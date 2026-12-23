//! Port of `ModelResourceAllocationService` + `SlotBindingHelperService`:
//! which channels/slots a model may still claim given the other models.

use std::collections::HashSet;

use serde_json::Value;

use super::AppState;
use crate::models::wire::{value_to_string, Module};

/// Every slot is built with exactly these channels, regardless of module.
const CHANNEL_INDICES: [u32; 2] = [1, 2];
const MAX_MODELS_PER_SLOT: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelOption {
    pub label: String,
    pub value: String,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotOption {
    pub slot_index: u32,
    pub node_id: String,
    pub module: Module,
    /// `localnode.slot[1]`
    pub label: String,
    /// `localnode.slot[1] (MSMU60_2)`
    pub display_label: String,
}

impl SlotOption {
    pub fn key(&self) -> String {
        format!("{}|{}", self.node_id, self.slot_index)
    }

    pub fn parse_key(key: &str) -> Option<(String, u32)> {
        let (node, slot) = key.rsplit_once('|')?;
        Some((node.to_string(), slot.parse().ok()?))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChannelUsage {
    pub in_use: usize,
    pub total: usize,
}

fn channel_values(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().map(value_to_string).collect(),
        Value::Null => vec![],
        other => {
            let s = value_to_string(other);
            if s.is_empty() {
                vec![]
            } else {
                vec![s]
            }
        }
    }
}

impl AppState {
    /// Channel indices of the slot a block's model is bound to; falls back to
    /// the fixed `[1, 2]` when hardware is missing.
    fn slot_channel_indices(&self, slot_index: u32, node_id: &str) -> Vec<u32> {
        let from_hw: Vec<u32> = self
            .slot_channel_list
            .as_ref()
            .and_then(|l| l.find_slot(slot_index, node_id))
            .map(|s| s.channels.iter().map(|c| c.channel_index).collect())
            .unwrap_or_default();
        if from_hw.is_empty() {
            CHANNEL_INDICES.to_vec()
        } else {
            from_hw
        }
    }

    /// Channels claimed by every *other* model sharing the same slot+node
    /// (models with a system_config error are ignored: their slot is gone).
    fn channels_used_by_other_models(
        &self,
        model_name: &str,
        slot_index: u32,
        node_id: &str,
    ) -> HashSet<String> {
        let mut used = HashSet::new();
        for (name, model) in &self.models {
            if name == model_name
                || model.slot_index != slot_index
                || model.node_id != node_id
                || model.has_system_config_error()
            {
                continue;
            }
            for block in &model.blocks {
                for param in &block.parameters {
                    if param.name == "channel_list" || param.name == "channel_index" {
                        used.extend(channel_values(&param.value));
                    }
                }
            }
        }
        used
    }

    /// Options for a `channel_list` / `channel_index` control on `block_id`.
    pub fn channel_options_for_block(&self, block_id: &str) -> Vec<ChannelOption> {
        let Some((model_name, model)) = self
            .models
            .iter()
            .find(|(_, m)| m.blocks.iter().any(|b| b.block_id == block_id))
        else {
            return vec![];
        };
        let used = self.channels_used_by_other_models(model_name, model.slot_index, &model.node_id);
        self.slot_channel_indices(model.slot_index, &model.node_id)
            .into_iter()
            .map(|idx| {
                let value = idx.to_string();
                ChannelOption {
                    label: format!("Channel {idx}"),
                    disabled: used.contains(&value),
                    value,
                }
            })
            .collect()
    }

    fn models_bound_to(&self, slot_index: u32, node_id: &str, exclude: Option<&str>) -> usize {
        self.models
            .iter()
            .filter(|(name, m)| {
                Some(name.as_str()) != exclude && m.slot_index == slot_index && m.node_id == node_id
            })
            .count()
    }

    /// Can another model be bound to this slot? Capacity is capped at two
    /// models and at least one channel must still be unclaimed.
    pub fn can_create_model_on_slot(
        &self,
        node_id: &str,
        slot_index: u32,
        exclude: Option<&str>,
    ) -> bool {
        let Some(slot) = self
            .slot_channel_list
            .as_ref()
            .and_then(|l| l.find_slot(slot_index, node_id))
        else {
            return false;
        };
        if self.models_bound_to(slot_index, node_id, exclude) >= MAX_MODELS_PER_SLOT {
            return false;
        }
        let used = self.channels_used_by_other_models(exclude.unwrap_or(""), slot_index, node_id);
        used.len() < slot.channels.len()
    }

    /// Hardware slots with a non-Empty module and spare model capacity.
    /// `exclude` names a model whose own binding should not count against it.
    pub fn valid_slot_options(&self, exclude: Option<&str>) -> Vec<SlotOption> {
        let Some(list) = &self.slot_channel_list else {
            return vec![];
        };
        let mut out = Vec::new();
        let mut push = |node_id: &str, slot: &crate::models::wire::Slot| {
            if slot.module.is_empty() {
                return;
            }
            if !self.can_create_model_on_slot(node_id, slot.slot_id, exclude) {
                return;
            }
            let label = format!("{node_id}.slot[{}]", slot.slot_id);
            out.push(SlotOption {
                slot_index: slot.slot_id,
                node_id: node_id.to_string(),
                module: slot.module,
                display_label: format!("{label} ({})", slot.module.as_str()),
                label,
            });
        };
        for slot in &list.slots {
            push(self.localnode(), slot);
        }
        for node in &list.nodes {
            for slot in node.slots.as_deref().unwrap_or(&[]) {
                push(&node.node_id, slot);
            }
        }
        out
    }

    /// `in_use / total` as reported by the backend across every non-Empty slot.
    pub fn channel_usage(&self) -> ChannelUsage {
        let Some(list) = &self.slot_channel_list else {
            return ChannelUsage::default();
        };
        let mut usage = ChannelUsage::default();
        for slot in list.all_slots().filter(|s| !s.module.is_empty()) {
            usage.total += slot.channels.len();
            usage.in_use += slot.channels.iter().filter(|c| c.in_use).count();
        }
        usage
    }

    /// True when the owning model has a blocking `system_config` error.
    pub fn model_is_stale(&self, model_name: &str) -> bool {
        self.models
            .get(model_name)
            .is_some_and(|m| m.has_system_config_error())
    }

    /// Banner text for a stale model: the blocking message, else the first.
    pub fn model_stale_tooltip(&self, model_name: &str) -> String {
        let Some(model) = self.models.get(model_name) else {
            return String::new();
        };
        model
            .model_error
            .iter()
            .find(|(kind, _)| kind == crate::models::wire::MODEL_ERROR_SYSTEM_CONFIG)
            .or_else(|| model.model_error.first())
            .map(|(_, msg)| msg.clone())
            .unwrap_or_default()
    }
}
