//! In-memory editor state for a block on the canvas (the Angular `CanvasBlock`
//! + `ActualParameter`).

use indexmap::IndexMap;
use serde_json::Value;

use super::param_helper::{is_block_reference_type, BLOCK_REFERENCE_UNKNOWN_VALUE};
use super::wire::{
    BlockDefinition, BlockErrorEntry, BlockPosition, ParamConstraint, ParamOption, ParamRange,
    Parameter,
};

#[derive(Clone, Debug, PartialEq)]
pub struct ActualParameter {
    pub name: String,
    pub kind: String,
    pub label: Option<String>,
    pub options: Option<Vec<ParamOption>>,
    pub constraints: Option<IndexMap<String, ParamConstraint>>,
    pub default: Option<Value>,
    pub range: Option<ParamRange>,
    pub required: bool,
    /// User-edited or default-initialised value. `Null` means "unset".
    pub value: Value,
}

impl ActualParameter {
    pub fn from_definition(p: &Parameter) -> Self {
        let value = match p.kind.as_str() {
            "EventList" | "ChannelList" => Value::Array(vec![]),
            "EventItem" => Value::Null,
            "BlockReference" => p
                .default
                .clone()
                .unwrap_or_else(|| Value::String(BLOCK_REFERENCE_UNKNOWN_VALUE.into())),
            _ => p.default.clone().unwrap_or(Value::Null),
        };
        Self {
            name: p.name.clone(),
            kind: p.kind.clone(),
            label: p.label.clone(),
            options: p.options.clone(),
            constraints: p.constraints.clone(),
            default: p.default.clone(),
            range: p.range.clone(),
            required: p.required,
            value,
        }
    }

    pub fn has_selectable_options(&self) -> bool {
        self.options.as_ref().is_some_and(|o| !o.is_empty())
    }

    pub fn option_values(&self) -> Vec<String> {
        self.options
            .as_ref()
            .map(|o| o.iter().map(|x| x.value.clone()).collect())
            .unwrap_or_default()
    }

    pub fn is_block_reference(&self) -> bool {
        is_block_reference_type(&self.kind)
    }

    pub fn value_string(&self) -> String {
        super::wire::value_to_string(&self.value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CanvasBlock {
    pub block_id: String,
    pub kind: String,
    pub definition: BlockDefinition,
    pub position: BlockPosition,
    pub incoming: Option<String>,
    pub outgoing: Option<String>,
    pub block_error: Option<Vec<BlockErrorEntry>>,
    pub parameters: Vec<ActualParameter>,
    pub notes: String,
}

impl CanvasBlock {
    pub fn param(&self, name: &str) -> Option<&ActualParameter> {
        self.parameters.iter().find(|p| p.name == name)
    }

    pub fn param_mut(&mut self, name: &str) -> Option<&mut ActualParameter> {
        self.parameters.iter_mut().find(|p| p.name == name)
    }

    pub fn trigger_block_name(&self) -> Option<String> {
        self.param("trigger_block_name")
            .filter(|p| !p.value.is_null())
            .map(ActualParameter::value_string)
    }

    pub fn display_name(&self) -> String {
        self.trigger_block_name()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| self.block_id.clone())
    }

    /// Serialised `block_parameters` map: raw values, `null` for cleared.
    pub fn parameter_map(&self) -> IndexMap<String, Value> {
        self.parameters
            .iter()
            .map(|p| (p.name.clone(), p.value.clone()))
            .collect()
    }
}
