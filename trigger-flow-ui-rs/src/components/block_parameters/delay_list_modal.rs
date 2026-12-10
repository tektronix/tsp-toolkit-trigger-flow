//! "Number of Delays" dialog for the constant-delay block's `list_config`
//! (port of `delay-list-modal`).

use dioxus::prelude::*;

use crate::components::controls::InputNumeric;
use crate::models::palette::ICON_X;

#[derive(Clone, Debug, PartialEq)]
pub struct DelayListValue {
    pub delay_count: u64,
    pub delay_durations: Vec<Option<f64>>,
    /// Count as typed by the user before clamping, for server-side messages.
    pub requested_delay_count: u64,
}

fn resize(durations: &mut Vec<Option<f64>>, count: usize) {
    durations.resize(count, Some(1.0));
}

#[component]
pub fn DelayListModal(
    delay_count: u64,
    delay_durations: Vec<Option<f64>>,
    max_delay_count: u64,
    on_cancel: EventHandler<()>,
    on_apply: EventHandler<DelayListValue>,
    on_verify: EventHandler<DelayListValue>,
) -> Element {
    let mut count = use_signal(|| delay_count.max(1));
    let mut requested = use_signal(|| delay_count.max(1));
    let mut durations = use_signal(|| {
        let mut d = delay_durations.clone();
        resize(&mut d, delay_count.max(1) as usize);
        d
    });
    let mut count_error = use_signal(String::new);

    // Re-hydrate when the parent pushes a new configuration (server echo).
    use_effect(use_reactive!(|delay_count, delay_durations| {
        let n = delay_count.max(1);
        count.set(n);
        requested.set(n);
        let mut d = delay_durations.clone();
        resize(&mut d, n as usize);
        durations.set(d);
    }));

    let value = move || DelayListValue {
        delay_count: count(),
        delay_durations: durations(),
        requested_delay_count: requested(),
    };

    let on_count_change = move |raw: String| {
        let parsed = raw
            .trim()
            .parse::<f64>()
            .ok()
            .map(|n| n.floor().max(0.0) as u64);
        let wanted = parsed.unwrap_or(1).max(1);
        requested.set(wanted);
        let clamped = wanted.min(max_delay_count);
        if wanted > max_delay_count {
            count_error.set(format!("Maximum {max_delay_count} delays are allowed."));
        } else {
            count_error.set(String::new());
        }
        count.set(clamped);
        let mut d = durations.write();
        resize(&mut d, clamped as usize);
        drop(d);
        on_verify.call(value());
    };

    let rows: Vec<(usize, Option<f64>)> = durations.read().iter().copied().enumerate().collect();
    let err = count_error();

    rsx! {
        div { class: "tf-modal-backdrop", onclick: move |_| on_cancel.call(()),
            div {
                class: "tf-modal delay-list-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: "Delay List",
                onclick: move |e| e.stop_propagation(),
                div { class: "tf-modal__header",
                    h2 { "Number of Delays" }
                    button {
                        r#type: "button",
                        class: "icon-btn",
                        title: "Close",
                        aria_label: "Close delay list dialog",
                        id: "Button-Close-Delay-List",
                        onclick: move |_| on_cancel.call(()),
                        img { src: ICON_X, class: "icon-img", alt: "" }
                    }
                }
                div { class: "tf-modal__divider tf-modal__divider--header" }
                div { class: "tf-modal__body",
                    InputNumeric {
                        label: "Number of Delays",
                        value: count().to_string(),
                        min: 1.0,
                        automation_id: Some("Input-Number-Of-Delays".to_string()),
                        error: if err.is_empty() { None } else { Some(err.clone()) },
                        on_change: on_count_change,
                    }
                    div { class: "delay-list-table-wrap",
                        table { class: "delay-list-table",
                            thead {
                                tr {
                                    th { "Index#" }
                                    th { "Delay Duration" }
                                }
                            }
                            tbody {
                                for (i, duration) in rows.into_iter() {
                                    tr { key: "{i}",
                                        td { "{i + 1}" }
                                        td {
                                            InputNumeric {
                                                value: duration.map(|d| d.to_string()).unwrap_or_default(),
                                                unit: "s",
                                                automation_id: Some(format!("Input-Delay-Duration-{}", i + 1)),
                                                host_aria_label: Some(format!("Delay duration for row {}", i + 1)),
                                                on_change: move |raw: String| {
                                                    let parsed = raw.trim().parse::<f64>().ok();
                                                    {
                                                        let mut d = durations.write();
                                                        if i < d.len() {
                                                            d[i] = parsed;
                                                        }
                                                    }
                                                    on_verify.call(value());
                                                },
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "tf-modal__footer-icons",
                    button {
                        r#type: "button",
                        class: "action-btn",
                        onclick: move |_| on_cancel.call(()),
                        "Cancel"
                    }
                    button {
                        r#type: "button",
                        class: "action-btn",
                        onclick: move |_| on_apply.call(value()),
                        "Apply"
                    }
                }
            }
        }
    }
}
