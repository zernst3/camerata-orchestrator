//! The Bombe's rows in Settings below Animate and Preview: the camera drift and the frame budget.

use dioxus::prelude::*;

use super::saved::{self, FrameBudget};
use crate::loading::{BombeBudget, BombeDrift};

#[component]
pub(crate) fn BombeSceneSettings() -> Element {
    let mut drift = use_hook(BombeDrift::here);
    let mut budget = use_hook(BombeBudget::here);
    let drifts = drift();
    let now = budget();

    rsx! {
        div { class: "bombe-settings-row", style: "margin-top: 12px",
            div { class: "bombe-settings-item",
                span { class: "bombe-settings-item-label", "Camera drift" }
                button {
                    class: if drifts {
                        "bombe-toggle-btn bombe-toggle-btn-on"
                    } else {
                        "bombe-toggle-btn bombe-toggle-btn-off"
                    },
                    "data-control": "bombe-drift",
                    "aria-pressed": "{drifts}",
                    "aria-label": "Camera drift",
                    title: "The camera moves slowly while the machine runs. It stays still while the system asks for reduced motion.",
                    onclick: move |_| {
                        drift.set(!drifts);
                        saved::write(saved::DRIFT, !drifts);
                    },
                    if drifts { "ON" } else { "OFF" }
                }
            }
            Choice {
                label: "Frames per second, at most",
                control: "bombe-max-fps",
                unit: "",
                choices: FrameBudget::MAX_FPS_CHOICES.to_vec(),
                chosen: now.max_fps,
                on_choose: move |max_fps| {
                    budget.set(FrameBudget { max_fps, ..now });
                    saved::write(saved::MAX_FPS, max_fps);
                },
            }
            Choice {
                label: "Light effects off above",
                control: "bombe-effects-off",
                unit: " ms per frame",
                choices: FrameBudget::EFFECTS_CHOICES.to_vec(),
                chosen: now.effects_off_above_ms,
                on_choose: move |effects_off_above_ms| {
                    budget.set(FrameBudget { effects_off_above_ms, ..now });
                    saved::write(saved::EFFECTS_OFF_ABOVE_MS, effects_off_above_ms);
                },
            }
        }
    }
}

/// A labelled list of numbers to choose one from.
#[component]
fn Choice(
    label: &'static str,
    control: &'static str,
    unit: &'static str,
    choices: Vec<u32>,
    chosen: u32,
    on_choose: EventHandler<u32>,
) -> Element {
    rsx! {
        label { class: "bombe-settings-item",
            span { class: "bombe-settings-item-label", "{label}" }
            select {
                class: "audit-model-select",
                "data-control": control,
                value: "{chosen}",
                onchange: move |event| {
                    if let Ok(number) = event.value().parse() {
                        on_choose.call(number);
                    }
                },
                for number in choices {
                    option { key: "{number}", value: "{number}", selected: number == chosen, "{number}{unit}" }
                }
            }
        }
    }
}
