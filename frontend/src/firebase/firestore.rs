use super::call_async;
use api_bot_shared::{AppError, SavedSession};
use wasm_bindgen::JsValue;

/// Saves or updates a lightweight `SavedSession` at `users/{uid}/sessions/{session_id}`.
pub async fn save_or_update_session(uid: &str, session: &SavedSession) -> Result<(), AppError> {
    let json = serde_json::to_string(session)
        .map_err(|err| AppError::FirestoreSyncError(format!("Failed to serialize session: {err}")))?;

    call_async(
        "saveSession",
        &[JsValue::from_str(uid), JsValue::from_str(&json)],
    )
    .await
    .map(|_| ())
    .map_err(AppError::FirestoreSyncError)
}

/// Lists the user's saved sessions ordered by `updated_at` descending (limit 30).
pub async fn list_user_sessions(uid: &str) -> Result<Vec<SavedSession>, AppError> {
    let val = call_async("listSessions", &[JsValue::from_str(uid)])
        .await
        .map_err(AppError::FirestoreSyncError)?;

    let Some(json) = val.as_string() else {
        return Ok(Vec::new());
    };

    serde_json::from_str::<Vec<SavedSession>>(&json).map_err(|err| {
        AppError::FirestoreSyncError(format!("Failed to decode saved sessions: {err}"))
    })
}

/// Deletes a saved session at `users/{uid}/sessions/{session_id}`.
pub async fn delete_session(uid: &str, session_id: &str) -> Result<(), AppError> {
    call_async(
        "deleteSession",
        &[JsValue::from_str(uid), JsValue::from_str(session_id)],
    )
    .await
    .map(|_| ())
    .map_err(AppError::FirestoreSyncError)
}
