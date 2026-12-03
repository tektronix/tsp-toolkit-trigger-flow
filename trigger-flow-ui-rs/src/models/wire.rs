//! Serde mirrors of the JSON exchanged with the `kic-trigger-flow` backend and
//! the catalog it serves. These are intentionally redefined here (rather than
//! depending on `trigger-flow-manager`) so the wasm build stays lean.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IpcData {
    pub request_type: String,
    #[serde(default)]
    pub additional_info: String,
    #[serde(default)]
    pub json_value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_camel_case_types)]
pub enum Module {
    MPSU50_2ST,
    MSMU60_2,
    MSMU200_2,
    Empty,
}

impl Module {
    pub fn is_empty(self) -> bool {
        self == Module::Empty
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Module::MPSU50_2ST => "MPSU50_2ST",
            Module::MSMU60_2 => "MSMU60_2",
            Module::MSMU200_2 => "MSMU200_2",
            Module::Empty => "Empty",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    #[serde(rename = "channelIndex")]
    pub channel_index: u32,
    #[serde(rename = "inUse", default)]
    pub in_use: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    #[serde(rename = "slotId")]
    pub slot_id: u32,
    pub module: Module,
    #[serde(default)]
    pub channels: Vec<Channel>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    #[serde(rename = "nodeId")]
    pub node_id: String,
    #[serde(default)]
    pub mainframe: String,
    #[serde(default)]
    pub slots: Option<Vec<Slot>>,
}

pub const LOCALNODE: &str = "localnode";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SlotChannelList {
    #[serde(default)]
    pub localnode: String,
    #[serde(default)]
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub nodes: Vec<Node>,
}

impl SlotChannelList {
    pub fn slots_for_node(&self, node_id: &str) -> &[Slot] {
        if node_id == LOCALNODE {
            return &self.slots;
        }
        self.nodes
            .iter()
            .find(|n| n.node_id == node_id)
            .and_then(|n| n.slots.as_deref())
            .unwrap_or(&[])
    }

    pub fn find_slot(&self, slot_id: u32, node_id: &str) -> Option<&Slot> {
        self.slots_for_node(node_id)
            .iter()
            .find(|s| s.slot_id == slot_id)
    }

    /// Every slot on the local node and every TSP-Link node, in order.
    pub fn all_slots(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter().chain(
            self.nodes
                .iter()
                .flat_map(|n| n.slots.as_deref().unwrap_or(&[]).iter()),
        )
    }

    pub fn has_valid_hardware(&self) -> bool {
        self.all_slots().any(|s| !s.module.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamOption {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParamConstraint {
    #[serde(default)]
    pub options: Option<Vec<ParamOption>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParamRange {
    #[serde(default)]
    pub min: Option<Value>,
    #[serde(default)]
    pub max: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    pub name: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: Option<Vec<ParamOption>>,
    #[serde(default)]
    pub constraints: Option<IndexMap<String, ParamConstraint>>,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub range: Option<ParamRange>,
}

impl Parameter {
    pub fn has_static_options(&self) -> bool {
        self.options.as_ref().is_some_and(|o| !o.is_empty())
    }

    pub fn has_constraint_options(&self) -> bool {
        self.constraints.as_ref().is_some_and(|c| {
            c.values()
                .any(|v| v.options.as_ref().is_some_and(|o| !o.is_empty()))
        })
    }

    pub fn option_values(&self) -> Vec<String> {
        self.options
            .as_ref()
            .map(|o| o.iter().map(|x| x.value.clone()).collect())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlockDefinition {
    #[serde(default)]
    pub parameters: Vec<Parameter>,
    #[serde(default)]
    pub syntax: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub shape: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EventDefinition {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub parameters: Vec<Parameter>,
    #[serde(default)]
    pub syntax: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateBlock {
    pub block_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub block_parameters: IndexMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateGroup {
    #[serde(default)]
    pub blocks: Vec<TemplateBlock>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Template {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub blocks: Vec<TemplateGroup>,
}

impl Template {
    /// Groups that actually contain blocks; each one maps to a trigger model.
    pub fn groups(&self) -> Vec<&TemplateGroup> {
        self.blocks
            .iter()
            .filter(|g| !g.blocks.is_empty())
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CustomTypeField {
    pub name: String,
    #[serde(default)]
    pub range: Option<ParamRange>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CustomType {
    #[serde(default)]
    pub item: Option<Value>,
    #[serde(default)]
    pub fields: Option<Vec<CustomTypeField>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub blocks: IndexMap<String, BlockDefinition>,
    #[serde(default)]
    pub trigger_events: IndexMap<String, EventDefinition>,
    #[serde(default)]
    pub templates: IndexMap<String, Template>,
    #[serde(default)]
    pub custom_types: IndexMap<String, CustomType>,
}

impl Catalog {
    /// Case/whitespace-insensitive block lookup, matching the Angular service.
    pub fn find_block(&self, label: &str) -> Option<&BlockDefinition> {
        let wanted = normalize_label(label);
        self.blocks
            .iter()
            .find(|(k, _)| normalize_label(k) == wanted)
            .map(|(_, v)| v)
    }

    pub fn max_delay_count(&self) -> u64 {
        const FALLBACK: u64 = 10_000;
        self.custom_types
            .get("DelayListConfig")
            .and_then(|t| t.fields.as_ref())
            .and_then(|fields| fields.iter().find(|f| f.name == "delay_count"))
            .and_then(|f| f.range.as_ref())
            .and_then(|r| r.max.as_ref())
            .and_then(Value::as_u64)
            .unwrap_or(FALLBACK)
    }
}

pub fn normalize_label(label: &str) -> String {
    label
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub type ModelErrorEntry = (String, String);
pub type BlockErrorEntry = (bool, String);

pub const MODEL_ERROR_SYSTEM_CONFIG: &str = "system_config";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlockPosition {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TriggerModelBlock {
    pub block_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub block_parameters: IndexMap<String, Value>,
    #[serde(default)]
    pub incoming: Option<String>,
    #[serde(default)]
    pub outgoing: Option<String>,
    #[serde(default)]
    pub block_position: BlockPosition,
    #[serde(default)]
    pub block_error: Option<Vec<BlockErrorEntry>>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TriggerModel {
    pub trigger_model_name: String,
    pub slot_index: u32,
    #[serde(default)]
    pub node_id: String,
    #[serde(default)]
    pub blocks: Vec<TriggerModelBlock>,
    #[serde(default)]
    pub slot_module: Option<Module>,
    #[serde(default)]
    pub model_error: Vec<ModelErrorEntry>,
}

pub fn has_system_config_error(errors: &[ModelErrorEntry]) -> bool {
    errors
        .iter()
        .any(|(kind, _)| kind == MODEL_ERROR_SYSTEM_CONFIG)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StateType {
    Recall,
    Systems,
    Evaluate,
    Init,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TriggerFlowStatePayload {
    #[serde(default)]
    pub catalog: Option<Catalog>,
    pub slot_channel_list: SlotChannelList,
    pub models: IndexMap<String, TriggerModel>,
    #[serde(default)]
    pub state_type: Option<StateType>,
}

/// Outgoing `evaluate_request` body.
#[derive(Clone, Debug, Serialize)]
pub struct TriggerFlowStateRequest {
    pub models: IndexMap<String, TriggerModel>,
    pub slot_channel_list: SlotChannelList,
    pub state_type: StateType,
}

/// Stringify a JSON scalar the way JS template interpolation would.
pub fn value_to_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}
