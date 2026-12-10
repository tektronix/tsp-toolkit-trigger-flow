//! Dialogs: new model, edit model binding, model settings list and template
//! channel assignment.

mod model;
mod settings;
mod template;

pub use model::{EditModelModal, ModelModal, NewModel};
pub use settings::ModelSettingsModal;
pub use template::{default_selections, TemplateModal};

use dioxus::prelude::*;

use crate::models::palette::ICON_X;

/// Shared dialog chrome: backdrop, card, header with close button.
#[component]
pub fn ModalFrame(
    title: String,
    #[props(default)] extra_class: String,
    #[props(default)] aria_label: Option<String>,
    #[props(default)] close_aria_label: Option<String>,
    #[props(default)] automation_id: Option<String>,
    on_close: EventHandler<()>,
    #[props(default)] on_keydown: Option<EventHandler<Event<KeyboardData>>>,
    children: Element,
) -> Element {
    let aria = aria_label.unwrap_or_else(|| title.clone());
    let close_aria = close_aria_label.unwrap_or_else(|| "Close".to_string());
    rsx! {
        div { class: "tf-modal-backdrop", onclick: move |_| on_close.call(()),
            div {
                class: "tf-modal {extra_class}",
                role: "dialog",
                aria_modal: "true",
                aria_label: "{aria}",
                id: automation_id.clone(),
                tabindex: "-1",
                onclick: move |e| e.stop_propagation(),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        on_close.call(());
                        return;
                    }
                    if let Some(handler) = &on_keydown {
                        handler.call(e);
                    }
                },
                div { class: "tf-modal__header",
                    h2 { "{title}" }
                    button {
                        r#type: "button",
                        class: "icon-btn",
                        title: "Close",
                        id: if automation_id.is_some() { Some("Button-Close-{title}".replace(" ", "-")) } else { None },
                        onclick: move |_| on_close.call(()),
                        img { src: ICON_X, class: "icon-img", alt: "", aria_label: "{close_aria}" }
                    }
                }
                div { class: "tf-modal__divider tf-modal__divider--header" }
                {children}
            }
        }
    }
}
