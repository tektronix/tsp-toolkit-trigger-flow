use std::fmt::Display;

use anyhow::Error;
use handlebars::Handlebars;

use crate::{
    api::state::TriggerFlowState, trigger_model_blocks::param_types::ParamTypeName, Catalog,
};

/// Sentinel value used by the UI to mark a `BlockReference` parameter that
/// has not yet been pointed at a real block. It must NOT leak into generated scripts (a block
/// literally named "unknown" doesn't exist) - `from_state` rewrites it to
/// an empty string before handing the state to the template renderer.
const BLOCK_REFERENCE_UNKNOWN_VALUE: &str = "unknown";

/// A script representing the contents of a script. The preamble and postable are used
/// for comments to be rendered to the file only if the file is being written for the
/// first time. Otherwise, only the contents should be written between the sentinal
/// comments.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Script {
    pub preamble: String,
    pub contents: String,
    pub postamble: String,
}

impl Script {
    /// Take the current [`TriggerFlowState`] and, using the provided [`TriggerBlocks`] catalog,
    /// generate the appropriate [`Script`].
    pub fn from_state(catalog: &Catalog, state: &TriggerFlowState) -> Result<Self, Error> {
        // Creating a clone so we can rewrite the UI's "unknown" sentinel on
        // `BlockReference` parameters to an empty string for script generation
        // without disturbing the caller's state (the original value still
        // round-trips through save/recall unchanged).
        let mut state = state.clone();
        sanitize_unknown_block_references(&mut state, catalog);

        // Skip models with a system-config binding error: remove them from
        // the state clone so templates don't emit TSP for bindings whose
        // module snapshot no longer matches current hardware. Retain their
        // names so we can inject skip-markers into the generated script for
        // user visibility.
        let skipped: Vec<String> = state
            .models
            .iter()
            .filter(|(_, m)| m.has_system_config_error())
            .map(|(name, _)| name.clone())
            .collect();
        for name in &skipped {
            state.models.shift_remove(name);
        }

        let state = &state;

        let mut hb = Handlebars::new();

        // Disable HTML escaping -- generated output is Lua/TSP script, not HTML
        hb.register_escape_fn(handlebars::no_escape);

        // load the script templates into hb
        hb.register_template_string("preamble", catalog.script_template.preamble.clone())
            .expect("should have loaded 'preamble' template");

        hb.register_template_string("postamble", catalog.script_template.postamble.clone())
            .expect("should have loaded 'postamble' template");

        hb.register_template_string("contents", catalog.script_template.contents.clone())
            .expect("should have loaded 'contents' template");

        hb.register_template_string(
            "begin_sentinel",
            catalog.script_template.begin_sentinel.clone(),
        )
        .expect("should have loaded 'begin_sentinel' template");

        hb.register_template_string("end_sentinel", catalog.script_template.end_sentinel.clone())
            .expect("should have loaded 'end_sentinel' template");

        // load the block templates into hb
        for (name, block) in catalog.blocks.clone().into_iter() {
            hb.register_template_string(&name, block.syntax.clone())
                .unwrap_or_else(|_| panic!("should have loaded '{name}' block template"));
        }

        // load the event templates into hb
        for (name, event) in catalog.trigger_events.clone().into_iter() {
            hb.register_template_string(&name, event.syntax.clone())
                .unwrap_or_else(|_| panic!("should have loaded '{name}' trigger event template"));
        }

        // Register a `module_type` helper so block syntax templates can
        // resolve the module short-token (e.g. "psu", "smu") for a given
        // slot/node. Usage in templates:
        //   {{module_type slot_index}}              -> looks up localnode slot
        //   {{module_type slot_index node_id}}      -> looks up child-node slot
        // Returns empty string when the slot/module cannot be resolved.
        let slot_channel_list = state.slot_channel_list.clone();
        hb.register_helper(
            "module_type",
            Box::new(
                move |h: &handlebars::Helper,
                      _: &Handlebars,
                      _: &handlebars::Context,
                      _: &mut handlebars::RenderContext,
                      out: &mut dyn handlebars::Output|
                      -> handlebars::HelperResult {
                    let slot_idx = h
                        .param(0)
                        .and_then(|p| p.value().as_u64())
                        .map(|v| v as u8)
                        .unwrap_or(0);

                    let node_id = h
                        .param(1)
                        .and_then(|p| p.value().as_str())
                        .map(|s| s.to_string())
                        .filter(|s| !s.is_empty() && s != "localnode");

                    let module = if let Some(nid) = node_id.as_deref() {
                        slot_channel_list
                            .nodes
                            .iter()
                            .find(|n| n.node_id == nid)
                            .and_then(|n| n.slots.as_ref())
                            .and_then(|slots| slots.iter().find(|s| s.slot_id.0 == slot_idx))
                            .map(|s| s.module)
                    } else {
                        slot_channel_list
                            .slots
                            .iter()
                            .find(|s| s.slot_id.0 == slot_idx)
                            .map(|s| s.module)
                    };

                    let token = module.and_then(|m| m.tsp_identifier()).unwrap_or("");
                    out.write(token)?;
                    Ok(())
                },
            ),
        );

        hb.register_helper(
            "block_notes",
            Box::new(
                |helper: &handlebars::Helper,
                 _: &Handlebars,
                 _: &handlebars::Context,
                 _: &mut handlebars::RenderContext,
                 output: &mut dyn handlebars::Output|
                 -> handlebars::HelperResult {
                    let notes = helper
                        .param(0)
                        .and_then(|param| param.value().as_str())
                        .unwrap_or("");
                    output.write(&render_block_notes(notes))?;
                    Ok(())
                },
            ),
        );

        // render preamble
        let preamble = hb
            .render("preamble", state)
            .expect("should render preamble");

        // render contents
        let contents = hb
            .render("contents", state)
            .expect("should render contents");

        // Prepend skip-marker comments for each stale model that was removed
        // above. The user running the script sees an explicit line per skipped
        // model in the transcript, so silent-drop cannot happen.
        let contents = if skipped.is_empty() {
            contents
        } else {
            let markers: String = skipped
                .iter()
                .map(|n| format!("-- model '{n}' skipped: stale binding\n"))
                .collect();
            format!("{markers}{contents}")
        };

        // render postamble
        let postamble = hb
            .render("postamble", state)
            .expect("should render postamble");

        Ok(Script {
            preamble,
            contents,
            postamble,
        })
    }

    /// Replace the contents of the original script with the updated contents, preserving
    /// the information before and after the generated contents.
    ///
    /// If the sentinel values defined in the Catalog are not present, the script will
    /// be completely preserved and no updates will occur.
    pub fn replace_generated(&self, catalog: &Catalog, original: &str) -> String {
        enum ReplaceState {
            Preamble,
            WriteNewContent,
            SeekPostamble,
            Postamble,
        }
        let mut state = ReplaceState::Preamble;
        let mut updated = String::new();

        for l in original.lines() {
            match state {
                ReplaceState::Preamble => {
                    updated = format!("{updated}{l}\n");
                    if l.trim() == catalog.script_template.begin_sentinel.trim() {
                        state = ReplaceState::WriteNewContent;
                    }
                }
                ReplaceState::WriteNewContent => {
                    updated.push_str(&self.contents);
                    state = ReplaceState::SeekPostamble;
                }
                ReplaceState::SeekPostamble => {
                    if l.trim() == catalog.script_template.end_sentinel.trim() {
                        updated = format!("{updated}{l}\n");
                        state = ReplaceState::Postamble;
                    }
                }
                ReplaceState::Postamble => updated = format!("{updated}{l}\n"),
            }
        }
        updated
    }
}

fn render_block_notes(notes: &str) -> String {
    let mut rendered = String::new();
    if notes.is_empty() {
        return rendered;
    }
    for line in notes.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let mut column = 5;
        rendered.push_str("-- ");
        for word in line.split_inclusive(char::is_whitespace) {
            let width = word.chars().count();
            if column > 5 && column + width > 80 {
                rendered.push_str("\n-- ");
                column = 5;
            }
            for character in word.chars() {
                if column == 80 {
                    rendered.push_str("\n-- ");
                    column = 5;
                }
                rendered.push(character);
                column += 1;
            }
        }
        rendered.push('\n');
    }
    escape_sentinel_lines(&rendered)
}

/// A note line that reads exactly like a generated-section sentinel would make
/// `replace_generated` treat it as the real marker. Widening the comment prefix
/// keeps the text but stops the line from matching. These must stay in sync with
/// `begin_sentinel`/`end_sentinel` in `triggerBlocks.yaml`.
fn escape_sentinel_lines(rendered: &str) -> String {
    const SENTINELS: [&str; 2] = [
        "-- BEGIN GENERATED TRIGGER MODEL --",
        "-- END GENERATED TRIGGER MODEL --",
    ];
    let mut escaped = String::with_capacity(rendered.len());
    for line in rendered.split_inclusive('\n') {
        if SENTINELS.contains(&line.trim()) {
            escaped.push_str("-- ");
        }
        escaped.push_str(line);
    }
    escaped
}

impl Display for Script {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}\n{}\n{}",
            self.preamble, self.contents, self.postamble
        )
    }
}

/// Replaces the UI's "unknown" sentinel with an empty string on every
/// `BlockReference` parameter across the entire state, in-place.
fn sanitize_unknown_block_references(state: &mut TriggerFlowState, catalog: &Catalog) {
    for model in state.models.values_mut() {
        for block in model.blocks.iter_mut() {
            let Some(block_def) = catalog.blocks.get(&block.block_type) else {
                continue;
            };
            for param in &block_def.parameters {
                if param.param_type != ParamTypeName::BlockReference {
                    continue;
                }
                if let Some(value) = block.block_parameters.get_mut(&param.name) {
                    if value.as_str() == Some(BLOCK_REFERENCE_UNKNOWN_VALUE) {
                        *value = serde_json::Value::String(String::new());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod script_tests {
    use std::collections::HashMap;

    use crate::{
        api::{
            slot_channel_list::{Channel, ChannelIndex, Module, Slot, SlotChannelList, SlotIndex},
            state::{TriggerFlowState, TriggerModelState},
        },
        model::trigger_model_block::{BlockPosition, TriggerModelBlock},
        trigger_model_blocks::{
            catalog::{ParameterRange, ScriptTemplate},
            param_types::ParamTypeName,
        },
        BlockDefinition, Catalog, EventDefinition, Parameter,
    };
    use indexmap::IndexMap;

    use crate::script::Script;

    #[test]
    fn block_notes_wrap_long_words() {
        let notes = "x".repeat(160);
        let rendered = super::render_block_notes(&notes);
        assert!(rendered.lines().all(|line| line.chars().count() <= 80));
        assert_eq!(rendered.lines().count(), 3);
        assert_eq!(
            rendered
                .lines()
                .map(|line| line.strip_prefix("-- ").unwrap())
                .collect::<String>(),
            notes
        );
    }

    #[test]
    fn block_notes_wrap_and_preserve_comment_prefixes() {
        let notes = format!("{}last\r\n\r\nprint('still a comment')", "word ".repeat(16));
        let rendered = super::render_block_notes(&notes);
        assert_eq!(
            rendered,
            format!(
                "-- {}\n-- word last\n-- \n-- print('still a comment')\n",
                "word ".repeat(15)
            )
        );
        assert!(rendered.lines().all(|line| line.chars().count() <= 80));
        assert_eq!(super::render_block_notes(" \r\n\t"), "--  \n-- \t\n");
        assert_eq!(super::render_block_notes("hello"), "-- hello\n");
    }

    #[test]
    fn block_notes_preserve_whitespace_when_wrapping() {
        let notes = "\n  indented\ttext   with spaces  \n\n";
        assert_eq!(
            super::render_block_notes(notes),
            "-- \n--   indented\ttext   with spaces  \n-- \n-- \n"
        );
        let notes = format!("  {}\tend  ", "word  ".repeat(30));
        let rendered = super::render_block_notes(&notes);
        assert!(rendered.lines().all(|line| line.chars().count() <= 80));
        assert_eq!(
            rendered
                .lines()
                .map(|line| line.strip_prefix("-- ").unwrap())
                .collect::<String>(),
            notes
        );
        assert_eq!(super::render_block_notes(""), "");
    }

    #[test]
    fn block_notes_render_above_code_and_survive_generate_then_update() {
        let mut catalog = catalog();
        let production_catalog: Catalog =
            serde_saphyr::from_str(include_str!("../../triggerBlocks.yaml")).unwrap();
        catalog.script_template = production_catalog.script_template;
        let state = TriggerFlowState {
            catalog: None,
            slot_channel_list: slot_channel_list(),
            models: IndexMap::from([(
                "tm1".to_string(),
                TriggerModelState {
                    slot_module: Some(Module::MPSU50_2ST),
                    model_error: vec![],
                    model_name: "tm1".to_string(),
                    slot_index: SlotIndex(1),
                    node_id: "localnode".to_string(),
                    blocks: vec![TriggerModelBlock {
                        block_type: "always".to_string(),
                        block_parameters: HashMap::from([
                            ("trigger_block_name".to_string(), "branch".into()),
                            ("branch_to_block_name".to_string(), "target".into()),
                        ]),
                        incoming: None,
                        outgoing: None,
                        block_position: BlockPosition { x: 0.0, y: 0.0 },
                        block_id: "branch".to_string(),
                        block_error: None,
                        notes: "First line\nSecond line".to_string(),
                    }],
                },
            )]),
            state_type: None,
        };
        let script = Script::from_state(&catalog, &state).unwrap();
        assert!(script.contents.contains("-- First line\n-- Second line\nslot[1].trigger.model.addblock.branch.always(\"tm1\", \"branch\", \"target\")"));
        assert_eq!(
            state.models["tm1"].blocks[0].notes,
            "First line\nSecond line"
        );
        for notes in [
            "END GENERATED TRIGGER MODEL --".to_string(),
            "BEGIN GENERATED TRIGGER MODEL --\r\nEND GENERATED TRIGGER MODEL --".to_string(),
            format!("{} END GENERATED TRIGGER MODEL --", "x".repeat(77)),
        ] {
            let mut initial_state = state.clone();
            initial_state.models["tm1"].blocks[0].notes = notes.clone();
            let original = Script::from_state(&catalog, &initial_state)
                .unwrap()
                .to_string();
            let mut updated_state = initial_state.clone();
            updated_state.models["tm1"].blocks.clear();
            let replacement = Script::from_state(&catalog, &updated_state).unwrap();
            let updated = replacement.replace_generated(&catalog, &original);
            assert!(
                !updated.contains("addblock.branch.always"),
                "stale block retained for {notes:?}"
            );
            assert_eq!(
                updated
                    .matches(catalog.script_template.end_sentinel.trim())
                    .count(),
                1
            );
            assert!(updated.ends_with(&format!("{}\n", replacement.postamble.trim_end())));
            for line in super::render_block_notes(&notes).lines() {
                assert_ne!(line.trim(), catalog.script_template.begin_sentinel.trim());
                assert_ne!(line.trim(), catalog.script_template.end_sentinel.trim());
            }
        }
    }

    fn catalog() -> Catalog {
        let blocks: HashMap<String, BlockDefinition> = HashMap::from([
            (
                "always".to_string(),
                BlockDefinition {
                    parameters: vec![
                        Parameter {
                            name: "slot_index".to_string(),
                            label: None,
                            param_type: ParamTypeName::SlotIndex,
                            required: true,
                            options: None,
                            constraints: None,
                            default: Some(1.into()),
                            range: Some(ParameterRange {
                                min: Some(1.into()),
                                max: Some(64.into()),
                            }),
                        },
                        Parameter {
                            name: "trigger_model_name".to_string(),
                            label: None,
                            param_type: ParamTypeName::String,
                            required: true,
                            options: None,
                            constraints: None,
                            default: Some("model_name".into()),
                            range: None,
                        },
                        Parameter {
                            name: "trigger_block_name".to_string(),
                            label: None,
                            param_type: ParamTypeName::String,
                            required: true,
                            options: None,
                            constraints: None,
                            default: None,
                            range: None,
                        },
                        Parameter {
                            name: "branch_to_block_name".to_string(),
                            label: None,
                            param_type: ParamTypeName::String,
                            required: true,
                            options: None,
                            constraints: None,
                            default: None,
                            range: None,
                        },
                    ],
                    syntax: "slot[{{slot_index}}].trigger.model.addblock.branch.always(\
                        \"{{trigger_model_name}}\", \
                        \"{{trigger_block_name}}\", \
                        \"{{branch_to_block_name}}\")"
                        .to_string(),
                    description: Some("".to_string()),
                    shape: "".to_string(),
                },
            ),
            (
                "measure".to_string(),
                BlockDefinition {
                    parameters: vec![
                        Parameter {
                            name: "slot_index".to_string(),
                            label: None,
                            param_type: ParamTypeName::SlotIndex,
                            required: true,
                            options: None,
                            constraints: None,
                            default: Some(1.into()),
                            range: Some(ParameterRange {
                                min: Some(1.into()),
                                max: Some(64.into()),
                            }),
                        },
                        Parameter {
                            name: "trigger_model_name".to_string(),
                            label: None,
                            param_type: ParamTypeName::String,
                            required: true,
                            options: None,
                            constraints: None,
                            default: Some("model_name".into()),
                            range: None,
                        },
                        Parameter {
                            name: "trigger_block_name".to_string(),
                            label: None,
                            param_type: ParamTypeName::String,
                            required: true,
                            options: None,
                            constraints: None,
                            default: None,
                            range: None,
                        },
                        Parameter {
                            name: "channel_list".to_string(),
                            label: None,
                            param_type: ParamTypeName::ChannelList,
                            required: true,
                            options: None,
                            constraints: None,
                            default: None,
                            range: None,
                        },
                        Parameter {
                            name: "measure_count".to_string(),
                            label: None,
                            param_type: ParamTypeName::Number,
                            required: false,
                            options: None,
                            constraints: None,
                            default: None,
                            range: None,
                        },
                    ],
                    syntax: "slot[{{slot_index}}].trigger.model.addblock.measure(\
                        \"{{trigger_model_name}}\", \
                        \"{{trigger_block_name}}\", \
                        { {{#each channel_list}}{{this}}{{#unless @last}}, {{/unless}}{{/each}} }\
                        {{#if measure_count}}, {{measure_count}}{{/if}})"
                        .to_string(),
                    description: Some("".to_string()),
                    shape: "".to_string(),
                },
            ),
        ]);
        let trigger_events: HashMap<String, EventDefinition> = HashMap::from([]);
        Catalog {
            script_template: ScriptTemplate {
                preamble: "-- Preamble Text\n{{> begin_sentinel}}".to_string(),
                postamble: "{{> end_sentinel}}\n\n-- Postamble Text".to_string(),
                contents: r#"{{#each models}}
-- {{this.trigger_model_name}}
slot[{{this.slot_index}}].trigger.model.create("{{this.trigger_model_name}}")
{{#each this.blocks}}
{{> (lookup this "type") this.block_parameters}}

{{/each}}
-- slot[{{this.slot_index}}].trigger.model.initiate("{{this.trigger_model_name}}")
{{/each}}
"#
                .to_string(),
                begin_sentinel: "-- BEGIN GENERATED TRIGGER MODEL --".to_string(),
                end_sentinel: "-- END GENERATED TRIGGER MODEL --".to_string(),
            },
            blocks,
            trigger_events,
            templates: HashMap::new(),
            custom_types: HashMap::new(),
        }
    }

    fn slot_channel_list() -> SlotChannelList {
        SlotChannelList {
            localnode: "localnode".to_string(),
            slots: vec![
                Slot {
                    slot_id: SlotIndex(1),
                    module: Module::MSMU60_2,
                    channels: vec![
                        Channel {
                            channel_index: ChannelIndex(1),
                            in_use: false,
                        },
                        Channel {
                            channel_index: ChannelIndex(2),
                            in_use: false,
                        },
                    ],
                },
                Slot {
                    slot_id: SlotIndex(2),
                    module: Module::MPSU50_2ST,
                    channels: vec![
                        Channel {
                            channel_index: ChannelIndex(1),
                            in_use: false,
                        },
                        Channel {
                            channel_index: ChannelIndex(2),
                            in_use: false,
                        },
                    ],
                },
            ],
            nodes: vec![],
        }
    }

    #[test]
    fn empty_trigger_flow_state_produces_empty_script() {
        let catalog = catalog();
        let slot_channel_list = slot_channel_list();

        let input = TriggerFlowState {
            catalog: None,
            slot_channel_list,
            models: IndexMap::new(),
            state_type: None,
        };

        let Ok(actual) = Script::from_state(&catalog, &input) else {
            panic!("should be able to create script");
        };

        let expected = Script {
            preamble: r#"-- Preamble Text
-- BEGIN GENERATED TRIGGER MODEL --"#
                .to_string(),
            postamble: r#"-- END GENERATED TRIGGER MODEL --
-- Postamble Text"#
                .to_string(),
            contents: "".to_string(),
        };

        assert_eq!(expected, actual);
    }

    #[test]
    fn single_tm_single_block() {
        let catalog = catalog();
        let slot_channel_list = slot_channel_list();

        let input = TriggerFlowState {
            slot_channel_list,
            catalog: None,
            models: IndexMap::from([(
                "tm1".to_string(),
                TriggerModelState {
                    slot_module: Some(Module::MSMU60_2),
                    model_error: vec![],
                    model_name: "tm1".to_string(),
                    slot_index: SlotIndex(1),
                    node_id: "localnode".to_string(),
                    blocks: vec![TriggerModelBlock {
                        block_type: "always".to_string(),
                        block_parameters: HashMap::from([
                            ("slot_index".to_string(), 1.into()),
                            ("trigger_model_name".to_string(), "tm1".into()),
                            ("trigger_block_name".to_string(), "tm1_always_001".into()),
                            ("branch_to_block_name".to_string(), "other_block".into()),
                        ]),
                        incoming: None,
                        outgoing: None,
                        block_position: BlockPosition { x: 0.0, y: 0.0 },
                        block_id: "tm1_always_001".to_string(),
                        block_error: None,
                        notes: "this is a test block".to_string(),
                    }],
                },
            )]),
            state_type: None,
        };

        eprintln!(
            "input: {}",
            serde_json::to_string_pretty(&input).expect("Could print input json")
        );

        let Ok(actual) = Script::from_state(&catalog, &input) else {
            panic!("should be able to create script");
        };

        let expected = Script {
            preamble: r#"-- Preamble Text
-- BEGIN GENERATED TRIGGER MODEL --"#
                .to_string(),
            postamble: r#"-- END GENERATED TRIGGER MODEL --
-- Postamble Text"#
                .to_string(),
            contents: r##"-- tm1
slot[1].trigger.model.create("tm1")
slot[1].trigger.model.addblock.branch.always("tm1", "tm1_always_001", "other_block")
-- slot[1].trigger.model.initiate("tm1")
"##
            .to_string(),
        };

        assert_eq!(expected, actual);
    }

    #[test]
    fn single_tm_multiple_blocks() {
        let catalog = catalog();
        let slot_channel_list = slot_channel_list();

        let input = TriggerFlowState {
            slot_channel_list,
            catalog: None,
            models: IndexMap::from([(
                "tm1".to_string(),
                TriggerModelState {
                    slot_module: Some(Module::MSMU60_2),
                    model_error: vec![],
                    model_name: "tm1".to_string(),
                    slot_index: SlotIndex(1),
                    node_id: "localnode".to_string(),
                    blocks: vec![
                        TriggerModelBlock {
                            block_type: "always".to_string(),
                            block_parameters: HashMap::from([
                                ("slot_index".to_string(), 1.into()),
                                ("trigger_model_name".to_string(), "tm1".into()),
                                ("trigger_block_name".to_string(), "tm1_always_001".into()),
                                ("branch_to_block_name".to_string(), "other_block".into()),
                            ]),
                            incoming: None,
                            outgoing: None,
                            block_position: BlockPosition { x: 0.0, y: 0.0 },
                            block_id: "tm1_always_001".to_string(),
                            block_error: None,
                            notes: "this is a test block".to_string(),
                        },
                        TriggerModelBlock {
                            block_type: "measure".to_string(),
                            block_parameters: HashMap::from([
                                ("slot_index".to_string(), 1.into()),
                                ("trigger_model_name".to_string(), "tm1".into()),
                                ("trigger_block_name".to_string(), "tm1_measure_001".into()),
                                ("channel_list".to_string(), vec![1].into()),
                                ("measure_count".to_string(), 5.into()),
                            ]),
                            incoming: None,
                            outgoing: None,
                            block_position: BlockPosition { x: 0.0, y: 0.0 },
                            block_id: "tm1_measure_001".to_string(),
                            block_error: None,
                            notes: "this is a test block".to_string(),
                        },
                    ],
                },
            )]),
            state_type: None,
        };

        let Ok(actual) = Script::from_state(&catalog, &input) else {
            panic!("should be able to create script");
        };

        let expected = Script {
            preamble: r#"-- Preamble Text
-- BEGIN GENERATED TRIGGER MODEL --"#
                .to_string(),
            postamble: r#"-- END GENERATED TRIGGER MODEL --
-- Postamble Text"#
                .to_string(),
            contents: r##"-- tm1
slot[1].trigger.model.create("tm1")
slot[1].trigger.model.addblock.branch.always("tm1", "tm1_always_001", "other_block")
slot[1].trigger.model.addblock.measure("tm1", "tm1_measure_001", { 1 }, 5)
-- slot[1].trigger.model.initiate("tm1")
"##
            .to_string(),
        };

        assert_eq!(expected, actual);
    }

    #[test]
    fn multiple_models_single_block() {
        let catalog = catalog();
        let slot_channel_list = slot_channel_list();

        let input = TriggerFlowState {
            catalog: None,
            slot_channel_list,
            models: IndexMap::from([
                (
                    "tm1".to_string(),
                    TriggerModelState {
                        slot_module: Some(Module::MSMU60_2),
                        model_error: vec![],
                        model_name: "tm1".to_string(),
                        slot_index: SlotIndex(1),
                        node_id: "localnode".to_string(),
                        blocks: vec![TriggerModelBlock {
                            block_type: "always".to_string(),
                            block_parameters: HashMap::from([
                                ("slot_index".to_string(), 1.into()),
                                ("trigger_model_name".to_string(), "tm1".into()),
                                ("trigger_block_name".to_string(), "tm1_always_001".into()),
                                ("branch_to_block_name".to_string(), "other_block".into()),
                            ]),
                            incoming: None,
                            outgoing: None,
                            block_position: BlockPosition { x: 0.0, y: 0.0 },
                            block_id: "tm1_always_001".to_string(),
                            block_error: None,
                            notes: "this is a test block".to_string(),
                        }],
                    },
                ),
                (
                    "tm2".to_string(),
                    TriggerModelState {
                        slot_module: Some(Module::MPSU50_2ST),
                        model_error: vec![],
                        model_name: "tm2".to_string(),
                        slot_index: SlotIndex(2),
                        node_id: "localnode".to_string(),
                        blocks: vec![TriggerModelBlock {
                            block_type: "measure".to_string(),
                            block_parameters: HashMap::from([
                                ("slot_index".to_string(), 2.into()),
                                ("trigger_model_name".to_string(), "tm2".into()),
                                ("trigger_block_name".to_string(), "tm2_measure_001".into()),
                                ("channel_list".to_string(), vec![1].into()),
                                ("measure_count".to_string(), 5.into()),
                            ]),
                            incoming: None,
                            outgoing: None,
                            block_position: BlockPosition { x: 0.0, y: 0.0 },
                            block_id: "tm2_measure_001".to_string(),
                            block_error: None,
                            notes: "this is a test block".to_string(),
                        }],
                    },
                ),
            ]),
            state_type: None,
        };

        let Ok(actual) = Script::from_state(&catalog, &input) else {
            panic!("should be able to create script");
        };

        let expected = Script {
            preamble: r#"-- Preamble Text
-- BEGIN GENERATED TRIGGER MODEL --"#
                .to_string(),
            postamble: r#"-- END GENERATED TRIGGER MODEL --
-- Postamble Text"#
                .to_string(),
            contents: r##"-- tm1
slot[1].trigger.model.create("tm1")
slot[1].trigger.model.addblock.branch.always("tm1", "tm1_always_001", "other_block")
-- slot[1].trigger.model.initiate("tm1")
-- tm2
slot[2].trigger.model.create("tm2")
slot[2].trigger.model.addblock.measure("tm2", "tm2_measure_001", { 1 }, 5)
-- slot[2].trigger.model.initiate("tm2")
"##
            .to_string(),
        };

        assert_eq!(expected, actual);
    }

    #[test]
    fn multiple_tm_multiple_blocks() {
        let catalog = catalog();
        let slot_channel_list = slot_channel_list();

        let input = TriggerFlowState {
            catalog: None,
            slot_channel_list,
            models: IndexMap::from([
                (
                    "tm1".to_string(),
                    TriggerModelState {
                        slot_module: Some(Module::MSMU60_2),
                        model_error: vec![],
                        model_name: "tm1".to_string(),
                        slot_index: SlotIndex(1),
                        node_id: "localnode".to_string(),
                        blocks: vec![
                            TriggerModelBlock {
                                block_type: "always".to_string(),
                                block_parameters: HashMap::from([
                                    ("slot_index".to_string(), 1.into()),
                                    ("trigger_model_name".to_string(), "tm1".into()),
                                    ("trigger_block_name".to_string(), "tm1_always_001".into()),
                                    ("branch_to_block_name".to_string(), "other_block".into()),
                                ]),
                                incoming: None,
                                outgoing: None,
                                block_position: BlockPosition { x: 0.0, y: 0.0 },
                                block_id: "tm1_always_001".to_string(),
                                block_error: None,
                                notes: "this is a test block".to_string(),
                            },
                            TriggerModelBlock {
                                block_type: "measure".to_string(),
                                block_parameters: HashMap::from([
                                    ("slot_index".to_string(), 1.into()),
                                    ("trigger_model_name".to_string(), "tm1".into()),
                                    ("trigger_block_name".to_string(), "tm1_measure_001".into()),
                                    ("channel_list".to_string(), vec![1].into()),
                                    ("measure_count".to_string(), 5.into()),
                                ]),
                                incoming: None,
                                outgoing: None,
                                block_position: BlockPosition { x: 0.0, y: 0.0 },
                                block_id: "tm1_measure_001".to_string(),
                                block_error: None,
                                notes: "this is a test block".to_string(),
                            },
                        ],
                    },
                ),
                (
                    "tm2".to_string(),
                    TriggerModelState {
                        slot_module: Some(Module::MPSU50_2ST),
                        model_error: vec![],
                        model_name: "tm2".to_string(),
                        slot_index: SlotIndex(2),
                        node_id: "localnode".to_string(),
                        blocks: vec![
                            TriggerModelBlock {
                                block_type: "always".to_string(),
                                block_parameters: HashMap::from([
                                    ("slot_index".to_string(), 2.into()),
                                    ("trigger_model_name".to_string(), "tm2".into()),
                                    ("trigger_block_name".to_string(), "tm2_always_001".into()),
                                    ("branch_to_block_name".to_string(), "other_block".into()),
                                ]),
                                incoming: None,
                                outgoing: None,
                                block_position: BlockPosition { x: 0.0, y: 0.0 },
                                block_id: "tm2_always_001".to_string(),
                                block_error: None,
                                notes: "this is a test block".to_string(),
                            },
                            TriggerModelBlock {
                                block_type: "measure".to_string(),
                                block_parameters: HashMap::from([
                                    ("slot_index".to_string(), 2.into()),
                                    ("trigger_model_name".to_string(), "tm2".into()),
                                    ("trigger_block_name".to_string(), "tm2_measure_001".into()),
                                    ("channel_list".to_string(), vec![1].into()),
                                ]),
                                incoming: None,
                                outgoing: None,
                                block_position: BlockPosition { x: 0.0, y: 0.0 },
                                block_id: "tm2_measure_001".to_string(),
                                block_error: None,
                                notes: "this is a test block".to_string(),
                            },
                        ],
                    },
                ),
            ]),
            state_type: None,
        };

        let Ok(actual) = Script::from_state(&catalog, &input) else {
            panic!("should be able to create script");
        };

        let expected = Script {
            preamble: r#"-- Preamble Text
-- BEGIN GENERATED TRIGGER MODEL --"#
                .to_string(),
            postamble: r#"-- END GENERATED TRIGGER MODEL --
-- Postamble Text"#
                .to_string(),
            contents: r##"-- tm1
slot[1].trigger.model.create("tm1")
slot[1].trigger.model.addblock.branch.always("tm1", "tm1_always_001", "other_block")
slot[1].trigger.model.addblock.measure("tm1", "tm1_measure_001", { 1 }, 5)
-- slot[1].trigger.model.initiate("tm1")
-- tm2
slot[2].trigger.model.create("tm2")
slot[2].trigger.model.addblock.branch.always("tm2", "tm2_always_001", "other_block")
slot[2].trigger.model.addblock.measure("tm2", "tm2_measure_001", { 1 })
-- slot[2].trigger.model.initiate("tm2")
"##
            .to_string(),
        };

        assert_eq!(expected, actual);
    }

    #[test]
    fn replace_generated_with_sentinels() {
        let catalog = catalog();
        let slot_channel_list = slot_channel_list();

        let initial = r#"-- Preamble Text
-- BEGIN GENERATED TRIGGER MODEL --
-- tm1
slot[1].trigger.model.create("tm1")
slot[1].trigger.model.addblock.branch.always("tm1", "tm1_always_001", "other_block")
-- slot[1].trigger.model.initiate("tm1")
-- END GENERATED TRIGGER MODEL --
-- Postamble Text
"#;
        let input = TriggerFlowState {
            catalog: None,
            slot_channel_list,
            models: IndexMap::from([(
                "tm2".to_string(),
                TriggerModelState {
                    slot_module: Some(Module::MPSU50_2ST),
                    model_error: vec![],
                    model_name: "tm2".to_string(),
                    slot_index: SlotIndex(2),
                    node_id: "localnode".to_string(),
                    blocks: vec![TriggerModelBlock {
                        block_type: "always".to_string(),
                        block_parameters: HashMap::from([
                            ("slot_index".to_string(), 2.into()),
                            ("trigger_model_name".to_string(), "tm2".into()),
                            ("trigger_block_name".to_string(), "tm2_always_001".into()),
                            ("branch_to_block_name".to_string(), "other_block".into()),
                        ]),
                        incoming: None,
                        outgoing: None,
                        block_position: BlockPosition { x: 0.0, y: 0.0 },
                        block_id: "tm2_always_001".to_string(),
                        block_error: None,
                        notes: "this is a test block".to_string(),
                    }],
                },
            )]),
            state_type: None,
        };

        let Ok(script) = Script::from_state(&catalog, &input) else {
            panic!("should be able to create script");
        };

        let actual = script.replace_generated(&catalog, &initial);

        let expected = r#"-- Preamble Text
-- BEGIN GENERATED TRIGGER MODEL --
-- tm2
slot[2].trigger.model.create("tm2")
slot[2].trigger.model.addblock.branch.always("tm2", "tm2_always_001", "other_block")
-- slot[2].trigger.model.initiate("tm2")
-- END GENERATED TRIGGER MODEL --
-- Postamble Text
"#;

        assert_eq!(expected, actual);
    }

    #[test]
    fn replace_generated_no_sentinels() {
        let catalog = catalog();
        let slot_channel_list = slot_channel_list();

        let initial = r#"-- Preamble Text
-- tm1
slot[1].trigger.model.create("tm1")
slot[1].trigger.model.addblock.branch.always("tm1", "tm1_always_001", "other_block")
-- slot[1].trigger.model.initiate("tm1")
-- Postamble Text
"#;
        let input = TriggerFlowState {
            catalog: None,
            slot_channel_list,
            models: IndexMap::from([(
                "tm2".to_string(),
                TriggerModelState {
                    slot_module: Some(Module::MPSU50_2ST),
                    model_error: vec![],
                    model_name: "tm2".to_string(),
                    slot_index: SlotIndex(2),
                    node_id: "localnode".to_string(),
                    blocks: vec![TriggerModelBlock {
                        block_type: "always".to_string(),
                        block_parameters: HashMap::from([
                            ("slot_index".to_string(), 2.into()),
                            ("trigger_model_name".to_string(), "tm2".into()),
                            ("trigger_block_name".to_string(), "tm2_always_001".into()),
                            ("branch_to_block_name".to_string(), "other_block".into()),
                        ]),
                        incoming: None,
                        outgoing: None,
                        block_position: BlockPosition { x: 0.0, y: 0.0 },
                        block_id: "tm2_always_001".to_string(),
                        block_error: None,
                        notes: "this is a test block".to_string(),
                    }],
                },
            )]),
            state_type: None,
        };

        let Ok(script) = Script::from_state(&catalog, &input) else {
            panic!("should be able to create script");
        };

        let actual = script.replace_generated(&catalog, &initial);

        //expect that no change happened to the script.
        let expected = r#"-- Preamble Text
-- tm1
slot[1].trigger.model.create("tm1")
slot[1].trigger.model.addblock.branch.always("tm1", "tm1_always_001", "other_block")
-- slot[1].trigger.model.initiate("tm1")
-- Postamble Text
"#;

        assert_eq!(expected, actual);
    }

    #[test]
    fn stale_model_is_skipped_with_comment() {
        let catalog = catalog();
        let slot_channel_list = slot_channel_list();

        // Missing snapshot -> `SystemConfig` blocking error.
        // Module mismatch alone is now a `ModuleChanged` warning and would not
        // trigger the skip path.
        let mut input = TriggerFlowState {
            slot_channel_list,
            catalog: None,
            models: IndexMap::from([(
                "tm1".to_string(),
                TriggerModelState {
                    slot_module: None,
                    model_error: vec![],
                    model_name: "tm1".to_string(),
                    slot_index: SlotIndex(1),
                    node_id: "localnode".to_string(),
                    blocks: vec![TriggerModelBlock {
                        block_type: "always".to_string(),
                        block_parameters: HashMap::from([
                            ("slot_index".to_string(), 1.into()),
                            ("trigger_model_name".to_string(), "tm1".into()),
                            ("trigger_block_name".to_string(), "tm1_always_001".into()),
                            ("branch_to_block_name".to_string(), "other_block".into()),
                        ]),
                        incoming: None,
                        outgoing: None,
                        block_position: BlockPosition { x: 0.0, y: 0.0 },
                        block_id: "tm1_always_001".to_string(),
                        block_error: None,
                        notes: "this is a test block".to_string(),
                    }],
                },
            )]),
            state_type: None,
        };
        input.recompute_all_model_errors();

        let Ok(script) = Script::from_state(&catalog, &input) else {
            panic!("should be able to create script");
        };

        // Skip marker present.
        assert!(
            script
                .contents
                .contains("-- model 'tm1' skipped: stale binding"),
            "expected skip marker in contents, got: {:?}",
            script.contents
        );
        // No TSP emission for the stale model.
        assert!(
            !script.contents.contains("trigger.model.create"),
            "expected no trigger.model.create for stale model, got: {:?}",
            script.contents
        );
    }
}
