// `rsx!` expands `"{x}"` text nodes to `format!`, which clippy flags when `x`
// is already a `String`; the lint is noise for this crate.
#![allow(clippy::useless_format)]

mod components;
mod models;
mod services;

use std::rc::Rc;

use dioxus::prelude::*;

use components::main_flow::MainFlow;
use services::store::{use_store, AppState};
use services::websocket::WsClient;

const STYLES: Asset = asset!("/assets/styles.css");

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let mut store = use_context_provider(|| Signal::new(AppState::default()));

    use_hook(move || {
        let handler: Rc<dyn Fn(String)> = Rc::new(move |msg: String| {
            let mut store = store;
            store.write().process_server_message(&msg);
        });
        match WsClient::connect(handler) {
            Ok(ws) => store.write().ws = Some(ws),
            Err(e) => web_sys::console::error_1(&e),
        }
    });

    rsx! {
        document::Stylesheet { href: STYLES }
        Root {}
    }
}

#[component]
fn Root() -> Element {
    let store = use_store();
    let mounted = store.read().main_flow_mounted;
    if mounted {
        return rsx! { MainFlow {} };
    }
    rsx! {
        div { class: "loading-gate", aria_label: "loading-gate",
            p {
                "TriggerFlow requires channels from a selected system configuration. Please select a system configuration that includes:"
            }
            ul {
                li { "An MP5000-series mainframe" }
                li { "Supported MP5000-series modules in the slots" }
                li { "Located in the localnode or one of the TSP-Link nodes" }
            }
        }
    }
}
