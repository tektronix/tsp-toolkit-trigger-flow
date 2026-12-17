//! Server message processing (`app.ts::processServerData`,
//! `TriggerFlowDataService::updateStatePayload`, `loadSessionData`,
//! `applyServerValidationResult`) and the outgoing `evaluate_request`.

use indexmap::IndexMap;
use serde_json::Value;

use super::{AppState, EditorModel};
use crate::models::block::{ActualParameter, CanvasBlock};
use crate::models::wire::{
    IpcData, StateType, TriggerFlowStatePayload, TriggerFlowStateRequest, TriggerModel,
    TriggerModelBlock,
};
use crate::services::vscode;

impl AppState {
    pub fn process_server_message(&mut self, raw: &str) {
        let ipc: IpcData = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(e) => {
                web_sys::console::error_1(&format!("Error processing server data: {e}").into());
                return;
            }
        };

        match ipc.request_type.as_str() {
            "evaluate_response" | "empty_system_config_error" => {
                if ipc.request_type == "empty_system_config_error" {
                    web_sys::console::warn_1(
                        &format!(
                            "Received empty_system_config_error: {}",
                            ipc.additional_info
                        )
                        .into(),
                    );
                }
                match serde_json::from_str::<TriggerFlowStatePayload>(&ipc.json_value) {
                    Ok(payload) => {
                        self.update_state_payload(payload);
                        let command = if ipc.request_type == "evaluate_response"
                            && !self.has_created_session
                        {
                            self.has_created_session = true;
                            "create_new_session"
                        } else {
                            "update_session"
                        };
                        vscode::post_message(command, Some(Value::String(raw.to_string())));
                    }
                    Err(e) => web_sys::console::error_1(
                        &format!("Error processing server data: {e}").into(),
                    ),
                }
            }
            "Reset_session" => {
                self.reset_state();
                self.main_flow_mounted = false;
                self.has_created_session = false;
                web_sys::console::log_1(&"Reset_session received, state reset".into());
                vscode::get_initial_configuration();
            }
            other => {
                web_sys::console::warn_1(&format!("Unknown request type: {other}").into());
            }
        }
    }

    fn update_state_payload(&mut self, payload: TriggerFlowStatePayload) {
        match payload.state_type {
            Some(StateType::Recall) | Some(StateType::Init) => {
                // Recalled ids collide with the per-instance `node-N` counter,
                // so never keep a selection across a rebuild.
                self.clear_selected_block();
                self.selected_connections.clear();
                if let Some(catalog) = payload.catalog {
                    self.catalog = Some(catalog);
                }
                self.slot_channel_list = Some(payload.slot_channel_list);
                self.load_session_data(&payload.models);
                self.server_models = payload.models;
            }
            Some(StateType::Evaluate) | Some(StateType::Systems) | None => {
                self.slot_channel_list = Some(payload.slot_channel_list);
                self.apply_server_validation_result(&payload.models);
                self.server_models = payload.models;
            }
        }
        if self.has_valid_hardware() || !self.server_models.is_empty() {
            self.main_flow_mounted = true;
        }
    }

    fn reset_state(&mut self) {
        self.models.clear();
        self.connections.clear();
        self.clear_selected_block();
        self.selected_connections.clear();
        self.catalog = None;
        self.slot_channel_list = None;
        self.server_models.clear();
    }

    fn load_session_data(&mut self, models: &IndexMap<String, TriggerModel>) {
        self.connections.clear();
        self.set_block_data(models);
        self.restore_connections();
    }

    fn set_block_data(&mut self, models: &IndexMap<String, TriggerModel>) {
        self.models.clear();
        let mut next = IndexMap::new();
        for (index, (name, model)) in models.iter().enumerate() {
            let mut blocks: Vec<CanvasBlock> = model
                .blocks
                .iter()
                .map(|item| self.restore_block(item))
                .collect();
            sort_blocks_by_position(&mut blocks);
            next.insert(
                name.clone(),
                EditorModel {
                    section_id: format!("group-{}", index + 1),
                    trigger_model_name: model.trigger_model_name.clone(),
                    slot_index: model.slot_index,
                    node_id: model.node_id.clone(),
                    blocks,
                    slot_module: model.slot_module,
                    model_error: model.model_error.clone(),
                    position_index: index,
                },
            );
        }
        self.group_counter = self.group_counter.max(models.len() as u32 + 1);
        self.models = next;
    }

    fn restore_block(&mut self, item: &TriggerModelBlock) -> CanvasBlock {
        let definition = self
            .catalog
            .as_ref()
            .and_then(|c| c.find_block(&item.kind))
            .cloned()
            .unwrap_or_default();

        let parameters = definition
            .parameters
            .iter()
            .map(|param| {
                let mut actual = ActualParameter::from_definition(param);
                let stored = item.block_parameters.get(&param.name);
                if param.name == "trigger_block_name" {
                    if let Some(Value::String(name)) = stored {
                        let base = strip_trailing_number(name);
                        let count = self.block_names.entry(base.to_string()).or_insert(0);
                        *count += 1;
                        actual.value = Value::String(format!("{base} {count}"));
                    }
                }
                if let Some(v) = stored {
                    if !v.is_null() {
                        actual.value = v.clone();
                    }
                }
                actual
            })
            .collect();

        CanvasBlock {
            block_id: item.block_id.clone(),
            kind: item.kind.clone(),
            definition,
            position: item.block_position,
            incoming: item.incoming.clone(),
            outgoing: item.outgoing.clone(),
            block_error: item.block_error.clone(),
            parameters,
            notes: item.notes.clone(),
        }
    }

    fn apply_server_validation_result(&mut self, models: &IndexMap<String, TriggerModel>) {
        for (name, model) in models {
            if let Some(local) = self.models.get_mut(name) {
                local.model_error = model.model_error.clone();
            }
            for server_block in &model.blocks {
                let Some(block) = self.block_mut(&server_block.block_id) else {
                    continue;
                };
                block.block_error = server_block.block_error.clone();
                block.notes = server_block.notes.clone();
                for param in &mut block.parameters {
                    if let Some(v) = server_block.block_parameters.get(&param.name) {
                        param.value = v.clone();
                    }
                }
            }
        }
    }

    pub fn evaluate_request(&self) -> IpcData {
        let models = self
            .models
            .iter()
            .map(|(name, model)| {
                (
                    name.clone(),
                    TriggerModel {
                        trigger_model_name: model.trigger_model_name.clone(),
                        slot_index: model.slot_index,
                        node_id: model.node_id.clone(),
                        blocks: model
                            .blocks
                            .iter()
                            .map(|b| TriggerModelBlock {
                                block_id: b.block_id.clone(),
                                kind: b.kind.clone(),
                                block_parameters: b.parameter_map(),
                                incoming: b.incoming.clone(),
                                outgoing: b.outgoing.clone(),
                                block_position: b.position,
                                block_error: b.block_error.clone(),
                                notes: b.notes.clone(),
                            })
                            .collect(),
                        slot_module: model.slot_module,
                        model_error: Vec::new(),
                    },
                )
            })
            .collect();
        let request = TriggerFlowStateRequest {
            models,
            slot_channel_list: self.slot_channel_list.clone().unwrap_or_default(),
            state_type: StateType::Evaluate,
        };
        IpcData {
            request_type: "evaluate_request".into(),
            additional_info: String::new(),
            json_value: serde_json::to_string(&request).unwrap_or_default(),
        }
    }

    /// Ship the full editor state to the server for validation (Angular's
    /// `updateAndPrint` → `logIpcDataFormat`).
    pub fn sync(&self) {
        let Some(ws) = &self.ws else {
            return;
        };
        match serde_json::to_string(&self.evaluate_request()) {
            Ok(text) => ws.send(&text),
            Err(e) => web_sys::console::error_1(
                &format!("Failed to serialise evaluate_request: {e}").into(),
            ),
        }
    }
}

/// `"config list next 3"` → `"config list next"` (mirrors `^(.*?)(?:\s\d+)?$`).
fn strip_trailing_number(name: &str) -> &str {
    match name.rsplit_once(' ') {
        Some((base, tail)) if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) => base,
        _ => name,
    }
}

pub(super) fn sort_blocks_by_position(blocks: &mut [CanvasBlock]) {
    blocks.sort_by(|a, b| {
        a.position
            .y
            .partial_cmp(&b.position.y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.position
                    .x
                    .partial_cmp(&b.position.x)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
}
