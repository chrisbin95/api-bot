use api_bot_shared::{
    truncate_chars, AppError, ProviderId, Role, SummarizeRequest, SummarizeResponse,
    INITIAL_BYTE_TIMEOUT_MS, MAX_SUMMARY_CHARS,
};
use http_body_util::BodyExt;
use hyper::{Method, StatusCode};
use serde_json::{json, Value};
use std::env;
use std::time::Duration;
use vercel_runtime::{run, service_fn, Error, Request, Response, ResponseBody};

const MAX_REQUEST_BYTES: usize = 32 * 1024;
const SUMMARIZE_SYSTEM_PROMPT: &str = "You are a concise conversation state compressor. Merge the prior summary and recent turns into a valid JSON object with EXACTLY these keys: {\"title\": \"3 to 5 word session title\", \"keywords\": [\"3 to 5 concise topic tags\"], \"summary\": \"neutral, factual 3-to-4-sentence summary under 950 characters preserving goals, decisions, constraints, and open questions\"}. Output ONLY raw JSON with no markdown fences or preamble.";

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

    let sum_req: SummarizeRequest = match serde_json::from_slice(&body_bytes) {
        Ok(parsed) => parsed,
        Err(err) => {
            return json_error_response(&AppError::MalformedStream {
                provider: None,
                message: format!("Invalid JSON summarize payload: {err}"),
            });
        }
    };

    if sum_req.turns.is_empty() && sum_req.previous_summary.trim().is_empty() {
        return json_ok_response(&SummarizeResponse {
            summary: String::new(),
            title: String::from("New Session"),
            keywords: Vec::new(),
            provider_used: sum_req.provider,
        });
    }

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(INITIAL_BYTE_TIMEOUT_MS))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return json_error_response(&AppError::NetworkFailure {
                provider: Some(sum_req.provider),
                upstream_status: None,
                message: format!("Failed to initialize HTTP client: {err}"),
            });
        }
    };

    let prompt_text = build_compression_prompt(&sum_req);
    let candidates = build_candidate_providers(sum_req.provider, custom_key.as_deref());

    let mut last_error: Option<AppError> = None;

    for (provider, api_key) in candidates {
        let model_override = if provider == sum_req.provider {
            sum_req.model.as_deref()
        } else {
            None
        };
        let custom_url = if provider == ProviderId::Custom {
            sum_req.custom_base_url.as_deref()
        } else {
            None
        };

        match call_provider_summarize(
            &client,
            provider,
            &api_key,
            model_override,
            custom_url,
            &prompt_text,
        )
        .await
        {
            Ok(raw_output) => {
                if let Some(parsed) = parse_summarize_output(&raw_output, provider) {
                    return json_ok_response(&parsed);
                }
                last_error = Some(AppError::MalformedStream {
                    provider: Some(provider),
                    message: String::from("Summarization returned an empty summary."),
                });
            }
            Err(err) => {
                last_error = Some(err);
            }
        }
    }

    let final_err = last_error.unwrap_or_else(|| AppError::InvalidApiKey {
        provider: Some(sum_req.provider),
        message: String::from("No configured provider available for summarization."),
    });
    json_error_response(&final_err)
}

fn build_candidate_providers(
    primary: ProviderId,
    custom_key: Option<&str>,
) -> Vec<(ProviderId, String)> {
    let mut list = Vec::new();

    if let Some(key) = resolve_key(primary, custom_key) {
        list.push((primary, key));
    }

    for candidate in [ProviderId::Groq, ProviderId::Gemini, ProviderId::OpenRouter] {
        if candidate == primary {
            continue;
        }
        if let Some(key) = resolve_key(candidate, None) {
            list.push((candidate, key));
        }
    }

    list
}

fn resolve_key(provider: ProviderId, custom_key: Option<&str>) -> Option<String> {
    if let Some(key) = custom_key {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    let env_name = provider.env_key_name()?;
    env::var(env_name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn build_compression_prompt(req: &SummarizeRequest) -> String {
    let prior = truncate_chars(req.previous_summary.trim(), MAX_SUMMARY_CHARS);
    let mut out = String::new();
    if prior.is_empty() {
        out.push_str("Prior summary: (none)\n\nRecent turns:\n");
    } else {
        out.push_str("Prior summary:\n");
        out.push_str(&prior);
        out.push_str("\n\nRecent turns:\n");
    }

    for turn in req.turns.iter().rev().take(6).collect::<Vec<_>>().into_iter().rev() {
        let label = match turn.role {
            Role::User => "User",
            Role::Assistant => "Assistant",
            Role::System => "System",
        };
        let content = truncate_chars(turn.content.trim(), 1_500);
        out.push_str(label);
        out.push_str(": ");
        out.push_str(&content);
        out.push('\n');
    }
    out
}

async fn call_provider_summarize(
    client: &reqwest::Client,
    provider: ProviderId,
    api_key: &str,
    model_override: Option<&str>,
    custom_base_url: Option<&str>,
    prompt_text: &str,
) -> Result<String, AppError> {
    let model = model_override
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| provider.default_model());

    let request = match provider {
        ProviderId::Gemini => {
            let clean_model = model.strip_prefix("models/").unwrap_or(model);
            let url = format!(
                "{}/models/{}:generateContent",
                ProviderId::Gemini.default_base_url(),
                clean_model
            );
            let body = json!({
                "system_instruction": {
                    "parts": [{ "text": SUMMARIZE_SYSTEM_PROMPT }]
                },
                "contents": [{
                    "role": "user",
                    "parts": [{ "text": prompt_text }]
                }],
                "generationConfig": {
                    "temperature": 0.2,
                    "maxOutputTokens": 384
                }
            });
            client
                .post(url)
                .header("x-goog-api-key", api_key)
                .header("content-type", "application/json")
                .json(&body)
        }
        ProviderId::Groq | ProviderId::OpenRouter | ProviderId::Custom => {
            let base_url = if provider == ProviderId::Custom {
                validate_custom_base_url(custom_base_url.unwrap_or(""))?
            } else {
                provider.default_base_url().to_string()
            };
            let url = format!("{base_url}/chat/completions");
            let body = json!({
                "model": model,
                "stream": false,
                "temperature": 0.2,
                "max_tokens": 384,
                "messages": [
                    { "role": "system", "content": SUMMARIZE_SYSTEM_PROMPT },
                    { "role": "user", "content": prompt_text }
                ]
            });

            let mut builder = client
                .post(url)
                .bearer_auth(api_key)
                .header("content-type", "application/json");
            if provider == ProviderId::OpenRouter {
                builder = builder
                    .header("HTTP-Referer", "https://api-bot.vercel.app")
                    .header("X-Title", "API BOT");
            }
            builder.json(&body)
        }
    };

    let resp = tokio::time::timeout(
        Duration::from_millis(INITIAL_BYTE_TIMEOUT_MS),
        request.send(),
    )
    .await
    .map_err(|_| AppError::UpstreamTimeout {
        provider: Some(provider),
        message: format!("{} summarization timed out after 8s.", provider.display_name()),
    })?
    .map_err(|err| {
        if err.is_timeout() {
            AppError::UpstreamTimeout {
                provider: Some(provider),
                message: format!("{} summarization timed out.", provider.display_name()),
            }
        } else {
            AppError::NetworkFailure {
                provider: Some(provider),
                upstream_status: err.status().map(|s| s.as_u16()),
                message: format!("Failed to reach {}: {err}", provider.display_name()),
            }
        }
    })?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(AppError::from_upstream_status(
            provider,
            status.as_u16(),
            truncate_chars(text.trim(), 180),
        ));
    }

    let val: Value = serde_json::from_str(&text).map_err(|err| AppError::MalformedStream {
        provider: Some(provider),
        message: format!("Invalid JSON response from {}: {err}", provider.display_name()),
    })?;

    let summary = match provider {
        ProviderId::Gemini => val
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            }),
        ProviderId::Groq | ProviderId::OpenRouter | ProviderId::Custom => val
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
    };

    summary.ok_or_else(|| AppError::MalformedStream {
        provider: Some(provider),
        message: format!(
            "Missing summary content in {} response.",
            provider.display_name()
        ),
    })
}

fn validate_custom_base_url(raw_url: &str) -> Result<String, AppError> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(AppError::InvalidApiKey {
            provider: Some(ProviderId::Custom),
            message: String::from("Custom provider requires a Base URL."),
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

fn extract_custom_key(req: &Request) -> Option<String> {
    req.headers()
        .get("x-custom-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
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

fn json_ok_response(payload: &SummarizeResponse) -> Result<Response<ResponseBody>, Error> {
    let body_json = serde_json::to_string(payload).map_err(|e| Box::new(e) as Error)?;
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/json; charset=utf-8")
        .header("access-control-allow-origin", "*")
        .body(ResponseBody::from(body_json))
        .map_err(|e| Box::new(e) as Error)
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

#[derive(serde::Deserialize)]
struct RawSummarizeJson {
    #[serde(default)]
    title: String,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    summary: String,
}

fn strip_markdown_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(after_open) = trimmed.strip_prefix("```") {
        let after_lang = after_open
            .find('\n')
            .map_or(after_open, |idx| &after_open[idx + 1..]);
        let body = after_lang.strip_suffix("```").unwrap_or(after_lang);
        return body.trim();
    }
    trimmed
}

/// Parses structured JSON `{ title, keywords, summary }` from an upstream LLM.
/// Safely falls back to plain-text parsing without returning a 422 error if the
/// model outputs unstructured prose or malformed JSON.
fn parse_summarize_output(raw: &str, provider: ProviderId) -> Option<SummarizeResponse> {
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return None;
    }

    let candidate = strip_markdown_fences(cleaned);
    let json_slice = match (candidate.find('{'), candidate.rfind('}')) {
        (Some(start), Some(end)) if end > start => &candidate[start..=end],
        _ => candidate,
    };

    if let Ok(parsed) = serde_json::from_str::<RawSummarizeJson>(json_slice) {
        let summary = truncate_chars(parsed.summary.trim(), MAX_SUMMARY_CHARS);
        if !summary.is_empty() {
            let title = normalize_title(&parsed.title, &summary);
            let keywords = normalize_keywords(&parsed.keywords, &summary);
            return Some(SummarizeResponse {
                summary,
                title,
                keywords,
                provider_used: provider,
            });
        }
    }

    // Safe fallback: treat cleaned output as summary and derive title + keywords.
    let summary = truncate_chars(cleaned, MAX_SUMMARY_CHARS);
    let title = derive_fallback_title(&summary);
    let keywords = derive_fallback_keywords(&summary);

    Some(SummarizeResponse {
        summary,
        title,
        keywords,
        provider_used: provider,
    })
}

fn normalize_title(raw_title: &str, summary: &str) -> String {
    let cleaned = raw_title
        .trim()
        .trim_matches(|c: char| c == '"' || c == '\'' || c == '.');
    if cleaned.is_empty() {
        return derive_fallback_title(summary);
    }
    let words: Vec<&str> = cleaned.split_whitespace().take(6).collect();
    if words.is_empty() {
        derive_fallback_title(summary)
    } else {
        truncate_chars(&words.join(" "), 64)
    }
}

fn normalize_keywords(raw_keywords: &[String], summary: &str) -> Vec<String> {
    let mut tags: Vec<String> = raw_keywords
        .iter()
        .map(|k| truncate_chars(k.trim(), 28))
        .filter(|k| !k.is_empty())
        .take(5)
        .collect();
    if tags.is_empty() {
        tags = derive_fallback_keywords(summary);
    }
    tags
}

fn derive_fallback_title(summary: &str) -> String {
    let words: Vec<&str> = summary
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '_'))
        .filter(|w| !w.is_empty())
        .take(5)
        .collect();
    if words.is_empty() {
        String::from("Saved Chat Session")
    } else {
        truncate_chars(&words.join(" "), 64)
    }
}

fn derive_fallback_keywords(summary: &str) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "the", "and", "for", "with", "that", "this", "from", "into", "about", "user",
        "assistant", "have", "has", "was", "were", "will", "would", "could", "should",
        "they", "their", "there", "then", "than", "when", "where", "which", "while",
        "continue", "session", "summary", "using",
    ];

    let mut keywords: Vec<String> = Vec::new();
    for raw_word in summary.split_whitespace() {
        let cleaned = raw_word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '_');
        if cleaned.len() < 3 {
            continue;
        }
        let lower = cleaned.to_ascii_lowercase();
        if STOP_WORDS.contains(&lower.as_str()) {
            continue;
        }
        if !keywords.iter().any(|existing| existing.eq_ignore_ascii_case(cleaned)) {
            keywords.push(truncate_chars(cleaned, 24));
            if keywords.len() >= 4 {
                break;
            }
        }
    }
    if keywords.is_empty() {
        keywords.push(String::from("General"));
    }
    keywords
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_strict_json_summarize_output() {
        let raw = r#"{"title":"Rust Wasm Chatbot Setup","keywords":["Rust Wasm","Leptos","Vercel","SSE"],"summary":"The user built a Leptos CSR chatbot with Vercel Rust functions and SSE streaming."}"#;
        let parsed = parse_summarize_output(raw, ProviderId::Groq);
        assert!(parsed.is_some());
        if let Some(resp) = parsed {
            assert_eq!(resp.title, "Rust Wasm Chatbot Setup");
            assert_eq!(resp.keywords, vec!["Rust Wasm", "Leptos", "Vercel", "SSE"]);
            assert!(resp.summary.contains("Leptos CSR chatbot"));
            assert_eq!(resp.provider_used, ProviderId::Groq);
        }
    }

    #[test]
    fn parses_fenced_json_summarize_output() {
        let raw = "```json\n{\"title\":\"Firestore Auth Flow\",\"keywords\":[\"Firebase\",\"Firestore\",\"Google Auth\"],\"summary\":\"Configured Google OAuth and Firestore session persistence.\"}\n```";
        let parsed = parse_summarize_output(raw, ProviderId::Gemini);
        assert!(parsed.is_some());
        if let Some(resp) = parsed {
            assert_eq!(resp.title, "Firestore Auth Flow");
            assert_eq!(resp.keywords.len(), 3);
            assert_eq!(resp.provider_used, ProviderId::Gemini);
        }
    }

    #[test]
    fn falls_back_gracefully_on_plain_text_output() {
        let raw = "Building a fault-tolerant Rust Wasm chatbot with Groq failover and Firestore session persistence.";
        let parsed = parse_summarize_output(raw, ProviderId::OpenRouter);
        assert!(parsed.is_some());
        if let Some(resp) = parsed {
            assert_eq!(resp.summary, raw);
            assert!(!resp.title.is_empty());
            assert!(!resp.keywords.is_empty());
            assert_eq!(resp.provider_used, ProviderId::OpenRouter);
        }
    }

    #[test]
    fn falls_back_gracefully_on_malformed_json() {
        let raw = "{\"title\": \"Broken JSON\", \"summary\":";
        let parsed = parse_summarize_output(raw, ProviderId::Groq);
        assert!(parsed.is_some());
        if let Some(resp) = parsed {
            assert_eq!(resp.summary, raw);
            assert!(!resp.title.is_empty());
            assert!(!resp.keywords.is_empty());
        }
    }
}
