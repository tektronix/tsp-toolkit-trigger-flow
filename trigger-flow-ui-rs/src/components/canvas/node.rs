//! One block on the canvas: the shape SVG (namespaced + filtered for the
//! block's visibility state) plus its input/output ports.

use std::collections::HashMap;

use dioxus::prelude::*;
use dioxus::web::WebEventExt;

use super::layout::NodeLayout;
use crate::services::store::{use_store, Side};
use crate::services::svg::{render_block_svg, visible_groups};
use crate::services::svg_cache;

/// Measured horizontal centre of `g.Arrow` as a fraction of the node width,
/// keyed by shape URL. Shared across every node using that shape.
pub static ARROW_CENTERS: GlobalSignal<HashMap<String, f64>> = Signal::global(HashMap::new);

fn measure_arrow(wrapper: &web_sys::Element, url: &str) {
    if ARROW_CENTERS.peek().contains_key(url) {
        return;
    }
    let Ok(Some(arrow)) = wrapper.query_selector("g.Arrow") else {
        return;
    };
    let host = wrapper.get_bounding_client_rect();
    let rect = arrow.get_bounding_client_rect();
    if host.width() <= 0.0 || rect.width() <= 0.0 {
        return;
    }
    let pct = (rect.left() + rect.width() / 2.0 - host.left()) / host.width();
    if pct.is_finite() {
        ARROW_CENTERS
            .write()
            .insert(url.to_string(), pct.clamp(0.0, 1.0));
    }
}

/// Shape SVG for one block. Re-renders only when the block's visible event
/// groups change or the shape finishes loading.
#[component]
fn BlockSvg(block_id: String, svg_url: Option<String>, width: f64, height: f64) -> Element {
    let store = use_store();
    let visible = {
        let s = store.read();
        s.block(&block_id).map(visible_groups).unwrap_or_default()
    };
    let Some(url) = svg_url else {
        return rsx! { div { class: "node-svg node-svg--missing", style: "width:{width}px;height:{height}px" } };
    };
    let loaded = svg_cache::get(&url);
    if loaded.is_none() {
        svg_cache::ensure_loaded(&url);
        return rsx! { div { class: "node-svg node-svg--loading", style: "width:{width}px;height:{height}px" } };
    }
    let text = loaded.unwrap().text;
    let html = render_block_svg(&text, &block_id, &visible);
    let measure_url = url.clone();
    rsx! {
        div {
            class: "node-svg",
            style: "width:{width}px;height:{height}px",
            dangerous_inner_html: "{html}",
            onmounted: move |e| {
                let el = e.as_web_event();
                measure_arrow(&el, &measure_url);
            },
        }
    }
}

#[component]
pub fn NodeView(
    node: NodeLayout,
    section_id: String,
    selected: bool,
    /// Visual override while the node is being dragged (section-relative).
    drag_pos: Option<(f64, f64)>,
    on_pointer_down: EventHandler<Event<MouseData>>,
    on_output_down: EventHandler<(Side, Event<MouseData>)>,
    on_input_up: EventHandler<Event<MouseData>>,
) -> Element {
    let (x, y) = drag_pos.unwrap_or((node.x, node.y));
    let mut class = String::from("node-wrapper");
    if selected {
        class.push_str(" node-wrapper--selected");
    }
    if node.has_error {
        class.push_str(" node-wrapper--error");
    }
    if drag_pos.is_some() {
        class.push_str(" node-wrapper--dragging");
    }
    let input_style = node.input_style();
    let input_class = if node.connector_pct.is_some() {
        "input-connector input-connector--svg"
    } else {
        "input-connector"
    };
    let category_class = node.catalog_label.replace(' ', "-");

    rsx! {
        div {
            class: "{class}",
            style: "left:{x}px;top:{y}px;width:{node.width}px;height:{node.height}px;--node-x:{x}px",
            title: "{node.error_tooltip}",
            role: "button",
            tabindex: "-1",
            aria_label: "{section_id}-{node.display_name}",
            "data-block-id": "{node.block_id}",
            "data-section-id": "{section_id}",
            onmousedown: move |e| {
                e.stop_propagation();
                on_pointer_down.call(e);
            },
            onmouseup: move |e| {
                on_input_up.call(e);
            },
            div { class: "node-content",
                div { class: "node-shape {category_class}",
                    BlockSvg {
                        block_id: node.block_id.clone(),
                        svg_url: node.svg_url.clone(),
                        width: node.width,
                        height: node.height,
                    }
                }
                div {
                    class: "{input_class}",
                    style: "{input_style}",
                    id: "{node.catalog_label}-input",
                    aria_label: "{node.catalog_label}-input",
                    onmouseup: move |e| {
                        on_input_up.call(e);
                    },
                }
                div {
                    class: "output-connector connector-right",
                    id: "{node.catalog_label}-output-right",
                    aria_label: "{node.catalog_label}-output-right",
                    onmousedown: move |e| {
                        e.stop_propagation();
                        on_output_down.call((Side::Right, e));
                    },
                }
                div {
                    class: "output-connector connector-left",
                    id: "{node.catalog_label}-output-left",
                    aria_label: "{node.catalog_label}-output-left",
                    onmousedown: move |e| {
                        e.stop_propagation();
                        on_output_down.call((Side::Left, e));
                    },
                }
            }
        }
    }
}
