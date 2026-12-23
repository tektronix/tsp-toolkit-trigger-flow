//! Model/block mutations (`CanvasBlocksService` add/remove/update paths).

use serde_json::Value;

use super::{AppState, EditorModel};
use crate::models::block::{ActualParameter, CanvasBlock};
use crate::models::param_helper::{
    is_link_param_name, BLOCK_REFERENCE_UNKNOWN_VALUE, LOOP_COUNTER_BLOCK_TYPE,
};
use crate::models::wire::{normalize_label, BlockPosition};

impl AppState {
    /// Create a model if it does not exist yet. Returns the model name.
    pub fn new_model(&mut self, name: &str, slot_index: u32, node_id: &str) -> String {
        if !self.models.contains_key(name) {
            let section_id = self.next_section_id();
            let position_index = self.next_position_index();
            let slot_module = self.snapshot_slot_module(slot_index, node_id);
            self.models.insert(
                name.to_string(),
                EditorModel {
                    section_id,
                    trigger_model_name: name.to_string(),
                    slot_index,
                    node_id: node_id.to_string(),
                    blocks: Vec::new(),
                    slot_module,
                    model_error: Vec::new(),
                    position_index,
                },
            );
        }
        self.sync();
        name.to_string()
    }

    pub fn rebind_model_slot(&mut self, name: &str, slot_index: u32, node_id: &str) {
        let slot_module = self.snapshot_slot_module(slot_index, node_id);
        let Some(model) = self.models.get_mut(name) else {
            web_sys::console::warn_1(&format!("rebindModelSlot: no model named \"{name}\"").into());
            return;
        };
        model.slot_index = slot_index;
        model.node_id = node_id.to_string();
        model.slot_module = slot_module;
        // Channel picks belonged to the previous slot; force a re-pick.
        for block in &mut model.blocks {
            for param in &mut block.parameters {
                match param.name.as_str() {
                    "channel_list" => param.value = Value::Array(vec![]),
                    "channel_index" => param.value = Value::Null,
                    _ => {}
                }
            }
        }
        self.sync();
    }

    /// Add a palette block to `model_name`. `insert_at` is the index in the
    /// model's block stack (None = append). Returns false if the catalog has
    /// no such block.
    pub fn add_block(
        &mut self,
        block_id: &str,
        label: &str,
        position: BlockPosition,
        model_name: &str,
        insert_at: Option<usize>,
    ) -> bool {
        let label = label.trim().to_lowercase();
        if label.is_empty() {
            return false;
        }
        let Some(mut definition) = self
            .catalog
            .as_ref()
            .and_then(|c| c.find_block(&label))
            .cloned()
        else {
            web_sys::console::warn_1(&format!("Block \"{label}\" not found in catalog").into());
            return false;
        };

        let base_name = definition
            .parameters
            .iter()
            .find(|p| p.name == "trigger_block_name")
            .and_then(|p| p.default.as_ref())
            .map(crate::models::wire::value_to_string)
            .unwrap_or_else(|| "No Default".to_string());
        let unique = self.unique_block_name(&base_name);
        if let Some(p) = definition
            .parameters
            .iter_mut()
            .find(|p| p.name == "trigger_block_name")
        {
            p.default = Some(Value::String(unique));
        }

        let (slot_index, node_id) = match self.models.get(model_name) {
            Some(m) => (m.slot_index, m.node_id.clone()),
            None => (1, self.localnode().to_string()),
        };
        if !self.models.contains_key(model_name) {
            self.new_model(model_name, slot_index, &node_id);
        }

        let parameters = definition
            .parameters
            .iter()
            .map(ActualParameter::from_definition)
            .collect();
        let block = CanvasBlock {
            block_id: block_id.to_string(),
            kind: normalize_label(&label),
            definition,
            position,
            incoming: None,
            outgoing: None,
            block_error: None,
            parameters,
            notes: String::new(),
        };

        if let Some(model) = self.models.get_mut(model_name) {
            let at = insert_at
                .unwrap_or(model.blocks.len())
                .min(model.blocks.len());
            model.blocks.insert(at, block);
        }
        self.sync();
        true
    }

    pub fn remove_model(&mut self, name: &str) {
        if let Some(model) = self.models.get(name) {
            let ids: Vec<String> = model.blocks.iter().map(|b| b.block_id.clone()).collect();
            self.connections.retain(|c| {
                !ids.iter()
                    .any(|id| c.target_block_id() == id || c.source_block_id() == id)
            });
            if self
                .selected_block
                .as_ref()
                .is_some_and(|sel| ids.contains(sel))
            {
                self.selected_block = None;
            }
        }
        self.models.shift_remove(name);
        self.sync();
    }

    /// Remove a block, reset references to it within its model and drop its
    /// connections. Caller is responsible for selection handling.
    pub fn remove_block(&mut self, block_id: &str) {
        let Some(model_name) = self.model_name_for_block(block_id).map(str::to_string) else {
            return;
        };
        let model = self.models.get_mut(&model_name).expect("model exists");
        let Some(index) = model.block_index(block_id) else {
            return;
        };
        let removed = model.blocks.remove(index);
        if let Some(removed_name) = removed.trigger_block_name() {
            for block in &mut model.blocks {
                for param in &mut block.parameters {
                    if is_link_param_name(&param.name)
                        && param.value.as_str() == Some(removed_name.as_str())
                    {
                        param.value = Value::String(BLOCK_REFERENCE_UNKNOWN_VALUE.into());
                    }
                }
            }
        }
        self.connections
            .retain(|c| c.target_block_id() != block_id && c.source_block_id() != block_id);
        self.sync();
    }

    pub fn delete_blocks(&mut self, block_ids: &[String]) {
        for id in block_ids {
            self.remove_block(id);
        }
        self.clear_selected_block();
    }

    /// Move `block_id` to `insert_at` within its model's stack.
    pub fn reorder_block(&mut self, block_id: &str, insert_at: usize) {
        let Some(model_name) = self.model_name_for_block(block_id).map(str::to_string) else {
            return;
        };
        let model = self.models.get_mut(&model_name).expect("model exists");
        let Some(from) = model.block_index(block_id) else {
            return;
        };
        let block = model.blocks.remove(from);
        let mut to = insert_at;
        if from < to {
            to -= 1;
        }
        let to = to.min(model.blocks.len());
        model.blocks.insert(to, block);
        self.sync();
    }

    /// Write freshly laid-out positions back; syncs only when something moved.
    pub fn set_block_positions(&mut self, positions: &[(String, BlockPosition)]) {
        let mut changed = false;
        for (id, pos) in positions {
            if let Some(block) = self.block_mut(id) {
                if block.position != *pos {
                    block.position = *pos;
                    changed = true;
                }
            }
        }
        if changed {
            self.sync();
        }
    }

    pub fn update_block_parameter_value(
        &mut self,
        block_id: &str,
        param_name: &str,
        value: Value,
    ) -> bool {
        let Some(block) = self.block_mut(block_id) else {
            return false;
        };
        let Some(param) = block.param_mut(param_name) else {
            return false;
        };
        param.value = value;
        self.sync();
        true
    }

    pub fn update_block_notes(&mut self, block_id: &str, notes: String) {
        if let Some(block) = self.block_mut(block_id) {
            block.notes = notes;
            self.sync();
        }
    }

    /// Rewrite references to `old_name` inside the renamed block's model.
    pub fn propagate_block_rename(&mut self, renamed_id: &str, old_name: &str, new_name: &str) {
        if old_name.is_empty() || new_name.is_empty() || old_name == new_name {
            return;
        }
        let Some(model_name) = self.model_name_for_block(renamed_id).map(str::to_string) else {
            return;
        };
        let model = self.models.get_mut(&model_name).expect("model exists");
        for block in &mut model.blocks {
            if block.block_id == renamed_id {
                continue;
            }
            for param in &mut block.parameters {
                if param.is_block_reference() && param.value.as_str() == Some(old_name) {
                    param.value = Value::String(new_name.to_string());
                }
            }
        }
    }

    /// Candidate `trigger_block_name` values a reference param may point to.
    pub fn block_reference_options(&self, block_id: &str, param_name: &str) -> Vec<String> {
        let Some(model) = self.model_for_block(block_id) else {
            return vec![];
        };
        let only_loop_counter = param_name == "reset_branch_count_block_name";
        model
            .blocks
            .iter()
            .filter(|b| b.block_id != block_id)
            .filter(|b| !only_loop_counter || b.kind == LOOP_COUNTER_BLOCK_TYPE)
            .filter_map(|b| b.trigger_block_name())
            .filter(|n| !n.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::palette::{canvas_svg_for, find_shape};
    use crate::models::param_helper::find_block_category;
    use crate::models::wire::Catalog;

    #[test]
    fn adds_pulse_palette_blocks_using_catalog_types() {
        let catalog: Catalog = serde_json::from_value(serde_json::json!({
            "blocks": {
                "pulse action step": {
                    "parameters": [
                        {
                            "name": "trigger_block_name",
                            "type": "string",
                            "default": "Pulse Action Step"
                        },
                        { "name": "channel_list", "type": "ChannelList" }
                    ]
                },
                "pulse action set": {
                    "parameters": [
                        {
                            "name": "trigger_block_name",
                            "type": "string",
                            "default": "Pulse Action Set"
                        },
                        { "name": "channel_list", "type": "ChannelList" }
                    ]
                }
            }
        }))
        .expect("pulse catalog");
        let mut state = AppState {
            catalog: Some(catalog),
            ..AppState::default()
        };

        for (id, kind, name) in [
            ("node-1", "pulse action step", "Pulse Action Step"),
            ("node-2", "pulse action set", "Pulse Action Set"),
        ] {
            let shape = find_shape(kind).expect("pulse palette shape");
            assert!(state.add_block(
                id,
                shape.catalog_label,
                BlockPosition::default(),
                "MyTriggerModel",
                None,
            ));
            let block = state.block(id).expect("created pulse block");
            assert_eq!(block.kind, kind);
            assert_eq!(block.trigger_block_name().as_deref(), Some(name));
            assert!(block.param("channel_list").is_some());
            assert!(canvas_svg_for(&block.kind).is_some());
            assert_eq!(find_block_category(&block.kind), Some("actions"));
        }

        let request: Value =
            serde_json::from_str(&state.evaluate_request().json_value).expect("evaluate payload");
        let blocks = request["models"]["MyTriggerModel"]["blocks"]
            .as_array()
            .expect("serialized blocks");
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["type"], "pulse action step");
        assert_eq!(blocks[1]["type"], "pulse action set");
    }
}
