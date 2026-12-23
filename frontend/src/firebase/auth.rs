use super::{call_async, call_sync_bool, get_bridge, js_error_to_string};
use api_bot_shared::AppError;
use js_sys::{Function, Reflect};
use leptos::prelude::RwSignal;
use leptos::prelude::Set;
use serde::{Deserialize, Serialize};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

/// Authenticated Google user profile returned by Firebase Authentication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserProfile {
    pub uid: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub photo_url: Option<String>,
}

/// Returns `true` when `window.__API_BOT_FIREBASE_CONFIG` is configured with real credentials.
#[must_use]
pub fn is_firebase_configured() -> bool {
    call_sync_bool("isConfigured")
}

/// Signs in with Google using `signInWithPopup` and automatic `signInWithRedirect` fallback.
pub async fn sign_in_with_google() -> Result<Option<UserProfile>, AppError> {
    let val = call_async("signInWithGoogle", &[])
        .await
        .map_err(AppError::AuthFailure)?;

    if val.is_null() || val.is_undefined() {
        return Ok(None);
    }

    let Some(json) = val.as_string() else {
        return Ok(None);
    };

    serde_json::from_str::<UserProfile>(&json)
        .map(Some)
        .map_err(|err| AppError::AuthFailure(format!("Failed to decode user profile: {err}")))
}

/// Signs out the current Firebase user.
pub async fn sign_out() -> Result<(), AppError> {
    call_async("signOut", &[])
        .await
        .map(|_| ())
        .map_err(AppError::AuthFailure)
}

/// Subscribes to Firebase `onAuthStateChanged` and updates `user_signal` reactively.
pub fn attach_auth_listener(
    user_signal: RwSignal<Option<UserProfile>>,
    on_user_change: impl Fn(Option<UserProfile>) + 'static,
) {
    let Ok(bridge) = get_bridge() else {
        user_signal.set(None);
        return;
    };
    let Ok(fn_val) = Reflect::get(&bridge, &JsValue::from_str("onAuthStateChanged")) else {
        user_signal.set(None);
        return;
    };
    let Ok(func) = fn_val.dyn_into::<Function>() else {
        user_signal.set(None);
        return;
    };

    let cb = Closure::<dyn FnMut(JsValue)>::new(move |val: JsValue| {
        let profile = val
            .as_string()
            .and_then(|json| serde_json::from_str::<UserProfile>(&json).ok());
        user_signal.set(profile.clone());
        on_user_change(profile);
    });

    let _ = func
        .call1(&bridge, cb.as_ref())
        .map_err(|e| js_error_to_string(&e));
    cb.forget();
}
