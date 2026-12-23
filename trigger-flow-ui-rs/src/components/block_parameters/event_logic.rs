//! Pure helpers for `EventItem` / `EventList` parameter values. An event is
//! stored as `{ "type": "event_xxx", "params": { ... } }`; lists hold up to
//! four of them.

use indexmap::IndexMap;
use serde_json::{json, Value};

use crate::models::block::ActualParameter;
use crate::models::param_helper::{
    module_constrained_options, normalize_parameter_values, resolve_control_type,
    resolve_parameter_options, ControlType, OptionContext,
};
use crate::models::wire::{value_to_string, Catalog, Module, Parameter, Slot, SlotChannelList};

pub const MAX_EVENTS: usize = 4;
pub const EVENT_TYPE_PLACEHOLDER: &str = "Select";
pub const PARAM_PLACEHOLDER: &str = "-";

const EVENT_TYPE_ORDER: [&str; 6] = [
    "event_digio",
    "event_notify_n",
    "event_generator",
    "event_timer",
    "event_tsplink",
    "event_at_limit",
];

fn fallback_param(name: &str, label: &str) -> Parameter {
    Parameter {
        name: name.into(),
        label: Some(label.into()),
        kind: "Number".into(),
        required: false,
        options: None,
        constraints: None,
        default: None,
        range: None,
    }
}

/// Used until the catalog's `trigger_events` arrive.
fn fallback_params(event_type: &str) -> Vec<Parameter> {
    match event_type {
        "event_digio" => vec![fallback_param("digio_trigger_line", "Trigger Line")],
        "event_notify_n" => vec![
            fallback_param("slot_index", "Slot"),
            fallback_param("notify_event_number", "Event Number"),
        ],
        "event_at_limit" => vec![
            fallback_param("slot_index", "Slot"),
            fallback_param("channel_index", "Channel"),
        ],
        "event_generator" => vec![fallback_param("generator_number", "Generator Number")],
        "event_timer" => vec![fallback_param("trigger_timer_number", "Timer Number")],
        "event_tsplink" => vec![fallback_param("trigger_line", "Trigger Line")],
        _ => vec![],
    }
}

/// Model context an event editor resolves options against.
#[derive(Clone, Debug, PartialEq)]
pub struct EventContext {
    pub catalog: Option<Catalog>,
    pub slot_channel_list: Option<SlotChannelList>,
    pub node_id: String,
    pub slot_index: u32,
}

impl EventContext {
    /// Known event types in stable UI order; unknown ones trail.
    pub fn event_types(&self) -> Vec<String> {
        let available: Vec<String> = match &self.catalog {
            Some(c) if !c.trigger_events.is_empty() => c.trigger_events.keys().cloned().collect(),
            _ => EVENT_TYPE_ORDER.iter().map(|s| s.to_string()).collect(),
        };
        let mut out: Vec<String> = EVENT_TYPE_ORDER
            .iter()
            .filter(|t| available.iter().any(|a| a == *t))
            .map(|t| t.to_string())
            .collect();
        out.extend(
            available
                .into_iter()
                .filter(|a| !EVENT_TYPE_ORDER.contains(&a.as_str())),
        );
        out
    }

    pub fn type_label(&self, event_type: &str) -> String {
        self.catalog
            .as_ref()
            .and_then(|c| c.trigger_events.get(event_type))
            .and_then(|d| d.label.clone())
            .unwrap_or_else(|| event_type.to_string())
    }

    pub fn type_from_label(&self, label: &str) -> String {
        self.event_types()
            .into_iter()
            .find(|t| self.type_label(t) == label)
            .unwrap_or_else(|| label.to_string())
    }

    pub fn params_for_type(&self, event_type: &str) -> Vec<Parameter> {
        self.catalog
            .as_ref()
            .and_then(|c| c.trigger_events.get(event_type))
            .map(|d| d.parameters.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| fallback_params(event_type))
    }

    fn slots_for_node(&self) -> &[Slot] {
        self.slot_channel_list
            .as_ref()
            .map(|l| l.slots_for_node(&self.node_id))
            .unwrap_or(&[])
    }

    fn valid_slot_options(&self) -> Vec<String> {
        self.slots_for_node()
            .iter()
            .filter(|s| !s.module.is_empty())
            .map(|s| s.slot_id.to_string())
            .collect()
    }

    fn module_for_slot(&self, slot: Option<&Value>) -> Option<Module> {
        let id = slot.and_then(|v| value_to_string(v).trim().parse::<f64>().ok())? as u32;
        self.slots_for_node()
            .iter()
            .find(|s| s.slot_id == id)
            .map(|s| s.module)
    }

    pub fn normalize(
        &self,
        event_type: &str,
        params: &IndexMap<String, Value>,
    ) -> IndexMap<String, Value> {
        normalize_parameter_values(
            &self.params_for_type(event_type),
            params,
            self.slot_channel_list.as_ref(),
            &self.node_id,
            self.slot_index,
        )
    }

    /// A fully initialised event payload so scripts never see empty params.
    pub fn create_event(&self, event_type: &str) -> Value {
        let mut raw = IndexMap::new();
        if self
            .params_for_type(event_type)
            .iter()
            .any(|p| p.name == "slot_index")
        {
            raw.insert("slot_index".to_string(), json!(self.slot_index));
        }
        let params = self.normalize(event_type, &raw);
        json!({ "type": event_type, "params": params })
    }

    /// Options plus optional stale marker for one event parameter.
    pub fn options_for(
        &self,
        param: &Parameter,
        values: &IndexMap<String, Value>,
    ) -> (Vec<String>, Option<String>) {
        let valid = if param.name == "slot_index" {
            self.valid_slot_options()
        } else if param.constraints.is_some() {
            module_constrained_options(param, self.module_for_slot(values.get("slot_index")))
        } else {
            resolve_parameter_options(
                param,
                &OptionContext {
                    values,
                    slot_channel_list: self.slot_channel_list.as_ref(),
                    model_node_id: &self.node_id,
                },
            )
        };
        if param.name == "slot_index" || param.constraints.is_some() {
            let stored = values
                .get(&param.name)
                .map(value_to_string)
                .unwrap_or_default();
            if !stored.is_empty() && !valid.contains(&stored) {
                let mut with_stale = vec![stored.clone()];
                with_stale.extend(valid);
                return (with_stale, Some(stored));
            }
        }
        (valid, None)
    }
}

pub fn control_type_for(param: &Parameter) -> ControlType {
    resolve_control_type(
        &param.name,
        &param.kind,
        param.has_static_options() || param.has_constraint_options(),
    )
}

pub fn param_label(param: &Parameter) -> String {
    param.label.clone().unwrap_or_else(|| param.name.clone())
}

pub fn event_type_of(event: &Value) -> Option<&str> {
    event.get("type").and_then(Value::as_str)
}

pub fn event_params(event: &Value) -> IndexMap<String, Value> {
    event
        .get("params")
        .and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default()
}

pub fn param_value_string(event: &Value, name: &str) -> String {
    event
        .get("params")
        .and_then(|p| p.get(name))
        .map(value_to_string)
        .unwrap_or_default()
}

/// Events currently stored on the parameter, as a list regardless of schema.
pub fn selected_events(param: &ActualParameter) -> Vec<Value> {
    match &param.value {
        Value::Array(items) => items.clone(),
        v @ Value::Object(_) if v.get("type").is_some() => vec![v.clone()],
        _ => vec![],
    }
}

pub fn selection_mode_is_single(param: &ActualParameter) -> bool {
    match param.kind.as_str() {
        "EventItem" => true,
        "EventList" => param.name == "event_id",
        _ => false,
    }
}

/// Pack a list back into the parameter's schema (`EventItem` stores one).
pub fn pack_events(param: &ActualParameter, events: Vec<Value>) -> Value {
    if param.kind == "EventItem" {
        events.into_iter().next().unwrap_or(Value::Null)
    } else {
        Value::Array(events)
    }
}

fn with_params(event: &Value, params: IndexMap<String, Value>) -> Value {
    let kind = event_type_of(event).unwrap_or_default();
    json!({ "type": kind, "params": params })
}

/// Angular's `ngOnChanges` reconciliation: coerce schema, enforce min/max,
/// and re-normalise every stored event. Returns the new value if it differs.
pub fn reconcile(param: &ActualParameter, ctx: &EventContext) -> Option<Value> {
    let single = selection_mode_is_single(param);
    let mut events = selected_events(param);
    if single && events.len() > 1 {
        events.truncate(1);
    }
    if !single && events.len() > MAX_EVENTS {
        events.truncate(MAX_EVENTS);
    }
    if single && events.is_empty() {
        if let Some(first) = ctx.event_types().first() {
            events.push(ctx.create_event(first));
        }
    }
    let normalized: Vec<Value> = events
        .iter()
        .filter_map(|e| {
            let kind = event_type_of(e)?;
            Some(with_params(e, ctx.normalize(kind, &event_params(e))))
        })
        .collect();
    let next = pack_events(param, normalized);
    (next != param.value).then_some(next)
}

/// Replace `name` on the event of `event_type` (single mode), auto-selecting
/// that type when it was not selected yet.
pub fn update_single(
    param: &ActualParameter,
    ctx: &EventContext,
    event_type: &str,
    name: &str,
    value: &str,
) -> Value {
    let mut events = selected_events(param);
    if !events.iter().any(|e| event_type_of(e) == Some(event_type)) {
        events = vec![ctx.create_event(event_type)];
    }
    let events = events
        .into_iter()
        .map(|e| {
            if event_type_of(&e) != Some(event_type) {
                return e;
            }
            let mut params = event_params(&e);
            params.insert(name.to_string(), Value::String(value.to_string()));
            with_params(&e, ctx.normalize(event_type, &params))
        })
        .collect();
    pack_events(param, events)
}

pub fn select_single(param: &ActualParameter, ctx: &EventContext, event_type: &str) -> Value {
    let existing = selected_events(param)
        .into_iter()
        .find(|e| event_type_of(e) == Some(event_type));
    pack_events(
        param,
        vec![existing.unwrap_or_else(|| ctx.create_event(event_type))],
    )
}

/// Multi mode: change the event type on row `index` (placeholder removes).
pub fn set_row_type(
    param: &ActualParameter,
    ctx: &EventContext,
    index: usize,
    label: &str,
) -> Value {
    let mut events = selected_events(param);
    if label == EVENT_TYPE_PLACEHOLDER {
        if index < events.len() {
            events.remove(index);
        }
        return Value::Array(events);
    }
    let event = ctx.create_event(&ctx.type_from_label(label));
    if index < events.len() {
        events[index] = event;
    } else if events.len() < MAX_EVENTS {
        events.push(event);
    }
    Value::Array(events)
}

pub fn update_row(
    param: &ActualParameter,
    ctx: &EventContext,
    index: usize,
    name: &str,
    value: &str,
) -> Value {
    let events: Vec<Value> = selected_events(param)
        .into_iter()
        .enumerate()
        .map(|(i, e)| {
            if i != index {
                return e;
            }
            let Some(kind) = event_type_of(&e).map(str::to_string) else {
                return e;
            };
            let mut params = event_params(&e);
            params.insert(name.to_string(), Value::String(value.to_string()));
            with_params(&e, ctx.normalize(&kind, &params))
        })
        .collect();
    Value::Array(events)
}

pub fn placeholder_options() -> Vec<String> {
    vec![PARAM_PLACEHOLDER.to_string()]
}
