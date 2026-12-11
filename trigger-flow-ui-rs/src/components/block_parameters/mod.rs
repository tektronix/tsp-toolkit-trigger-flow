//! Right-hand parameter editor for the selected block (port of
//! `block-parameters`). Reconciliation that Angular ran in `ngOnChanges`
//! (seeding defaults, normalising events) lives in `plan_reconcile`.

mod delay_list_modal;
mod event_block;
mod event_logic;
mod specific_event;

use std::collections::HashMap;

use dioxus::prelude::*;
use serde_json::{json, Value};

use crate::components::controls::{
    Checkbox, CheckboxGroup, ChoiceOption, InputNumeric, MultilineTextbox, RadioGroup,
    SimpleDropdown, Textbox, Toggle,
};
use crate::models::block::{ActualParameter, CanvasBlock};
use crate::models::palette::category_icon;
use crate::models::param_helper::{
    display_name, find_block_category, resolve_control_type, should_show_parameter, ControlType,
    BLOCK_REFERENCE_UNKNOWN_VALUE,
};
use crate::models::wire::value_to_string;
use crate::services::store::{use_store, AppState};
use crate::services::vscode;

use delay_list_modal::{DelayListModal, DelayListValue};
use event_block::EventBlock;
use event_logic::EventContext;
use specific_event::{SpecificEvent, SpecificEventRow};

const SOURCE_OUTPUT_STATES: [&str; 2] = ["ON", "OFF"];

fn control_type(param: &ActualParameter) -> ControlType {
    resolve_control_type(&param.name, &param.kind, param.has_selectable_options())
}

fn event_context(state: &AppState, block_id: &str) -> EventContext {
    let model = state.model_for_block(block_id);
    EventContext {
        catalog: state.catalog.clone(),
        slot_channel_list: state.slot_channel_list.clone(),
        node_id: model
            .map(|m| m.node_id.clone())
            .unwrap_or_else(|| state.localnode().to_string()),
        slot_index: model.map(|m| m.slot_index).unwrap_or(1),
    }
}

fn source_output_state(param: &ActualParameter) -> (String, String) {
    let channel = param
        .value
        .get("channel_index")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .unwrap_or_default();
    let state = param
        .value
        .get("state_value")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("ON")
        .to_string();
    (channel, state)
}

/// Parsed `list_config`, if it is a usable delay list.
fn delay_list_config(block: &CanvasBlock) -> Option<(u64, Vec<Option<f64>>)> {
    let raw = &block.param("list_config")?.value;
    let obj = raw.as_object()?;
    let count = obj.get("delay_count").and_then(Value::as_f64)?;
    if count < 1.0 {
        return None;
    }
    let durations: Vec<Option<f64>> = obj
        .get("delay_durations")?
        .as_array()?
        .iter()
        .map(|v| v.as_f64().filter(|n| n.is_finite()))
        .collect();
    if durations.is_empty() {
        return None;
    }
    Some((count.floor() as u64, durations))
}

fn seed_delay_list(block: &CanvasBlock) -> Value {
    if let Some((count, durations)) = delay_list_config(block) {
        return json!({ "delay_count": count, "delay_durations": durations });
    }
    let delay = block
        .param("delay_time")
        .and_then(|p| p.value.as_f64())
        .filter(|n| n.is_finite())
        .unwrap_or(1.0);
    json!({ "delay_count": 1, "delay_durations": [delay] })
}

/// Values that must be written before the panel is consistent.
fn plan_reconcile(state: &AppState, block_id: &str) -> Vec<(String, Value)> {
    let Some(block) = state.block(block_id) else {
        return vec![];
    };
    let ctx = event_context(state, block_id);
    let channel_options: Vec<String> = state
        .channel_options_for_block(block_id)
        .into_iter()
        .map(|o| o.value)
        .collect();
    let mut updates = Vec::new();
    for p in &block.parameters {
        match control_type(p) {
            ControlType::Custom => {
                if let Some(v) = event_logic::reconcile(p, &ctx) {
                    updates.push((p.name.clone(), v));
                }
            }
            ControlType::SpecificEvent => {
                if let (_, Some(v)) = specific_event::build_rows(state, block_id, p) {
                    updates.push((p.name.clone(), v));
                }
            }
            ControlType::SourceOutputState => {
                let (channel, st) = source_output_state(p);
                let channel = if channel.is_empty() {
                    channel_options.first().cloned().unwrap_or_default()
                } else {
                    channel
                };
                let next = json!({ "channel_index": channel, "state_value": st });
                if next != p.value {
                    updates.push((p.name.clone(), next));
                }
            }
            _ => {
                let empty = p.value.is_null() || p.value.as_str() == Some("");
                if p.has_selectable_options() && empty {
                    if let Some(first) = p.option_values().first() {
                        updates.push((p.name.clone(), Value::String(first.clone())));
                    }
                }
            }
        }
    }
    updates
}

fn number_value(raw: &str) -> Value {
    let raw = raw.trim();
    if let Ok(value) = raw.parse::<i64>() {
        return Value::from(value);
    }
    raw.parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_selections_round_trip_without_changing_option_ids() {
        for selected in [vec!["1"], vec!["1", "2"], vec!["2"], vec![], vec!["1", "2"]] {
            let value = Value::Array(selected.iter().map(|v| number_value(v)).collect());
            let serialized = serde_json::to_string(&value).unwrap();
            let restored: Value = serde_json::from_str(&serialized).unwrap();
            let channels = restored.as_array().unwrap();

            assert_eq!(
                channels.iter().map(value_to_string).collect::<Vec<_>>(),
                selected
            );
            assert!(channels.iter().all(|v| v.as_u64().is_some()));
        }
    }

    #[test]
    fn numeric_inputs_keep_fractional_values_and_clear_to_null() {
        assert_eq!(number_value(" 0.125 ").as_f64(), Some(0.125));
        assert_eq!(number_value("1e-3").as_f64(), Some(0.001));
        assert_eq!(number_value("-2").as_i64(), Some(-2));
        assert_eq!(number_value("01").as_u64(), Some(1));
        assert!(number_value("").is_null());
        assert!(number_value("invalid").is_null());
    }
}

#[component]
pub fn BlockParameters() -> Element {
    let mut store = use_store();
    let mut show_delay_modal = use_signal(|| false);

    use_effect(move || {
        let plan = {
            let state = store.read();
            state
                .selected_block
                .as_ref()
                .map(|id| (id.clone(), plan_reconcile(&state, id)))
        };
        if let Some((id, updates)) = plan {
            if updates.is_empty() {
                return;
            }
            let mut state = store.write();
            for (name, value) in updates {
                if let Some(p) = state.block_mut(&id).and_then(|b| b.param_mut(&name)) {
                    p.value = value;
                }
            }

            state.sync();
        }
    });

    let state = store.read();
    let Some(block) = state.selected_block().cloned() else {
        return rsx! {
            div {
                class: "empty-state",
                aria_label: "empty-block-parameter-editing-panel",
                h3 { "No block added or selected" }
                p {
                    "Add a new block onto the canvas or select an existing block to edit the block parameters."
                }
            }
        };
    };
    let block_id = block.block_id.clone();
    let model = state.model_for_block(&block_id).cloned();
    let (model_name, node_info) = match &model {
        Some(m) => (m.trigger_model_name.clone(), m.binding_label()),
        None => (String::new(), String::new()),
    };
    let stale = state.model_is_stale(&model_name);
    let stale_tooltip = state.model_stale_tooltip(&model_name);
    let ctx = event_context(&state, &block_id);
    let channel_options: Vec<ChoiceOption> = state
        .channel_options_for_block(&block_id)
        .into_iter()
        .map(Into::into)
        .collect();
    let max_delay_count = state
        .catalog
        .as_ref()
        .map(|c| c.max_delay_count())
        .unwrap_or(10_000);
    let specific_rows: HashMap<String, Vec<SpecificEventRow>> = block
        .parameters
        .iter()
        .filter(|p| control_type(p) == ControlType::SpecificEvent)
        .map(|p| {
            (
                p.name.clone(),
                specific_event::build_rows(&state, &block_id, p).0,
            )
        })
        .collect();
    let reference_options: HashMap<String, Vec<String>> = block
        .parameters
        .iter()
        .filter(|p| control_type(p) == ControlType::BlockReference)
        .map(|p| {
            let mut opts = vec![BLOCK_REFERENCE_UNKNOWN_VALUE.to_string()];
            opts.extend(state.block_reference_options(&block_id, &p.name));
            (p.name.clone(), opts)
        })
        .collect();
    drop(state);

    let icon = find_block_category(&block.kind).and_then(category_icon);
    let title = block.kind.to_uppercase();
    let delay_config = delay_list_config(&block);
    let delay_list_enabled = delay_config.is_some();
    let has_delay_list = block.param("list_config").is_some();
    let manual_name = block.kind.clone();

    let set_param: Callback<(String, Value)> = {
        let block_id = block_id.clone();
        Callback::new(move |(name, value): (String, Value)| {
            store
                .write()
                .update_block_parameter_value(&block_id, &name, value);
        })
    };

    rsx! {
        section {
            class: "params-shell",
            aria_label: "block-parameter-editing-panel",
            header { class: "params-header",
                div { class: "params-header-left",
                    if let Some(icon) = icon {
                        img { src: icon, class: "block-icon", alt: "" }
                    }
                    h3 { class: "block-name", "{title}" }
                }
                button {
                    r#type: "button",
                    class: "block-info-btn",
                    title: "Show Block Information",
                    aria_label: "block-info-button",
                    onclick: move |_| vscode::open_manual(&manual_name.to_uppercase()),

                    svg {
                        width: "16",
                        height: "16",
                        view_box: "0 0 16 16",
                        fill: "none",
                        "aria-hidden": "true",
                        circle {
                            cx: "8",
                            cy: "8",
                            r: "7",
                            stroke: "currentColor",
                            stroke_width: "1.25",
                            fill: "none",
                        }
                        circle {
                            cx: "8",
                            cy: "4.5",
                            r: "0.9",
                            fill: "currentColor",
                        }
                        rect {
                            x: "7.25",
                            y: "6.75",
                            width: "1.5",
                            height: "5.25",
                            rx: "0.5",
                            fill: "currentColor",
                        }
                    }
                }
            }
            span { class: "model-name",
                "Trigger Model: "
                em { "{model_name}, {node_info}" }
            }
            if stale {
                div {
                    class: "params-stale-banner",
                    title: "{stale_tooltip}",
                    role: "status",
                    "Model binding is invalid. Rebind the slot to edit parameters."
                }
            }
            div { class: if stale { "params-body params-body--disabled" } else { "params-body" },
                for param in block.parameters.iter().filter(|p| should_show_parameter(&p.name)) {
                    {
                        let name = param.name.clone();
                        let label = display_name(&name);
                        let value_str = param.value_string();
                        let required = param.required;
                        let set_name = name.clone();
                        let on_value: Callback<Value> = Callback::new(move |v: Value| {
                            set_param.call((set_name.clone(), v))
                        });
                        match control_type(param) {
                            ControlType::Custom => rsx! {
                                EventBlock {
                                    key: "{name}",
                                    param: param.clone(),
                                    ctx: ctx.clone(),
                                    disabled: stale,
                                    on_change: on_value,
                                }
                            },
                            ControlType::SpecificEvent => rsx! {
                                div { key: "{name}",
                                    div { class: "param-label", "{label}" }
                                    SpecificEvent {
                                        param: param.clone(),
                                        rows: specific_rows.get(&name).cloned().unwrap_or_default(),
                                        disabled: stale,
                                        on_change: on_value,
                                    }
                                }
                            },
                            ControlType::Radio => rsx! {
                                RadioGroup {
                                    key: "{name}",
                                    label: name.clone(),
                                    name: "param-{block_id}-{name}",
                                    options: param.option_values().into_iter().map(ChoiceOption::simple).collect::<Vec<_>>(),
                                    selected: value_str,
                                    disabled: stale,
                                    required,
                                    automation_id: Some(format!("param-{}", name)),
                                    on_change: move |v: String| on_value.call(Value::String(v)),
                                }
                            },
                            ControlType::BlockReference => rsx! {
                                SimpleDropdown {
                                    key: "{name}",
                                    label,
                                    options: reference_options.get(&name).cloned().unwrap_or_default(),
                                    selected: value_str.clone(),
                                    invalid: value_str == BLOCK_REFERENCE_UNKNOWN_VALUE,
                                    disabled: stale,
                                    required,
                                    automation_id: Some(format!("input-{}", name)),
                                    on_change: {
                                        let block_id = block_id.clone();
                                        let name = name.clone();
                                        move |v: String| store.write().set_block_reference(&block_id, &name, &v)
                                    },
                                }
                            },
                            ControlType::Select => rsx! {
                                SimpleDropdown {
                                    key: "{name}",
                                    label,
                                    options: param.option_values(),
                                    selected: value_str,
                                    disabled: stale,
                                    required,
                                    automation_id: Some(format!("param-{}", name)),
                                    on_change: move |v: String| on_value.call(Value::String(v)),
                                }
                            },
                            ControlType::ChannelList => rsx! {
                                CheckboxGroup {
                                    key: "{name}",
                                    label,
                                    options: channel_options.clone(),
                                    selected: param
                                        .value
                                        .as_array()
                                        .map(|a| a.iter().map(value_to_string).collect())
                                        .unwrap_or_default(),
                                    disabled: stale,
                                    required,
                                    automation_id: Some(format!("param-{}", name)),
                                    on_change: move |vals: Vec<String>| {
                                        let nums: Vec<Value> = vals.iter().map(|v| number_value(v)).collect();
                                        on_value.call(Value::Array(nums));
                                    },
                                }
                            },
                            ControlType::ChannelItem => rsx! {
                                RadioGroup {
                                    key: "{name}",
                                    label,
                                    name: "param-{block_id}-{name}",
                                    options: channel_options.clone(),
                                    selected: value_str,
                                    disabled: stale,
                                    required,
                                    automation_id: Some(format!("param-{}", name)),
                                    on_change: move |v: String| {
                                        on_value.call(if v.is_empty() { Value::Null } else { number_value(&v) })
                                    },
                                }
                            },
                            ControlType::SourceOutputState => {
                                let (channel, st) = source_output_state(param);
                                let channel_values: Vec<String> = channel_options
                                    .iter()
                                    .map(|o| o.value.clone())
                                    .collect();
                                let on_channel = {
                                    let st = st.clone();
                                    move |c: String| {
                                        on_value.call(json!({ "channel_index" : c, "state_value" : st }))
                                    }
                                };
                                let on_state = {
                                    let channel = channel.clone();
                                    move |s: String| {
                                        on_value
                                            .call(
                                                json!({ "channel_index" : channel, "state_value" : s }),
                                            )
                                    }
                                };
                                rsx! {
                                    div { key: "{name}", class: "param-group source-output-state",
                                        div { class: "param-label", "{label}" }
                                        div { class: "source-output-state-controls",
                                            SimpleDropdown {
                                                label: "Channel",
                                                options: channel_values,
                                                selected: channel.clone(),
                                                disabled: stale,
                                                required,
                                                automation_id: Some(format!("{}-channel dropdown", name)),
                                                on_change: on_channel,
                                            }
                                            SimpleDropdown {
                                                label: "State",
                                                options: SOURCE_OUTPUT_STATES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                                                selected: st.clone(),
                                                disabled: stale,
                                                required,
                                                automation_id: Some(format!("{}-state dropdown", name)),
                                                on_change: on_state,
                                            }
                                        }
                                    }
                                }
                            }
                            ControlType::Number => {
                                let is_delay = name == "delay_time";
                                let delay_required = if is_delay {
                                    required && !delay_list_enabled
                                } else {
                                    required
                                };
                                let block_for_seed = block.clone();
                                rsx! {
                                    div { key: "{name}", class: "param-group",
                                        InputNumeric {
                                            label,
                                            value: value_str,
                                            unit: if is_delay { Some("s".to_string()) } else { None },
                                            disabled: stale || (is_delay && delay_list_enabled),
                                            required: delay_required,
                                            automation_id: Some(format!("input-{}", name)),
                                            on_change: move |v: String| on_value.call(number_value(&v)),
                                        }
                                        if is_delay && has_delay_list {
                                            div { class: "delay-list-row",
                                                Checkbox {
                                                    label: "List",
                                                    checked: delay_list_enabled,
                                                    required: delay_list_enabled,
                                                    disabled: stale,
                                                    on_change: move |checked: bool| {
                                                        if checked {
                                                            set_param.call(("list_config".into(), seed_delay_list(&block_for_seed)));
                                                        } else {
                                                            show_delay_modal.set(false);
                                                            set_param.call(("list_config".into(), Value::Null));
                                                        }
                                                    },
                                                }
                                                if delay_list_enabled {
                                                    button {
                                                        r#type: "button",
                                                        class: "delay-list-configure-btn",
                                                        aria_label: "Edit List",
                                                        title: "Edit",
                                                        onclick: move |_| show_delay_modal.set(true),
                                                        "Edit"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            ControlType::Toggle if param.has_selectable_options() => rsx! {
                                Toggle {
                                    key: "{name}",
                                    label,
                                    options: param.option_values(),
                                    selected: value_str,
                                    disabled: stale,
                                    required,
                                    on_change: move |v: String| on_value.call(Value::String(v)),
                                }
                            },
                            ControlType::Multiline => rsx! {
                                MultilineTextbox {
                                    key: "{name}",
                                    label,
                                    value: value_str,
                                    rows: 5,
                                    max_length: 31,
                                    disabled: stale,
                                    required,
                                    automation_id: Some(format!("{}-notes", name)),
                                    on_change: move |v: String| on_value.call(Value::String(v)),
                                }
                            },
                            ControlType::Text => rsx! {
                                Textbox {
                                    key: "{name}",
                                    label,
                                    value: value_str.clone(),
                                    disabled: stale,
                                    required,
                                    automation_id: Some(format!("input-{}", name)),
                                    on_change: {
                                        let block_id = block_id.clone();
                                        let name = name.clone();
                                        let old = value_str.clone();
                                        move |v: String| {
                                            let mut s = store.write();
                                            if name == "trigger_block_name" {
                                                s.propagate_block_rename(&block_id, &old, &v);
                                            }
                                            s.update_block_parameter_value(&block_id, &name, Value::String(v));
                                        }
                                    },
                                }
                            },
                            _ => rsx! {},
                        }
                    }
                }
                MultilineTextbox {
                    label: "Notes",
                    value: block.notes.clone(),
                    rows: 5,
                    max_length: 31,
                    automation_id: Some("block-notes".to_string()),
                    on_change: {
                        let block_id = block_id.clone();
                        move |v: String| store.write().update_block_notes(&block_id, v)
                    },
                }
            }
            if show_delay_modal() {
                {
                    let (count, durations) = delay_config.clone().unwrap_or((1, vec![Some(1.0)]));
                    let apply: Callback<DelayListValue> = Callback::new(move |v: DelayListValue| {
                        set_param
                            .call((
                                "list_config".into(),
                                json!(
                                    { "delay_count" : v.delay_count, "delay_durations" : v
                                    .delay_durations, "requested_delay_count" : v
                                    .requested_delay_count, }
                                ),
                            ));
                    });
                    rsx! {
                        DelayListModal {
                            delay_count: count,
                            delay_durations: durations,
                            max_delay_count,
                            on_cancel: move |_| show_delay_modal.set(false),
                            on_verify: move |v| apply.call(v),
                            on_apply: move |v| {
                                apply.call(v);
                                show_delay_modal.set(false);
                            },
                        }
                    }
                }
            }
        }
    }
}
