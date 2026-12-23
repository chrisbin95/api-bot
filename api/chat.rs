use api_bot_shared::{
    truncate_chars, AppError, ChatRequest, ProviderId, Role, StreamEvent, INITIAL_BYTE_TIMEOUT_MS,
    MAX_PROMPT_CHARS, MAX_WIRE_MESSAGES,
};
use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::{BodyExt, StreamBody};
use hyper::body::Frame;
use hyper::{Method, StatusCode};
use serde_json::{json, Value};
use std::env;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use vercel_runtime::{run, service_fn, Error, Request, Response, ResponseBody};

const MAX_REQUEST_BYTES: usize = 32 * 1024;
const MAX_TOTAL_CHARS: usize = 16_000;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let service = service_fn(handler);
    run(service).await
}

async fn handler(req: Request) -> Result<Response<ResponseBody>, Error> {
    if req.method() == Method::OPTIONS {
        return cors_preflight_response();
    }

    if req.method() != Method::POST {
        return json_error_response(&AppError::NetworkFailure {
            provider: None,
            upstream_status: Some(405),
            message: String::from("Method not allowed. Use POST."),
        });
    }

    let custom_key = extract_custom_key(&req);
    let body_bytes = match read_bounded_body(req, MAX_REQUEST_BYTES).await {
        Ok(b) => b,
        Err(err) => return json_error_response(&err),
    };

    let chat_req: ChatRequest = match serde_json::from_slice(&body_bytes) {
        Ok(parsed) => parsed,
        Err(err) => {
            return json_error_response(&AppError::MalformedStream {
                provider: None,
                message: format!("Invalid JSON request payload: {err}"),
            });
        }
    };

    if let Err(err) = validate_chat_request(&chat_req) {
        return json_error_response(&err);
    }

    let api_key = match resolve_api_key(chat_req.provider, custom_key.as_deref()) {
        Ok(key) => key,
        Err(err) => return json_error_response(&err),
    };

    let client = match reqwest::Client::builder()
        .connect_timeout(Duration::from_millis(INITIAL_BYTE_TIMEOUT_MS))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return json_error_response(&AppError::NetworkFailure {
                provider: Some(chat_req.provider),
                upstream_status: None,
                message: format!("Failed to initialize HTTP client: {err}"),
            });
        }
    };

    let start = Instant::now();
    let request_builder = match build_upstream_request(&client, &chat_req, &api_key) {
        Ok(rb) => rb,
        Err(err) => return json_error_response(&err),
    };

    let upstream_resp = match tokio::time::timeout(
        Duration::from_millis(INITIAL_BYTE_TIMEOUT_MS),
        request_builder.send(),
    )
    .await
    {
        Ok(Ok(resp)) => resp,
        Ok(Err(err)) => {
            let app_err = if err.is_timeout() {
                AppError::UpstreamTimeout {
                    provider: Some(chat_req.provider),
                    message: format!(
                        "{} connection timed out after 8s.",
                        chat_req.provider.display_name()
                    ),
                }
            } else {
                AppError::NetworkFailure {
                    provider: Some(chat_req.provider),
                    upstream_status: err.status().map(|s| s.as_u16()),
                    message: format!(
                        "Failed to reach {}: {}",
                        chat_req.provider.display_name(),
                        err
                    ),
                }
            };
            return json_error_response(&app_err);
        }
        Err(_) => {
            return json_error_response(&AppError::UpstreamTimeout {
                provider: Some(chat_req.provider),
                message: format!(
                    "{} exceeded 8s initial-byte timeout.",
                    chat_req.provider.display_name()
                ),
            });
        }
    };

    let status = upstream_resp.status();
    if !status.is_success() {
        let error_text = upstream_resp.text().await.unwrap_or_default();
        let detail = extract_upstream_error_detail(&error_text);
        let app_err = AppError::from_upstream_status(chat_req.provider, status.as_u16(), detail);
        return json_error_response(&app_err);
    }

    let mut byte_stream = upstream_resp.bytes_stream();
    let first_chunk = match tokio::time::timeout(
        Duration::from_millis(INITIAL_BYTE_TIMEOUT_MS.saturating_sub(start.elapsed().as_millis() as u64).max(1_000)),
        byte_stream.next(),
    )
    .await
    {
        Ok(Some(Ok(chunk))) => Some(chunk),
        Ok(Some(Err(err))) => {
            return json_error_response(&AppError::NetworkFailure {
                provider: Some(chat_req.provider),
                upstream_status: None,
                message: format!(
                    "{} stream interrupted before first byte: {err}",
                    chat_req.provider.display_name()
                ),
            });
        }
        Ok(None) => None,
        Err(_) => {
            return json_error_response(&AppError::UpstreamTimeout {
                provider: Some(chat_req.provider),
                message: format!(
                    "{} timed out waiting for initial response byte (> 8s).",
                    chat_req.provider.display_name()
                ),
            });
        }
    };

    let (tx, rx) = mpsc::channel::<Result<Frame<Bytes>, Error>>(32);
    let provider = chat_req.provider;

    tokio::spawn(async move {
        let mut line_buf = Vec::<u8>::new();
        let mut sent_done = false;

        if let Some(chunk) = first_chunk {
            if process_chunk(provider, &chunk, &mut line_buf, &tx, start, &mut sent_done).await {
                return;
            }
        }

        while let Some(next_item) = byte_stream.next().await {
            match next_item {
                Ok(chunk) => {
                    if process_chunk(provider, &chunk, &mut line_buf, &tx, start, &mut sent_done)
                        .await
                    {
                        return;
                    }
                }
                Err(err) => {
                    let _ = send_sse_event(
                        &tx,
                        &StreamEvent::Error {
                            error: AppError::NetworkFailure {
                                provider: Some(provider),
                                upstream_status: None,
                                message: format!("Stream read error: {err}"),
                            },
                        },
                    )
                    .await;
                    return;
                }
            }
        }

        if !line_buf.is_empty() {
            let trailing = String::from_utf8_lossy(&line_buf).to_string();
            let _ = handle_sse_line(provider, &trailing, &tx, start, &mut sent_done).await;
        }

        if !sent_done {
            let latency_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = send_sse_event(&tx, &StreamEvent::Done { latency_ms: Some(latency_ms) }).await;
        }
    });

    let stream = ReceiverStream::new(rx);
    let body = ResponseBody::from(StreamBody::new(stream));

    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream; charset=utf-8")
        .header("cache-control", "no-cache, no-transform")
        .header("x-accel-buffering", "no")
        .header("access-control-allow-origin", "*")
        .body(body)
        .map_err(|e| Box::new(e) as Error)
}

async fn process_chunk(
    provider: ProviderId,
    chunk: &Bytes,
    line_buf: &mut Vec<u8>,
    tx: &mpsc::Sender<Result<Frame<Bytes>, Error>>,
    start: Instant,
    sent_done: &mut bool,
) -> bool {
    for &byte in chunk.iter() {
        if byte == b'\n' {
            let line = String::from_utf8_lossy(line_buf).to_string();
            line_buf.clear();
            if handle_sse_line(provider, &line, tx, start, sent_done).await {
                return true;
            }
        } else if byte != b'\r' {
            line_buf.push(byte);
        }
    }
    false
}

/// Returns `true` if the stream should terminate immediately.
async fn handle_sse_line(
    provider: ProviderId,
    raw_line: &str,
    tx: &mpsc::Sender<Result<Frame<Bytes>, Error>>,
    start: Instant,
    sent_done: &mut bool,
) -> bool {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return false;
    }

    let Some(data) = trimmed.strip_prefix("data:") else {
        return false;
    };
    let payload = data.trim();
    if payload.is_empty() {
        return false;
    }

    if payload == "[DONE]" {
        *sent_done = true;
        let latency_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        let _ = send_sse_event(tx, &StreamEvent::Done { latency_ms: Some(latency_ms) }).await;
        return true;
    }

    let parsed: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(err) => {
            let _ = send_sse_event(
                tx,
                &StreamEvent::Error {
                    error: AppError::MalformedStream {
                        provider: Some(provider),
                        message: format!("Malformed SSE JSON from {}: {err}", provider.display_name()),
                    },
                },
            )
            .await;
            return true;
        }
    };

    if let Some(err_obj) = parsed.get("error") {
        let code = err_obj
            .get("code")
            .and_then(Value::as_u64)
            .and_then(|c| u16::try_from(c).ok())
            .unwrap_or(502);
        let msg = err_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Upstream streaming error")
            .to_string();
        let app_err = if code >= 400 {
            AppError::from_upstream_status(provider, code, msg)
        } else {
            AppError::MalformedStream {
                provider: Some(provider),
                message: msg,
            }
        };
        let _ = send_sse_event(tx, &StreamEvent::Error { error: app_err }).await;
        return true;
    }

    let delta_text = match provider {
        ProviderId::Gemini => extract_gemini_delta(&parsed),
        ProviderId::Groq | ProviderId::OpenRouter | ProviderId::Custom => {
            extract_openai_delta(&parsed)
        }
    };

    if let Some(text) = delta_text {
        if !text.is_empty() && send_sse_event(tx, &StreamEvent::Delta { text }).await.is_err() {
            return true;
        }
    }

    false
}

fn extract_openai_delta(value: &Value) -> Option<String> {
    value
        .get("choices")?
        .as_array()?
        .first()?
        .get("delta")?
        .get("content")?
        .as_str()
        .map(ToString::to_string)
}

fn extract_gemini_delta(value: &Value) -> Option<String> {
    let parts = value
        .get("candidates")?
        .as_array()?
        .first()?
        .get("content")?
        .get("parts")?
        .as_array()?;

    let mut out = String::new();
    for part in parts {
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            out.push_str(text);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

async fn send_sse_event(
    tx: &mpsc::Sender<Result<Frame<Bytes>, Error>>,
    event: &StreamEvent,
) -> Result<(), ()> {
    let serialized = serde_json::to_string(event).map_err(|_| ())?;
    let frame_str = format!("data: {serialized}\n\n");
    tx.send(Ok(Frame::data(Bytes::from(frame_str))))
        .await
        .map_err(|_| ())
}

fn extract_custom_key(req: &Request) -> Option<String> {
    req.headers()
        .get("x-custom-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn resolve_api_key(provider: ProviderId, custom_key: Option<&str>) -> Result<String, AppError> {
    if let Some(key) = custom_key {
        return Ok(key.to_string());
    }

    if let Some(env_name) = provider.env_key_name() {
        if let Ok(val) = env::var(env_name) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
    }

    Err(AppError::InvalidApiKey {
        provider: Some(provider),
        message: format!(
            "No API key configured for {}. Add a personal key in Settings or configure the server environment variable.",
            provider.display_name()
        ),
    })
}

async fn read_bounded_body(mut req: Request, max_bytes: usize) -> Result<Vec<u8>, AppError> {
    let mut buf = Vec::new();
    while let Some(frame_res) = req.body_mut().frame().await {
        let frame = frame_res.map_err(|err| AppError::NetworkFailure {
            provider: None,
            upstream_status: None,
            message: format!("Failed to read request body: {err}"),
        })?;
        if let Some(data) = frame.data_ref() {
            if buf.len().saturating_add(data.len()) > max_bytes {
                return Err(AppError::PayloadTooLarge {
                    message: format!("Request body exceeds {max_bytes} byte limit."),
                });
            }
            buf.extend_from_slice(data);
        }
    }
    Ok(buf)
}

fn validate_chat_request(req: &ChatRequest) -> Result<(), AppError> {
    if req.messages.is_empty() {
        return Err(AppError::MalformedStream {
            provider: Some(req.provider),
            message: String::from("Conversation payload must contain at least one message."),
        });
    }

    if req.messages.len() > MAX_WIRE_MESSAGES {
        return Err(AppError::PayloadTooLarge {
            message: format!(
                "Strict payload isolation rejects > {MAX_WIRE_MESSAGES} messages per request."
            ),
        });
    }

    let mut total_chars = req.system_prompt.chars().count();
    for msg in &req.messages {
        let count = msg.content.chars().count();
        if msg.role == Role::User && count > MAX_PROMPT_CHARS {
            return Err(AppError::PayloadTooLarge {
                message: format!(
                    "User prompt exceeds maximum length of {MAX_PROMPT_CHARS} characters."
                ),
            });
        }
        total_chars = total_chars.saturating_add(count);
    }

    if total_chars > MAX_TOTAL_CHARS {
        return Err(AppError::PayloadTooLarge {
            message: format!("Total context payload exceeds {MAX_TOTAL_CHARS} characters."),
        });
    }

    if req.provider == ProviderId::Custom {
        let base = req.custom_base_url.as_deref().map(str::trim).unwrap_or("");
        validate_custom_base_url(base)?;
    }

    Ok(())
}

fn validate_custom_base_url(raw_url: &str) -> Result<String, AppError> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(AppError::InvalidApiKey {
            provider: Some(ProviderId::Custom),
            message: String::from("Custom provider requires a Base URL in Settings."),
        });
    }
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(AppError::MalformedStream {
            provider: Some(ProviderId::Custom),
            message: String::from("Custom Base URL must start with https:// or http://."),
        });
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("169.254.169.254") || lower.contains("metadata.google.internal") {
        return Err(AppError::InvalidApiKey {
            provider: Some(ProviderId::Custom),
            message: String::from("Blocked restricted metadata endpoint URL."),
        });
    }
    Ok(trimmed.to_string())
}

fn build_upstream_request(
    client: &reqwest::Client,
    req: &ChatRequest,
    api_key: &str,
) -> Result<reqwest::RequestBuilder, AppError> {
    let model = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| req.provider.default_model());

    match req.provider {
        ProviderId::Gemini => {
            let clean_model = model.strip_prefix("models/").unwrap_or(model);
            let url = format!(
                "{}/models/{}:streamGenerateContent?alt=sse",
                ProviderId::Gemini.default_base_url(),
                clean_model
            );

            let contents: Vec<Value> = req
                .messages
                .iter()
                .filter(|m| m.role != Role::System)
                .map(|m| {
                    let role = match m.role {
                        Role::Assistant => "model",
                        Role::User | Role::System => "user",
                    };
                    json!({
                        "role": role,
                        "parts": [{ "text": m.content }]
                    })
                })
                .collect();

            let mut body = json!({
                "contents": contents,
                "generationConfig": {
                    "temperature": 0.7
                }
            });

            if !req.system_prompt.trim().is_empty() {
                body["system_instruction"] = json!({
                    "parts": [{ "text": req.system_prompt }]
                });
            }

            Ok(client
                .post(url)
                .header("x-goog-api-key", api_key)
                .header("content-type", "application/json")
                .json(&body))
        }
        ProviderId::Groq | ProviderId::OpenRouter | ProviderId::Custom => {
            let base_url = if req.provider == ProviderId::Custom {
                validate_custom_base_url(req.custom_base_url.as_deref().unwrap_or(""))?
            } else {
                req.provider.default_base_url().to_string()
            };
            let url = format!("{base_url}/chat/completions");

            let mut messages = Vec::with_capacity(req.messages.len() + 1);
            if !req.system_prompt.trim().is_empty() {
                messages.push(json!({
                    "role": "system",
                    "content": req.system_prompt
                }));
            }
            for m in &req.messages {
                let role = match m.role {
                    Role::System => "system",
                    Role::User => "user",
                    Role::Assistant => "assistant",
                };
                messages.push(json!({
                    "role": role,
                    "content": m.content
                }));
            }

            let body = json!({
                "model": model,
                "stream": true,
                "temperature": 0.7,
                "messages": messages
            });

            let mut builder = client
                .post(url)
                .bearer_auth(api_key)
                .header("content-type", "application/json");

            if req.provider == ProviderId::OpenRouter {
                builder = builder
                    .header("HTTP-Referer", "https://api-bot.vercel.app")
                    .header("X-Title", "API BOT");
            }

            Ok(builder.json(&body))
        }
    }
}

fn extract_upstream_error_detail(raw: &str) -> String {
    if let Ok(val) = serde_json::from_str::<Value>(raw) {
        if let Some(msg) = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
        {
            return truncate_chars(msg.trim(), 180);
        }
        if let Some(msg) = val.get("message").and_then(Value::as_str) {
            return truncate_chars(msg.trim(), 180);
        }
    }
    truncate_chars(raw.trim(), 180)
}

fn json_error_response(err: &AppError) -> Result<Response<ResponseBody>, Error> {
    let status = StatusCode::from_u16(err.status_code()).unwrap_or(StatusCode::BAD_GATEWAY);
    let body_json = serde_json::to_string(err).unwrap_or_else(|_| {
        String::from("{\"code\":\"network_failure\",\"message\":\"Serialization error\"}")
    });
    Response::builder()
        .status(status)
        .header("content-type", "application/json; charset=utf-8")
        .header("access-control-allow-origin", "*")
        .body(ResponseBody::from(body_json))
        .map_err(|e| Box::new(e) as Error)
}

fn cors_preflight_response() -> Result<Response<ResponseBody>, Error> {
    Response::builder()
        .status(StatusCode::NO_CONTENT)
        .header("access-control-allow-origin", "*")
        .header("access-control-allow-methods", "POST, OPTIONS")
        .header(
            "access-control-allow-headers",
            "content-type, x-custom-api-key",
        )
        .body(ResponseBody::from(()))
        .map_err(|e| Box::new(e) as Error)
}
