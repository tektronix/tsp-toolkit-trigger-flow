//! Connection wires. Drawn as orthogonal segments from the source block's
//! output port to the target block's input port, with the arrow head at the
//! source end (matching the original editor).

use dioxus::prelude::*;

use super::layout::{NodeLayout, SectionLayout};
use crate::services::store::{Connection, Side};

const STUB: f64 = 24.0;
pub const ARROW_MARKER_ID: &str = "tf-connection-arrow";

#[derive(Clone, Debug, PartialEq)]
pub struct WireGeometry {
    pub id: String,
    pub path: String,
    pub selected: bool,
}

/// Absolute canvas coordinates of a node's ports.
fn absolute(section: &SectionLayout, (x, y): (f64, f64)) -> (f64, f64) {
    (section.x + x, y)
}

fn find_node<'a>(
    sections: &'a [SectionLayout],
    block_id: &str,
) -> Option<(&'a SectionLayout, &'a NodeLayout)> {
    sections
        .iter()
        .find_map(|s| s.node(block_id).map(|n| (s, n)))
}

pub fn segment_path(from: (f64, f64), to: (f64, f64), side: Side) -> String {
    let (x1, y1) = from;
    let (x2, y2) = to;
    let turn_x = match side {
        Side::Left => x1.min(x2) - STUB,
        Side::Right => x1.max(x2) + STUB,
    };
    format!("M{x1:.1},{y1:.1} H{turn_x:.1} V{y2:.1} H{x2:.1}")
}

pub fn wire_geometry(
    sections: &[SectionLayout],
    connections: &[Connection],
    selected: &[String],
) -> Vec<WireGeometry> {
    connections
        .iter()
        .filter_map(|c| {
            let side = if c.output_id.ends_with("-out-left") {
                Side::Left
            } else {
                Side::Right
            };
            let (src_section, src) = find_node(sections, c.source_block_id())?;
            let (dst_section, dst) = find_node(sections, c.target_block_id())?;
            let from = absolute(src_section, src.output_point(side));
            let to = absolute(dst_section, dst.input_point());
            Some(WireGeometry {
                id: c.id.clone(),
                path: segment_path(from, to, side),
                selected: selected.contains(&c.id),
            })
        })
        .collect()
}

#[component]
pub fn ArrowMarkerDefs() -> Element {
    rsx! {
        defs {
            marker {
                id: "{ARROW_MARKER_ID}",
                "markerWidth": "12",
                "markerHeight": "12",
                "refX": "0",
                "refY": "6",
                orient: "auto",
                "markerUnits": "userSpaceOnUse",
                path { d: "M0,6 L10,0 L10,12 Z", fill: "currentColor" }
            }
        }
    }
}

#[component]
pub fn ConnectionView(wire: WireGeometry, on_click: EventHandler<Event<MouseData>>) -> Element {
    let class = if wire.selected {
        "connection connection--selected"
    } else {
        "connection"
    };
    rsx! {
        g {
            class: "{class}",
            "data-connection-id": "{wire.id}",
            path {
                class: "connection__hit",
                d: "{wire.path}",
                onclick: move |e| {
                    e.stop_propagation();
                    on_click.call(e);
                },
            }
            path {
                class: "connection__line",
                d: "{wire.path}",
                "marker-start": "url(#{ARROW_MARKER_ID})",
            }
        }
    }
}

#[component]
pub fn ConnectionPreview(from: (f64, f64), to: (f64, f64), side: Side) -> Element {
    let d = segment_path(from, to, side);
    rsx! {
        path { class: "connection__preview", d: "{d}" }
    }
}
