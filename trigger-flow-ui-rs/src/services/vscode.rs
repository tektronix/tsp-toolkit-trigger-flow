//! Bridge to the VS Code webview host. Outside of VS Code (plain browser dev
//! runs) `acquireVsCodeApi` does not exist and every call is a no-op.

use std::cell::RefCell;

use js_sys::{Function, Object, Reflect};
use serde_json::Value;
use wasm_bindgen::{JsCast, JsValue};

thread_local! {
    static API: RefCell<Option<Option<Object>>> = const { RefCell::new(None) };
}

fn api() -> Option<Object> {
    API.with(|cell| {
        if let Some(cached) = cell.borrow().as_ref() {
            return cached.clone();
        }
        let resolved = (|| {
            let window = web_sys::window()?;
            let acquire = Reflect::get(&window, &JsValue::from_str("acquireVsCodeApi")).ok()?;
            let acquire: Function = acquire.dyn_into().ok()?;
            let api = acquire.call0(&JsValue::NULL).ok()?;
            api.dyn_into::<Object>().ok()
        })();
        *cell.borrow_mut() = Some(resolved.clone());
        resolved
    })
}

pub fn post_message(command: &str, payload: Option<Value>) {
    let Some(api) = api() else {
        web_sys::console::debug_1(
            &format!("vscode.postMessage({command}) skipped: no host").into(),
        );
        return;
    };
    let msg = Object::new();
    let _ = Reflect::set(&msg, &"command".into(), &JsValue::from_str(command));
    if let Some(payload) = payload {
        let js_payload = match payload {
            Value::String(s) => JsValue::from_str(&s),
            other => serde_wasm_bindgen::to_value(&other).unwrap_or(JsValue::NULL),
        };
        let _ = Reflect::set(&msg, &"payload".into(), &js_payload);
    }
    let Ok(post) = Reflect::get(&api, &"postMessage".into()) else {
        return;
    };
    if let Ok(post) = post.dyn_into::<Function>() {
        let _ = post.call1(&api, &msg);
    }
}

pub fn get_initial_configuration() {
    post_message("get_initial_configuration", None);
}

pub fn open_script() {
    post_message("open_script", None);
}

pub fn open_manual(block_name: &str) {
    post_message(
        "open_manual",
        Some(serde_json::json!({ "block_name": block_name })),
    );
}
