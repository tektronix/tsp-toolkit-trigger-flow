//! Visual connection bookkeeping. A connection is purely derived state: the
//! source of truth is the `*_block_name` reference parameter on the target
//! block, which is why every mutation here touches that parameter too.

use serde_json::Value;

use super::{AppState, Connection};
use crate::models::param_helper::{BLOCK_REFERENCE_UNKNOWN_VALUE, LINK_PARAM_NAMES};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

fn warn_connection(message: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&message.into());
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{message}");
}

impl AppState {
    /// Side on which a block's input port lives, based on which link parameter
    /// its catalog entry defines.
    pub fn input_direction(&self, catalog_label: &str) -> Side {
        let params = self
            .catalog
            .as_ref()
            .and_then(|c| c.blocks.get(catalog_label))
            .map(|d| d.parameters.as_slice())
            .unwrap_or(&[]);
        let has = |n: &str| params.iter().any(|p| p.name == n);
        if has("branch_to_block_name") {
            Side::Right
        } else if has("reset_branch_count_block_name") || has("reference_block_name") {
            Side::Left
        } else {
            Side::Right
        }
    }

    /// First link parameter a block owns, in priority order.
    pub fn link_param_name(&self, block_id: &str) -> Option<&'static str> {
        let block = self.block(block_id)?;
        LINK_PARAM_NAMES
            .iter()
            .copied()
            .find(|name| block.parameters.iter().any(|p| p.name == *name))
    }

    /// Rebuild connections from every reference parameter that points at an
    /// existing block name.
    pub fn restore_connections(&mut self) {
        let mut pairs = Vec::new();
        for model in self.models.values() {
            for target in &model.blocks {
                for param in &target.parameters {
                    if !param.is_block_reference() {
                        continue;
                    }
                    let Some(source_name) = param.value.as_str() else {
                        continue;
                    };
                    if source_name.is_empty() || source_name == BLOCK_REFERENCE_UNKNOWN_VALUE {
                        continue;
                    }
                    if let Some(source) = self.find_block_by_name(source_name, &target.block_id) {
                        pairs.push((source.block_id.clone(), target.block_id.clone()));
                    }
                }
            }
        }
        for (source, target) in pairs {
            self.add_connection_by_block_ids(&source, &target);
        }
    }

    pub fn add_connection_by_block_ids(&mut self, source_id: &str, target_id: &str) {
        let Some(target) = self.block(target_id) else {
            return;
        };
        if self.block(source_id).is_none() {
            return;
        }
        let side = self.input_direction(&target.kind);
        let output_id = format!("{source_id}-out-{}", side.as_str());
        let input_id = format!("{target_id}-in");
        if self
            .connections
            .iter()
            .any(|c| c.output_id == output_id && c.input_id == input_id)
        {
            return;
        }
        self.connection_counter += 1;
        self.connections.push(Connection {
            id: format!("connection-{}", self.connection_counter),
            output_id,
            input_id,
        });
    }

    pub fn remove_incoming_connections(&mut self, target_id: &str) {
        let input_id = format!("{target_id}-in");
        self.connections.retain(|c| c.input_id != input_id);
    }

    /// Remove a line and reset the parameter that produced it.
    pub fn remove_connection_by_id(&mut self, connection_id: &str) {
        let Some(conn) = self
            .connections
            .iter()
            .find(|c| c.id == connection_id)
            .cloned()
        else {
            return;
        };
        let target_id = conn.target_block_id().to_string();
        let source_id = conn.source_block_id().to_string();
        let source_value = self
            .block(&source_id)
            .and_then(|b| b.trigger_block_name())
            .unwrap_or_else(|| source_id.clone());
        if let Some(target) = self.block_mut(&target_id) {
            for param in &mut target.parameters {
                if param.is_block_reference() && param.value_string() == source_value {
                    param.value = Value::String(BLOCK_REFERENCE_UNKNOWN_VALUE.into());
                }
            }
        }
        self.connections.retain(|c| c.id != connection_id);
        self.sync();
    }

    /// User finished dragging a wire between two ports. The referencing block
    /// is whichever endpoint owns a link parameter (drop target wins).
    pub fn create_connection(&mut self, output_block_id: &str, input_block_id: &str) {
        if self.block(output_block_id).is_none() || self.block(input_block_id).is_none() {
            return;
        }
        let output_param = self.link_param_name(output_block_id);
        let input_param = self.link_param_name(input_block_id);

        let (target_id, source_id, param_name) = if let Some(p) = input_param {
            (input_block_id, output_block_id, p)
        } else if let Some(p) = output_param {
            (output_block_id, input_block_id, p)
        } else {
            warn_connection(
                "Connection ignored: neither endpoint supports a block-reference parameter.",
            );
            return;
        };

        let source_value = self
            .block(source_id)
            .and_then(|b| b.trigger_block_name())
            .unwrap_or_else(|| source_id.to_string());

        if self.model_name_for_block(source_id) != self.model_name_for_block(target_id)
            || !self
                .block_reference_options(target_id, param_name)
                .contains(&source_value)
        {
            warn_connection(&format!(
                "Connection ignored: \"{source_value}\" is not an allowed reference for parameter \"{param_name}\"."
            ));
            return;
        }

        self.remove_incoming_connections(target_id);
        self.update_block_parameter_value(target_id, param_name, Value::String(source_value));
        self.add_connection_by_block_ids(source_id, target_id);
    }

    /// Reference parameter changed from the parameter panel: redraw the line.
    pub fn set_block_reference(&mut self, block_id: &str, param_name: &str, value: &str) {
        self.remove_incoming_connections(block_id);
        self.update_block_parameter_value(block_id, param_name, Value::String(value.to_string()));
        if value != BLOCK_REFERENCE_UNKNOWN_VALUE && !value.is_empty() {
            if let Some(source) = self
                .find_block_by_name(value, block_id)
                .map(|b| b.block_id.clone())
            {
                self.add_connection_by_block_ids(&source, block_id);
            }
        }
    }

    pub fn delete_connections(&mut self, ids: &[String]) {
        for id in ids {
            self.remove_connection_by_id(id);
        }
        self.selected_connections.clear();
    }

    pub fn toggle_connection_selection(&mut self, id: &str, additive: bool) {
        if additive {
            if let Some(pos) = self.selected_connections.iter().position(|c| c == id) {
                self.selected_connections.remove(pos);
            } else {
                self.selected_connections.push(id.to_string());
            }
        } else {
            self.selected_connections = vec![id.to_string()];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::wire::{BlockPosition, Catalog};

    fn state_with_catalog() -> AppState {
        let catalog: Catalog = serde_json::from_value(serde_json::json!({
            "blocks": {
                "reset branch counter": {
                    "parameters": [
                        {
                            "name": "trigger_block_name",
                            "type": "string",
                            "default": "Reset Branch Counter"
                        },
                        {
                            "name": "reset_branch_count_block_name",
                            "type": "BlockReference",
                            "default": "unknown"
                        }
                    ]
                },
                "< loop counter": {
                    "parameters": [
                        {
                            "name": "trigger_block_name",
                            "type": "string",
                            "default": "Loop Counter"
                        }
                    ]
                },
                "measure": {
                    "parameters": [
                        {
                            "name": "trigger_block_name",
                            "type": "string",
                            "default": "Measure"
                        }
                    ]
                }
            }
        }))
        .expect("test catalog");
        AppState {
            catalog: Some(catalog),
            ..AppState::default()
        }
    }

    fn add_block(state: &mut AppState, id: &str, label: &str, model: &str) {
        assert!(state.add_block(id, label, BlockPosition::default(), model, None,));
    }

    #[test]
    fn accepts_allowed_loop_counter_source() {
        let mut state = state_with_catalog();
        add_block(&mut state, "counter", "< loop counter", "model");
        add_block(&mut state, "reset", "reset branch counter", "model");

        state.create_connection("counter", "reset");

        assert_eq!(
            state
                .block("reset")
                .and_then(|block| block.param("reset_branch_count_block_name"))
                .map(|parameter| parameter.value_string())
                .as_deref(),
            Some("Loop Counter")
        );
        assert_eq!(state.connections.len(), 1);
        assert_eq!(state.connections[0].source_block_id(), "counter");
        assert_eq!(state.connections[0].target_block_id(), "reset");
    }

    #[test]
    fn rejects_disallowed_source_without_replacing_existing_connection() {
        let mut state = state_with_catalog();
        add_block(&mut state, "counter", "< loop counter", "model");
        add_block(&mut state, "measure", "measure", "model");
        add_block(&mut state, "reset", "reset branch counter", "model");
        state.create_connection("counter", "reset");
        let existing_connections = state.connections.clone();

        state.create_connection("measure", "reset");

        assert_eq!(
            state
                .block("reset")
                .and_then(|block| block.param("reset_branch_count_block_name"))
                .map(|parameter| parameter.value_string())
                .as_deref(),
            Some("Loop Counter")
        );
        assert_eq!(state.connections, existing_connections);
    }

    #[test]
    fn set_block_reference_connects_to_same_named_block_in_own_model() {
        let mut state = state_with_catalog();
        add_block(&mut state, "other-counter", "< loop counter", "other-model");
        add_block(&mut state, "counter", "< loop counter", "model");
        add_block(&mut state, "reset", "reset branch counter", "model");
        state.update_block_parameter_value(
            "other-counter",
            "trigger_block_name",
            Value::String("Loop Counter".into()),
        );
        state.update_block_parameter_value(
            "counter",
            "trigger_block_name",
            Value::String("Loop Counter".into()),
        );

        state.set_block_reference("reset", "reset_branch_count_block_name", "Loop Counter");

        assert_eq!(state.connections.len(), 1);
        assert_eq!(state.connections[0].source_block_id(), "counter");
        assert_eq!(state.connections[0].target_block_id(), "reset");
    }

    #[test]
    fn rejects_source_from_another_model() {
        let mut state = state_with_catalog();
        add_block(&mut state, "measure", "measure", "other-model");
        add_block(&mut state, "reset", "reset branch counter", "model");

        state.create_connection("measure", "reset");

        assert_eq!(
            state
                .block("reset")
                .and_then(|block| block.param("reset_branch_count_block_name"))
                .map(|parameter| parameter.value_string())
                .as_deref(),
            Some(BLOCK_REFERENCE_UNKNOWN_VALUE)
        );
        assert!(state.connections.is_empty());
    }
}
