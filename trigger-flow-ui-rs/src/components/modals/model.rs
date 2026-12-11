//! "New Model" and "Edit Model" dialogs.

use dioxus::prelude::*;

use super::ModalFrame;
use crate::components::controls::{
    textbox_special_char_error, ChoiceOption, Dropdown, MultilineTextbox, Textbox,
};
use crate::services::store::{use_store, SlotOption};

#[derive(Clone, Debug, PartialEq)]
pub struct NewModel {
    pub name: String,
    pub slot_index: u32,
    pub node_id: String,
}

fn slot_choices(options: &[SlotOption]) -> Vec<ChoiceOption> {
    options
        .iter()
        .map(|o| ChoiceOption {
            label: o.display_label.clone(),
            value: o.key(),
            disabled: false,
        })
        .collect()
}

#[component]
pub fn ModelModal(on_cancel: EventHandler<()>, on_create: EventHandler<NewModel>) -> Element {
    let store = use_store();
    let (suggested, slot_options, existing): (String, Vec<SlotOption>, Vec<String>) = {
        let s = store.read();
        (
            s.unique_model_name(),
            s.valid_slot_options(None),
            s.models.keys().cloned().collect(),
        )
    };
    let mut name = use_signal(|| suggested.clone());
    let mut slot_key = use_signal(|| {
        slot_options
            .first()
            .map(SlotOption::key)
            .unwrap_or_default()
    });
    let mut notes = use_signal(String::new);

    let trimmed = name().trim().to_string();
    let name_error = if trimmed.is_empty() {
        Some("Model name is required.".to_string())
    } else if let Some(error) = textbox_special_char_error(&trimmed) {
        Some(error)
    } else if existing.iter().any(|m| m == &trimmed) {
        Some(format!("A model named \"{trimmed}\" already exists."))
    } else {
        None
    };
    let slot_error = if slot_options.is_empty() {
        Some(
            "No valid slots available. Configure hardware or free a slot to create a model."
                .to_string(),
        )
    } else if !slot_options.iter().any(|o| o.key() == slot_key()) {
        Some("Select a slot.".to_string())
    } else {
        None
    };
    let error = name_error.clone().or(slot_error.clone());
    let create_title = error
        .clone()
        .unwrap_or_else(|| "Create New Model".to_string());

    let submit = {
        let trimmed = trimmed.clone();
        let error = error.clone();
        move || {
            if error.is_some() {
                return;
            }
            let Some((node_id, slot_index)) = SlotOption::parse_key(&slot_key()) else {
                return;
            };
            on_create.call(NewModel {
                name: trimmed.clone(),
                slot_index,
                node_id,
            });
        }
    };
    let submit_on_enter = submit.clone();
    let can_create = error.is_none();

    rsx! {
        ModalFrame {
            title: "New Model",
            aria_label: "New-Model-Settings",
            close_aria_label: "Close-Model-Settings",
            automation_id: Some("Dialog-Model-Settings".to_string()),
            on_close: move |_| on_cancel.call(()),
            on_keydown: move |e: Event<KeyboardData>| {
                if e.key() == Key::Enter {
                    e.prevent_default();
                    submit_on_enter();
                }
            },
            div { class: "tf-modal__body",
                Textbox {
                    label: "Name",
                    value: name(),
                    required: true,
                    error: name_error.clone(),
                    automation_id: Some("Input-Model-Name".to_string()),
                    on_change: move |v| name.set(v),
                }
                if slot_options.is_empty() {
                    div { class: "tf-modal__field-label", "Slot" }
                    p { class: "tf-modal__empty-slot-message", {slot_error.clone().unwrap_or_default()} }
                } else {
                    Dropdown {
                        label: "Slot",
                        options: slot_choices(&slot_options),
                        selected: slot_key(),
                        required: true,
                        automation_id: Some("Model-Slot-Selection".to_string()),
                        on_change: move |v| slot_key.set(v),
                    }
                }
                div { class: "tf-modal__divider tf-modal__divider--notes" }
                MultilineTextbox {
                    label: "Notes",
                    value: notes(),
                    rows: 3,
                    max_length: 200,
                    automation_id: Some("Input-Model-Notes".to_string()),
                    on_change: move |v| notes.set(v),
                }
            }
            div { class: "tf-modal__footer-icons",
                button {
                    r#type: "button",
                    class: "action-btn",
                    disabled: !can_create,
                    id: "Button-Create-Model-Settings",
                    aria_label: if can_create { "Create-Model-Settings" } else { "Create-Model-Settings-Disabled" },
                    title: "{create_title}",
                    onclick: move |_| submit(),
                    "Create"
                }
            }
        }
    }
}

#[component]
pub fn EditModelModal(
    model_name: String,
    on_cancel: EventHandler<()>,
    on_save: EventHandler<(u32, String)>,
) -> Element {
    let store = use_store();
    let (current_key, current_label, options) = {
        let s = store.read();
        let model = s.model(&model_name).cloned();
        let key = model
            .as_ref()
            .map(|m| format!("{}|{}", m.node_id, m.slot_index))
            .unwrap_or_default();
        let label = model
            .as_ref()
            .map(|m| m.binding_label())
            .unwrap_or_default();
        (key, label, s.valid_slot_options(Some(&model_name)))
    };
    let current_is_valid = options.iter().any(|o| o.key() == current_key);
    let mut selected = use_signal(|| current_key.clone());

    let mut choices = slot_choices(&options);
    if !current_is_valid {
        choices.insert(
            0,
            ChoiceOption {
                label: format!("{current_label} - unavailable"),
                value: current_key.clone(),
                disabled: true,
            },
        );
    }
    let other_available = options.iter().any(|o| o.key() != current_key);
    let is_noop = selected() == current_key;
    let can_save = other_available && !is_noop && SlotOption::parse_key(&selected()).is_some();
    let save_title = if can_save {
        "Save".to_string()
    } else {
        "Pick a different slot to rebind.".to_string()
    };

    let submit = move || {
        if !can_save {
            return;
        }
        if let Some((node_id, slot_index)) = SlotOption::parse_key(&selected()) {
            on_save.call((slot_index, node_id));
        }
    };
    let submit_on_enter = submit;

    rsx! {
        ModalFrame {
            title: "Edit Model",
            aria_label: "Edit-Model",
            close_aria_label: "Close-Edit-Model",
            on_close: move |_| on_cancel.call(()),
            on_keydown: move |e: Event<KeyboardData>| {
                if e.key() == Key::Enter {
                    e.prevent_default();
                    submit_on_enter();
                }
            },
            div { class: "tf-modal__body",
                Textbox {
                    label: "Name",
                    value: model_name.clone(),
                    disabled: true,
                    automation_id: Some("Input-Edit-Model-Name".to_string()),
                    on_change: move |_| {},
                }
                Dropdown {
                    label: "Slot",
                    options: choices,
                    selected: selected(),
                    invalid_option: if current_is_valid { None } else { Some(current_key.clone()) },
                    required: true,
                    automation_id: Some("Edit-Model-Slot-Selection".to_string()),
                    on_change: move |v| selected.set(v),
                }
                if !other_available {
                    p { class: "tf-modal__empty-slot-message",
                        "No other valid slots available; reconfigure hardware to rebind."
                    }
                }
            }
            div { class: "tf-modal__footer-icons",
                button {
                    r#type: "button",
                    class: "action-btn",
                    disabled: !can_save,
                    id: "Button-Save-Edit-Model",
                    aria_label: if can_save { "Save-Edit-Model" } else { "Save-Edit-Model-Disabled" },
                    title: "{save_title}",
                    onclick: move |_| submit(),
                    "OK"
                }
            }
        }
    }
}
