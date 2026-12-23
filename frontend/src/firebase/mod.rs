pub mod auth;
pub mod firestore;

use js_sys::{Function, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

pub(crate) fn get_bridge() -> Result<JsValue, String> {
    let window = web_sys::window().ok_or_else(|| String::from("Browser window unavailable."))?;
    let bridge = Reflect::get(&window, &JsValue::from_str("__apiBotFirebase"))
        .map_err(|e| js_error_to_string(&e))?;
    if bridge.is_undefined() || bridge.is_null() {
        return Err(String::from("Firebase bridge not initialized."));
    }
    Ok(bridge)
}

pub(crate) fn call_sync_bool(method: &str) -> bool {
    let Ok(bridge) = get_bridge() else {
        return false;
    };
    let Ok(fn_val) = Reflect::get(&bridge, &JsValue::from_str(method)) else {
        return false;
    };
    let Ok(func) = fn_val.dyn_into::<Function>() else {
        return false;
    };
    func.call0(&bridge)
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub(crate) async fn call_async(method: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let bridge = get_bridge()?;
    let fn_val =
        Reflect::get(&bridge, &JsValue::from_str(method)).map_err(|e| js_error_to_string(&e))?;
    let func = fn_val
        .dyn_into::<Function>()
        .map_err(|_| format!("Bridge method '{method}' is not a function."))?;

    let js_args = js_sys::Array::new();
    for arg in args {
        js_args.push(arg);
    }

    let promise_val = func
        .apply(&bridge, &js_args)
        .map_err(|e| js_error_to_string(&e))?;
    let promise: Promise = promise_val
        .dyn_into()
        .map_err(|_| format!("Bridge method '{method}' did not return a Promise."))?;

    JsFuture::from(promise)
        .await
        .map_err(|e| js_error_to_string(&e))
}

pub(crate) fn js_error_to_string(err: &JsValue) -> String {
    if let Some(s) = err.as_string() {
        return s;
    }
    if let Ok(msg) = Reflect::get(err, &JsValue::from_str("message")) {
        if let Some(s) = msg.as_string() {
            return s;
        }
    }
    String::from("Unexpected JavaScript error")
}
