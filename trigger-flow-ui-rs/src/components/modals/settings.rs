//! "MODELS" settings dialog: list, edit, delete and add trigger models.

use dioxus::prelude::*;

use crate::models::palette::{ICON_PENCIL, ICON_TRASH, ICON_X};
use crate::services::store::use_store;

#[component]
pub fn ModelSettingsModal(
    on_close: EventHandler<()>,
    on_add: EventHandler<()>,
    on_edit: EventHandler<String>,
    on_delete: EventHandler<String>,
) -> Element {
    let store = use_store();
    let state = store.read();
    let mut models: Vec<_> = state.models.values().cloned().collect();
    models.sort_by_key(|m| m.position_index);
    let usage = state.channel_usage();
    let add_disabled = state.valid_slot_options(None).is_empty();
    drop(state);

    let add_title = if add_disabled {
        "Maximum number of models reached"
    } else {
        "Add a new model"
    };
    let count_class = if add_disabled {
        "model-count model-count-limit"
    } else {
        "model-count"
    };

    rsx! {
        div { class: "modal-overlay", onclick: move |_| on_close.call(()),
            div {
                class: "modal-container",
                role: "dialog",
                aria_modal: "true",
                aria_label: "Model-Settings",
                id: "Dialog-Model-Settings",
                tabindex: "-1",
                onclick: move |e| e.stop_propagation(),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        on_close.call(());
                    }
                },
                div { class: "modal-header",
                    aria_label: "Models dialog",
                    div { class: "modal-title-group",
                        h2 { class: "modal-title", "MODELS" }
                        span { class: "{count_class}", id: "Label-Model-Count",
                            aria_label: "Channel-Count-{usage.in_use}-of-{usage.total}",
                            "CHANNELS: {usage.in_use}/{usage.total} USED"
                        }
                    }
                    button {
                        r#type: "button",
                        class: "icon-btn",
                        title: "Close",
                        id: "Button-Close-Model-Settings",
                        onclick: move |_| on_close.call(()),
                        img { src: ICON_X, class: "icon-img", alt: "", aria_label: "Close-Model-Settings" }
                    }
                }
                div { class: "modal-body", id: "List-Models", aria_label: "Models-List",
                    if models.is_empty() {
                        p { class: "empty-models", id: "Label-Empty-State", aria_label: "No models added", "No models added yet." }
                    }
                    for model in models.iter() {
                        div {
                            key: "{model.section_id}",
                            class: "model-row",
                            id: "Row-Model-{model.section_id}",
                            aria_label: "Model-{model.trigger_model_name}",
                            div { class: "model-info",
                                span {
                                    class: "model-name",
                                    id: "Label-Model-Name-{model.section_id}",
                                    title: "{model.trigger_model_name}",
                                    "{model.trigger_model_name}"
                                }
                                span {
                                    class: "model-binding",
                                    id: "Label-Model-Details-{model.section_id}",
                                    "NODE: {model.node_id}"
                                    span { class: "model-binding-gap" }
                                    "SLOT: {model.slot_index}"
                                }
                            }
                            div { class: "model-actions",
                                button {
                                    r#type: "button",
                                    class: "icon-btn",
                                    title: "Edit model",
                                    aria_label: "Edit-Model-{model.trigger_model_name}",
                                    id: "Button-Edit-Model-{model.trigger_model_name}",
                                    onclick: {
                                        let name = model.trigger_model_name.clone();
                                        move |_| on_edit.call(name.clone())
                                    },
                                    img {
                                        src: ICON_PENCIL,
                                        class: "icon-img",
                                        alt: "",
                                    }
                                }
                                button {
                                    r#type: "button",
                                    class: "icon-btn",
                                    title: "Delete model",
                                    id: "Button-Delete-Model-{model.section_id}",
                                    onclick: {
                                        let name = model.trigger_model_name.clone();
                                        move |_| on_delete.call(name.clone())
                                    },
                                    img {
                                        src: ICON_TRASH,
                                        class: "icon-img",
                                        alt: "",
                                        aria_label: "Delete-Model-{model.trigger_model_name}",
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "modal-footer",
                    button {
                        r#type: "button",
                        class: "action-btn add-model-btn",
                        disabled: add_disabled,
                        id: "Button-Add-Model",
                        aria_label: if add_disabled { "Add-Model-Disabled" } else { "Add-Model" },
                        title: "{add_title}",
                        onclick: move |_| on_add.call(()),
                        "+ Add Model"
                    }
                }
            }
        }
    }
}
