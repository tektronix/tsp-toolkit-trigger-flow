//! Thin wrapper over the browser `WebSocket` talking to `kic-trigger-flow`.
//! Large outgoing messages are split into `chunk` envelopes the server
//! reassembles by `msg_id`.

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{MessageEvent, WebSocket};

use super::vscode;

pub const WS_URL: &str = "ws://localhost:27951/ws";
const CHUNK_SIZE: usize = 30 * 1024;

pub type MessageHandler = Rc<dyn Fn(String)>;

pub struct WsClient {
    socket: WebSocket,
    // Closures must outlive the socket; keep them alive alongside it.
    _callbacks: RefCell<Vec<Box<dyn std::any::Any>>>,
}

impl WsClient {
    pub fn connect(on_message: MessageHandler) -> Result<Rc<Self>, JsValue> {
        let socket = WebSocket::new(WS_URL)?;
        let client = Rc::new(Self {
            socket,
            _callbacks: RefCell::new(Vec::new()),
        });

        let on_open = Closure::<dyn FnMut()>::new(move || {
            web_sys::console::log_1(&"WebSocket connection established".into());
            vscode::get_initial_configuration();
        });
        client
            .socket
            .set_onopen(Some(on_open.as_ref().unchecked_ref()));

        let handler = on_message.clone();
        let on_msg = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            if let Some(text) = event.data().as_string() {
                handler(text);
            }
        });
        client
            .socket
            .set_onmessage(Some(on_msg.as_ref().unchecked_ref()));

        let on_error = Closure::<dyn FnMut(JsValue)>::new(move |err: JsValue| {
            web_sys::console::error_2(&"WebSocket error:".into(), &err);
        });
        client
            .socket
            .set_onerror(Some(on_error.as_ref().unchecked_ref()));

        let on_close = Closure::<dyn FnMut()>::new(move || {
            web_sys::console::log_1(&"WebSocket connection closed".into());
        });
        client
            .socket
            .set_onclose(Some(on_close.as_ref().unchecked_ref()));

        client._callbacks.borrow_mut().extend([
            Box::new(on_open) as Box<dyn std::any::Any>,
            Box::new(on_msg),
            Box::new(on_error),
            Box::new(on_close),
        ]);
        Ok(client)
    }

    pub fn is_open(&self) -> bool {
        self.socket.ready_state() == WebSocket::OPEN
    }

    pub fn send(&self, message: &str) {
        if !self.is_open() {
            web_sys::console::error_1(
                &format!(
                    "WebSocket is not open. ReadyState: {}",
                    self.socket.ready_state()
                )
                .into(),
            );
            return;
        }
        let total_len = message.chars().count();
        if total_len <= CHUNK_SIZE {
            let _ = self.socket.send_with_str(message);
            return;
        }

        let msg_id = uuid_v4();
        let chunks: Vec<String> = message
            .chars()
            .collect::<Vec<_>>()
            .chunks(CHUNK_SIZE)
            .map(|c| c.iter().collect())
            .collect();
        let total_chunks = chunks.len();
        web_sys::console::log_1(&format!("Sending large message in {total_chunks} chunks").into());
        for (i, data) in chunks.iter().enumerate() {
            let envelope = serde_json::json!({
                "type": "chunk",
                "msg_id": msg_id,
                "chunk_index": i,
                "total_chunks": total_chunks,
                "data": data,
            });
            let _ = self.socket.send_with_str(&envelope.to_string());
        }
    }
}

fn uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    for b in bytes.iter_mut() {
        *b = (js_sys::Math::random() * 256.0) as u8;
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = |slice: &[u8]| slice.iter().map(|b| format!("{b:02x}")).collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        hex(&bytes[0..4]),
        hex(&bytes[4..6]),
        hex(&bytes[6..8]),
        hex(&bytes[8..10]),
        hex(&bytes[10..16])
    )
}
