//! Single editor store (port of `CanvasBlocksService`, `TriggerFlowDataService`
//! and the session handling in `app.ts`). Held in a `Signal<AppState>` provided
//! via context; mutations that Angular followed with `updateAndPrint()` call
//! [`AppState::sync`] themselves so callers never forget the server round-trip.

mod blocks;
mod connections;
mod resources;
mod session;
mod template;

use std::collections::HashMap;
use std::rc::Rc;

use dioxus::prelude::*;
use indexmap::IndexMap;

pub use connections::Side;
pub use resources::{ChannelOption, SlotOption};
pub use template::TemplateDrop;

use crate::models::block::CanvasBlock;
use crate::models::wire::{
    Catalog, ModelErrorEntry, Module, SlotChannelList, TriggerModel, LOCALNODE,
};
use crate::services::websocket::WsClient;

#[derive(Clone, Debug, PartialEq)]
pub struct EditorModel {
    pub section_id: String,
    pub trigger_model_name: String,
    pub slot_index: u32,
    pub node_id: String,
    pub blocks: Vec<CanvasBlock>,
    pub slot_module: Option<Module>,
    pub model_error: Vec<ModelErrorEntry>,
    /// Stable horizontal slot assigned at creation so deleting a model does
    /// not shift the remaining sections.
    pub position_index: usize,
}

impl EditorModel {
    pub fn binding_label(&self) -> String {
        format!("{}.slot[{}]", self.node_id, self.slot_index)
    }

    pub fn has_system_config_error(&self) -> bool {
        crate::models::wire::has_system_config_error(&self.model_error)
    }

    pub fn block_index(&self, block_id: &str) -> Option<usize> {
        self.blocks.iter().position(|b| b.block_id == block_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub id: String,
    pub output_id: String,
    pub input_id: String,
}

impl Connection {
    pub fn source_block_id(&self) -> &str {
        self.output_id
            .rsplit_once("-out-")
            .map(|(id, _)| id)
            .unwrap_or(&self.output_id)
    }

    pub fn target_block_id(&self) -> &str {
        self.input_id.strip_suffix("-in").unwrap_or(&self.input_id)
    }
}

pub struct AppState {
    pub catalog: Option<Catalog>,
    pub slot_channel_list: Option<SlotChannelList>,
    /// Models exactly as last reported by the server; used for error display.
    pub server_models: IndexMap<String, TriggerModel>,
    pub models: IndexMap<String, EditorModel>,
    pub connections: Vec<Connection>,
    pub selected_block: Option<String>,
    pub selected_connections: Vec<String>,
    /// Sticky latch: once the main flow has been shown it stays until reset.
    pub main_flow_mounted: bool,
    pub ws: Option<Rc<WsClient>>,
    block_names: HashMap<String, u32>,
    connection_counter: u32,
    node_counter: u32,
    group_counter: u32,
    has_created_session: bool,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            catalog: None,
            slot_channel_list: None,
            server_models: IndexMap::new(),
            models: IndexMap::new(),
            connections: Vec::new(),
            selected_block: None,
            selected_connections: Vec::new(),
            main_flow_mounted: false,
            ws: None,
            block_names: HashMap::new(),
            connection_counter: 0,
            node_counter: 0,
            group_counter: 0,
            has_created_session: false,
        }
    }
}

pub type Store = Signal<AppState>;

pub fn use_store() -> Store {
    use_context::<Store>()
}

impl AppState {
    pub fn has_valid_hardware(&self) -> bool {
        self.slot_channel_list
            .as_ref()
            .is_some_and(SlotChannelList::has_valid_hardware)
    }

    pub fn model(&self, name: &str) -> Option<&EditorModel> {
        self.models.get(name)
    }

    pub fn block(&self, block_id: &str) -> Option<&CanvasBlock> {
        self.models
            .values()
            .flat_map(|m| m.blocks.iter())
            .find(|b| b.block_id == block_id)
    }

    pub fn block_mut(&mut self, block_id: &str) -> Option<&mut CanvasBlock> {
        self.models
            .values_mut()
            .flat_map(|m| m.blocks.iter_mut())
            .find(|b| b.block_id == block_id)
    }

    pub fn model_name_for_block(&self, block_id: &str) -> Option<&str> {
        self.models
            .iter()
            .find(|(_, m)| m.blocks.iter().any(|b| b.block_id == block_id))
            .map(|(name, _)| name.as_str())
    }

    pub fn model_for_block(&self, block_id: &str) -> Option<&EditorModel> {
        self.models
            .values()
            .find(|m| m.blocks.iter().any(|b| b.block_id == block_id))
    }

    /// Finds a block by name within the model that owns `referencing_block_id`.
    /// Names are only unique per model, so other models are never searched.
    pub fn find_block_by_name(
        &self,
        name: &str,
        referencing_block_id: &str,
    ) -> Option<&CanvasBlock> {
        if name.is_empty() {
            return None;
        }
        self.model_for_block(referencing_block_id)?
            .blocks
            .iter()
            .find(|b| b.trigger_block_name().as_deref() == Some(name))
    }

    pub fn selected_block(&self) -> Option<&CanvasBlock> {
        self.selected_block.as_deref().and_then(|id| self.block(id))
    }

    pub fn select_block(&mut self, block_id: &str) {
        self.selected_block = Some(block_id.to_string());
    }

    pub fn clear_selected_block(&mut self) {
        self.selected_block = None;
    }

    pub fn all_block_ids(&self) -> impl Iterator<Item = &str> {
        self.models
            .values()
            .flat_map(|m| m.blocks.iter().map(|b| b.block_id.as_str()))
    }

    /// `node-N`, skipping ids that already exist (recalled sessions reuse them).
    pub fn next_node_id(&mut self) -> String {
        loop {
            self.node_counter += 1;
            let candidate = format!("node-{}", self.node_counter);
            if !self.all_block_ids().any(|id| id == candidate) {
                return candidate;
            }
        }
    }

    fn next_section_id(&mut self) -> String {
        let id = format!("group-{}", self.group_counter);
        self.group_counter += 1;
        id
    }

    fn next_position_index(&self) -> usize {
        self.models
            .values()
            .map(|m| m.position_index + 1)
            .max()
            .unwrap_or(0)
    }

    pub fn unique_block_name(&mut self, base: &str) -> String {
        match self.block_names.get_mut(base) {
            None => {
                self.block_names.insert(base.to_string(), 1);
                base.to_string()
            }
            Some(count) => {
                let name = format!("{base} {count}");
                *count += 1;
                name
            }
        }
    }

    pub fn unique_model_name(&self) -> String {
        const BASE: &str = "MyTriggerModel";
        if !self.models.contains_key(BASE) {
            return BASE.to_string();
        }
        let mut i = 1;
        loop {
            let candidate = format!("{BASE}{i}");
            if !self.models.contains_key(&candidate) {
                return candidate;
            }
            i += 1;
        }
    }

    pub fn snapshot_slot_module(&self, slot_index: u32, node_id: &str) -> Option<Module> {
        self.slot_channel_list
            .as_ref()?
            .find_slot(slot_index, node_id)
            .map(|s| s.module)
    }

    /// Non-Empty slots on the node owning `block_id`.
    pub fn node_slots_for_block(&self, block_id: &str) -> Vec<crate::models::wire::Slot> {
        let Some(list) = &self.slot_channel_list else {
            return vec![];
        };
        let Some(model) = self.model_for_block(block_id) else {
            return vec![];
        };
        list.slots_for_node(&model.node_id)
            .iter()
            .filter(|s| !s.module.is_empty())
            .cloned()
            .collect()
    }

    pub fn module_for_node_slot(&self, block_id: &str, slot_id: &str) -> Option<Module> {
        self.node_slots_for_block(block_id)
            .into_iter()
            .find(|s| s.slot_id.to_string() == slot_id)
            .map(|s| s.module)
    }

    pub fn localnode(&self) -> &str {
        LOCALNODE
    }

    /// Per-model error summary built from the last server payload
    /// (model errors first, then the list of erroring blocks).
    pub fn model_error_summary(&self, model_name: &str) -> (bool, String) {
        let Some(model) = self.server_models.get(model_name) else {
            return (false, String::new());
        };
        let mut has_error = !model.model_error.is_empty();
        let model_lines: Vec<&str> = model.model_error.iter().map(|(_, m)| m.as_str()).collect();
        let mut block_lines = Vec::new();
        for block in &model.blocks {
            if block.block_error.as_ref().is_some_and(|e| !e.is_empty()) {
                has_error = true;
                let name = block
                    .block_parameters
                    .get("trigger_block_name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&block.block_id);
                block_lines.push(format!("- {name}"));
            }
        }
        let mut parts = Vec::new();
        if !model_lines.is_empty() {
            parts.push(model_lines.join("\n"));
        }
        if !block_lines.is_empty() {
            parts.push(format!(
                "The following blocks have errors:\n{}",
                block_lines.join("\n")
            ));
        }
        let tooltip = if parts.is_empty() {
            if has_error {
                "Validation errors found".to_string()
            } else {
                String::new()
            }
        } else {
            parts.join("\n\n")
        };
        (has_error, tooltip)
    }

    pub fn block_error_summary(&self, block_id: &str) -> (bool, String) {
        for model in self.server_models.values() {
            if let Some(block) = model.blocks.iter().find(|b| b.block_id == block_id) {
                let errors = block.block_error.as_deref().unwrap_or(&[]);
                let messages: Vec<&str> = errors
                    .iter()
                    .map(|(_, m)| m.trim())
                    .filter(|m| !m.is_empty())
                    .collect();
                return (!errors.is_empty(), messages.join("\n"));
            }
        }
        (false, String::new())
    }
}
