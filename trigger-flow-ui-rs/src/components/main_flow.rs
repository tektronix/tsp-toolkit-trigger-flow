//! Top-level layout (port of `main-flow`): palette sidebar, canvas, block
//! parameter sidebar, and orchestration of the model/template dialogs.

use dioxus::prelude::*;

use crate::components::block_parameters::BlockParameters;
use crate::components::canvas::{
    complete_drop, template_group_count, Canvas, PendingDrop, FOCUS_SECTION,
};
use crate::components::controls::Banner;
use crate::components::modals::{
    EditModelModal, ModelModal, ModelSettingsModal, NewModel, TemplateModal,
};
use crate::components::palette::Palette;
use crate::services::store::use_store;
use crate::services::vscode;

/// Why the "New Model" dialog is open; decides what happens on create.
#[derive(Clone, Debug, PartialEq)]
enum ModelModalIntent {
    /// Opened from Model Settings: just create the model.
    Standalone,
    /// A palette drop landed on an empty canvas; finish it with the new model.
    ForDrop,
    /// "+ New Model" inside the template dialog for group `index`.
    ForTemplateGroup(usize),
}

#[derive(Clone, Debug, PartialEq)]
struct TemplateSelection {
    drop: PendingDrop,
    group_count: usize,
    selections: Vec<String>,
}

fn sorted_model_names(state: &crate::services::store::AppState) -> Vec<String> {
    let mut list: Vec<_> = state.models.values().collect();
    list.sort_by_key(|m| m.position_index);
    list.iter().map(|m| m.trigger_model_name.clone()).collect()
}

#[component]
fn ChevronIcon(left: bool) -> Element {
    let d = if left {
        "M15.41 7.41L14 6l-6 6 6 6 1.41-1.41L10.83 12z"
    } else {
        "M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z"
    };
    rsx! {
        svg { view_box: "0 0 24 24", width: "24", height: "24", "aria-hidden": "true",
            path { d: "{d}", fill: "currentColor" }
        }
    }
}

#[component]
pub fn MainFlow() -> Element {
    let mut store = use_store();
    let mut sidebar_collapsed = use_signal(|| false);
    let mut params_collapsed = use_signal(|| false);
    let mut show_settings = use_signal(|| false);
    let mut model_modal = use_signal(|| None::<ModelModalIntent>);
    let mut editing_model = use_signal(|| None::<String>);
    let mut pending_drop = use_signal(|| None::<PendingDrop>);
    let mut template = use_signal(|| None::<TemplateSelection>);

    // Selecting a block reveals the parameter panel if it was hidden.
    let selected = use_memo(move || store.read().selected_block.clone());
    use_effect(move || {
        if selected.read().is_some() && *params_collapsed.peek() {
            params_collapsed.set(false);
        }
    });

    let open_script = move |_| {
        store.read().sync();
        vscode::open_script();
    };

    let on_request_model_modal = move |drop: PendingDrop| {
        pending_drop.set(Some(drop));
        model_modal.set(Some(ModelModalIntent::ForDrop));
    };

    let on_request_template_modal = move |drop: PendingDrop| {
        let (group_count, models) = {
            let s = store.read();
            (template_group_count(&s, &drop.item), sorted_model_names(&s))
        };
        let selections = crate::components::modals::default_selections(&models, group_count);
        template.set(Some(TemplateSelection {
            drop,
            group_count,
            selections,
        }));
    };

    let on_model_create = move |m: NewModel| {
        let intent = model_modal.replace(None);
        let created = store.write().new_model(&m.name, m.slot_index, &m.node_id);
        match intent {
            Some(ModelModalIntent::ForDrop) => {
                if let Some(drop) = pending_drop.replace(None) {
                    complete_drop(&mut store.write(), &drop, Some(created.clone()), vec![]);
                }
            }
            Some(ModelModalIntent::ForTemplateGroup(index)) => {
                if let Some(t) = template.write().as_mut() {
                    if index < t.selections.len() {
                        t.selections[index] = created.clone();
                    }
                }
            }
            Some(ModelModalIntent::Standalone) | None => {}
        }
        *FOCUS_SECTION.write() = Some(created);
    };

    let on_model_cancel = move |_| {
        let intent = model_modal.replace(None);
        if intent == Some(ModelModalIntent::ForDrop) {
            pending_drop.set(None);
        }
    };

    let on_template_confirm = move |_| {
        if let Some(t) = template.replace(None) {
            let first = t.selections.first().cloned();
            complete_drop(&mut store.write(), &t.drop, first, t.selections);
        }
    };

    let sidebar_class = if sidebar_collapsed() {
        "palette-sidebar collapsed"
    } else {
        "palette-sidebar"
    };
    let params_class = if params_collapsed() {
        "parameters-sidebar collapsed"
    } else {
        "parameters-sidebar"
    };
    let template_view = template.read().clone();

    rsx! {
        div { class: "main-flow-container",
            aside { class: "{sidebar_class}", aria_label: "Left-panel",
                div { class: "collapse-btn-header",
                    div { class: "header-left-buttons",
                        button {
                            r#type: "button",
                            class: "action-btn",
                            aria_label: "ModelSettings",
                            title: "Model Settings",
                            onclick: move |_| show_settings.set(true),
                            "Model Settings"
                        }
                        button {
                            r#type: "button",
                            class: "action-btn",
                            aria_label: "OpenScript",
                            title: "Open Script",
                            onclick: open_script,
                            "Open Script"
                        }
                    }
                    button {
                        r#type: "button",
                        class: "collapse-btn",
                        aria_label: "left-panel-collapse-button",
                        title: if sidebar_collapsed() { "Show Panel" } else { "Hide Panel" },
                        onclick: move |_| sidebar_collapsed.toggle(),
                        ChevronIcon { left: !sidebar_collapsed() }
                    }
                }
                if !sidebar_collapsed() {
                    Palette {}
                }
            }
            main { class: "canvas-area",
                Banner {}
                Canvas { on_request_model_modal, on_request_template_modal }

                if let Some(t) = template_view {
                    TemplateModal {
                        template_name: t.drop.item.label.to_string(),
                        group_count: t.group_count,
                        selections: t.selections.clone(),
                        on_select: move |(i, v): (usize, String)| {
                            if let Some(t) = template.write().as_mut() {
                                if i < t.selections.len() {
                                    t.selections[i] = v;
                                }
                            }
                        },
                        on_new_model: move |i: usize| model_modal.set(Some(ModelModalIntent::ForTemplateGroup(i))),
                        on_confirm: on_template_confirm,
                        on_cancel: move |_| template.set(None),
                    }
                }
                if show_settings() {
                    ModelSettingsModal {
                        on_close: move |_| show_settings.set(false),
                        on_add: move |_| {
                            show_settings.set(false);
                            model_modal.set(Some(ModelModalIntent::Standalone));
                        },
                        on_edit: move |name: String| {
                            show_settings.set(false);
                            editing_model.set(Some(name));
                        },
                        on_delete: move |name: String| store.write().remove_model(&name),
                    }
                }
                if let Some(name) = editing_model() {
                    EditModelModal {
                        model_name: name.clone(),
                        on_cancel: move |_| editing_model.set(None),
                        on_save: move |(slot, node): (u32, String)| {
                            store.write().rebind_model_slot(&name, slot, &node);
                            editing_model.set(None);
                        },
                    }
                }
                if model_modal().is_some() {
                    ModelModal { on_cancel: on_model_cancel, on_create: on_model_create }
                }
            }
            aside { class: "{params_class}", aria_label: "Block-parameters-sidebar",
                div { class: "collapse-btn-header parameters-collapse-header",
                    button {
                        r#type: "button",
                        class: "parameters-collapse-btn",
                        aria_label: "right-panel-collapse-button",
                        title: if params_collapsed() { "Show Panel" } else { "Hide Panel" },
                        onclick: move |_| params_collapsed.toggle(),
                        ChevronIcon { left: params_collapsed() }
                    }
                }
                if !params_collapsed() {
                    BlockParameters {}
                }
            }
        }
    }
}
