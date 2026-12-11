//! The flow canvas: pan/zoom surface, model sections, draggable block
//! stack, wires and palette drop handling. Hand-rolled on plain HTML/SVG
//! so Dioxus owns the DOM end to end.

mod connection;
pub mod layout;
mod node;

use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;
use dioxus::web::WebEventExt;

use crate::components::palette::PALETTE_DRAG;
use crate::models::palette::{PaletteItem, ICON_ERROR_SVG};
use crate::models::wire::BlockPosition;
use crate::services::store::{use_store, AppState, Side, TemplateDrop};

use connection::{wire_geometry, ArrowMarkerDefs, ConnectionPreview, ConnectionView};
use layout::{
    compute_layout, indicator_top, insertion_index, section_at_x, SectionLayout, SECTION_WIDTH,
};
use node::{NodeView, ARROW_CENTERS};

const MIN_ZOOM: f64 = 0.25;
const MAX_ZOOM: f64 = 3.0;
const ZOOM_STEP: f64 = 1.1;

/// Ask the canvas to scroll a model's section to the left edge of the view.
pub static FOCUS_SECTION: GlobalSignal<Option<String>> = Signal::global(|| None);

/// A palette drop that still needs user input (a model or template
/// selections) before it can be materialised.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingDrop {
    pub item: PaletteItem,
    pub position: BlockPosition,
    /// Section the drop landed in, if any existed.
    pub model_name: Option<String>,
    pub insert_at: Option<usize>,
}

/// Materialise a drop. `forced_model` overrides the drop's own section (used
/// right after a model was created for it). Returns the selected block id.
pub fn complete_drop(
    state: &mut AppState,
    drop: &PendingDrop,
    forced_model: Option<String>,
    group_selections: Vec<String>,
) -> Option<String> {
    let model_name = forced_model
        .or_else(|| drop.model_name.clone())
        .or_else(|| group_selections.first().cloned())
        .or_else(|| {
            state
                .models
                .values()
                .min_by_key(|m| m.position_index)
                .map(|m| m.trigger_model_name.clone())
        })?;
    let insert_at = if Some(&model_name) == drop.model_name.as_ref() {
        drop.insert_at
    } else {
        None
    };
    if drop.item.is_template() {
        let ids = state.instantiate_template(&TemplateDrop {
            template_key: drop.item.catalog_label.to_string(),
            position: drop.position,
            starting_model: model_name,
            insertion_index: insert_at,
            group_selections,
        });
        let first = ids.first().cloned();
        if let Some(id) = &first {
            state.select_block(id);
        }
        first
    } else {
        let id = state.next_node_id();
        if state.add_block(
            &id,
            drop.item.catalog_label,
            drop.position,
            &model_name,
            insert_at,
        ) {
            state.select_block(&id);
            Some(id)
        } else {
            None
        }
    }
}

pub fn template_group_count(state: &AppState, item: &PaletteItem) -> usize {
    state
        .catalog
        .as_ref()
        .and_then(|c| c.templates.get(item.catalog_label))
        .map(|t| t.groups().len())
        .unwrap_or(1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    pan: (f64, f64),
    zoom: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            pan: (0.0, 0.0),
            zoom: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Interaction {
    Idle,
    Pan {
        start: (f64, f64),
        origin: (f64, f64),
    },
    NodeDrag {
        block_id: String,
        model_name: String,
        section_x: f64,
        height: f64,
        grab: (f64, f64),
        pos: (f64, f64),
        moved: bool,
    },
    Connect {
        source: String,
        side: Side,
        from: (f64, f64),
        to: (f64, f64),
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Indicator {
    model_name: String,
    position: usize,
}

#[component]
pub fn Canvas(
    on_request_model_modal: EventHandler<PendingDrop>,
    on_request_template_modal: EventHandler<PendingDrop>,
) -> Element {
    let mut store = use_store();
    let mut view = use_signal(View::default);
    let mut interaction = use_signal(|| Interaction::Idle);
    let mut indicator = use_signal(|| None::<Indicator>);
    let mut viewport = use_signal(|| None::<web_sys::Element>);

    let layout = use_memo(move || {
        let state = store.read();
        let arrows = ARROW_CENTERS.read();
        compute_layout(&state, &arrows, 0.0)
    });

    // Persist derived positions so recalls and the server see the same
    // coordinates the user does.
    use_effect(move || {
        let sections = layout.read();
        let mut updates = Vec::new();
        {
            let state = store.peek();
            for section in sections.iter() {
                for node in &section.nodes {
                    let abs = BlockPosition {
                        x: section.x + node.x,
                        y: node.y,
                    };
                    if state
                        .block(&node.block_id)
                        .is_some_and(|b| b.position != abs)
                    {
                        updates.push((node.block_id.clone(), abs));
                    }
                }
            }
        }
        if !updates.is_empty() {
            store.write().set_block_positions(&updates);
        }
    });

    use_effect(move || {
        let Some(model) = FOCUS_SECTION.read().clone() else {
            return;
        };
        let sections = layout.peek();
        if let Some(section) = sections.iter().find(|s| s.model_name == model) {
            let mut v = view.write();
            v.pan.0 = -section.x * v.zoom;
        }
        *FOCUS_SECTION.write() = None;
    });

    // Client -> canvas coordinate conversion.
    let to_canvas = move |client: (f64, f64)| -> (f64, f64) {
        let (left, top) = viewport
            .read()
            .as_ref()
            .map(|el| {
                let r = el.get_bounding_client_rect();
                (r.left(), r.top())
            })
            .unwrap_or((0.0, 0.0));
        let v = view.peek();
        (
            (client.0 - left - v.pan.0) / v.zoom,
            (client.1 - top - v.pan.1) / v.zoom,
        )
    };

    let mut compute_drag_indicator = move |block_id: &str, model_name: &str, center_y: f64| {
        let sections = layout.peek();
        let Some(section) = sections.iter().find(|s| s.model_name == model_name) else {
            indicator.set(None);
            return;
        };
        let Some(current) = section.node_index(block_id) else {
            indicator.set(None);
            return;
        };
        let idx = insertion_index(&section.nodes, Some(block_id), center_y);
        if idx == current {
            indicator.set(None);
            return;
        }
        let position = if idx > current { idx + 1 } else { idx };
        indicator.set(Some(Indicator {
            model_name: model_name.to_string(),
            position,
        }));
    };

    let on_background_down = move |e: Event<MouseData>| {
        let button = e.trigger_button();
        if !matches!(
            button,
            Some(MouseButton::Primary) | Some(MouseButton::Auxiliary)
        ) {
            return;
        }
        e.prevent_default();
        {
            let mut s = store.write();
            if !s.selected_connections.is_empty() {
                s.selected_connections.clear();
            }
        }
        let c = e.client_coordinates();
        interaction.set(Interaction::Pan {
            start: (c.x, c.y),
            origin: view.peek().pan,
        });
    };

    let on_move = move |e: Event<MouseData>| {
        let c = e.client_coordinates();
        let current = interaction.peek().clone();
        match current {
            Interaction::Idle => {}
            Interaction::Pan { start, origin } => {
                view.write().pan = (origin.0 + c.x - start.0, origin.1 + c.y - start.1);
            }
            Interaction::NodeDrag {
                block_id,
                model_name,
                section_x,
                height,
                grab,
                ..
            } => {
                let canvas = to_canvas((c.x, c.y));
                let pos = (canvas.0 - section_x - grab.0, canvas.1 - grab.1);
                compute_drag_indicator(&block_id, &model_name, pos.1 + height / 2.0);
                interaction.set(Interaction::NodeDrag {
                    block_id,
                    model_name,
                    section_x,
                    height,
                    grab,
                    pos,
                    moved: true,
                });
            }
            Interaction::Connect {
                source, side, from, ..
            } => {
                let to = to_canvas((c.x, c.y));
                interaction.set(Interaction::Connect {
                    source,
                    side,
                    from,
                    to,
                });
            }
        }
    };

    let finish = move |_e: Event<MouseData>| {
        let current = interaction.replace(Interaction::Idle);
        if let Interaction::NodeDrag {
            block_id, moved, ..
        } = current
        {
            let target = indicator.replace(None);
            if moved {
                if let Some(ind) = target {
                    store.write().reorder_block(&block_id, ind.position);
                }
            }
        }
    };

    let on_wheel = move |e: Event<WheelData>| {
        e.prevent_default();
        let delta = e.delta().strip_units().y;
        if delta == 0.0 {
            return;
        }
        let c = e.client_coordinates();
        let (left, top) = viewport
            .read()
            .as_ref()
            .map(|el| {
                let r = el.get_bounding_client_rect();
                (r.left(), r.top())
            })
            .unwrap_or((0.0, 0.0));
        let m = (c.x - left, c.y - top);
        let mut v = view.write();
        let factor = if delta < 0.0 {
            ZOOM_STEP
        } else {
            1.0 / ZOOM_STEP
        };
        let new_zoom = (v.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let ratio = new_zoom / v.zoom;
        v.pan = (m.0 - (m.0 - v.pan.0) * ratio, m.1 - (m.1 - v.pan.1) * ratio);
        v.zoom = new_zoom;
    };

    let on_key = move |e: Event<KeyboardData>| {
        if !matches!(e.key(), Key::Delete | Key::Backspace) {
            return;
        }
        e.prevent_default();
        let mut s = store.write();
        if !s.selected_connections.is_empty() {
            let ids = s.selected_connections.clone();
            s.delete_connections(&ids);
        } else if let Some(id) = s.selected_block.clone() {
            s.delete_blocks(&[id]);
        }
    };

    let on_drag_over = move |e: Event<DragData>| {
        e.prevent_default();
        if PALETTE_DRAG.peek().is_none() {
            return;
        }
        e.data_transfer().set_drop_effect("copy");
        let c = e.client_coordinates();
        let p = to_canvas((c.x, c.y));
        let sections = layout.peek();
        let next = section_at_x(&sections, p.0).map(|section| Indicator {
            model_name: section.model_name.clone(),
            position: insertion_index(&section.nodes, None, p.1),
        });
        if *indicator.peek() != next {
            indicator.set(next);
        }
    };

    let on_drag_leave = move |_e: Event<DragData>| {
        indicator.set(None);
    };

    let on_drop = move |e: Event<DragData>| {
        e.prevent_default();
        indicator.set(None);
        let Some(item) = PALETTE_DRAG.write().take() else {
            return;
        };
        let c = e.client_coordinates();
        let p = to_canvas((c.x, c.y));
        let (model_name, insert_at) = {
            let sections = layout.peek();
            match section_at_x(&sections, p.0) {
                Some(section) => (
                    Some(section.model_name.clone()),
                    Some(insertion_index(&section.nodes, None, p.1)),
                ),
                None => (None, None),
            }
        };
        let pending = PendingDrop {
            item,
            position: BlockPosition { x: p.0, y: p.1 },
            model_name,
            insert_at,
        };
        let groups = template_group_count(&store.peek(), &item);
        if item.is_template() && groups > 1 {
            on_request_template_modal.call(pending);
            return;
        }
        if pending.model_name.is_none() {
            on_request_model_modal.call(pending);
            return;
        }
        complete_drop(&mut store.write(), &pending, None, vec![]);
    };

    let sections = layout.read();
    let v = *view.read();
    let state = store.read();
    let wires = wire_geometry(&sections, &state.connections, &state.selected_connections);
    let selected_block = state.selected_block.clone();
    drop(state);
    let current_interaction = interaction.read().clone();
    let current_indicator = indicator.read().clone();

    let layer_width = sections
        .iter()
        .map(|s| s.x + SECTION_WIDTH)
        .fold(SECTION_WIDTH, f64::max);
    let layer_height = sections
        .first()
        .map(|s| s.height)
        .unwrap_or(layout::MIN_SECTION_HEIGHT);
    let transform = format!("translate({}px, {}px) scale({})", v.pan.0, v.pan.1, v.zoom);

    rsx! {
        div {
            class: "canvas-viewport",
            tabindex: "0",
            aria_label: "Trigger flow canvas",
            onmounted: move |e| viewport.set(Some(e.as_web_event())),
            onmousedown: on_background_down,
            onmousemove: on_move,
            onmouseup: finish,
            onmouseleave: finish,
            onwheel: on_wheel,
            onkeydown: on_key,
            ondragover: on_drag_over,
            ondragleave: on_drag_leave,
            ondrop: on_drop,
            div { class: "canvas-background" }
            div {
                class: "canvas-layer",
                style: "transform:{transform};width:{layer_width}px;height:{layer_height}px",
                if sections.is_empty() {
                    div {
                        id: "no-trigger-model-message",
                        class: "message-node",
                        style: "left:30px;top:30px",
                        aria_label: "Empty-Canvas-Block",
                        p { "No trigger models exist." }
                        p {
                            "Drag blocks from the left panel or create a model using the Model Settings button to start building your TriggerFlow."
                        }
                    }
                }
                for section in sections.iter() {
                    SectionView {
                        key: "{section.id}",
                        section: section.clone(),
                        selected_block: selected_block.clone(),
                        drag: match &current_interaction {
                            Interaction::NodeDrag { block_id, model_name, pos, moved: true, .. }
                                if model_name == &section.model_name => Some((block_id.clone(), *pos)),
                            _ => None,
                        },
                        indicator_position: current_indicator
                            .as_ref()
                            .filter(|i| i.model_name == section.model_name)
                            .map(|i| i.position),
                        on_node_down: {
                            let section_x = section.x;
                            move |(block_id, model_name, height, grab): (String, String, f64, (f64, f64))| {
                                store.write().select_block(&block_id);
                                interaction.set(Interaction::NodeDrag {
                                    block_id,
                                    model_name,
                                    section_x,
                                    height,
                                    grab,
                                    pos: (0.0, 0.0),
                                    moved: false,
                                });
                            }
                        },
                        on_output_down: move |(block_id, side, from): (String, Side, (f64, f64))| {
                            interaction.set(Interaction::Connect { source: block_id, side, from, to: from });
                        },
                        on_input_up: move |block_id: String| {
                            // Only a wire drop ends here; a block drag must bubble
                            // up to the viewport's mouseup so it can reorder.
                            if !matches!(&*interaction.peek(), Interaction::Connect { .. }) {
                                return;
                            }
                            if let Interaction::Connect { source, .. } = interaction.replace(Interaction::Idle) {
                                if source != block_id {
                                    store.write().create_connection(&source, &block_id);
                                }
                            }
                        },
                        to_canvas: move |client: (f64, f64)| to_canvas(client),
                    }
                }
                svg {
                    class: "connection-layer",
                    width: "{layer_width}",
                    height: "{layer_height}",
                    ArrowMarkerDefs {}
                    for wire in wires.iter() {
                        ConnectionView {
                            key: "{wire.id}",
                            wire: wire.clone(),
                            on_click: {
                                let id = wire.id.clone();
                                move |e: Event<MouseData>| {
                                    let mods = e.modifiers();
                                    let additive = mods.shift() || mods.ctrl() || mods.meta();
                                    store.write().toggle_connection_selection(&id, additive);
                                }
                            },
                        }
                    }
                    if let Interaction::Connect { side, from, to, .. } = &current_interaction {
                        ConnectionPreview { from: *from, to: *to, side: *side }
                    }
                }
            }
        }
    }
}

#[component]
fn SectionView(
    section: SectionLayout,
    selected_block: Option<String>,
    drag: Option<(String, (f64, f64))>,
    indicator_position: Option<usize>,
    on_node_down: EventHandler<(String, String, f64, (f64, f64))>,
    on_output_down: EventHandler<(String, Side, (f64, f64))>,
    on_input_up: EventHandler<String>,
    to_canvas: Callback<(f64, f64), (f64, f64)>,
) -> Element {
    let mut title_class = String::from("section-title");
    if section.has_system_config_error {
        title_class.push_str(" section-title--has-model-error");
    }
    let icon_class = if section.has_error {
        "title-btn-icon error-icon--has-error"
    } else {
        "title-btn-icon"
    };
    let section_x = section.x;

    rsx! {
        div {
            class: "section-group",
            style: "left:{section.x}px;top:0px;width:{SECTION_WIDTH}px;height:{section.height}px",
            "data-section-id": "{section.id}",
            aria_label: "Section-{section.model_name}",
            div { class: "{title_class}",
                div { class: "title-left",
                    span { class: "title-chip title-chip-primary", title: "{section.model_name}", "{section.model_name}" }
                    span { class: "title-chip", title: "{section.binding_label}", "{section.binding_label}" }
                }
                div { class: "title-right",
                    button {
                        r#type: "button",
                        class: "title-btn",
                        aria_label: "Model-Errors-{section.model_name}",
                        title: "{section.error_tooltip}",
                        span { class: "{icon_class}", dangerous_inner_html: ICON_ERROR_SVG }
                    }
                }
            }
            div { class: "section-body" }
            if let Some(position) = indicator_position {
                div {
                    class: "insert-indicator",
                    style: "top:{indicator_top(&section, position)}px",
                }
            }
            for node in section.nodes.iter() {
                NodeView {
                    key: "{node.block_id}",
                    node: node.clone(),
                    section_id: section.id.clone(),
                    selected: selected_block.as_deref() == Some(node.block_id.as_str()),
                    drag_pos: drag
                        .as_ref()
                        .filter(|(id, _)| id == &node.block_id)
                        .map(|(_, pos)| *pos),
                    on_pointer_down: {
                        let block_id = node.block_id.clone();
                        let model_name = node.model_name.clone();
                        let (nx, ny, nh) = (node.x, node.y, node.height);
                        move |e: Event<MouseData>| {
                            if e.trigger_button() != Some(MouseButton::Primary) {
                                return;
                            }
                            let c = e.client_coordinates();
                            let p = to_canvas.call((c.x, c.y));
                            let grab = (p.0 - section_x - nx, p.1 - ny);
                            on_node_down.call((block_id.clone(), model_name.clone(), nh, grab));
                        }
                    },
                    on_output_down: {
                        let block_id = node.block_id.clone();
                        let node = node.clone();
                        move |(side, _e): (Side, Event<MouseData>)| {
                            let (px, py) = node.output_point(side);
                            on_output_down.call((block_id.clone(), side, (section_x + px, py)));
                        }
                    },
                    on_input_up: {
                        let block_id = node.block_id.clone();
                        move |_e: Event<MouseData>| on_input_up.call(block_id.clone())
                    },
                }
            }
        }
    }
}
