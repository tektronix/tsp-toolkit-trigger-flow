//! Port of `TemplateInstantiationService`: expand a catalog template into
//! real blocks across one or more models.

use std::collections::HashMap;

use indexmap::IndexMap;
use serde_json::Value;

use super::AppState;
use crate::models::block::{ActualParameter, CanvasBlock};
use crate::models::param_helper::{is_link_param_name, normalize_parameter_values};
use crate::models::wire::{normalize_label, BlockPosition};
use crate::services::status::{self, StatusType};

/// Template problems are surfaced to the user, not just the console.
fn warn(message: String) {
    web_sys::console::warn_1(&message.clone().into());
    status::show(StatusType::Warning, message);
}

const VERTICAL_GAP: f64 = 120.0;

/// Where a template drop should land.
pub struct TemplateDrop {
    pub template_key: String,
    pub position: BlockPosition,
    /// Model whose section received the drop.
    pub starting_model: String,
    /// Insertion index into the starting model's block stack (None = append).
    pub insertion_index: Option<usize>,
    /// Model name per template group; required when the template has more
    /// than one group.
    pub group_selections: Vec<String>,
}

impl AppState {
    /// Returns the ids of the created blocks (first one is auto-selected).
    pub fn instantiate_template(&mut self, drop: &TemplateDrop) -> Vec<String> {
        let Some(template) = self
            .catalog
            .as_ref()
            .and_then(|c| c.templates.get(&drop.template_key))
            .cloned()
        else {
            warn(format!(
                "Template \"{}\" not found in catalog",
                drop.template_key
            ));
            return vec![];
        };
        let groups = template.groups();
        if groups.is_empty() {
            warn(format!(
                "Template \"{}\" has no block groups",
                drop.template_key
            ));
            return vec![];
        }

        let targets: Vec<String> = if groups.len() > 1 {
            if drop.group_selections.len() != groups.len() {
                warn(format!(
                    "Template \"{}\" is missing model selections",
                    drop.template_key
                ));
                return vec![];
            }
            if drop
                .group_selections
                .iter()
                .any(|m| !self.models.contains_key(m))
            {
                warn(format!(
                    "Template \"{}\" has an invalid model selection",
                    drop.template_key
                ));
                return vec![];
            }
            drop.group_selections.clone()
        } else {
            vec![drop.starting_model.clone()]
        };

        let mut created = Vec::new();
        for (group_index, group) in groups.iter().enumerate() {
            let model_name = &targets[group_index];
            if !self.models.contains_key(model_name) {
                continue;
            }

            // Names are reserved up front so link parameters can be remapped
            // from template ids to the final `trigger_block_name`s.
            let mut name_map: HashMap<String, String> = HashMap::new();
            for tmpl in &group.blocks {
                let base = tmpl
                    .block_parameters
                    .get("trigger_block_name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&tmpl.block_id);
                let unique = self.unique_block_name(base);
                name_map.insert(tmpl.block_id.clone(), unique);
            }

            let mut new_blocks = Vec::new();
            for (index, tmpl) in group.blocks.iter().enumerate() {
                let label = tmpl.kind.trim().to_lowercase();
                let Some(definition) = self
                    .catalog
                    .as_ref()
                    .and_then(|c| c.find_block(&label))
                    .cloned()
                else {
                    warn(format!("Block \"{label}\" not found in catalog"));
                    continue;
                };

                let mut resolved: IndexMap<String, Value> = tmpl.block_parameters.clone();
                for (name, value) in resolved.iter_mut() {
                    if is_link_param_name(name) {
                        if let Some(mapped) = value.as_str().and_then(|v| name_map.get(v)) {
                            *value = Value::String(mapped.clone());
                        }
                    }
                }

                let final_name = name_map
                    .get(&tmpl.block_id)
                    .cloned()
                    .unwrap_or_else(|| tmpl.block_id.clone());
                let parameters = definition
                    .parameters
                    .iter()
                    .map(|p| {
                        let mut actual = ActualParameter::from_definition(p);
                        if p.name == "trigger_block_name" {
                            actual.value = Value::String(final_name.clone());
                        } else if let Some(v) = resolved.get(&p.name) {
                            if !v.is_null() {
                                actual.value = v.clone();
                            }
                        }
                        actual
                    })
                    .collect();

                let block_id = self.next_node_id();
                new_blocks.push(CanvasBlock {
                    block_id,
                    kind: normalize_label(&label),
                    definition,
                    position: BlockPosition {
                        x: drop.position.x,
                        y: drop.position.y + index as f64 * VERTICAL_GAP,
                    },
                    incoming: None,
                    outgoing: None,
                    block_error: None,
                    parameters,
                    notes: String::new(),
                });
            }

            let ids: Vec<String> = new_blocks.iter().map(|b| b.block_id.clone()).collect();
            if let Some(model) = self.models.get_mut(model_name) {
                let at = if group_index == 0 && *model_name == drop.starting_model {
                    drop.insertion_index
                        .unwrap_or(model.blocks.len())
                        .min(model.blocks.len())
                } else {
                    model.blocks.len()
                };
                let tail = model.blocks.split_off(at);
                model.blocks.extend(new_blocks);
                model.blocks.extend(tail);
            }

            for id in &ids {
                self.initialize_event_parameter_defaults(id, model_name);
            }
            created.extend(ids);
        }

        self.restore_connections();
        if let Some(first) = created.first() {
            self.select_block(first);
        }
        self.sync();
        created
    }

    /// Give event parameters that the template left empty a concrete
    /// `{type, params}` value so the parameter panel has something to edit.
    fn initialize_event_parameter_defaults(&mut self, block_id: &str, model_name: &str) {
        let Some(model) = self.models.get(model_name) else {
            return;
        };
        let (slot_index, node_id) = (model.slot_index, model.node_id.clone());
        let trigger_events = self
            .catalog
            .as_ref()
            .map(|c| c.trigger_events.clone())
            .unwrap_or_default();
        let slot_channel_list = self.slot_channel_list.clone();

        let Some(block) = self.block(block_id) else {
            return;
        };
        let mut updates = Vec::new();
        for param in &block.parameters {
            let is_list = param.kind == "EventList";
            let is_item = param.kind == "EventItem";
            let is_concrete = param.kind.starts_with("event_");
            if !is_list && !is_item && !is_concrete {
                continue;
            }
            let has_value = if is_list {
                param.value.as_array().is_some_and(|a| !a.is_empty())
            } else {
                param
                    .value
                    .as_object()
                    .is_some_and(|o| o.contains_key("type"))
            };
            if has_value {
                continue;
            }
            let event_type = if is_concrete {
                param.kind.clone()
            } else {
                trigger_events
                    .keys()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "event_notify_n".to_string())
            };
            let params_for_type = trigger_events
                .get(&event_type)
                .map(|d| d.parameters.clone())
                .unwrap_or_default();
            let mut raw = IndexMap::new();
            if params_for_type.iter().any(|p| p.name == "slot_index") {
                raw.insert("slot_index".to_string(), Value::from(slot_index));
            }
            let normalized = normalize_parameter_values(
                &params_for_type,
                &raw,
                slot_channel_list.as_ref(),
                &node_id,
                slot_index,
            );
            let item = serde_json::json!({ "type": event_type, "params": normalized });
            let value = if is_list {
                Value::Array(vec![item])
            } else {
                item
            };
            updates.push((param.name.clone(), value));
        }

        if let Some(block) = self.block_mut(block_id) {
            for (name, value) in updates {
                if let Some(p) = block.param_mut(&name) {
                    p.value = value;
                }
            }
        }
    }
}
