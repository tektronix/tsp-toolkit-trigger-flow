//! Port of `blockParameterHelper.ts`: parameter type → control mapping,
//! option resolution against the live hardware list, and value normalisation.

use indexmap::IndexMap;
use serde_json::Value;

use super::wire::{value_to_string, Module, Parameter, Slot, SlotChannelList};

pub const BLOCK_REFERENCE_PARAM_TYPE: &str = "BlockReference";
pub const BLOCK_REFERENCE_UNKNOWN_VALUE: &str = "unknown";
pub const LOOP_COUNTER_BLOCK_TYPE: &str = "< loop counter";

pub const LINK_PARAM_NAMES: [&str; 3] = [
    "branch_to_block_name",
    "reference_block_name",
    "reset_branch_count_block_name",
];

pub const BLOCK_CATEGORIES: [(&str, &[&str]); 4] = [
    (
        "actions",
        &[
            "config list next",
            "config list prev",
            "config list recall",
            "measure",
            "measure overlapped",
            "no operation",
            "reset branch counter",
            "source action bias",
            "source action skip",
            "source action step",
            "source action set",
            "pulse action step",
            "pulse action set",
            "source output",
        ],
    ),
    (
        "branches",
        &[
            "always",
            "once excluded",
            "once",
            "< loop counter",
            "on event",
        ],
    ),
    ("notify", &["log event", "notify"]),
    ("timing", &["constant delay", "wait on event"]),
];

const HIDDEN_PARAMETER_NAMES: [&str; 2] = ["trigger_model_name", "slot_index"];

pub fn is_block_reference_type(kind: &str) -> bool {
    kind == BLOCK_REFERENCE_PARAM_TYPE
}

pub fn is_link_param_name(name: &str) -> bool {
    LINK_PARAM_NAMES.contains(&name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlType {
    Number,
    Select,
    Radio,
    Text,
    Toggle,
    Multiline,
    Custom,
    SpecificEvent,
    ChannelList,
    ChannelItem,
    SourceOutputState,
    BlockReference,
    Unknown,
}

fn mapped_control(kind: &str) -> Option<ControlType> {
    Some(match kind {
        "String" => ControlType::Text,
        "Number" | "DelayTime" => ControlType::Number,
        "SlotIndex" | "ChannelIndex" | "DelayList" | "EventID" | "LogEventType" => {
            ControlType::Select
        }
        "ChannelList" => ControlType::ChannelList,
        "ChannelItem" => ControlType::ChannelItem,
        "ClearType" | "LogicType" | "TriggerEventType" => ControlType::Radio,
        "SourceState" => ControlType::Toggle,
        "SourceOutputState" => ControlType::SourceOutputState,
        "EventItem" | "EventList" => ControlType::Custom,
        "MultiString" => ControlType::Multiline,
        "BlockReference" => ControlType::BlockReference,
        _ => return None,
    })
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

pub fn resolve_control_type(name: &str, kind: &str, has_options: bool) -> ControlType {
    if kind.starts_with("event_") {
        return ControlType::SpecificEvent;
    }
    let mapped = mapped_control(kind);
    let is_index_like = contains_ci(name, "index")
        || contains_ci(name, "number")
        || kind.contains("Index")
        || kind.contains("Number");

    match mapped {
        Some(ControlType::Text) => ControlType::Text,
        Some(ControlType::Custom) => ControlType::Custom,
        Some(ControlType::Number) => ControlType::Number,
        Some(ControlType::Radio) => {
            if has_options {
                ControlType::Radio
            } else {
                ControlType::Text
            }
        }
        Some(ControlType::Multiline) => ControlType::Multiline,
        Some(ControlType::ChannelList) => ControlType::ChannelList,
        Some(ControlType::ChannelItem) => ControlType::ChannelItem,
        Some(ControlType::SourceOutputState) => ControlType::SourceOutputState,
        Some(ControlType::BlockReference) => ControlType::BlockReference,
        Some(ControlType::Select) if has_options || is_index_like => ControlType::Select,
        _ => {
            if has_options || is_index_like {
                ControlType::Select
            } else {
                ControlType::Unknown
            }
        }
    }
}

pub fn find_block_category(kind: &str) -> Option<&'static str> {
    let normalized = kind.trim().to_lowercase();
    BLOCK_CATEGORIES
        .iter()
        .find(|(_, values)| values.contains(&normalized.as_str()))
        .map(|(cat, _)| *cat)
}

pub fn should_show_parameter(name: &str) -> bool {
    !HIDDEN_PARAMETER_NAMES.contains(&name)
}

pub fn display_name(param_name: &str) -> String {
    match param_name {
        "trigger_block_name" => return "Block Name".into(),
        "event_id" => return "Event ID".into(),
        _ => {}
    }
    param_name
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn constraint_key_for_module(module: Option<Module>) -> Option<&'static str> {
    let m = module?.as_str().to_uppercase();
    if m.contains("SMU") {
        Some("SMU")
    } else if m.contains("PSU") {
        Some("PSU")
    } else {
        None
    }
}

/// Context used while resolving a parameter's options.
pub struct OptionContext<'a> {
    pub values: &'a IndexMap<String, Value>,
    pub slot_channel_list: Option<&'a SlotChannelList>,
    pub model_node_id: &'a str,
}

fn slots_for<'a>(list: Option<&'a SlotChannelList>, node_id: &str) -> &'a [Slot] {
    list.map(|l| l.slots_for_node(node_id)).unwrap_or(&[])
}

fn parse_slot_id(value: Option<&Value>) -> Option<u32> {
    let v = value?;
    match v {
        Value::Number(n) => n.as_u64().map(|x| x as u32),
        Value::String(s) => s.trim().parse::<f64>().ok().map(|f| f as u32),
        _ => None,
    }
}

fn constraint_key_for_slot(ctx: &OptionContext<'_>) -> Option<&'static str> {
    let slot_id = parse_slot_id(ctx.values.get("slot_index"))?;
    let slot = slots_for(ctx.slot_channel_list, ctx.model_node_id)
        .iter()
        .find(|s| s.slot_id == slot_id)?;
    constraint_key_for_module(Some(slot.module))
}

fn constrained_options(param: &Parameter, ctx: &OptionContext<'_>) -> Vec<String> {
    let Some(constraints) = &param.constraints else {
        return vec![];
    };
    let Some(key) = constraint_key_for_slot(ctx) else {
        return vec![];
    };
    constraints
        .get(key)
        .and_then(|c| c.options.as_ref())
        .filter(|o| !o.is_empty())
        .map(|o| o.iter().map(|x| x.value.clone()).collect())
        .unwrap_or_default()
}

pub fn slot_index_options(list: Option<&SlotChannelList>, node_id: &str) -> Vec<String> {
    slots_for(list, node_id)
        .iter()
        .filter(|s| !s.module.is_empty())
        .map(|s| s.slot_id.to_string())
        .collect()
}

fn channel_index_options(
    list: Option<&SlotChannelList>,
    node_id: &str,
    selected_slot: Option<&Value>,
) -> Vec<String> {
    let mut slots: Vec<&Slot> = slots_for(list, node_id).iter().collect();
    if selected_slot.is_some() {
        let wanted = parse_slot_id(selected_slot);
        slots.retain(|s| Some(s.slot_id) == wanted);
    }
    let mut values: Vec<u32> = slots
        .iter()
        .flat_map(|s| s.channels.iter().map(|c| c.channel_index))
        .collect();
    values.sort_unstable();
    values.dedup();
    if values.is_empty() {
        return vec!["1".into(), "2".into()];
    }
    values.iter().map(ToString::to_string).collect()
}

pub fn reconcile_slot_index_options(stored: &str, valid: &[String]) -> Vec<String> {
    if !stored.is_empty() && !valid.iter().any(|v| v == stored) {
        let mut out = vec![stored.to_string()];
        out.extend(valid.iter().cloned());
        return out;
    }
    valid.to_vec()
}

pub fn resolve_parameter_options(param: &Parameter, ctx: &OptionContext<'_>) -> Vec<String> {
    if param.has_static_options() {
        return param.option_values();
    }
    let constrained = constrained_options(param, ctx);
    if !constrained.is_empty() {
        return constrained;
    }
    if param.constraints.is_some() {
        return vec![];
    }
    if param.name == "slot_index" {
        let valid = slot_index_options(ctx.slot_channel_list, ctx.model_node_id);
        let current = ctx
            .values
            .get("slot_index")
            .map(value_to_string)
            .unwrap_or_default();
        return reconcile_slot_index_options(&current, &valid);
    }
    if param.name == "channel_index" {
        return channel_index_options(
            ctx.slot_channel_list,
            ctx.model_node_id,
            ctx.values.get("slot_index"),
        );
    }
    (1..=16).map(|i| i.to_string()).collect()
}

/// Fill in missing values and snap invalid ones to the first valid option.
pub fn normalize_parameter_values(
    params: &[Parameter],
    values: &IndexMap<String, Value>,
    slot_channel_list: Option<&SlotChannelList>,
    model_node_id: &str,
    model_slot_index: u32,
) -> IndexMap<String, Value> {
    let mut normalized = values.clone();
    for param in params {
        let options = {
            let ctx = OptionContext {
                values: &normalized,
                slot_channel_list,
                model_node_id,
            };
            resolve_parameter_options(param, &ctx)
        };
        if options.is_empty() {
            continue;
        }
        let current = normalized.get(&param.name).cloned();
        let is_missing = current.as_ref().is_none_or(Value::is_null);
        let is_invalid = !is_missing
            && !options
                .iter()
                .any(|o| Some(o.as_str()) == current.as_ref().map(value_to_string).as_deref());

        if is_missing {
            let slot_str = model_slot_index.to_string();
            if param.name == "slot_index" && options.contains(&slot_str) {
                normalized.insert(param.name.clone(), Value::String(slot_str));
            } else {
                normalized.insert(param.name.clone(), Value::String(options[0].clone()));
            }
        } else if is_invalid {
            if param.constraints.is_some() {
                continue;
            }
            normalized.insert(param.name.clone(), Value::String(options[0].clone()));
        }
    }
    normalized
}

pub fn module_constrained_options(param: &Parameter, module: Option<Module>) -> Vec<String> {
    if param.has_static_options() {
        return param.option_values();
    }
    let Some(key) = constraint_key_for_module(module) else {
        return vec![];
    };
    param
        .constraints
        .as_ref()
        .and_then(|c| c.get(key))
        .and_then(|c| c.options.as_ref())
        .map(|o| o.iter().map(|x| x.value.clone()).collect())
        .unwrap_or_default()
}
