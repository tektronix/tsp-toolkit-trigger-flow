//! `EventItem` / `EventList` editor UI (port of `event-block`). Single mode is
//! one radio row per event type; multi mode is up to four dropdown rows.

use dioxus::prelude::*;
use serde_json::Value;

use super::event_logic::{
    control_type_for, event_params, event_type_of, param_label, param_value_string,
    placeholder_options, select_single, selected_events, selection_mode_is_single, set_row_type,
    update_row, update_single, EventContext, EVENT_TYPE_PLACEHOLDER, MAX_EVENTS, PARAM_PLACEHOLDER,
};
use crate::components::controls::{RadioButton, SimpleDropdown, Textbox};
use crate::models::block::ActualParameter;
use crate::models::param_helper::ControlType;
use crate::models::wire::Parameter;

#[component]
pub fn EventBlock(
    param: ActualParameter,
    ctx: EventContext,
    disabled: bool,
    on_change: EventHandler<Value>,
) -> Element {
    let single = selection_mode_is_single(&param);
    let events = selected_events(&param);
    let types = ctx.event_types();

    rsx! {
        div { class: if param.required { "event-block required" } else { "event-block" },
            if single {
                div { class: "event-title-row",
                    div { class: "event-title event-label", "Event" }
                }
                div { class: "event-hint", "(select one)" }
            } else {
                div { class: "event-title-row",
                    div { class: "event-title event-label", "Event" }
                    span {
                        class: if events.len() >= MAX_EVENTS { "event-count event-count-limit" } else { "event-count" },
                        id: "Label-Event-Count",
                        aria_label: "Event-Count-{events.len()}-of-{MAX_EVENTS}",
                        "{events.len()}/{MAX_EVENTS}"
                    }
                }
                div { class: "event-hint", "(up to {MAX_EVENTS} maximum)" }
            }
            div { class: "event-divider event-divider--header" }

            if single {
                for (i , event_type) in types.iter().enumerate() {
                    {
                        let selected_event = events
                            .iter()
                            .find(|e| event_type_of(e) == Some(event_type.as_str()))
                            .cloned();
                        let is_selected = selected_event.is_some();
                        let values = selected_event.as_ref().map(event_params).unwrap_or_default();
                        let params = ctx.params_for_type(event_type);
                        let last = i + 1 == types.len();
                        let et = event_type.clone();
                        let select_param = param.clone();
                        let select_ctx = ctx.clone();
                        rsx! {
                            div {
                                key: "{event_type}",
                                class: if last { "event-row event-row--single event-row--last" } else { "event-row event-row--single" },
                                div { class: "event-type-selector",
                                    RadioButton {
                                        label: ctx.type_label(event_type),
                                        name: "event-list-selection",
                                        value: event_type.clone(),
                                        checked: is_selected,
                                        disabled,
                                        automation_id: Some(format!("Radio-Event-{}", event_type)),
                                        host_aria_label: Some(format!("Radio-Event-{event_type}")),
                                        on_change: move |_| on_change.call(select_single(&select_param, &select_ctx, &et)),
                                    }
                                }
                                div { class: "event-config",
                                    for p in params.iter() {
                                        EventParamControl {
                                            key: "{p.name}",
                                            param: p.clone(),
                                            options: ctx.options_for(p, &values),
                                            selected: selected_event.as_ref().map(|e| param_value_string(e, &p.name)).unwrap_or_default(),
                                            host_aria_label: Some(format!(
                                                "{} for event {}",
                                                param_label(p),
                                                ctx.type_label(event_type)
                                            )),
                                            event_type: Some(event_type.clone()),
                                            row_index: None,
                                            disabled: disabled || !is_selected,
                                            on_change: {
                                                let et = event_type.clone();
                                                let name = p.name.clone();
                                                let param = param.clone();
                                                let ctx = ctx.clone();
                                                move |v: String| on_change.call(update_single(&param, &ctx, &et, &name, &v))
                                            },
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                {
                    let mut rows: Vec<Option<Value>> = events.iter().cloned().map(Some).collect();
                    if rows.len() < MAX_EVENTS {
                        rows.push(None);
                    }
                    let type_options: Vec<String> = std::iter::once(
                            EVENT_TYPE_PLACEHOLDER.to_string(),
                        )
                        .chain(types.iter().map(|t| ctx.type_label(t)))
                        .collect();
                    let row_count = rows.len();
                    rsx! {
                        for (i , row) in rows.into_iter().enumerate() {
                            {
                                let last = i + 1 == row_count;
                                let selected_label = row
                                    .as_ref()
                                    .and_then(|e| event_type_of(e).map(|t| ctx.type_label(t)))
                                    .unwrap_or_else(|| EVENT_TYPE_PLACEHOLDER.to_string());
                                let selector_class = if row.is_none() {
                                    "event-type-selector event-type-selector--dropdown event-type-placeholder-selected"
                                } else {
                                    "event-type-selector event-type-selector--dropdown"
                                };
                                let type_param = param.clone();
                                let type_ctx = ctx.clone();
                                rsx! {
                                    div {
                                        key: "{i}",
                                        class: if last { "event-row event-row--multi event-row--last" } else { "event-row event-row--multi" },
                                        div { class: "{selector_class}",
                                            SimpleDropdown {
                                                options: type_options.clone(),
                                                selected: selected_label,
                                                disabled,
                                                automation_id: Some(format!("Dropdown-EventType-{}", i)),
                                                on_change: move |label: String| on_change.call(set_row_type(&type_param, &type_ctx, i, &label)),
                                            }
                                        }
                                        div { class: "event-config",
                                            if let Some(event) = row {
                                                {
                                                    let kind = event_type_of(&event).unwrap_or_default().to_string();
                                                    let values = event_params(&event);
                                                    let params = ctx.params_for_type(&kind);
                                                    rsx! {
                                                        for p in params.iter() {
                                                            EventParamControl {
                                                                key: "{p.name}",
                                                                param: p.clone(),
                                                                options: ctx.options_for(p, &values),
                                                                selected: param_value_string(&event, &p.name),
                                                                host_aria_label: Some(format!(
                                                                    "{} for event {}",
                                                                    param_label(p),
                                                                    ctx.type_label(&kind)
                                                                )),
                                                                event_type: Some(kind.clone()),
                                                                row_index: Some(i),
                                                                disabled,
                                                                on_change: {
                                                                    let name = p.name.clone();
                                                                    let param = param.clone();
                                                                    let ctx = ctx.clone();
                                                                    move |v: String| on_change.call(update_row(&param, &ctx, i, &name, &v))
                                                                },
                                                            }
                                                        }
                                                    }
                                                }
                                            } else {
                                                div { class: "event-param-control",
                                                    SimpleDropdown {
                                                        options: placeholder_options(),
                                                        selected: PARAM_PLACEHOLDER,
                                                        disabled: true,
                                                        automation_id: Some(format!("Dropdown-EventParam-Placeholder-{}", i)),
                                                        on_change: move |_| {},
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "event-divider event-divider--footer" }
        }
    }
}

#[component]
fn EventParamControl(
    param: Parameter,
    options: (Vec<String>, Option<String>),
    selected: String,
    disabled: bool,
    #[props(default)] event_type: Option<String>,
    #[props(default)] row_index: Option<usize>,
    #[props(default)] host_aria_label: Option<String>,
    on_change: EventHandler<String>,
) -> Element {
    let (options, invalid_option) = options;
    let label = param_label(&param);

    let automation_id = match (event_type.clone(), row_index) {
        (Some(et), Some(i)) => Some(format!("Dropdown-Event-{}-{}-{}", i, et, param.name)),
        (Some(et), None) => Some(format!("Dropdown-Event-{}-{}", et, param.name)),
        _ => None,
    };

    let textbox_automation_id = match (event_type.clone(), row_index) {
        (Some(et), Some(i)) => Some(format!("Textbox-Event-{}-{}-{}", i, et, param.name)),
        (Some(et), None) => Some(format!("Textbox-Event-{}-{}", et, param.name)),
        _ => None,
    };

    rsx! {
        div { class: "event-param-control",
            match control_type_for(&param) {
                ControlType::Select | ControlType::Number => rsx! {
                    SimpleDropdown {
                        label,
                        options,
                        invalid_option,
                        selected,
                        disabled,
                        automation_id,
                        on_change: move |v| on_change.call(v),
                    }
                },
                _ => rsx! {
                    Textbox {
                        label,
                        value: selected,
                        disabled,
                        automation_id: textbox_automation_id,
                        host_aria_label,
                        on_change: move |v| on_change.call(v),
                    }
                },
            }
        }
    }
}
