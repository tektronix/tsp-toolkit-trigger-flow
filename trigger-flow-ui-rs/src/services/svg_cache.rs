//! Lazy loader for canvas shape SVGs. Shapes are bundled assets fetched on
//! first use and kept for the lifetime of the page; the parsed geometry is
//! cached alongside so layout code never re-scans multi-megabyte strings.

use std::collections::HashMap;
use std::rc::Rc;

use dioxus::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

use super::svg::{parse_geometry, SvgGeometry};

#[derive(Clone)]
pub struct LoadedSvg {
    pub text: Rc<String>,
    pub geometry: SvgGeometry,
}

#[derive(Default)]
pub struct SvgCache {
    loaded: HashMap<String, LoadedSvg>,
    pending: std::collections::HashSet<String>,
}

pub static SVG_CACHE: GlobalSignal<SvgCache> = Signal::global(SvgCache::default);

pub fn get(url: &str) -> Option<LoadedSvg> {
    SVG_CACHE.read().loaded.get(url).cloned()
}

/// Kick off a fetch for `url` unless it is loaded or in flight. Safe to call
/// from render; the cache signal updates once the text arrives.
pub fn ensure_loaded(url: &str) {
    {
        let cache = SVG_CACHE.peek();
        if cache.loaded.contains_key(url) || cache.pending.contains(url) {
            return;
        }
    }
    SVG_CACHE.write().pending.insert(url.to_string());
    let url = url.to_string();
    spawn(async move {
        match fetch_text(&url).await {
            Ok(text) => {
                let geometry = parse_geometry(&text);
                let mut cache = SVG_CACHE.write();
                cache.pending.remove(&url);
                cache.loaded.insert(
                    url,
                    LoadedSvg {
                        text: Rc::new(text),
                        geometry,
                    },
                );
            }
            Err(e) => {
                web_sys::console::error_2(&format!("Failed to load shape {url}:").into(), &e);
                SVG_CACHE.write().pending.remove(&url);
            }
        }
    });
}

async fn fetch_text(url: &str) -> Result<String, wasm_bindgen::JsValue> {
    let window = web_sys::window().ok_or_else(|| wasm_bindgen::JsValue::from_str("no window"))?;
    let response = JsFuture::from(window.fetch_with_str(url)).await?;
    let response: web_sys::Response = response.dyn_into()?;
    if !response.ok() {
        return Err(wasm_bindgen::JsValue::from_str(&format!(
            "HTTP {}",
            response.status()
        )));
    }
    let text = JsFuture::from(response.text()?).await?;
    text.as_string()
        .ok_or_else(|| wasm_bindgen::JsValue::from_str("response was not text"))
}
