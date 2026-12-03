//! Pure layout of the canvas: one vertical section per trigger model, blocks
//! stacked top-to-bottom in model order. Nothing here touches the DOM; the
//! only measured input is the horizontal centre of each shape's arrow, which
//! decides where the block sits inside its section.

use std::collections::HashMap;

use crate::models::palette::canvas_svg_for;
use crate::services::store::{AppState, Side};
use crate::services::svg_cache;

pub const SECTION_WIDTH: f64 = 400.0;
pub const SECTION_TOP_PADDING: f64 = 58.0;
pub const STACK_GAP: f64 = 12.0;
pub const DEFAULT_NODE_WIDTH: f64 = 160.0;
pub const DEFAULT_NODE_HEIGHT: f64 = 88.0;
pub const MIN_SECTION_HEIGHT: f64 = 2000.0;
/// Horizontal position every block's arrow is aligned to within a section.
pub const ARROW_ALIGN_X: f64 = 200.0;

#[derive(Clone, Debug, PartialEq)]
pub struct NodeLayout {
    pub block_id: String,
    pub model_name: String,
    pub catalog_label: String,
    pub display_name: String,
    pub svg_url: Option<String>,
    /// Position relative to the owning section.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// `g.Connector` position as a fraction of the node box, when the shape has one.
    pub connector_pct: Option<(f64, f64)>,
    pub input_side: Side,
    pub has_error: bool,
    pub error_tooltip: String,
}

impl NodeLayout {
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn center_y(&self) -> f64 {
        self.y + self.height / 2.0
    }

    /// Output port location (section-relative) for the given side.
    pub fn output_point(&self, side: Side) -> (f64, f64) {
        let y = self.y + self.height * 0.4;
        match side {
            Side::Left => (self.x, y),
            Side::Right => (self.x + self.width, y),
        }
    }

    /// Input port location (section-relative).
    pub fn input_point(&self) -> (f64, f64) {
        match self.connector_pct {
            Some((px, py)) => (self.x + px * self.width, self.y + py * self.height),
            None => self.output_point(self.input_side),
        }
    }

    /// Input port position as CSS percentages of the node box.
    pub fn input_style(&self) -> String {
        match self.connector_pct {
            Some((px, py)) => format!("left:{:.2}%;top:{:.2}%", px * 100.0, py * 100.0),
            None => match self.input_side {
                Side::Left => "left:0%;top:40%".to_string(),
                Side::Right => "left:100%;top:40%".to_string(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SectionLayout {
    pub id: String,
    pub model_name: String,
    pub binding_label: String,
    pub x: f64,
    pub height: f64,
    /// Blocking `system_config` error: tints the whole header.
    pub has_system_config_error: bool,
    pub has_error: bool,
    pub error_tooltip: String,
    pub nodes: Vec<NodeLayout>,
}

impl SectionLayout {
    pub fn node(&self, block_id: &str) -> Option<&NodeLayout> {
        self.nodes.iter().find(|n| n.block_id == block_id)
    }

    pub fn node_index(&self, block_id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.block_id == block_id)
    }
}

/// Measured arrow centre (fraction of node width) per shape URL.
pub type ArrowMetrics = HashMap<String, f64>;

fn node_x(width: f64, arrow_pct: Option<f64>) -> f64 {
    let max_x = (SECTION_WIDTH - width).max(0.0);
    match arrow_pct {
        Some(pct) => (ARROW_ALIGN_X - pct * width).clamp(0.0, max_x),
        None => max_x / 2.0,
    }
}

pub fn compute_layout(
    state: &AppState,
    arrows: &ArrowMetrics,
    canvas_height: f64,
) -> Vec<SectionLayout> {
    let mut models: Vec<_> = state.models.values().collect();
    models.sort_by_key(|m| m.position_index);
    let section_height = canvas_height.max(MIN_SECTION_HEIGHT);

    models
        .into_iter()
        .map(|model| {
            let mut y = SECTION_TOP_PADDING;
            let nodes = model
                .blocks
                .iter()
                .map(|block| {
                    let svg_url = canvas_svg_for(&block.kind).map(|a| a.to_string());
                    let loaded = svg_url.as_deref().and_then(svg_cache::get);
                    let (width, height, connector_pct) = match &loaded {
                        Some(l) => {
                            let g = l.geometry;
                            let w = if g.width > 0.0 { g.width } else { g.view_box.2 };
                            let h = if g.height > 0.0 {
                                g.height
                            } else {
                                g.view_box.3
                            };
                            (
                                if w > 0.0 { w } else { DEFAULT_NODE_WIDTH },
                                if h > 0.0 { h } else { DEFAULT_NODE_HEIGHT },
                                g.connector_pct,
                            )
                        }
                        None => (DEFAULT_NODE_WIDTH, DEFAULT_NODE_HEIGHT, None),
                    };
                    let arrow = svg_url.as_deref().and_then(|u| arrows.get(u).copied());
                    let (has_error, error_tooltip) = state.block_error_summary(&block.block_id);
                    let node = NodeLayout {
                        block_id: block.block_id.clone(),
                        model_name: model.trigger_model_name.clone(),
                        catalog_label: block.kind.clone(),
                        display_name: block.display_name(),
                        svg_url,
                        x: node_x(width, arrow),
                        y,
                        width,
                        height,
                        connector_pct,
                        input_side: state.input_direction(&block.kind),
                        has_error,
                        error_tooltip,
                    };
                    y += height + STACK_GAP;
                    node
                })
                .collect();
            let (has_error, error_tooltip) = state.model_error_summary(&model.trigger_model_name);
            SectionLayout {
                id: model.section_id.clone(),
                model_name: model.trigger_model_name.clone(),
                binding_label: model.binding_label(),
                x: model.position_index as f64 * SECTION_WIDTH,
                height: section_height,
                has_system_config_error: model.has_system_config_error(),
                has_error,
                error_tooltip,
                nodes,
            }
        })
        .collect()
}

/// Index at which a block whose vertical centre is `center_y` would be
/// inserted into `nodes` (midpoint rule), ignoring `exclude`.
pub fn insertion_index(nodes: &[NodeLayout], exclude: Option<&str>, center_y: f64) -> usize {
    nodes
        .iter()
        .filter(|n| Some(n.block_id.as_str()) != exclude)
        .take_while(|n| n.center_y() < center_y)
        .count()
}

/// Section-relative `top` of the insertion indicator for `position`.
pub fn indicator_top(section: &SectionLayout, position: usize) -> f64 {
    let nodes = &section.nodes;
    if nodes.is_empty() {
        return SECTION_TOP_PADDING;
    }
    let position = position.min(nodes.len());
    if position == 0 {
        return (nodes[0].y - STACK_GAP / 2.0).max(SECTION_TOP_PADDING);
    }
    nodes[position - 1].bottom() + STACK_GAP / 2.0
}

/// Section whose horizontal range contains `x`, else the nearest one.
pub fn section_at_x(sections: &[SectionLayout], x: f64) -> Option<&SectionLayout> {
    sections
        .iter()
        .find(|s| x >= s.x && x < s.x + SECTION_WIDTH)
        .or_else(|| {
            sections.iter().min_by(|a, b| {
                let da = (a.x + SECTION_WIDTH / 2.0 - x).abs();
                let db = (b.x + SECTION_WIDTH / 2.0 - x).abs();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, y: f64, h: f64) -> NodeLayout {
        NodeLayout {
            block_id: id.into(),
            model_name: "m".into(),
            catalog_label: "measure".into(),
            display_name: id.into(),
            svg_url: None,
            x: 0.0,
            y,
            width: 100.0,
            height: h,
            connector_pct: None,
            input_side: Side::Right,
            has_error: false,
            error_tooltip: String::new(),
        }
    }

    #[test]
    fn insertion_uses_midpoints_and_skips_excluded() {
        let nodes = vec![
            node("a", 58.0, 100.0),
            node("b", 170.0, 100.0),
            node("c", 282.0, 100.0),
        ];
        assert_eq!(insertion_index(&nodes, None, 0.0), 0);
        assert_eq!(insertion_index(&nodes, None, 150.0), 1);
        assert_eq!(insertion_index(&nodes, None, 1000.0), 3);
        assert_eq!(insertion_index(&nodes, Some("a"), 150.0), 0);
        assert_eq!(insertion_index(&nodes, Some("a"), 250.0), 1);
    }

    #[test]
    fn node_x_aligns_arrow() {
        assert_eq!(node_x(190.0, Some(0.5)), 105.0);
        assert_eq!(node_x(190.0, None), 105.0);
        assert_eq!(node_x(390.0, Some(0.0)), 10.0);
        assert_eq!(node_x(390.0, Some(1.0)), 0.0);
    }
}
