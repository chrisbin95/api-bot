use serde::{Deserialize, Serialize};
use std::fmt;

/// Maximum characters allowed per user prompt (client and server enforced).
pub const MAX_PROMPT_CHARS: usize = 4_000;

/// Maximum characters retained in the rolling conversation summary.
pub const MAX_SUMMARY_CHARS: usize = 1_000;

/// Maximum number of recent conversational turns retained in `RollingContext`.
/// Each turn consists of up to 2 messages (user + assistant), so 2 turns = 4 messages.
pub const RECENT_WINDOW_TURNS: usize = 2;

/// Character threshold on `recent_window` that immediately triggers background summarization.
pub const RECENT_WINDOW_MAX_CHARS: usize = 1_500;

/// Trigger background summarization after every N completed turns.
pub const SUMMARIZE_EVERY_N_TURNS: usize = 3;

/// Maximum initial-byte latency in milliseconds before failing over.
pub const INITIAL_BYTE_TIMEOUT_MS: u64 = 8_000;

/// Maximum messages accepted in a single chat payload to enforce strict payload isolation.
/// (Up to 2 prior turns = 4 messages + 1 pending user message = 5 messages.)
pub const MAX_WIRE_MESSAGES: usize = 5;

/// Supported AI inference providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    #[default]
    Groq,
    Gemini,
    OpenRouter,
    Custom,
}

impl ProviderId {
    /// Ordered list of built-in providers for display and failover rotation.
    pub const ALL: [ProviderId; 4] = [
        ProviderId::Groq,
        ProviderId::Gemini,
        ProviderId::OpenRouter,
        ProviderId::Custom,
    ];

    /// Human-readable provider label.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Groq => "Groq",
            Self::Gemini => "Google Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::Custom => "Custom OpenAI-Compatible",
        }
    }

    /// Short badge label for compact mobile UI.
    #[must_use]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Groq => "Groq",
            Self::Gemini => "Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::Custom => "Custom",
        }
    }

    /// Default free-tier or recommended model identifier for this provider.
    #[must_use]
    pub const fn default_model(self) -> &'static str {
        match self {
            Self::Groq => "llama-3.3-70b-versatile",
            Self::Gemini => "gemini-2.5-flash",
            Self::OpenRouter => "openrouter/free",
            Self::Custom => "gpt-4o-mini",
        }
    }

    /// Default API base URL for OpenAI-compatible providers.
    #[must_use]
    pub const fn default_base_url(self) -> &'static str {
        match self {
            Self::Groq => "https://api.groq.com/openai/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Custom => "https://api.openai.com/v1",
        }
    }

    /// Environment variable name holding the server-side fallback API key.
    #[must_use]
    pub const fn env_key_name(self) -> Option<&'static str> {
        match self {
            Self::Groq => Some("GROQ_API_KEY"),
            Self::Gemini => Some("GEMINI_API_KEY"),
            Self::OpenRouter => Some("OPENROUTER_API_KEY"),
            Self::Custom => None,
        }
    }

    /// Slug identifier used in DOM values and localStorage keys.
    #[must_use]
    pub const fn as_slug(self) -> &'static str {
        match self {
            Self::Groq => "groq",
            Self::Gemini => "gemini",
            Self::OpenRouter => "openrouter",
            Self::Custom => "custom",
        }
    }

    /// Parse from a slug string.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "groq" => Some(Self::Groq),
            "gemini" => Some(Self::Gemini),
            "openrouter" => Some(Self::OpenRouter),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    /// Next provider in deterministic failover rotation.
    /// Skips `Custom` unless `include_custom` is true.
    #[must_use]
    pub fn next_failover(self, include_custom: bool) -> Option<Self> {
        let candidates: Vec<Self> = Self::ALL
            .iter()
            .copied()
            .filter(|&p| p != self && (include_custom || p != Self::Custom))
            .collect();
        let idx = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        for offset in 1..=Self::ALL.len() {
            let candidate = Self::ALL[(idx + offset) % Self::ALL.len()];
            if candidate != self && candidates.contains(&candidate) {
                return Some(candidate);
            }
        }
        None
    }
}

impl fmt::Display for ProviderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Conversation message role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

/// Minimal wire representation of a message sent to serverless endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireMessage {
    pub role: Role,
    pub content: String,
}

/// Typed, serializable application error mapped to exact HTTP status codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum AppError {
    QuotaExceeded {
        #[serde(default)]
        provider: Option<ProviderId>,
        #[serde(default)]
        upstream_status: Option<u16>,
        message: String,
    },
    InvalidApiKey {
        #[serde(default)]
        provider: Option<ProviderId>,
        message: String,
    },
    UpstreamTimeout {
        #[serde(default)]
        provider: Option<ProviderId>,
        message: String,
    },
    NetworkFailure {
        #[serde(default)]
        provider: Option<ProviderId>,
        #[serde(default)]
        upstream_status: Option<u16>,
        message: String,
    },
    MalformedStream {
        #[serde(default)]
        provider: Option<ProviderId>,
        message: String,
    },
    PayloadTooLarge {
        message: String,
    },
    AuthFailure(String),
    FirestoreSyncError(String),
}

impl AppError {
    /// Exact HTTP status code for this error variant.
    #[must_use]
    pub const fn status_code(&self) -> u16 {
        match self {
            Self::QuotaExceeded { .. } => 429,
            Self::InvalidApiKey { .. } | Self::AuthFailure(_) => 401,
            Self::UpstreamTimeout { .. } => 504,
            Self::NetworkFailure { .. } | Self::FirestoreSyncError(_) => 502,
            Self::MalformedStream { .. } => 422,
            Self::PayloadTooLarge { .. } => 413,
        }
    }

    /// Returns true if this error should trigger automatic provider failover.
    /// Triggers on HTTP 429, 402, 503, and > 8s initial-byte timeout (`UpstreamTimeout`).
    #[must_use]
    pub const fn is_failover_trigger(&self) -> bool {
        match self {
            Self::QuotaExceeded { .. } | Self::UpstreamTimeout { .. } => true,
            Self::NetworkFailure {
                upstream_status: Some(503 | 429 | 402),
                ..
            } => true,
            Self::InvalidApiKey { .. }
            | Self::NetworkFailure { .. }
            | Self::MalformedStream { .. }
            | Self::PayloadTooLarge { .. }
            | Self::AuthFailure(_)
            | Self::FirestoreSyncError(_) => false,
        }
    }

    /// Maps an upstream HTTP status code into an `AppError`.
    #[must_use]
    pub fn from_upstream_status(
        provider: ProviderId,
        status: u16,
        detail: String,
    ) -> Self {
        match status {
            429 => Self::QuotaExceeded {
                provider: Some(provider),
                upstream_status: Some(429),
                message: format!(
                    "{} rate limit or quota exceeded (HTTP 429). {}",
                    provider.display_name(),
                    detail
                ),
            },
            402 => Self::QuotaExceeded {
                provider: Some(provider),
                upstream_status: Some(402),
                message: format!(
                    "{} requires credits/quota (HTTP 402). {}",
                    provider.display_name(),
                    detail
                ),
            },
            401 | 403 => Self::InvalidApiKey {
                provider: Some(provider),
                message: format!(
                    "Authentication failed for {} (HTTP {}). Check your API key in Settings.",
                    provider.display_name(),
                    status
                ),
            },
            504 | 408 => Self::UpstreamTimeout {
                provider: Some(provider),
                message: format!(
                    "{} timed out (HTTP {}).",
                    provider.display_name(),
                    status
                ),
            },
            413 => Self::PayloadTooLarge {
                message: format!(
                    "Request payload exceeded {}'s limit (HTTP 413).",
                    provider.display_name()
                ),
            },
            _ => Self::NetworkFailure {
                provider: Some(provider),
                upstream_status: Some(status),
                message: format!(
                    "{} returned upstream error HTTP {}. {}",
                    provider.display_name(),
                    status,
                    detail
                ),
            },
        }
    }

    /// Maps an HTTP response status from `/api/chat` or `/api/summarize` when no JSON body was decoded.
    #[must_use]
    pub fn from_http_status(provider: ProviderId, status: u16, body: &str) -> Self {
        if let Ok(parsed) = serde_json::from_str::<Self>(body) {
            return parsed;
        }
        Self::from_upstream_status(provider, status, truncate_chars(body.trim(), 180))
    }

    /// Human-readable banner message suitable for end users.
    #[must_use]
    pub fn user_message(&self) -> String {
        match self {
            Self::QuotaExceeded { message, .. }
            | Self::InvalidApiKey { message, .. }
            | Self::UpstreamTimeout { message, .. }
            | Self::NetworkFailure { message, .. }
            | Self::MalformedStream { message, .. }
            | Self::PayloadTooLarge { message } => message.clone(),
            Self::AuthFailure(detail) => format!("Google sign-in error: {detail}"),
            Self::FirestoreSyncError(detail) => format!("Cloud session sync error: {detail}"),
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message())
    }
}

impl std::error::Error for AppError {}

/// Request payload for `POST /api/chat`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub provider: ProviderId,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub custom_base_url: Option<String>,
    #[serde(default)]
    pub system_prompt: String,
    pub messages: Vec<WireMessage>,
}

/// Request payload for `POST /api/summarize`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummarizeRequest {
    pub provider: ProviderId,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub custom_base_url: Option<String>,
    #[serde(default)]
    pub previous_summary: String,
    pub turns: Vec<WireMessage>,
}

/// Response payload from `POST /api/summarize`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SummarizeResponse {
    pub summary: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub provider_used: ProviderId,
}

/// Lightweight persisted conversation state stored in Cloud Firestore under
/// `users/{uid}/sessions/{session_id}`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavedSession {
    pub session_id: String,
    pub title: String,
    pub keywords: Vec<String>,
    pub absolute_summary: String,
    pub recent_turns: Vec<WireMessage>,
    pub last_provider: ProviderId,
    pub updated_at: String,
}

/// Normalized SSE chunk emitted by `POST /api/chat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Delta {
        text: String,
    },
    Done {
        #[serde(default)]
        latency_ms: Option<u64>,
    },
    Error {
        error: AppError,
    },
}

/// Formats the handoff / context system prompt injected into the active provider.
#[must_use]
pub fn format_system_prompt(summary: &str) -> String {
    let trimmed = summary.trim();
    if trimmed.is_empty() {
        "You are API BOT, a helpful, concise, and accurate AI assistant. Format code with fenced markdown code blocks including the language tag.".to_string()
    } else {
        format!(
            "Prior conversation summary: {trimmed}. Continue naturally without repeating this context.\n\nYou are API BOT, a helpful, concise, and accurate AI assistant. Format code with fenced markdown code blocks including the language tag."
        )
    }
}

/// Formats the system prompt injected when resuming a saved Firestore session.
#[must_use]
pub fn format_resume_system_prompt(absolute_summary: &str) -> String {
    let trimmed = absolute_summary.trim();
    if trimmed.is_empty() {
        format_system_prompt("")
    } else {
        format!(
            "Prior conversation summary: {trimmed}. Continue seamlessly from where the user left off.\n\nYou are API BOT, a helpful, concise, and accurate AI assistant. Format code with fenced markdown code blocks including the language tag."
        )
    }
}

/// Safely truncates a string to at most `max_chars` Unicode scalar values.
#[must_use]
pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_string();
    }
    input.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_status_codes_match_spec() {
        assert_eq!(
            AppError::QuotaExceeded {
                provider: Some(ProviderId::Groq),
                upstream_status: Some(429),
                message: String::new(),
            }
            .status_code(),
            429
        );
        assert_eq!(
            AppError::InvalidApiKey {
                provider: Some(ProviderId::Gemini),
                message: String::new(),
            }
            .status_code(),
            401
        );
        assert_eq!(
            AppError::UpstreamTimeout {
                provider: Some(ProviderId::OpenRouter),
                message: String::new(),
            }
            .status_code(),
            504
        );
        assert_eq!(
            AppError::NetworkFailure {
                provider: Some(ProviderId::Groq),
                upstream_status: Some(502),
                message: String::new(),
            }
            .status_code(),
            502
        );
        assert_eq!(
            AppError::MalformedStream {
                provider: Some(ProviderId::Gemini),
                message: String::new(),
            }
            .status_code(),
            422
        );
        assert_eq!(
            AppError::PayloadTooLarge {
                message: String::new(),
            }
            .status_code(),
            413
        );
    }

    #[test]
    fn failover_triggers_on_429_402_503_and_timeout() {
        assert!(AppError::from_upstream_status(ProviderId::Groq, 429, String::new()).is_failover_trigger());
        assert!(AppError::from_upstream_status(ProviderId::OpenRouter, 402, String::new()).is_failover_trigger());
        assert!(AppError::from_upstream_status(ProviderId::Gemini, 503, String::new()).is_failover_trigger());
        assert!(AppError::UpstreamTimeout {
            provider: Some(ProviderId::Groq),
            message: String::from("timeout"),
        }
        .is_failover_trigger());
        assert!(!AppError::InvalidApiKey {
            provider: Some(ProviderId::Groq),
            message: String::from("bad key"),
        }
        .is_failover_trigger());
    }

    #[test]
    fn provider_failover_rotation_skips_custom_when_unconfigured() {
        assert_eq!(ProviderId::Groq.next_failover(false), Some(ProviderId::Gemini));
        assert_eq!(
            ProviderId::Gemini.next_failover(false),
            Some(ProviderId::OpenRouter)
        );
        assert_eq!(
            ProviderId::OpenRouter.next_failover(false),
            Some(ProviderId::Groq)
        );
        assert_eq!(
            ProviderId::OpenRouter.next_failover(true),
            Some(ProviderId::Custom)
        );
    }
}
