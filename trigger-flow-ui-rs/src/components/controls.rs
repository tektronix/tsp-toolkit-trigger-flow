//! Form controls (port of `custom-controls/*`). They are all controlled
//! components: the parent owns the value and receives edits through an
//! `EventHandler`.

use dioxus::prelude::*;
use dioxus::web::WebEventExt;
use wasm_bindgen::JsCast;

use crate::services::status::STATUS;

/// Shared option shape for checkbox groups, radio groups and dropdowns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceOption {
    pub label: String,
    pub value: String,
    pub disabled: bool,
}

impl ChoiceOption {
    pub fn simple(value: impl Into<String>) -> Self {
        let value = value.into();
        Self {
            label: value.clone(),
            value,
            disabled: false,
        }
    }
}

impl From<crate::services::store::ChannelOption> for ChoiceOption {
    fn from(o: crate::services::store::ChannelOption) -> Self {
        Self {
            label: o.label,
            value: o.value,
            disabled: o.disabled,
        }
    }
}

const TEXTBOX_SPECIAL_CHARS: [char; 2] = ['"', '/'];

fn automation_aria_label(
    automation_id: &Option<String>,
    disabled: bool,
    disabled_suffix: &str,
) -> Option<String> {
    automation_id.as_ref().map(|id| {
        if disabled {
            format!("{id}{disabled_suffix}")
        } else {
            id.clone()
        }
    })
}

#[component]
pub fn Textbox(
    #[props(default)] label: Option<String>,
    value: String,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] max_length: Option<u32>,
    #[props(default)] placeholder: Option<String>,
    /// Error supplied by the parent; takes precedence over the built-in
    /// special-character check.
    #[props(default)]
    error: Option<String>,
    #[props(default)] automation_id: Option<String>,
    #[props(default)] host_aria_label: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    let mut special_error = use_signal(|| None::<String>);
    let shown_error = error.clone().or(special_error());
    let has_error = shown_error.is_some();

    rsx! {
        div { class: "textbox", aria_label: host_aria_label,
            if let Some(label) = label {
                label { class: if required { "textbox__label required" } else { "textbox__label" },
                    "{label}"
                }
            }
            input {
                r#type: "text",
                class: if has_error { "textbox__input textbox--error" } else { "textbox__input" },
                value: "{value}",
                disabled,
                id: automation_id.clone(),
                aria_label: automation_aria_label(&automation_id, disabled, "-Disabled"),
                maxlength: max_length.map(|m| m.to_string()),
                placeholder: placeholder.unwrap_or_default(),
                oninput: move |e| {
                    let text = e.value();
                    let found: Vec<char> = TEXTBOX_SPECIAL_CHARS
                        .iter()
                        .copied()
                        .filter(|c| text.contains(*c))
                        .collect();
                    if found.is_empty() {
                        special_error.set(None);
                    } else {
                        let list: String = found.iter().map(|c| format!("{c} ")).collect();
                        special_error
                            .set(
                                Some(format!("Special characters not allowed: {}", list.trim_end())),
                            );
                    }
                    on_change.call(text);
                },
            }
            if let Some(err) = shown_error {
                div { class: "textbox__error", role: "alert", "{err}" }
            }
        }
    }
}

#[component]
pub fn Dropdown(
    #[props(default)] label: Option<String>,
    options: Vec<ChoiceOption>,
    selected: String,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] invalid: bool,
    /// Option value that should be rendered as a stale/invalid entry.
    #[props(default)]
    invalid_option: Option<String>,
    #[props(default)] automation_id: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    let select_class = if invalid || invalid_option.as_deref() == Some(selected.as_str()) {
        "dropdown__select invalid"
    } else {
        "dropdown__select"
    };
    rsx! {
        div { class: "dropdown",
            if let Some(label) = label {
                label { class: if required { "dropdown__label required" } else { "dropdown__label" },
                    "{label}"
                }
            }
            select {
                class: select_class,
                disabled,
                id: automation_id.clone(),
                aria_label: automation_aria_label(&automation_id, disabled, "-Disabled"),
                value: "{selected}",
                onchange: move |e| on_change.call(e.value()),
                for opt in options.iter() {
                    option {
                        key: "{opt.value}",
                        value: "{opt.value}",
                        selected: opt.value == selected,
                        disabled: opt.disabled,
                        aria_label: "option-{opt.label}",
                        class: if invalid_option.as_deref() == Some(opt.value.as_str()) { "invalid-option" } else { "" },
                        "{opt.label}"
                    }
                }
            }
        }
    }
}

/// Convenience wrapper for the common "options are just strings" case.
#[component]
pub fn SimpleDropdown(
    #[props(default)] label: Option<String>,
    options: Vec<String>,
    selected: String,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] invalid: bool,
    #[props(default)] invalid_option: Option<String>,
    #[props(default)] automation_id: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    let options: Vec<ChoiceOption> = options.into_iter().map(ChoiceOption::simple).collect();
    rsx! {
        Dropdown {
            label,
            options,
            selected,
            disabled,
            required,
            invalid,
            invalid_option,
            automation_id,
            on_change,
        }
    }
}

fn format_numeric(value: &str, unit: Option<&str>) -> String {
    if value.is_empty() {
        return String::new();
    }
    match unit {
        Some(u) if !value.ends_with(u) => format!("{value}{u}"),
        _ => value.to_string(),
    }
}

/// Numeric input. Commits on change (blur / Enter) so partially typed
/// numbers are not pushed to the server. Emits the bare number as a string
/// (unit stripped), or an empty string when cleared.
#[component]
pub fn InputNumeric(
    #[props(default)] label: Option<String>,
    value: String,
    #[props(default)] unit: Option<String>,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] min: Option<f64>,
    #[props(default)] max: Option<f64>,
    #[props(default)] error: Option<String>,
    #[props(default)] automation_id: Option<String>,
    #[props(default)] host_aria_label: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    let display = format_numeric(&value, unit.as_deref());
    let display_for_restore = display.clone();
    let input_type = if unit.is_some() { "text" } else { "number" };
    let unit_for_parse = unit.clone();
    let has_error = error.is_some();
    rsx! {
        div { class: "input-numeric", aria_label: host_aria_label,
            if let Some(label) = label {
                label { class: if required { "input-numeric__label required" } else { "input-numeric__label" },
                    "{label}"
                }
            }
            input {
                r#type: input_type,
                class: if has_error { "input-numeric__input textbox--error" } else { "input-numeric__input" },
                value: "{display}",
                disabled,
                id: automation_id.clone(),
                aria_label: automation_aria_label(&automation_id, disabled, "-Disabled"),
                min: min.map(|m| m.to_string()),
                max: max.map(|m| m.to_string()),
                step: "any",
                onchange: move |e| {
                    let input = e
                        .as_web_event()
                        .target()
                        .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok());
                    let restore = || {
                        if let Some(input) = &input {
                            input.set_value(&display_for_restore);
                        }
                    };

                    // A number input holding unparseable text reports an empty
                    // value, so check validity first or it reads as "cleared".
                    if input.as_ref().is_some_and(|i| i.validity().bad_input()) {
                        restore();
                        return;
                    }

                    let raw = e.value();
                    let trimmed = match &unit_for_parse {
                        Some(u) => raw.trim().trim_end_matches(u.as_str()).trim().to_string(),
                        None => raw.trim().to_string(),
                    };
                    if trimmed.is_empty() {
                        on_change.call(String::new());
                        return;
                    }
                    match trimmed.parse::<f64>() {
                        Ok(mut n) if n.is_finite() => {
                            if let Some(lo) = min {
                                n = n.max(lo);
                            }
                            if let Some(hi) = max {
                                n = n.min(hi);
                            }
                            on_change.call(n.to_string());
                        }
                        _ => restore(),
                    }
                },
            }
            if let Some(err) = error {
                div { class: "textbox__error", role: "alert", "{err}" }
            }
        }
    }
}

#[component]
pub fn MultilineTextbox(
    #[props(default)] label: Option<String>,
    value: String,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default = 31)] max_length: u32,
    #[props(default = 5)] rows: u32,
    #[props(default)] automation_id: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    let count = value.chars().count();
    rsx! {
        div { class: "input-multiline",
            div { class: "label-row",
                if let Some(label) = label {
                    label { class: if required { "required" } else { "" }, "{label}" }
                }
                span { class: "char-count", "{count}/{max_length}" }
            }
            textarea {
                class: "input-multiline__textarea",
                rows: "{rows}",
                maxlength: "{max_length}",
                disabled,
                id: automation_id.clone(),
                aria_label: automation_aria_label(&automation_id, disabled, "-Disabled"),
                value: "{value}",
                oninput: move |e| {
                    let mut text = e.value();
                    if text.chars().count() > max_length as usize {
                        text = text.chars().take(max_length as usize).collect();
                    }
                    on_change.call(text);
                },
            }
        }
    }
}

#[component]
pub fn Checkbox(
    label: String,
    checked: bool,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] automation_id: Option<String>,
    #[props(default)] aria_label: Option<String>,
    on_change: EventHandler<bool>,
) -> Element {
    rsx! {
        label { class: if disabled { "checkbox checkbox--disabled" } else { "checkbox" },
            input {
                r#type: "checkbox",
                class: "checkbox__input",
                checked,
                id: automation_id.clone(),
                disabled,
                aria_label: aria_label.or_else(|| {
                    automation_aria_label(&automation_id, disabled, " Disabled")
                }),
                onchange: move |e| on_change.call(e.checked()),
            }
            span { class: "checkbox__box" }
            span { class: if required { "checkbox__label required" } else { "checkbox__label" },
                "{label}"
            }
        }
    }
}

#[component]
pub fn CheckboxGroup(
    #[props(default)] label: Option<String>,
    options: Vec<ChoiceOption>,
    selected: Vec<String>,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] automation_id: Option<String>,
    on_change: EventHandler<Vec<String>>,
) -> Element {
    rsx! {
        div { class: "checkbox-group",
            if let Some(label) = label {
                div {
                    class: if required { "checkbox-group__label required" } else { "checkbox-group__label" },
                    id: automation_id.clone(),
                    "{label}"
                }
            }
            div { class: "checkbox-group__items",
                for opt in options.iter() {
                    {
                        let value = opt.value.clone();
                        let is_checked = selected.contains(&value);
                        let selected = selected.clone();
                        rsx! {
                            Checkbox {
                                key: "{opt.value}",
                                label: opt.label.clone(),
                                checked: is_checked,
                                disabled: disabled || opt.disabled,
                                automation_id: automation_id.as_ref().map(|id| {
                                    format!("{id}-{}{}", opt.value, if disabled || opt.disabled { "-Disabled" } else { "" })
                                }),
                                aria_label: automation_id.as_ref().map(|id| {
                                    format!("{id}-{}{}", opt.value, if disabled || opt.disabled { "-Disabled" } else { "" })
                                }),
                                on_change: move |checked: bool| {
                                    let mut next = selected.clone();
                                    if checked {
                                        if !next.contains(&value) {
                                            next.push(value.clone());
                                        }
                                    } else {
                                        next.retain(|v| v != &value);
                                    }
                                    on_change.call(next);
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn RadioButton(
    label: String,
    name: String,
    value: String,
    checked: bool,
    #[props(default)] disabled: bool,
    #[props(default)] automation_id: Option<String>,
    #[props(default)] aria_label: Option<String>,
    #[props(default)] host_aria_label: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    let emit_value = value.clone();
    rsx! {
        label {
            class: if disabled { "radio radio--disabled" } else { "radio" },
            aria_label: host_aria_label.clone(),
            input {
                r#type: "radio",
                class: "radio__input",
                name: "{name}",
                value: "{value}",
                id: automation_id.clone(),
                checked,
                disabled,
                aria_label: aria_label.or_else(|| {
                    if host_aria_label.is_some() {
                        None
                    } else {
                        automation_aria_label(&automation_id, disabled, "-Disabled")
                    }
                }),
                onchange: move |_| on_change.call(emit_value.clone()),
            }
            span { class: "radio__dot" }
            span { class: "radio__label", "{label}" }
        }
    }
}

#[component]
pub fn RadioGroup(
    #[props(default)] label: Option<String>,
    name: String,
    options: Vec<ChoiceOption>,
    selected: String,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] automation_id: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "radio-group",
            if let Some(label) = label {
                div {
                    class: if required { "radio-group__label required" } else { "radio-group__label" },
                    id: automation_id.clone(),
                    "{label}"
                }
            }
            div { class: "radio-group__items",
                for opt in options.iter() {
                    RadioButton {
                        key: "{opt.value}",
                        label: opt.label.clone(),
                        name: name.clone(),
                        value: opt.value.clone(),
                        checked: opt.value == selected,
                        disabled: disabled || opt.disabled,
                        automation_id: automation_id.as_ref().map(|id| {
                            format!("{id}-{}{}", opt.value, if disabled || opt.disabled { "-Disabled" } else { "" })
                        }),
                        aria_label: automation_id.as_ref().map(|id| {
                            format!("{id}-{}{}", opt.value, if disabled || opt.disabled { "-Disabled" } else { "" })
                        }),
                        on_change: move |v| on_change.call(v),
                    }
                }
            }
        }
    }
}

/// Two-state switch. `options[0]` is the "on" state.
#[component]
pub fn Toggle(
    #[props(default)] label: Option<String>,
    options: Vec<String>,
    selected: String,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] automation_id: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    let on_value = options.first().cloned().unwrap_or_else(|| "ON".into());
    let off_value = options.get(1).cloned().unwrap_or_else(|| "OFF".into());
    let is_on = selected == on_value;
    let shown = if selected.is_empty() {
        on_value.clone()
    } else {
        selected.clone()
    };
    rsx! {
        div { class: "toggle",
            if let Some(label) = label {
                div { class: if required { "toggle__label required" } else { "toggle__label" },
                    "{label}"
                }
            }
            div { class: "toggle__row",
                button {
                    r#type: "button",
                    class: if is_on { "toggle__track on" } else { "toggle__track" },
                    role: "switch",
                    aria_label: automation_aria_label(&automation_id, disabled, "-Disabled"),
                    aria_checked: if is_on { "true" } else { "false" },
                    disabled,
                    onclick: move |_| {
                        let next = if is_on { off_value.clone() } else { on_value.clone() };
                        on_change.call(next);
                    },
                    span { class: "toggle__thumb" }
                }
                span { class: "toggle__option", "{shown}" }
            }
        }
    }
}

/// Transient status banner driven by `services::status`.
#[component]
pub fn Banner() -> Element {
    let status = STATUS.read();
    let Some(msg) = status.as_ref() else {
        return rsx! {};
    };
    rsx! {
        div { class: "banner-display {msg.kind.class()}", role: "status",
            span { class: "status-message", title: "{msg.text}", "{msg.text}" }
        }
    }
}
