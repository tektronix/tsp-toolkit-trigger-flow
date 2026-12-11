//! "Template Model Selection" dialog: assign one trigger model to each
//! channel group of a multi-channel template before it is instantiated.

use dioxus::prelude::*;

use super::ModalFrame;
use crate::components::controls::SimpleDropdown;
use crate::services::store::use_store;

/// Default selections for `group_count` groups: models in section order,
/// falling back to the first model, then to empty.
pub fn default_selections(models: &[String], group_count: usize) -> Vec<String> {
    (0..group_count)
        .map(|i| {
            models
                .get(i)
                .or_else(|| models.first())
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

fn is_duplicate(selections: &[String], index: usize) -> bool {
    let value = &selections[index];
    !value.is_empty()
        && selections
            .iter()
            .enumerate()
            .any(|(i, v)| i != index && v == value)
}

#[component]
pub fn TemplateModal(
    template_name: String,
    group_count: usize,
    selections: Vec<String>,
    on_select: EventHandler<(usize, String)>,
    on_new_model: EventHandler<usize>,
    on_confirm: EventHandler<()>,
    on_cancel: EventHandler<()>,
) -> Element {
    let store = use_store();
    let models: Vec<String> = {
        let s = store.read();
        let mut list: Vec<_> = s.models.values().collect();
        list.sort_by_key(|m| m.position_index);
        list.iter().map(|m| m.trigger_model_name.clone()).collect()
    };

    let mut selections = selections;
    selections.resize(group_count, String::new());

    let has_empty = selections
        .iter()
        .any(|s| s.is_empty() || !models.contains(s));
    let has_duplicate = (0..group_count).any(|i| is_duplicate(&selections, i));
    let disable_create = has_empty || has_duplicate;
    let create_reason = if has_duplicate {
        "Each template part must be assigned a different model."
    } else if has_empty {
        "Select a model for every template channel."
    } else {
        "Create"
    };

    rsx! {
        ModalFrame {
            title: "Template Model Selection",
            extra_class: "template-modal",
            aria_label: "Template-modal",
            close_aria_label: "Close-Template-Modal",
            automation_id: Some("Dialog-Template-Modal".to_string()),
            on_close: move |_| on_cancel.call(()),
            p { class: "template-modal__message",
                "The "
                b { "{template_name}" }
                " template contains trigger models for multiple channels. Select a model for each channel to continue."
            }
            div { class: "tf-modal__body template-modal__body",
                div { class: "template-modal__field",
                    for i in 0..group_count {
                        div { key: "{i}", class: "template-modal__group",
                            SimpleDropdown {
                                label: format!("Template Channel-{}", i + 1),
                                options: models.clone(),
                                selected: selections[i].clone(),
                                required: true,
                                invalid: is_duplicate(&selections, i),
                                automation_id: Some(format!("dropdown-template-channel-{}", i + 1)),
                                on_change: move |v: String| on_select.call((i, v)),
                            }
                            button {
                                r#type: "button",
                                class: "add-model-btn",
                                id: "Button-Add-Model-Group-{i + 1}",
                                aria_label: "Add-Model-Group-{i + 1}",
                                title: "Create a new model for this template",
                                onclick: move |_| on_new_model.call(i),
                                "+ New Model"
                            }
                        }
                    }
                }
                div { class: "tf-modal__divider tf-modal__divider--header" }
                div { class: "tf-modal__footer-icons",
                    button {
                        r#type: "button",
                        class: "action-btn",
                        id: "Button-Create-Model-Settings",
                        aria_label: if disable_create { "Create-Model-Settings-Disabled" } else { "Create-Model-Settings" },
                        title: "{create_reason}",
                        disabled: disable_create,
                        onclick: move |_| on_confirm.call(()),
                        "Create"
                    }
                }
            }
        }
    }
}
