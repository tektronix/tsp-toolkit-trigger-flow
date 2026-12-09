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
            Value::Object(obj) => {
                // Manually convert JSON object to JS object using Reflect
                let js_obj = Object::new();
                for (key, val) in obj.iter() {
                    let js_val = json_value_to_js_value(val);
                    let _ = Reflect::set(&js_obj, &JsValue::from_str(key), &js_val);
                }
                js_obj.into()
            }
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

fn json_value_to_js_value(val: &Value) -> JsValue {
    match val {
        Value::Null => JsValue::NULL,
        Value::Bool(b) => JsValue::from_bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                JsValue::from_f64(i as f64)
            } else if let Some(f) = n.as_f64() {
                JsValue::from_f64(f)
            } else {
                JsValue::NULL
            }
        }
        Value::String(s) => JsValue::from_str(s),
        Value::Array(arr) => {
            let js_arr = js_sys::Array::new();
            for item in arr {
                js_arr.push(&json_value_to_js_value(item));
            }
            js_arr.into()
        }
        Value::Object(obj) => {
            let js_obj = Object::new();
            for (key, val) in obj.iter() {
                let _ = Reflect::set(
                    &js_obj,
                    &JsValue::from_str(key),
                    &json_value_to_js_value(val),
                );
            }
            js_obj.into()
        }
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
