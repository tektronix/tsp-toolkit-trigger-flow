//! Static palette definition (port of `palette-data.service.ts`). Palette,
//! icon and canvas SVGs are all served as bundled assets. Canvas SVGs are
//! fetched lazily at runtime (the event-bearing ones are multi-megabyte) and
//! cached by `services::svg_cache`.

use dioxus::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaletteItem {
    /// `Action` | `Branch` | `Notify` | `Timing` | `Template`
    pub kind: &'static str,
    pub catalog_label: &'static str,
    pub label: &'static str,
    pub palette_svg: Asset,
    /// Canvas rendition of the shape, `None` for templates.
    pub canvas_svg: Option<Asset>,
}

impl PaletteItem {
    pub fn is_template(&self) -> bool {
        self.kind == "Template"
    }
}

macro_rules! shape {
    ($kind:literal, $dir:literal, $file:literal, $label:literal) => {
        PaletteItem {
            kind: $kind,
            catalog_label: $label,
            label: $label,
            palette_svg: asset!(concat!("/assets/shapes/palette/", $dir, "/", $file, ".svg")),
            canvas_svg: Some(asset!(concat!(
                "/assets/shapes/canvas/",
                $dir,
                "/",
                $file,
                ".svg"
            ))),
        }
    };
}

macro_rules! template {
    ($file:literal, $catalog:literal, $label:literal) => {
        PaletteItem {
            kind: "Template",
            catalog_label: $catalog,
            label: $label,
            palette_svg: asset!(concat!("/assets/shapes/templates/", $file, ".svg")),
            canvas_svg: None,
        }
    };
}

pub const SHAPES: &[PaletteItem] = &[
    shape!(
        "Action",
        "Action",
        "Action-ConfigListNext",
        "config list next"
    ),
    shape!(
        "Action",
        "Action",
        "Action-ConfigListPrev",
        "config list prev"
    ),
    shape!(
        "Action",
        "Action",
        "Action-ConfigListRecall",
        "config list recall"
    ),
    shape!("Action", "Action", "Action-Measure", "measure"),
    shape!(
        "Action",
        "Action",
        "Action-MeasureOverlapped",
        "measure overlapped"
    ),
    shape!("Action", "Action", "Action-NoOperation", "no operation"),
    shape!(
        "Action",
        "Action",
        "Action-ResetBranchCounter",
        "reset branch counter"
    ),
    shape!(
        "Action",
        "Action",
        "Action-SourceActionBias",
        "source action bias"
    ),
    shape!(
        "Action",
        "Action",
        "Action-SourceActionSkip",
        "source action skip"
    ),
    shape!(
        "Action",
        "Action",
        "Action-SourceActionStep",
        "source action step"
    ),
    shape!(
        "Action",
        "Action",
        "Action-SourceActionSet",
        "source action set"
    ),
    shape!(
        "Action",
        "Action",
        "Action-SourceActionPulseStep",
        "source action pulse step"
    ),
    shape!(
        "Action",
        "Action",
        "Action-SourceActionPulseSet",
        "source action pulse set"
    ),
    shape!("Action", "Action", "Action-SourceOutput", "source output"),
    shape!("Branch", "Branch", "BranchBlock-Always", "always"),
    shape!(
        "Branch",
        "Branch",
        "BranchBlock-OnceExcluded",
        "once excluded"
    ),
    shape!("Branch", "Branch", "BranchBlock-Once", "once"),
    shape!(
        "Branch",
        "Branch",
        "BranchBlock-LoopCounter",
        "< loop counter"
    ),
    shape!("Branch", "Branch", "BranchBlock-OnEvent", "on event"),
    shape!("Notify", "Notify", "NotifyBlock-LogEvent", "log event"),
    shape!("Notify", "Notify", "NotifyBlock-Notify", "notify"),
    shape!("Timing", "Timing", "Timing-ConstantDelay", "constant delay"),
    shape!("Timing", "Timing", "Timing-WaitOnEvent", "wait on event"),
];

pub const TEMPLATES: &[PaletteItem] = &[
    template!("PulsedSweep", "pulsed_sweep", "Pulsed Sweep"),
    template!(
        "PulseMeasuredSweep",
        "pulsed_measure_sweep",
        "Pulsed Measure Sweep"
    ),
    template!("DCSweep", "dc_sweep", "DC Sweep"),
    template!("DCMeasureSweep", "dc_measure_sweep", "DC Measure Sweep"),
    template!("WaveformCapture", "waveform_capture", "Waveform Capture"),
    template!("ConfigListLoad", "config_list_load", "Config List Load"),
    template!(
        "DigitalIOTrigger",
        "digital_io_trigger",
        "Digital IO Trigger"
    ),
    template!(
        "SimpleMeasureLoop",
        "simple_measure_loop",
        "Simple Measure Loop"
    ),
    template!("LoopUntilEvent", "loop_until_event", "Loop Until Event"),
    template!(
        "WaitOnTriggerModel",
        "wait_on_trigger_model",
        "Wait On Trigger Model"
    ),
    template!(
        "MOSFET",
        "mosfet_family_of_curves",
        "MOSFET Family of Curves"
    ),
    template!("LIVCurve", "liv_curves", "LIV Curves"),
];

pub const ICON_X: Asset = asset!("/assets/shapes/Icons/X.svg");
pub const ICON_PENCIL: Asset = asset!("/assets/shapes/Icons/Pencil.svg");
pub const ICON_TRASH: Asset = asset!("/assets/shapes/Icons/Trash.svg");
pub const ICON_TINY_ACTION: Asset = asset!("/assets/shapes/Icons/TinyAction.svg");
pub const ICON_TINY_BRANCH: Asset = asset!("/assets/shapes/Icons/TinyBranch.svg");
pub const ICON_TINY_NOTIFY: Asset = asset!("/assets/shapes/Icons/TinyNotify.svg");
pub const ICON_TINY_TIMING: Asset = asset!("/assets/shapes/Icons/TinyTiming.svg");

/// `Error.svg` is inlined so its outline/mark paths can be recoloured via CSS.
pub const ICON_ERROR_SVG: &str = include_str!("../../assets/shapes/Icons/Error.svg");

pub fn find_shape(catalog_label: &str) -> Option<&'static PaletteItem> {
    SHAPES
        .iter()
        .chain(TEMPLATES.iter())
        .find(|s| s.catalog_label == catalog_label)
}

pub fn canvas_svg_for(catalog_label: &str) -> Option<Asset> {
    find_shape(catalog_label).and_then(|s| s.canvas_svg)
}

pub fn category_icon(category: &str) -> Option<Asset> {
    match category {
        "actions" => Some(ICON_TINY_ACTION),
        "branches" => Some(ICON_TINY_BRANCH),
        "notify" => Some(ICON_TINY_NOTIFY),
        "timing" => Some(ICON_TINY_TIMING),
        _ => None,
    }
}

pub struct PaletteSubgroup {
    pub label: &'static str,
    pub kind: &'static str,
}

/// `Blocks` accordion subgroups, in display order.
pub const BLOCK_SUBGROUPS: &[PaletteSubgroup] = &[
    PaletteSubgroup {
        label: "Actions",
        kind: "Action",
    },
    PaletteSubgroup {
        label: "Branches",
        kind: "Branch",
    },
    PaletteSubgroup {
        label: "Notify",
        kind: "Notify",
    },
    PaletteSubgroup {
        label: "Timing",
        kind: "Timing",
    },
];

pub fn shapes_of_kind(kind: &str) -> Vec<&'static PaletteItem> {
    SHAPES.iter().filter(|s| s.kind == kind).collect()
}
