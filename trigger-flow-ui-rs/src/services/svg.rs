//! Canvas SVG processing (port of the `appSvgIdNamespace` directive and the
//! `resolveSvgVisibilityGroups` rules in `canvas.ts`).
//!
//! The shape SVGs ship every possible event decoration as a `<g id="…">`
//! group. Angular toggled a `hidden` class on those groups after mount; here
//! the markup is rewritten before it reaches the DOM and hidden subtrees are
//! dropped entirely, which matters because the event-bearing shapes weigh in
//! at several megabytes.

use std::collections::HashSet;

use serde_json::Value;

use crate::models::block::CanvasBlock;

const EVENT_TYPES: [&str; 7] = [
    "DigitalIO",
    "TSPLink",
    "Notify",
    "Blender",
    "Generator",
    "Timer",
    "AtLimit",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SvgGeometry {
    pub width: f64,
    pub height: f64,
    /// `(x, y, w, h)` of the viewBox, or the width/height when absent.
    pub view_box: (f64, f64, f64, f64),
    /// Position of the `g.Connector` circle as a fraction of the box.
    pub connector_pct: Option<(f64, f64)>,
    pub has_arrow: bool,
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut search = tag;
    loop {
        let idx = search.find(name)?;
        let before_ok = idx == 0
            || search[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace());
        let rest = &search[idx + name.len()..];
        if before_ok {
            if let Some(rest) = rest.strip_prefix("=\"") {
                let end = rest.find('"')?;
                return Some(&rest[..end]);
            }
        }
        search = &search[idx + name.len()..];
    }
}

fn parse_num(s: &str) -> Option<f64> {
    s.trim().trim_end_matches("px").parse::<f64>().ok()
}

fn tag_at(text: &str, start: usize) -> Option<&str> {
    let rest = &text[start..];
    let end = rest.find('>')?;
    Some(&rest[..=end])
}

pub fn parse_geometry(svg: &str) -> SvgGeometry {
    let mut geo = SvgGeometry::default();
    let Some(svg_start) = svg.find("<svg") else {
        return geo;
    };
    let Some(root) = tag_at(svg, svg_start) else {
        return geo;
    };
    geo.width = attr(root, "width").and_then(parse_num).unwrap_or(0.0);
    geo.height = attr(root, "height").and_then(parse_num).unwrap_or(0.0);
    let vb: Vec<f64> = attr(root, "viewBox")
        .map(|v| {
            v.split(|c: char| c.is_whitespace() || c == ',')
                .filter(|p| !p.is_empty())
                .filter_map(|p| p.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    geo.view_box = if vb.len() == 4 && vb[2] > 0.0 && vb[3] > 0.0 {
        (vb[0], vb[1], vb[2], vb[3])
    } else {
        (0.0, 0.0, geo.width, geo.height)
    };
    geo.has_arrow = svg.contains("class=\"Arrow\"");

    if let Some(idx) = svg.find("<g class=\"Connector\"") {
        let after = &svg[idx..];
        if let Some(circle_idx) = after.find("<circle") {
            if let Some(circle) = tag_at(after, circle_idx) {
                let cx = attr(circle, "cx").and_then(parse_num);
                let cy = attr(circle, "cy").and_then(parse_num);
                let (vx, vy, vw, vh) = geo.view_box;
                if let (Some(cx), Some(cy)) = (cx, cy) {
                    if vw > 0.0 && vh > 0.0 {
                        geo.connector_pct = Some(((cx - vx) / vw, (cy - vy) / vh));
                    }
                }
            }
        }
    }
    geo
}

fn is_event_segment(s: &str) -> bool {
    matches!(s, "Event1" | "Event2" | "Event3" | "Event4")
}

fn is_any_all(s: &str) -> bool {
    matches!(s, "EventsAll" | "EventsAny")
}

fn in_range(s: &str, lo: u32, hi: u32) -> bool {
    s.parse::<u32>().is_ok_and(|n| (lo..=hi).contains(&n))
}

fn is_suffix(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix('_') {
        return in_range(rest, 1, 18);
    }
    let Some(rest) = s.strip_prefix('s') else {
        return false;
    };
    if let Some((slot, ch)) = rest.split_once('c') {
        return in_range(slot, 1, 3) && in_range(ch, 1, 2);
    }
    if let Some((slot, id)) = rest.split_once("id") {
        return in_range(slot, 1, 3) && in_range(id, 1, 16);
    }
    false
}

/// Membership test equivalent to Angular's enumerated `DEFAULT_HIDDEN_SELECTORS`.
pub fn is_default_hidden(id: &str) -> bool {
    let parts: Vec<&str> = id.split('+').collect();
    let mut i = 0;
    let has_any_all = parts.first().is_some_and(|p| is_any_all(p));
    if has_any_all {
        i += 1;
    }
    if parts.len() == i {
        return has_any_all;
    }
    if !is_event_segment(parts[i]) {
        return false;
    }
    i += 1;
    if parts.len() == i {
        return true;
    }
    if !EVENT_TYPES.contains(&parts[i]) {
        return false;
    }
    i += 1;
    if parts.len() == i {
        return true;
    }
    parts.len() == i + 1 && is_suffix(parts[i])
}

fn param_str(params: &Value, key: &str) -> Option<String> {
    let v = params.get(key)?;
    let s = crate::models::wire::value_to_string(v);
    if s.is_empty() || s == "0" || s == "false" {
        None
    } else {
        Some(s)
    }
}

fn visible_groups_for_event(
    event_type: &str,
    event: &Value,
    parent: &str,
    out: &mut HashSet<String>,
) {
    let Some(params) = event.get("params") else {
        return;
    };
    let (kind, suffix) = match event_type {
        "event_at_limit" => (
            "AtLimit",
            match (
                param_str(params, "slot_index"),
                param_str(params, "channel_index"),
            ) {
                (Some(s), Some(c)) => Some(format!("s{s}c{c}")),
                _ => None,
            },
        ),
        "event_tsplink" => (
            "TSPLink",
            param_str(params, "trigger_line").map(|v| format!("_{v}")),
        ),
        "event_timer" => (
            "Timer",
            param_str(params, "trigger_timer_number").map(|v| format!("_{v}")),
        ),
        "event_generator" => (
            "Generator",
            param_str(params, "generator_number").map(|v| format!("_{v}")),
        ),
        "event_digio" => (
            "DigitalIO",
            param_str(params, "digio_trigger_line").map(|v| format!("_{v}")),
        ),
        "event_notify_n" => (
            "Notify",
            match (
                param_str(params, "slot_index"),
                param_str(params, "notify_event_number"),
            ) {
                (Some(s), Some(n)) => Some(format!("s{s}id{n}")),
                _ => None,
            },
        ),
        _ => return,
    };
    out.insert(format!("{parent}+{kind}"));
    if let Some(suffix) = suffix {
        out.insert(format!("{parent}+{kind}+{suffix}"));
    }
}

/// Group ids (un-namespaced) that must be visible for this block's state.
pub fn visible_groups(block: &CanvasBlock) -> HashSet<String> {
    let mut out = HashSet::new();
    match block.kind.as_str() {
        "notify" | "on event" => {
            let Some(event) = block.param("event_id").map(|p| &p.value) else {
                return out;
            };
            if let Some(kind) = event.get("type").and_then(Value::as_str) {
                out.insert("Event1".to_string());
                visible_groups_for_event(kind, event, "Event1", &mut out);
            }
        }
        "wait on event" => {
            let logic = block
                .param("Logic")
                .and_then(|p| p.value.as_str())
                .map(|l| if l == "AND" { "EventsAny" } else { "EventsAll" });
            let Some(logic) = logic else {
                return out;
            };
            out.insert(logic.to_string());
            if let Some(events) = block.param("event").and_then(|p| p.value.as_array()) {
                let mut count = 0;
                for event in events {
                    let Some(kind) = event.get("type").and_then(Value::as_str) else {
                        continue;
                    };
                    count += 1;
                    if count > 4 {
                        continue;
                    }
                    let parent = format!("{logic}+Event{count}");
                    out.insert(parent.clone());
                    visible_groups_for_event(kind, event, &parent, &mut out);
                }
            }
        }
        _ => {}
    }
    out
}

fn is_hidden_group(id: Option<&str>, class: Option<&str>, visible: &HashSet<String>) -> bool {
    let Some(id) = id else {
        return false;
    };
    if visible.contains(id) {
        return false;
    }
    if is_default_hidden(id) {
        return true;
    }
    class.is_some_and(|c| c.split_whitespace().any(|t| t == "hidden"))
}

/// Rewrite a shape SVG for one block: namespace ids with `{block_id}+`,
/// drop every hidden group and strip pre-existing `hidden` classes from the
/// groups that remain.
pub fn render_block_svg(svg: &str, block_id: &str, visible: &HashSet<String>) -> String {
    let mut out = String::with_capacity(svg.len().min(64 * 1024));
    let bytes = svg.as_bytes();
    let mut pos = 0;
    while pos < svg.len() {
        let Some(rel) = svg[pos..].find('<') else {
            out.push_str(&svg[pos..]);
            break;
        };
        let tag_start = pos + rel;
        out.push_str(&svg[pos..tag_start]);
        let rest = &svg[tag_start..];

        if rest.starts_with("<!--") {
            let end = rest.find("-->").map(|e| e + 3).unwrap_or(rest.len());
            pos = tag_start + end;
            continue;
        }
        let Some(tag_end) = rest.find('>') else {
            out.push_str(rest);
            break;
        };
        let tag = &rest[..=tag_end];
        let is_group_open =
            tag.starts_with("<g") && bytes[tag_start + 2].is_ascii_whitespace() || tag == "<g>";
        if !is_group_open {
            out.push_str(tag);
            pos = tag_start + tag_end + 1;
            continue;
        }

        let id = attr(tag, "id");
        let class = attr(tag, "class");
        if is_hidden_group(id, class, visible) && !tag.ends_with("/>") {
            // Skip to the matching </g>.
            let mut depth = 1usize;
            let mut cursor = tag_start + tag_end + 1;
            while depth > 0 {
                let Some(rel) = svg[cursor..].find('<') else {
                    cursor = svg.len();
                    break;
                };
                let at = cursor + rel;
                let after = &svg[at..];
                if after.starts_with("</g") {
                    depth -= 1;
                    cursor = at + after.find('>').map(|e| e + 1).unwrap_or(after.len());
                } else if after.starts_with("<g")
                    && after
                        .as_bytes()
                        .get(2)
                        .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
                {
                    let end = after.find('>').map(|e| e + 1).unwrap_or(after.len());
                    if !after[..end].ends_with("/>") {
                        depth += 1;
                    }
                    cursor = at + end;
                } else if after.starts_with("<!--") {
                    cursor = at + after.find("-->").map(|e| e + 3).unwrap_or(after.len());
                } else {
                    cursor = at + after.find('>').map(|e| e + 1).unwrap_or(after.len());
                }
            }
            pos = cursor;
            continue;
        }

        let mut rewritten = tag.to_string();
        if let Some(id) = id {
            let block_id = block_id
                 .replace('&', "&amp;")
                 .replace('"', "&quot;")
                 .replace('<', "&lt;")
                 .replace('>', "&gt;");
            rewritten = rewritten.replacen(
                &format!("id=\"{id}\""),
                &format!("id=\"{block_id}+{id}\""),
                1,
            );
        }
        if let Some(class) = class {
            if class.split_whitespace().any(|t| t == "hidden") {
                let cleaned: Vec<&str> = class
                    .split_whitespace()
                    .filter(|t| *t != "hidden")
                    .collect();
                rewritten = rewritten.replacen(
                    &format!("class=\"{class}\""),
                    &format!("class=\"{}\"", cleaned.join(" ")),
                    1,
                );
            }
        }
        out.push_str(&rewritten);
        pos = tag_start + tag_end + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hidden_membership() {
        assert!(is_default_hidden("EventsAll"));
        assert!(is_default_hidden("Event2"));
        assert!(is_default_hidden("EventsAny+Event4"));
        assert!(is_default_hidden("Event1+Notify"));
        assert!(is_default_hidden("Event1+Notify+s3id16"));
        assert!(is_default_hidden("EventsAll+Event1+AtLimit+s1c2"));
        assert!(is_default_hidden("Event1+Timer+_18"));
        assert!(!is_default_hidden("Event1+Notify+s1id1+Notify"));
        assert!(!is_default_hidden("Event5"));
        assert!(!is_default_hidden("Event1+Timer+_19"));
        assert!(!is_default_hidden("Arrow"));
    }

    #[test]
    fn strips_hidden_groups() {
        let svg = r#"<svg viewBox="0 0 10 10"><g class="Event1" id="Event1"><g class="Notify hidden" id="Event1+Notify"><path/></g><g class="Timer hidden" id="Event1+Timer"><path/></g></g><g class="Arrow"><path/></g></svg>"#;
        let visible: HashSet<String> = ["Event1", "Event1+Notify"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let out = render_block_svg(svg, "node-1", &visible);
        assert!(out.contains(r#"id="node-1+Event1""#));
        assert!(out.contains(r#"class="Notify" id="node-1+Event1+Notify""#));
        assert!(!out.contains("Timer"));
        assert!(out.contains(r#"<g class="Arrow">"#));
    }
}
