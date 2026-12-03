//! Left-hand shape palette (port of `side-panel-accordion`). Items are HTML5
//! draggable; the dragged item is published through [`PALETTE_DRAG`] because
//! `dataTransfer` payloads are not readable during `dragover`.

use std::collections::HashSet;

use dioxus::prelude::*;

use crate::models::palette::{shapes_of_kind, PaletteItem, BLOCK_SUBGROUPS, TEMPLATES};

pub static PALETTE_DRAG: GlobalSignal<Option<PaletteItem>> = Signal::global(|| None);

const GROUP_TEMPLATES: usize = 0;
const GROUP_BLOCKS: usize = 1;

#[component]
fn Chevron(expanded: bool) -> Element {
    let path = if expanded {
        "M7 10l5 5 5-5z"
    } else {
        "M10 17l5-5-5-5z"
    };
    rsx! {
        svg {
            class: if expanded { "arrow expanded" } else { "arrow" },
            view_box: "0 0 24 24",
            width: "24",
            height: "24",
            path { d: "{path}", fill: "currentColor" }
        }
    }
}

#[component]
fn AccordionHeader(
    label: String,
    expanded: bool,
    sub: bool,
    on_toggle: EventHandler<()>,
) -> Element {
    let aria = if expanded {
        format!("Collapse-{label}")
    } else {
        format!("Expand-{label}")
    };
    rsx! {
        div {
            class: if sub { "accordion-header sub-header" } else { "accordion-header" },
            aria_label: "{aria}",
            onclick: move |e| {
                e.stop_propagation();
                on_toggle.call(());
            },
            Chevron { expanded }
            span { class: "title", "{label}" }
        }
    }
}

fn start_drag(item: PaletteItem) -> impl FnMut(Event<DragData>) {
    move |e: Event<DragData>| {
        let dt = e.data_transfer();
        dt.set_effect_allowed("copy");
        let _ = dt.set_data("text/plain", item.catalog_label);
        *PALETTE_DRAG.write() = Some(item);
    }
}

fn end_drag(_e: Event<DragData>) {
    *PALETTE_DRAG.write() = None;
}

#[component]
pub fn Palette() -> Element {
    let mut expanded = use_signal(|| HashSet::from([GROUP_BLOCKS]));
    let mut block_expanded = use_signal(|| HashSet::from([0usize, 1, 2, 3]));

    let toggle = move |set: &mut Signal<HashSet<usize>>, idx: usize| {
        let mut s = set.write();
        if !s.remove(&idx) {
            s.insert(idx);
        }
    };

    let templates_open = expanded.read().contains(&GROUP_TEMPLATES);
    let blocks_open = expanded.read().contains(&GROUP_BLOCKS);

    rsx! {
        div { class: "custom-accordion",
            div { class: "accordion-item",
                AccordionHeader {
                    label: "Templates",
                    expanded: templates_open,
                    sub: false,
                    on_toggle: move |_| toggle(&mut expanded, GROUP_TEMPLATES),
                }
                if templates_open {
                    div { class: "accordion-content",
                        if TEMPLATES.is_empty() {
                            div { class: "empty-message", "No shapes available" }
                        }
                        for template in TEMPLATES.iter().copied() {
                            div {
                                key: "{template.catalog_label}",
                                class: "palette-template-item",
                                draggable: true,
                                aria_label: "{template.catalog_label}_palette",
                                ondragstart: start_drag(template),
                                ondragend: end_drag,
                                div { class: "shape-icon",
                                    img { src: template.palette_svg, class: "template-svg", draggable: false, alt: "{template.label}" }
                                }
                                span { class: "template-label", "{template.label}" }
                            }
                        }
                    }
                }
            }
            div { class: "accordion-item",
                AccordionHeader {
                    label: "Blocks",
                    expanded: blocks_open,
                    sub: false,
                    on_toggle: move |_| toggle(&mut expanded, GROUP_BLOCKS),
                }
                if blocks_open {
                    div { class: "accordion-content",
                        div { class: "custom-accordion sub-accordion",
                            for (j, sub) in BLOCK_SUBGROUPS.iter().enumerate() {
                                {
                                    let open = block_expanded.read().contains(&j);
                                    let shapes = shapes_of_kind(sub.kind);
                                    rsx! {
                                        div { key: "{sub.label}", class: "accordion-item",
                                            AccordionHeader {
                                                label: sub.label,
                                                expanded: open,
                                                sub: true,
                                                on_toggle: move |_| toggle(&mut block_expanded, j),
                                            }
                                            if open {
                                                div { class: "accordion-shapes",
                                                    if shapes.is_empty() {
                                                        div { class: "empty-message", "No shapes available" }
                                                    }
                                                    for shape in shapes.into_iter().copied() {
                                                        div { key: "{shape.catalog_label}", class: "palette-item",
                                                            div {
                                                                class: "shape-icon",
                                                                draggable: true,
                                                                aria_label: "{shape.catalog_label}_palette",
                                                                ondragstart: start_drag(shape),
                                                                ondragend: end_drag,
                                                                img { src: shape.palette_svg, class: "shape-svg", draggable: false, alt: "{shape.label}" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
