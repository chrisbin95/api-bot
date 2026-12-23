use crate::firebase::auth::{
    attach_auth_listener, is_firebase_configured, sign_in_with_google, sign_out, UserProfile,
};
use crate::firebase::firestore::{delete_session, list_user_sessions, save_or_update_session};
use api_bot_shared::{
    format_resume_system_prompt, format_system_prompt, truncate_chars, AppError, ChatRequest,
    ProviderId, Role, SavedSession, StreamEvent, SummarizeRequest, SummarizeResponse, WireMessage,
    INITIAL_BYTE_TIMEOUT_MS, MAX_PROMPT_CHARS, MAX_SUMMARY_CHARS, RECENT_WINDOW_MAX_CHARS,
    RECENT_WINDOW_TURNS, SUMMARIZE_EVERY_N_TURNS,
};
use gloo_timers::callback::Timeout;
use js_sys::{Reflect, Uint8Array};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, Headers, ReadableStreamDefaultReader, Request, RequestInit, RequestMode,
    Response,
};

const SETTINGS_STORAGE_KEY: &str = "api_bot_settings_v1";

/// UI message representation stored in the chat display list and `RollingContext`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub content: String,
    pub provider: Option<ProviderId>,
    pub latency_ms: Option<u64>,
    pub is_streaming: bool,
}

/// Strict payload-isolated context buffer.
/// Never transmits full conversation history to any LLM API.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RollingContext {
    pub summary: String,
    pub recent_window: VecDeque<Message>,
}

impl RollingContext {
    /// Appends a completed user/assistant turn and caps `recent_window` to the last 2 turns.
    pub fn push_turn(&mut self, user_msg: Message, assistant_msg: Message) {
        self.recent_window.push_back(user_msg);
        self.recent_window.push_back(assistant_msg);
        let max_msgs = RECENT_WINDOW_TURNS * 2;
        while self.recent_window.len() > max_msgs {
            self.recent_window.pop_front();
        }
    }

    /// Total character count across messages currently in `recent_window`.
    #[must_use]
    pub fn recent_window_chars(&self) -> usize {
        self.recent_window
            .iter()
            .map(|m| m.content.chars().count())
            .sum()
    }

    /// Current summary character count (capped at `MAX_SUMMARY_CHARS`).
    #[must_use]
    pub fn summary_chars(&self) -> usize {
        self.summary.chars().count()
    }

    /// Updates the rolling summary with safe UTF-8 truncation at `MAX_SUMMARY_CHARS`.
    pub fn set_summary(&mut self, next_summary: &str) {
        self.summary = truncate_chars(next_summary.trim(), MAX_SUMMARY_CHARS);
    }

    /// Builds the isolated wire message list for `/api/chat`.
    /// When `handoff_only` is true (provider switch), drops prior raw history and sends
    /// ONLY the pending/latest user message alongside the summary system prompt.
    #[must_use]
    pub fn build_wire_messages(&self, pending_user: &str, handoff_only: bool) -> Vec<WireMessage> {
        let mut out = Vec::new();
        if !handoff_only {
            for msg in &self.recent_window {
                out.push(WireMessage {
                    role: msg.role,
                    content: msg.content.clone(),
                });
            }
        }
        out.push(WireMessage {
            role: Role::User,
            content: pending_user.to_string(),
        });
        out
    }

    /// Fail-safe local summary fallback used when switching providers before background
    /// summarization completes or when `/api/summarize` is unavailable.
    pub fn fold_window_locally_and_drop(&mut self) {
        if self.recent_window.is_empty() {
            return;
        }
        let mut combined = String::new();
        if !self.summary.trim().is_empty() {
            combined.push_str(self.summary.trim());
            combined.push(' ');
        }
        for msg in &self.recent_window {
            let prefix = match msg.role {
                Role::User => "User asked: ",
                Role::Assistant => "Assistant answered: ",
                Role::System => "",
            };
            combined.push_str(prefix);
            combined.push_str(&truncate_chars(msg.content.trim(), 140));
            combined.push_str(". ");
        }
        self.summary = truncate_chars(combined.trim(), MAX_SUMMARY_CHARS);
        self.recent_window.clear();
    }

    /// Restores `RollingContext` from a persisted `SavedSession`, capping
    /// `recent_window` to at most `RECENT_WINDOW_TURNS * 2` (4) messages.
    pub fn restore_from_session(&mut self, session: &SavedSession) {
        self.summary = truncate_chars(session.absolute_summary.trim(), MAX_SUMMARY_CHARS);
        self.recent_window.clear();
        let max_msgs = RECENT_WINDOW_TURNS * 2;
        let skip = session.recent_turns.len().saturating_sub(max_msgs);
        for (idx, turn) in session.recent_turns.iter().skip(skip).enumerate() {
            self.recent_window.push_back(Message {
                id: format!("resumed-{idx}"),
                role: turn.role,
                content: turn.content.clone(),
                provider: if turn.role == Role::Assistant {
                    Some(session.last_provider)
                } else {
                    None
                },
                latency_ms: None,
                is_streaming: false,
            });
        }
    }
}

/// BYOK and model configuration persisted exclusively in browser `localStorage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UserSettings {
    pub active_provider: ProviderId,
    pub groq_api_key: String,
    pub gemini_api_key: String,
    pub openrouter_api_key: String,
    pub custom_api_key: String,
    pub groq_model: String,
    pub gemini_model: String,
    pub openrouter_model: String,
    pub custom_base_url: String,
    pub custom_model: String,
}

impl UserSettings {
    #[must_use]
    pub fn key_for(&self, provider: ProviderId) -> Option<String> {
        let raw = match provider {
            ProviderId::Groq => &self.groq_api_key,
            ProviderId::Gemini => &self.gemini_api_key,
            ProviderId::OpenRouter => &self.openrouter_api_key,
            ProviderId::Custom => &self.custom_api_key,
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    #[must_use]
    pub fn model_for(&self, provider: ProviderId) -> Option<String> {
        let raw = match provider {
            ProviderId::Groq => &self.groq_model,
            ProviderId::Gemini => &self.gemini_model,
            ProviderId::OpenRouter => &self.openrouter_model,
            ProviderId::Custom => &self.custom_model,
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    #[must_use]
    pub fn effective_model(&self, provider: ProviderId) -> String {
        self.model_for(provider)
            .unwrap_or_else(|| provider.default_model().to_string())
    }

    #[must_use]
    pub fn custom_base_url_opt(&self) -> Option<String> {
        let trimmed = self.custom_base_url.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    #[must_use]
    pub fn has_custom_configured(&self) -> bool {
        !self.custom_base_url.trim().is_empty() && !self.custom_api_key.trim().is_empty()
    }

    #[must_use]
    pub fn load_from_storage() -> Self {
        let Some(window) = web_sys::window() else {
            return Self::default();
        };
        let Ok(Some(storage)) = window.local_storage() else {
            return Self::default();
        };
        let Ok(Some(raw)) = storage.get_item(SETTINGS_STORAGE_KEY) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_to_storage(&self) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Ok(Some(storage)) = window.local_storage() else {
            return;
        };
        if let Ok(json) = serde_json::to_string(self) {
            let _ = storage.set_item(SETTINGS_STORAGE_KEY, &json);
        }
    }
}

/// Deterministic frontend chat engine managing rolling context, SSE streaming,
/// `AbortController` cancellation, and quota-aware provider failover.
#[derive(Clone)]
pub struct ChatEngine {
    pub messages: RwSignal<Vec<Message>>,
    pub rolling_context: RwSignal<RollingContext>,
    pub settings: RwSignal<UserSettings>,
    pub active_provider: RwSignal<ProviderId>,
    pub is_streaming: RwSignal<bool>,
    pub is_switching: RwSignal<bool>,
    pub is_summarizing: RwSignal<bool>,
    pub status_badge: RwSignal<Option<String>>,
    pub last_latency_ms: RwSignal<Option<u64>>,
    pub error_banner: RwSignal<Option<AppError>>,
    pub settings_open: RwSignal<bool>,
    pub completed_turns: RwSignal<usize>,
    pub turns_since_summary: RwSignal<usize>,
    pub current_user: RwSignal<Option<UserProfile>>,
    pub firebase_enabled: RwSignal<bool>,
    pub saved_sessions: RwSignal<Vec<SavedSession>>,
    pub sessions_loading: RwSignal<bool>,
    pub session_saving: RwSignal<bool>,
    pub sidebar_open: RwSignal<bool>,
    pub active_session_id: RwSignal<String>,
    pub session_title: RwSignal<String>,
    pub session_keywords: RwSignal<Vec<String>>,
    pub resumed_context_banner: RwSignal<Option<(Vec<String>, String)>>,
    is_resumed_session: RwSignal<bool>,
    pending_handoff: RwSignal<bool>,
    last_failed_prompt: RwSignal<Option<String>>,
    active_abort: RwSignal<Option<AbortController>, LocalStorage>,
    manually_aborted: Arc<AtomicBool>,
    request_generation: Arc<AtomicU64>,
    msg_counter: Arc<AtomicU64>,
}

impl ChatEngine {
    #[must_use]
    pub fn new() -> Self {
        let loaded = UserSettings::load_from_storage();
        let initial_provider = loaded.active_provider;
        let engine = Self {
            messages: RwSignal::new(Vec::new()),
            rolling_context: RwSignal::new(RollingContext::default()),
            settings: RwSignal::new(loaded),
            active_provider: RwSignal::new(initial_provider),
            is_streaming: RwSignal::new(false),
            is_switching: RwSignal::new(false),
            is_summarizing: RwSignal::new(false),
            status_badge: RwSignal::new(None),
            last_latency_ms: RwSignal::new(None),
            error_banner: RwSignal::new(None),
            settings_open: RwSignal::new(false),
            completed_turns: RwSignal::new(0),
            turns_since_summary: RwSignal::new(0),
            current_user: RwSignal::new(None),
            firebase_enabled: RwSignal::new(is_firebase_configured()),
            saved_sessions: RwSignal::new(Vec::new()),
            sessions_loading: RwSignal::new(false),
            session_saving: RwSignal::new(false),
            sidebar_open: RwSignal::new(false),
            active_session_id: RwSignal::new(generate_session_id()),
            session_title: RwSignal::new(String::from("New Session")),
            session_keywords: RwSignal::new(Vec::new()),
            resumed_context_banner: RwSignal::new(None),
            is_resumed_session: RwSignal::new(false),
            pending_handoff: RwSignal::new(false),
            last_failed_prompt: RwSignal::new(None),
            active_abort: RwSignal::new_local(None),
            manually_aborted: Arc::new(AtomicBool::new(false)),
            request_generation: Arc::new(AtomicU64::new(0)),
            msg_counter: Arc::new(AtomicU64::new(0)),
        };

        let eng_for_auth = engine.clone();
        attach_auth_listener(engine.current_user, move |profile| {
            if let Some(user) = profile {
                eng_for_auth.refresh_saved_sessions(user.uid);
            } else {
                eng_for_auth.saved_sessions.set(Vec::new());
            }
        });

        engine
    }

    fn next_id(&self, prefix: &str) -> String {
        let next = self.msg_counter.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        format!("{prefix}-{next}")
    }

    pub fn update_settings(&self, mut next: UserSettings) {
        next.active_provider = self.active_provider.get_untracked();
        next.save_to_storage();
        self.settings.set(next);
    }

    pub fn dismiss_error(&self) {
        self.error_banner.set(None);
    }

    pub fn dismiss_resumed_banner(&self) {
        self.resumed_context_banner.set(None);
    }

    pub fn sign_in_google(&self) {
        if !self.firebase_enabled.get_untracked() {
            self.error_banner.set(Some(AppError::AuthFailure(String::from(
                "Firebase is not configured. Add firebase-config.js to enable Google Sign-In.",
            ))));
            return;
        }
        let engine = self.clone();
        spawn_local(async move {
            match sign_in_with_google().await {
                Ok(Some(profile)) => {
                    let uid = profile.uid.clone();
                    engine.current_user.set(Some(profile));
                    engine.refresh_saved_sessions(uid);
                }
                Ok(None) => {}
                Err(err) => {
                    engine.error_banner.set(Some(err));
                }
            }
        });
    }

    pub fn sign_out_google(&self) {
        let engine = self.clone();
        spawn_local(async move {
            match sign_out().await {
                Ok(()) => {
                    engine.current_user.set(None);
                    engine.saved_sessions.set(Vec::new());
                }
                Err(err) => {
                    engine.error_banner.set(Some(err));
                }
            }
        });
    }

    pub fn refresh_saved_sessions(&self, uid: String) {
        self.sessions_loading.set(true);
        let engine = self.clone();
        spawn_local(async move {
            match list_user_sessions(&uid).await {
                Ok(list) => engine.saved_sessions.set(list),
                Err(err) => engine.error_banner.set(Some(err)),
            }
            engine.sessions_loading.set(false);
        });
    }

    /// Manually saves the current session state to Cloud Firestore for signed-in users.
    pub fn save_current_session(&self) {
        let Some(user) = self.current_user.get_untracked() else {
            return;
        };
        if self.session_saving.get_untracked() {
            return;
        }

        let session = self.build_saved_session();
        if session.absolute_summary.is_empty() && session.recent_turns.is_empty() {
            return;
        }

        self.session_saving.set(true);
        let engine = self.clone();
        spawn_local(async move {
            match save_or_update_session(&user.uid, &session).await {
                Ok(()) => {
                    engine.upsert_local_session(session);
                }
                Err(err) => {
                    engine.error_banner.set(Some(err));
                }
            }
            engine.session_saving.set(false);
        });
    }

    /// Resumes any saved Firestore session on the currently selected provider:
    /// 1. Aborts any active SSE stream via `AbortController`.
    /// 2. Loads `absolute_summary`, `keywords`, and `recent_turns` into `RollingContext`.
    /// 3. Displays the dismissible Resumed Context Banner.
    /// 4. Marks `is_resumed_session` so the next prompt injects the resume system prompt
    ///    and sends ONLY the system prompt + new user message.
    pub fn resume_session(&self, session: SavedSession) {
        self.abort_in_flight();
        self.is_streaming.set(false);
        self.is_switching.set(false);
        self.status_badge.set(None);
        self.error_banner.set(None);

        self.rolling_context.update(|ctx| {
            ctx.restore_from_session(&session);
        });

        let restored_ui_msgs = self.rolling_context.get_untracked().recent_window.into_iter().collect();
        self.messages.set(restored_ui_msgs);
        self.active_session_id.set(session.session_id.clone());
        self.session_title.set(session.title.clone());
        self.session_keywords.set(session.keywords.clone());
        self.is_resumed_session.set(true);
        self.pending_handoff.set(true);
        self.resumed_context_banner.set(Some((
            session.keywords,
            session.absolute_summary,
        )));
    }

    pub fn delete_saved_session(&self, session_id: String) {
        let Some(user) = self.current_user.get_untracked() else {
            return;
        };
        let engine = self.clone();
        spawn_local(async move {
            match delete_session(&user.uid, &session_id).await {
                Ok(()) => {
                    engine.saved_sessions.update(|list| {
                        list.retain(|s| s.session_id != session_id);
                    });
                }
                Err(err) => {
                    engine.error_banner.set(Some(err));
                }
            }
        });
    }

    fn build_saved_session(&self) -> SavedSession {
        let mut ctx = self.rolling_context.get_untracked();
        if ctx.summary.trim().is_empty() && !ctx.recent_window.is_empty() {
            let mut preview = String::new();
            for m in &ctx.recent_window {
                preview.push_str(&truncate_chars(m.content.trim(), 160));
                preview.push(' ');
            }
            ctx.set_summary(&preview);
        }

        let recent_turns: Vec<WireMessage> = ctx
            .recent_window
            .iter()
            .take(RECENT_WINDOW_TURNS * 2)
            .map(|m| WireMessage {
                role: m.role,
                content: m.content.clone(),
            })
            .collect();

        let mut title = self.session_title.get_untracked();
        if title.trim().is_empty() || title == "New Session" {
            if let Some(first_user) = self
                .messages
                .get_untracked()
                .iter()
                .find(|m| m.role == Role::User)
            {
                let words: Vec<&str> = first_user.content.split_whitespace().take(5).collect();
                if !words.is_empty() {
                    title = truncate_chars(&words.join(" "), 64);
                }
            }
        }

        let keywords = self.session_keywords.get_untracked();
        SavedSession {
            session_id: self.active_session_id.get_untracked(),
            title,
            keywords,
            absolute_summary: truncate_chars(&ctx.summary, MAX_SUMMARY_CHARS),
            recent_turns,
            last_provider: self.active_provider.get_untracked(),
            updated_at: current_iso_timestamp(),
        }
    }

    fn upsert_local_session(&self, session: SavedSession) {
        self.saved_sessions.update(|list| {
            list.retain(|s| s.session_id != session.session_id);
            list.insert(0, session);
            if list.len() > 30 {
                list.truncate(30);
            }
        });
    }

    pub fn clear_chat(&self) {
        self.abort_in_flight();
        self.messages.set(Vec::new());
        self.rolling_context.set(RollingContext::default());
        self.completed_turns.set(0);
        self.turns_since_summary.set(0);
        self.pending_handoff.set(false);
        self.is_resumed_session.set(false);
        self.resumed_context_banner.set(None);
        self.active_session_id.set(generate_session_id());
        self.session_title.set(String::from("New Session"));
        self.session_keywords.set(Vec::new());
        self.last_failed_prompt.set(None);
        self.last_latency_ms.set(None);
        self.status_badge.set(None);
        self.error_banner.set(None);
    }

    pub fn stop_generating(&self) {
        self.abort_in_flight();
        self.is_streaming.set(false);
        self.is_switching.set(false);
        self.status_badge.set(None);
        self.messages.update(|list| {
            if let Some(last) = list.last_mut() {
                if last.role == Role::Assistant && last.is_streaming {
                    last.is_streaming = false;
                    if last.content.trim().is_empty() {
                        last.content = String::from("*Generation stopped.*");
                    }
                }
            }
        });
    }

    fn abort_in_flight(&self) {
        self.manually_aborted.store(true, Ordering::SeqCst);
        self.request_generation.fetch_add(1, Ordering::SeqCst);
        self.active_abort.update(|slot| {
            if let Some(controller) = slot.take() {
                controller.abort();
            }
        });
    }

    /// Manual provider switch from header dropdown.
    /// Freezes input briefly, clears raw Provider A history, and triggers context handoff.
    pub fn switch_provider_manual(&self, target: ProviderId) {
        let current = self.active_provider.get_untracked();
        if current == target {
            return;
        }

        self.abort_in_flight();
        self.is_streaming.set(false);
        self.error_banner.set(None);
        self.is_switching.set(true);
        self.status_badge.set(Some(format!(
            "Switching to {} & transferring context...",
            target.display_name()
        )));

        // Fold unsummarized recent window locally so zero context is lost,
        // and drop Provider A's raw message history.
        let snapshot_turns: Vec<WireMessage> = self
            .rolling_context
            .get_untracked()
            .recent_window
            .iter()
            .map(|m| WireMessage {
                role: m.role,
                content: m.content.clone(),
            })
            .collect();
        let prev_summary = self.rolling_context.get_untracked().summary;

        self.rolling_context.update(|ctx| {
            ctx.fold_window_locally_and_drop();
        });
        self.pending_handoff.set(true);

        self.active_provider.set(target);
        self.settings.update(|s| {
            s.active_provider = target;
            s.save_to_storage();
        });

        let engine = self.clone();
        spawn_local(async move {
            if !snapshot_turns.is_empty() {
                engine.run_background_summarize(target, prev_summary, snapshot_turns).await;
            } else {
                gloo_timers::future::TimeoutFuture::new(350).await;
            }
            engine.is_switching.set(false);
            engine.status_badge.set(None);
        });
    }

    /// Submits a user prompt through the deterministic streaming & failover pipeline.
    pub fn send_message(&self, raw_prompt: String) {
        let trimmed = raw_prompt.trim().to_string();
        if trimmed.is_empty() || self.is_streaming.get_untracked() || self.is_switching.get_untracked()
        {
            return;
        }

        if trimmed.chars().count() > MAX_PROMPT_CHARS {
            self.error_banner.set(Some(AppError::PayloadTooLarge {
                message: format!(
                    "Prompt exceeds the {MAX_PROMPT_CHARS}-character limit. Please shorten your message."
                ),
            }));
            return;
        }

        self.error_banner.set(None);
        self.last_failed_prompt.set(Some(trimmed.clone()));

        let user_msg = Message {
            id: self.next_id("user"),
            role: Role::User,
            content: trimmed.clone(),
            provider: None,
            latency_ms: None,
            is_streaming: false,
        };

        let active = self.active_provider.get_untracked();
        let assistant_id = self.next_id("assistant");
        let assistant_placeholder = Message {
            id: assistant_id.clone(),
            role: Role::Assistant,
            content: String::new(),
            provider: Some(active),
            latency_ms: None,
            is_streaming: true,
        };

        self.messages.update(|list| {
            list.push(user_msg.clone());
            list.push(assistant_placeholder);
        });

        let handoff = self.pending_handoff.get_untracked();
        self.pending_handoff.set(false);

        let engine = self.clone();
        spawn_local(async move {
            engine
                .execute_with_failover(trimmed, user_msg, assistant_id, handoff, Vec::new())
                .await;
        });
    }

    /// Retries the most recent failed prompt on the active provider.
    pub fn retry_last(&self) {
        let Some(prompt) = self.last_failed_prompt.get_untracked() else {
            self.error_banner.set(None);
            return;
        };
        if self.is_streaming.get_untracked() || self.is_switching.get_untracked() {
            return;
        }
        self.remove_trailing_empty_assistant();
        self.error_banner.set(None);

        let active = self.active_provider.get_untracked();
        let user_msg = Message {
            id: self.next_id("user"),
            role: Role::User,
            content: prompt.clone(),
            provider: None,
            latency_ms: None,
            is_streaming: false,
        };
        let assistant_id = self.next_id("assistant");
        let placeholder = Message {
            id: assistant_id.clone(),
            role: Role::Assistant,
            content: String::new(),
            provider: Some(active),
            latency_ms: None,
            is_streaming: true,
        };
        self.messages.update(|list| {
            list.push(placeholder);
        });

        let handoff = self.pending_handoff.get_untracked();
        self.pending_handoff.set(false);
        let engine = self.clone();
        spawn_local(async move {
            engine
                .execute_with_failover(prompt, user_msg, assistant_id, handoff, Vec::new())
                .await;
        });
    }

    /// One-click "Switch Provider Now" action from the error banner.
    pub fn switch_and_retry(&self) {
        let current = self.active_provider.get_untracked();
        let include_custom = self.settings.get_untracked().has_custom_configured();
        let Some(next) = current.next_failover(include_custom) else {
            self.retry_last();
            return;
        };

        self.error_banner.set(None);
        if let Some(prompt) = self.last_failed_prompt.get_untracked() {
            self.remove_trailing_empty_assistant();
            self.rolling_context.update(|ctx| {
                ctx.fold_window_locally_and_drop();
            });
            self.active_provider.set(next);
            self.settings.update(|s| {
                s.active_provider = next;
                s.save_to_storage();
            });

            let user_msg = Message {
                id: self.next_id("user"),
                role: Role::User,
                content: prompt.clone(),
                provider: None,
                latency_ms: None,
                is_streaming: false,
            };
            let assistant_id = self.next_id("assistant");
            let placeholder = Message {
                id: assistant_id.clone(),
                role: Role::Assistant,
                content: String::new(),
                provider: Some(next),
                latency_ms: None,
                is_streaming: true,
            };
            self.messages.update(|list| {
                list.push(placeholder);
            });

            let engine = self.clone();
            spawn_local(async move {
                engine
                    .execute_with_failover(prompt, user_msg, assistant_id, true, vec![current])
                    .await;
            });
        } else {
            self.switch_provider_manual(next);
        }
    }

    fn remove_trailing_empty_assistant(&self) {
        self.messages.update(|list| {
            if let Some(last) = list.last() {
                if last.role == Role::Assistant && last.content.trim().is_empty() {
                    list.pop();
                }
            }
        });
    }

    async fn execute_with_failover(
        &self,
        prompt: String,
        user_msg: Message,
        assistant_id: String,
        mut handoff_only: bool,
        mut attempted: Vec<ProviderId>,
    ) {
        self.is_streaming.set(true);

        loop {
            let provider = self.active_provider.get_untracked();
            if !attempted.contains(&provider) {
                attempted.push(provider);
            }

            // Prepare isolated payload:
            // On handoff or session resume, drop raw history and send ONLY system prompt + latest user message.
            let ctx_snapshot = self.rolling_context.get_untracked();
            let resumed_now = self.is_resumed_session.get_untracked();
            let system_prompt = if resumed_now {
                self.is_resumed_session.set(false);
                handoff_only = true;
                format_resume_system_prompt(&ctx_snapshot.summary)
            } else {
                format_system_prompt(&ctx_snapshot.summary)
            };
            let wire_messages = ctx_snapshot.build_wire_messages(&prompt, handoff_only);
            let current_settings = self.settings.get_untracked();

            let req_payload = ChatRequest {
                provider,
                model: current_settings.model_for(provider),
                custom_base_url: if provider == ProviderId::Custom {
                    current_settings.custom_base_url_opt()
                } else {
                    None
                },
                system_prompt,
                messages: wire_messages,
            };

            let custom_key = current_settings.key_for(provider);

            let gen_id = self
                .request_generation
                .fetch_add(1, Ordering::SeqCst)
                .wrapping_add(1);
            self.manually_aborted.store(false, Ordering::SeqCst);

            match self
                .stream_chat_request(provider, &req_payload, custom_key.as_deref(), &assistant_id, gen_id)
                .await
            {
                Ok(StreamOutcome::Completed { latency_ms }) => {
                    if self.request_generation.load(Ordering::SeqCst) != gen_id {
                        return;
                    }
                    self.is_streaming.set(false);
                    self.is_switching.set(false);
                    self.status_badge.set(None);
                    self.last_failed_prompt.set(None);
                    if let Some(ms) = latency_ms {
                        self.last_latency_ms.set(Some(ms));
                    }

                    let mut final_assistant: Option<Message> = None;
                    self.messages.update(|list| {
                        if let Some(msg) = list.iter_mut().find(|m| m.id == assistant_id) {
                            msg.is_streaming = false;
                            msg.provider = Some(provider);
                            msg.latency_ms = latency_ms;
                            final_assistant = Some(msg.clone());
                        }
                    });

                    if let Some(assistant_msg) = final_assistant {
                        self.record_completed_turn(provider, user_msg, assistant_msg);
                    }
                    return;
                }
                Ok(StreamOutcome::Aborted) => {
                    return;
                }
                Err(err) => {
                    if self.request_generation.load(Ordering::SeqCst) != gen_id {
                        return;
                    }

                    let include_custom = self.settings.get_untracked().has_custom_configured();
                    let next_candidate = if err.is_failover_trigger() {
                        Self::find_unattempted_failover(provider, include_custom, &attempted)
                    } else {
                        None
                    };

                    if let Some(next_provider) = next_candidate {
                        // Deterministic Handoff Sequence:
                        // 1. Freeze input & display switching status badge
                        // 2. Fold/keep summary, drop Provider A raw history
                        // 3. Switch provider and retry ONLY system prompt + pending user message
                        self.is_switching.set(true);
                        self.status_badge.set(Some(format!(
                            "Switching to {} & transferring context...",
                            next_provider.display_name()
                        )));

                        self.rolling_context.update(|ctx| {
                            ctx.fold_window_locally_and_drop();
                        });

                        self.messages.update(|list| {
                            if let Some(msg) = list.iter_mut().find(|m| m.id == assistant_id) {
                                msg.content.clear();
                                msg.provider = Some(next_provider);
                            }
                        });

                        self.active_provider.set(next_provider);
                        self.settings.update(|s| {
                            s.active_provider = next_provider;
                            s.save_to_storage();
                        });

                        handoff_only = true;
                        gloo_timers::future::TimeoutFuture::new(250).await;
                        if self.request_generation.load(Ordering::SeqCst) != gen_id {
                            return;
                        }
                        self.is_switching.set(false);
                        continue;
                    }

                    // Non-failover error or all providers exhausted: show actionable banner.
                    self.is_streaming.set(false);
                    self.is_switching.set(false);
                    self.status_badge.set(None);
                    self.messages.update(|list| {
                        if let Some(msg) = list.iter_mut().find(|m| m.id == assistant_id) {
                            msg.is_streaming = false;
                        }
                    });
                    self.error_banner.set(Some(err));
                    return;
                }
            }
        }
    }

    fn find_unattempted_failover(
        current: ProviderId,
        include_custom: bool,
        attempted: &[ProviderId],
    ) -> Option<ProviderId> {
        let mut cursor = current;
        for _ in 0..ProviderId::ALL.len() {
            let next = cursor.next_failover(include_custom)?;
            if !attempted.contains(&next) {
                return Some(next);
            }
            cursor = next;
        }
        None
    }

    fn record_completed_turn(
        &self,
        provider: ProviderId,
        user_msg: Message,
        assistant_msg: Message,
    ) {
        self.rolling_context.update(|ctx| {
            ctx.push_turn(user_msg, assistant_msg);
        });

        let total = self.completed_turns.get_untracked().saturating_add(1);
        self.completed_turns.set(total);

        let since_sum = self.turns_since_summary.get_untracked().saturating_add(1);
        let window_chars = self.rolling_context.get_untracked().recent_window_chars();

        if since_sum >= SUMMARIZE_EVERY_N_TURNS || window_chars > RECENT_WINDOW_MAX_CHARS {
            self.turns_since_summary.set(0);
            let ctx_now = self.rolling_context.get_untracked();
            let prev_summary = ctx_now.summary;
            let turns: Vec<WireMessage> = ctx_now
                .recent_window
                .iter()
                .map(|m| WireMessage {
                    role: m.role,
                    content: m.content.clone(),
                })
                .collect();

            let engine = self.clone();
            spawn_local(async move {
                engine
                    .run_background_summarize(provider, prev_summary, turns)
                    .await;
            });
        } else {
            self.turns_since_summary.set(since_sum);
        }
    }

    async fn run_background_summarize(
        &self,
        provider: ProviderId,
        previous_summary: String,
        turns: Vec<WireMessage>,
    ) {
        if turns.is_empty() && previous_summary.trim().is_empty() {
            return;
        }
        self.is_summarizing.set(true);

        let current_settings = self.settings.get_untracked();
        let req_payload = SummarizeRequest {
            provider,
            model: current_settings.model_for(provider),
            custom_base_url: if provider == ProviderId::Custom {
                current_settings.custom_base_url_opt()
            } else {
                None
            },
            previous_summary,
            turns,
        };
        let custom_key = current_settings.key_for(provider);

        if let Ok(resp) = post_summarize(&req_payload, custom_key.as_deref()).await {
            self.rolling_context.update(|ctx| {
                ctx.set_summary(&resp.summary);
            });
            if !resp.title.trim().is_empty() {
                self.session_title.set(resp.title);
            }
            if !resp.keywords.is_empty() {
                self.session_keywords.set(resp.keywords);
            }
            if let Some(user) = self.current_user.get_untracked() {
                let session = self.build_saved_session();
                if save_or_update_session(&user.uid, &session).await.is_ok() {
                    self.upsert_local_session(session);
                }
            }
        }
        // Fail-safe: on error, keep previous valid summary untouched without blocking chat.
        self.is_summarizing.set(false);
    }

    async fn stream_chat_request(
        &self,
        provider: ProviderId,
        payload: &ChatRequest,
        custom_key: Option<&str>,
        assistant_id: &str,
        gen_id: u64,
    ) -> Result<StreamOutcome, AppError> {
        let window = web_sys::window().ok_or_else(|| AppError::NetworkFailure {
            provider: Some(provider),
            upstream_status: None,
            message: String::from("Browser window object unavailable."),
        })?;

        let controller = AbortController::new().map_err(|_| AppError::NetworkFailure {
            provider: Some(provider),
            upstream_status: None,
            message: String::from("Failed to initialize AbortController."),
        })?;
        self.active_abort.set(Some(controller.clone()));

        let timed_out = Arc::new(AtomicBool::new(false));
        let timed_out_flag = timed_out.clone();
        let abort_for_timer = controller.clone();
        let initial_timer = Some(Timeout::new(INITIAL_BYTE_TIMEOUT_MS as u32, move || {
            timed_out_flag.store(true, Ordering::SeqCst);
            abort_for_timer.abort();
        }));

        let json_body = serde_json::to_string(payload).map_err(|err| AppError::MalformedStream {
            provider: Some(provider),
            message: format!("Failed to serialize chat payload: {err}"),
        })?;

        let headers = Headers::new().map_err(|_| AppError::NetworkFailure {
            provider: Some(provider),
            upstream_status: None,
            message: String::from("Failed to build HTTP headers."),
        })?;
        let _ = headers.set("Content-Type", "application/json");
        if let Some(key) = custom_key {
            let _ = headers.set("X-Custom-Api-Key", key);
        }

        let init = RequestInit::new();
        init.set_method("POST");
        init.set_mode(RequestMode::Cors);
        init.set_headers(&headers);
        init.set_signal(Some(&controller.signal()));
        init.set_body(&JsValue::from_str(&json_body));

        let request = Request::new_with_str_and_init("/api/chat", &init).map_err(|_| {
            AppError::NetworkFailure {
                provider: Some(provider),
                upstream_status: None,
                message: String::from("Failed to construct /api/chat request."),
            }
        })?;

        let resp_val = match JsFuture::from(window.fetch_with_request(&request)).await {
            Ok(v) => v,
            Err(err) => {
                drop(initial_timer);
                if self.manually_aborted.load(Ordering::SeqCst)
                    || self.request_generation.load(Ordering::SeqCst) != gen_id
                {
                    return Ok(StreamOutcome::Aborted);
                }
                if timed_out.load(Ordering::SeqCst) {
                    return Err(AppError::UpstreamTimeout {
                        provider: Some(provider),
                        message: format!(
                            "{} exceeded 8s initial-byte timeout.",
                            provider.display_name()
                        ),
                    });
                }
                return Err(AppError::NetworkFailure {
                    provider: Some(provider),
                    upstream_status: None,
                    message: format!("Network error contacting /api/chat: {:?}", err),
                });
            }
        };

        let resp: Response = resp_val.dyn_into().map_err(|_| AppError::NetworkFailure {
            provider: Some(provider),
            upstream_status: None,
            message: String::from("Invalid Response object from fetch."),
        })?;

        let status = resp.status();
        if !(200..300).contains(&status) {
            drop(initial_timer);
            let body_text = if let Ok(text_promise) = resp.text() {
                JsFuture::from(text_promise)
                    .await
                    .ok()
                    .and_then(|v| v.as_string())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            return Err(AppError::from_http_status(provider, status, &body_text));
        }

        let Some(body_stream) = resp.body() else {
            drop(initial_timer);
            return Err(AppError::MalformedStream {
                provider: Some(provider),
                message: String::from("Empty response stream from /api/chat."),
            });
        };

        let reader: ReadableStreamDefaultReader = body_stream
            .get_reader()
            .dyn_into()
            .map_err(|_| AppError::MalformedStream {
                provider: Some(provider),
                message: String::from("Failed to acquire ReadableStreamDefaultReader."),
            })?;

        let mut initial_timer = initial_timer;
        let mut line_buf: Vec<u8> = Vec::new();
        let mut final_latency: Option<u64> = None;

        loop {
            let chunk_js = match JsFuture::from(reader.read()).await {
                Ok(v) => v,
                Err(err) => {
                    drop(initial_timer.take());
                    if self.manually_aborted.load(Ordering::SeqCst)
                        || self.request_generation.load(Ordering::SeqCst) != gen_id
                    {
                        return Ok(StreamOutcome::Aborted);
                    }
                    if timed_out.load(Ordering::SeqCst) {
                        return Err(AppError::UpstreamTimeout {
                            provider: Some(provider),
                            message: format!(
                                "{} timed out waiting for initial response byte (> 8s).",
                                provider.display_name()
                            ),
                        });
                    }
                    return Err(AppError::NetworkFailure {
                        provider: Some(provider),
                        upstream_status: None,
                        message: format!("Stream read interrupted: {:?}", err),
                    });
                }
            };

            if self.manually_aborted.load(Ordering::SeqCst)
                || self.request_generation.load(Ordering::SeqCst) != gen_id
            {
                drop(initial_timer.take());
                let _ = reader.cancel();
                return Ok(StreamOutcome::Aborted);
            }

            let done = Reflect::get(&chunk_js, &JsValue::from_str("done"))
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            if done {
                drop(initial_timer.take());
                break;
            }

            let val = Reflect::get(&chunk_js, &JsValue::from_str("value"))
                .unwrap_or(JsValue::UNDEFINED);
            if !val.is_undefined() && !val.is_null() {
                // First byte received — cancel the 8s initial-byte timer.
                drop(initial_timer.take());

                let bytes = Uint8Array::new(&val).to_vec();
                for byte in bytes {
                    if byte == b'\n' {
                        let line = String::from_utf8_lossy(&line_buf).to_string();
                        line_buf.clear();
                        if let Some(outcome) =
                            self.process_sse_line(&line, assistant_id, &mut final_latency)?
                        {
                            return Ok(outcome);
                        }
                    } else if byte != b'\r' {
                        line_buf.push(byte);
                    }
                }
            }
        }

        if !line_buf.is_empty() {
            let trailing = String::from_utf8_lossy(&line_buf).to_string();
            if let Some(outcome) =
                self.process_sse_line(&trailing, assistant_id, &mut final_latency)?
            {
                return Ok(outcome);
            }
        }

        Ok(StreamOutcome::Completed {
            latency_ms: final_latency,
        })
    }

    fn process_sse_line(
        &self,
        raw_line: &str,
        assistant_id: &str,
        final_latency: &mut Option<u64>,
    ) -> Result<Option<StreamOutcome>, AppError> {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            return Ok(None);
        }
        let Some(data) = trimmed.strip_prefix("data:") else {
            return Ok(None);
        };
        let payload = data.trim();
        if payload.is_empty() {
            return Ok(None);
        }

        let event: StreamEvent =
            serde_json::from_str(payload).map_err(|err| AppError::MalformedStream {
                provider: Some(self.active_provider.get_untracked()),
                message: format!("Malformed SSE event from backend: {err}"),
            })?;

        match event {
            StreamEvent::Delta { text } => {
                self.messages.update(|list| {
                    if let Some(msg) = list.iter_mut().find(|m| m.id == assistant_id) {
                        msg.content.push_str(&text);
                    }
                });
                Ok(None)
            }
            StreamEvent::Done { latency_ms } => {
                *final_latency = latency_ms;
                Ok(Some(StreamOutcome::Completed { latency_ms }))
            }
            StreamEvent::Error { error } => Err(error),
        }
    }
}

impl Default for ChatEngine {
    fn default() -> Self {
        Self::new()
    }
}

enum StreamOutcome {
    Completed { latency_ms: Option<u64> },
    Aborted,
}

async fn post_summarize(
    payload: &SummarizeRequest,
    custom_key: Option<&str>,
) -> Result<SummarizeResponse, AppError> {
    let window = web_sys::window().ok_or_else(|| AppError::NetworkFailure {
        provider: Some(payload.provider),
        upstream_status: None,
        message: String::from("Window unavailable."),
    })?;

    let json_body = serde_json::to_string(payload).map_err(|err| AppError::MalformedStream {
        provider: Some(payload.provider),
        message: format!("Failed to serialize summarize request: {err}"),
    })?;

    let headers = Headers::new().map_err(|_| AppError::NetworkFailure {
        provider: Some(payload.provider),
        upstream_status: None,
        message: String::from("Failed to build headers."),
    })?;
    let _ = headers.set("Content-Type", "application/json");
    if let Some(key) = custom_key {
        let _ = headers.set("X-Custom-Api-Key", key);
    }

    let init = RequestInit::new();
    init.set_method("POST");
    init.set_mode(RequestMode::Cors);
    init.set_headers(&headers);
    init.set_body(&JsValue::from_str(&json_body));

    let request = Request::new_with_str_and_init("/api/summarize", &init).map_err(|_| {
        AppError::NetworkFailure {
            provider: Some(payload.provider),
            upstream_status: None,
            message: String::from("Failed to build /api/summarize request."),
        }
    })?;

    let resp_val = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|_| AppError::NetworkFailure {
            provider: Some(payload.provider),
            upstream_status: None,
            message: String::from("Network error calling /api/summarize."),
        })?;

    let resp: Response = resp_val.dyn_into().map_err(|_| AppError::NetworkFailure {
        provider: Some(payload.provider),
        upstream_status: None,
        message: String::from("Invalid response from /api/summarize."),
    })?;

    let status = resp.status();
    let text = if let Ok(p) = resp.text() {
        JsFuture::from(p)
            .await
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default()
    } else {
        String::new()
    };

    if !(200..300).contains(&status) {
        return Err(AppError::from_http_status(payload.provider, status, &text));
    }

    serde_json::from_str(&text).map_err(|err| AppError::MalformedStream {
        provider: Some(payload.provider),
        message: format!("Invalid summarize JSON response: {err}"),
    })
}

/// Copies text to the system clipboard using the browser Clipboard API.
pub fn copy_text_to_clipboard(text: &str) {
    if let Some(window) = web_sys::window() {
        let clipboard = window.navigator().clipboard();
        let _ = clipboard.write_text(text);
    }
}

fn current_iso_timestamp() -> String {
    js_sys::Date::new_0()
        .to_iso_string()
        .as_string()
        .unwrap_or_else(|| String::from("1970-01-01T00:00:00.000Z"))
}

fn generate_session_id() -> String {
    let ms = js_sys::Date::now() as u64;
    let rand_part = (js_sys::Math::random() * 1_000_000.0) as u64;
    format!("sess-{ms}-{rand_part}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_context_caps_recent_window_to_two_turns() {
        let mut ctx = RollingContext::default();
        for i in 1..=5 {
            ctx.push_turn(
                Message {
                    id: format!("u{i}"),
                    role: Role::User,
                    content: format!("User message {i}"),
                    provider: None,
                    latency_ms: None,
                    is_streaming: false,
                },
                Message {
                    id: format!("a{i}"),
                    role: Role::Assistant,
                    content: format!("Assistant reply {i}"),
                    provider: Some(ProviderId::Groq),
                    latency_ms: Some(120),
                    is_streaming: false,
                },
            );
        }
        assert_eq!(ctx.recent_window.len(), 4);
        assert_eq!(
            ctx.recent_window.front().map(|m| m.id.as_str()),
            Some("u4")
        );
        assert_eq!(
            ctx.recent_window.back().map(|m| m.id.as_str()),
            Some("a5")
        );
    }

    #[test]
    fn handoff_drops_prior_raw_history() {
        let mut ctx = RollingContext::default();
        ctx.set_summary("User is building a Rust Wasm chatbot.");
        ctx.push_turn(
            Message {
                id: String::from("u1"),
                role: Role::User,
                content: String::from("Hello Groq"),
                provider: None,
                latency_ms: None,
                is_streaming: false,
            },
            Message {
                id: String::from("a1"),
                role: Role::Assistant,
                content: String::from("Hi there!"),
                provider: Some(ProviderId::Groq),
                latency_ms: Some(90),
                is_streaming: false,
            },
        );

        let wire = ctx.build_wire_messages("Continue on Gemini", true);
        assert_eq!(wire.len(), 1);
        assert_eq!(wire[0].role, Role::User);
        assert_eq!(wire[0].content, "Continue on Gemini");
    }

    #[test]
    fn restore_from_saved_session_populates_summary_and_caps_window() {
        let session = SavedSession {
            session_id: String::from("sess-42"),
            title: String::from("Rust Wasm Auth"),
            keywords: vec![String::from("Rust"), String::from("Firebase")],
            absolute_summary: String::from("User configured Google OAuth and Firestore rules."),
            recent_turns: vec![
                WireMessage { role: Role::User, content: String::from("m1") },
                WireMessage { role: Role::Assistant, content: String::from("m2") },
                WireMessage { role: Role::User, content: String::from("m3") },
                WireMessage { role: Role::Assistant, content: String::from("m4") },
                WireMessage { role: Role::User, content: String::from("m5") },
                WireMessage { role: Role::Assistant, content: String::from("m6") },
            ],
            last_provider: ProviderId::Gemini,
            updated_at: String::from("2026-12-16T10:00:00Z"),
        };

        let mut ctx = RollingContext::default();
        ctx.restore_from_session(&session);

        assert_eq!(ctx.summary, "User configured Google OAuth and Firestore rules.");
        assert_eq!(ctx.recent_window.len(), 4);
        assert_eq!(ctx.recent_window.front().map(|m| m.content.as_str()), Some("m3"));
        assert_eq!(ctx.recent_window.back().map(|m| m.content.as_str()), Some("m6"));
        assert_eq!(
            ctx.recent_window.back().and_then(|m| m.provider),
            Some(ProviderId::Gemini)
        );
    }
}
