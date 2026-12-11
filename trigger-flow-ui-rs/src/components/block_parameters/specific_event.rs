//! Editor for a parameter whose type is a fixed trigger event such as
//! `event_notify_n` (port of `specific-event`). The event's own `slot_index`
//! picks the module that constrains its sibling parameters.

use dioxus::prelude::*;
use indexmap::IndexMap;
use serde_json::{json, Value};

use crate::components::controls::SimpleDropdown;
use crate::models::block::ActualParameter;
use crate::models::param_helper::{display_name, module_constrained_options};
use crate::models::wire::{value_to_string, Parameter};
use crate::services::store::AppState;

#[derive(Clone, Debug, PartialEq)]
pub struct SpecificEventRow {
    pub name: String,
    pub label: String,
    pub options: Vec<String>,
    pub selected: String,
    pub invalid_option: Option<String>,
}

fn stored_params(param: &ActualParameter) -> IndexMap<String, Value> {
    param
        .value
        .get("params")
        .and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default()
}

fn read(params: &IndexMap<String, Value>, name: &str) -> String {
    params.get(name).map(value_to_string).unwrap_or_default()
}

fn options_for(
    state: &AppState,
    block_id: &str,
    def: &Parameter,
    params: &IndexMap<String, Value>,
    slot_options: &[String],
) -> (Vec<String>, Option<String>) {
    if def.name == "slot_index" {
        let stored = read(params, "slot_index");
        if !stored.is_empty() && !slot_options.contains(&stored) {
            let mut out = vec![stored.clone()];
            out.extend(slot_options.iter().cloned());
            return (out, Some(stored));
        }
        return (slot_options.to_vec(), None);
    }
    let slot = read(params, "slot_index");
    let module = if slot.is_empty() {
        None
    } else {
        state.module_for_node_slot(block_id, &slot)
    };
    let valid = module_constrained_options(def, module);
    if def.constraints.is_some() {
        let stored = read(params, &def.name);
        if !stored.is_empty() && !valid.contains(&stored) {
            let mut out = vec![stored.clone()];
            out.extend(valid);
            return (out, Some(stored));
        }
    }
    (valid, None)
}

/// Build the rows to render, seeding any empty parameter with its default
/// (or first option). Returns the seeded value when something was written.
pub fn build_rows(
    state: &AppState,
    block_id: &str,
    param: &ActualParameter,
) -> (Vec<SpecificEventRow>, Option<Value>) {
    let defs = state
        .catalog
        .as_ref()
        .and_then(|c| c.trigger_events.get(&param.kind))
        .map(|d| d.parameters.clone())
        .unwrap_or_default();
    let slot_options: Vec<String> = state
        .node_slots_for_block(block_id)
        .iter()
        .map(|s| s.slot_id.to_string())
        .collect();
    let mut params = stored_params(param);
    let mut changed = false;
    let rows = defs
        .iter()
        .map(|def| {
            let (options, invalid_option) =
                options_for(state, block_id, def, &params, &slot_options);
            let mut selected = read(&params, &def.name);
            if selected.is_empty() && !options.is_empty() {
                selected = def
                    .default
                    .as_ref()
                    .map(value_to_string)
                    .filter(|d| options.contains(d))
                    .unwrap_or_else(|| options[0].clone());
                params.insert(def.name.clone(), Value::String(selected.clone()));
                changed = true;
            }
            SpecificEventRow {
                name: def.name.clone(),
                label: display_name(&def.name),
                options,
                selected,
                invalid_option,
            }
        })
        .collect();
    let seeded = changed.then(|| json!({ "type": param.kind, "params": params }));
    (rows, seeded)
}

/// Value after the user edits one field; the caller re-runs `build_rows`
/// through the store so dependent options snap.
pub fn with_field(param: &ActualParameter, name: &str, value: &str) -> Value {
    let mut params = stored_params(param);
    params.insert(name.to_string(), Value::String(value.to_string()));
    json!({ "type": param.kind, "params": params })
}

#[component]
pub fn SpecificEvent(
    param: ActualParameter,
    rows: Vec<SpecificEventRow>,
    disabled: bool,
    on_change: EventHandler<Value>,
) -> Element {
    rsx! {
        div {
            class: if param.required { "specific-event required" } else { "specific-event" },
            aria_label: "event-type-label",
            for row in rows.iter().filter(|r| !r.options.is_empty()) {
                div { key: "{row.name}", class: "specific-event__row",
                    SimpleDropdown {
                        label: row.label.clone(),
                        options: row.options.clone(),
                        selected: row.selected.clone(),
                        invalid_option: row.invalid_option.clone(),
                        disabled,
                        automation_id: Some(format!("dropdown-{}", row.name)),
                        on_change: {
                            let name = row.name.clone();
                            let param = param.clone();
                            move |v: String| on_change.call(with_field(&param, &name, &v))
                        },
                    }
                }
            }
        }
    }
}
