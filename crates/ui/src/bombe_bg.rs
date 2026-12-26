//! `BombeBg`: the Bletchley Park Bombe in 3D, as a full-window layer behind the app shell.
//!
//! The layer is `position: fixed`, `z-index: 0` and takes no pointer events; a dark overlay
//! (`.bombe-overlay`, `z-index: 2`) lies between it and the app (`.app-root`, `z-index: 10`).
//!
//! The picture is a WebGL canvas drawn by `bombe-scene/`, a crate of its own compiled to
//! WebAssembly and embedded as built files (`scene_file.rs`). This component says when it runs and
//! with which settings; the scene owns the loop.
//!
//! - **Running** (`enabled && (count > 0 || preview)`, [`crate::loading::bombe_running`]): the
//!   layer has the class `bombe-running` and the scene draws, at most as often as the budget says.
//! - **Idle**: one still picture and no frame loop, so it costs nothing.
//! - **At the start** the first screen comes first: the scene is sent to the page once that is drawn
//!   and quiet, or at once when a run starts.
//! - **Off** in Settings: no canvas, and the scene is never even sent to the page.
//! - **No 3D drawing**: the canvas goes, the app keeps its plain background and one line in the log
//!   says why. Nothing is shown to the user, and nothing half drawn stays on screen: the canvas is
//!   only visible once the scene has reported its first whole picture.

mod saved;
mod scene_file;
mod settings;

use dioxus::prelude::*;

use crate::loading::{BombeBudget, BombeDrift, BombeEnabled, BombePreview, LoadingCount};
pub(crate) use saved::{write as save_setting, FrameBudget, ENABLED as ENABLED_KEY};
pub(crate) use scene_file::picture_script;
use scene_file::{SceneColors, SceneSettings};
pub(crate) use settings::BombeSceneSettings;

/// What the layer shows behind the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// The Bombe is off, or the app is still starting: no canvas.
    Off,
    /// The canvas is there and nothing whole is drawn on it: it stays invisible.
    Waiting,
    /// The machine.
    Machine,
    /// This web view cannot draw it: no canvas, the plain background.
    Plain,
}

impl Shown {
    /// What a report of the scene (`start` in `bombe-scene/src/lib.rs`) leaves on screen.
    fn after(report: &str) -> Option<Self> {
        match report {
            "drawn" => Some(Self::Machine),
            "hidden" => Some(Self::Waiting),
            "plain" => Some(Self::Plain),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Waiting => "waiting",
            Self::Machine => "machine",
            Self::Plain => "plain",
        }
    }
}

/// The app's signals the Bombe follows. Where nothing provides one (a component mounted alone in a
/// test) it stands at its default.
#[derive(Clone, Copy)]
struct Controls {
    count: LoadingCount,
    enabled: Signal<bool>,
    preview: Signal<bool>,
    drift: Signal<bool>,
    budget: Signal<FrameBudget>,
}

impl Controls {
    fn from_context() -> Self {
        Self {
            count: try_consume_context().unwrap_or_else(|| Signal::new(0)),
            enabled: try_consume_context::<BombeEnabled>()
                .map_or_else(|| Signal::new(true), |c| c.0),
            preview: try_consume_context::<BombePreview>()
                .map_or_else(|| Signal::new(false), |c| c.0),
            drift: BombeDrift::here(),
            budget: BombeBudget::here(),
        }
    }

    /// The count is driven only by the `LoadingGuard`s around AI and other heavy work, so the
    /// Bombe stays reserved for it.
    fn running(&self) -> bool {
        crate::loading::bombe_running((self.enabled)(), (self.count)(), (self.preview)())
    }

    fn scene_settings(&self) -> SceneSettings {
        SceneSettings {
            running: self.running(),
            drift: (self.drift)(),
            budget: (self.budget)(),
            colors: SceneColors::TODAY,
        }
    }
}

/// The line in the log for what is shown instead of the machine: that it cannot be drawn, or that
/// its canvas is away for now.
fn log_line(shown: Shown, why: &str) -> Option<String> {
    match shown {
        Shown::Plain => {
            let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(format!(
                "[camerata-ui] no 3D drawing for the Bombe, the background stays plain: {why}"
            ))
        }
        Shown::Waiting => Some(
            "[camerata-ui] the graphics chip took the Bombe's canvas away; the background is plain \
             until it gives it back"
                .to_string(),
        ),
        Shown::Off | Shown::Machine => None,
    }
}

/// The background, from the app's signals. Mounted once, at the app's root.
#[component]
pub fn BombeBg() -> Element {
    let controls = use_hook(Controls::from_context);
    let mut shown = use_signal(|| Shown::Off);
    // The saved switch is read before anything is drawn, so a Bombe that is off never shows.
    let mut saved_read = use_signal(|| false);
    // Set once, for good: from then on the scene may hold the page while it starts.
    let mut may_start = use_signal(|| false);
    let mut sent = use_hook(|| CopyValue::new(false));
    let mut started = use_hook(|| CopyValue::new(false));
    let mut starts = use_signal(|| 0_u32);
    // Each kind of line is written once.
    let mut logged = use_hook(|| CopyValue::new(Vec::<Shown>::new()));

    use_future(move || async move {
        if let Some(saved) = saved::Saved::read().await {
            let Controls {
                mut enabled,
                mut drift,
                mut budget,
                ..
            } = controls;
            enabled.set(saved.enabled);
            drift.set(saved.drift);
            budget.set(saved.budget);
        }
        saved_read.set(true);
        // Without an answer there is no page to wait for.
        let _ = document::eval(scene_file::FIRST_SCREEN_SCRIPT).await;
        may_start.set(true);
    });

    let on = use_memo(move || saved_read() && (controls.enabled)());
    use_effect(move || {
        if on() && controls.running() {
            may_start.set(true);
        }
    });
    let drawn = use_memo(move || on() && may_start());
    let settings = use_memo(move || controls.scene_settings());

    use_effect(move || {
        if !drawn() {
            if started() {
                started.set(false);
                let _ = document::eval(scene_file::STOP_SCRIPT);
            }
            shown.set(Shown::Off);
            return;
        }
        let this_start = *starts.peek() + 1;
        starts.set(this_start);
        shown.set(Shown::Waiting);
        started.set(true);
        spawn(async move {
            if !sent() {
                sent.set(true);
                let _ = document::eval(&scene_file::load_script());
            }
            let mut scene = document::eval(&scene_file::start_script(this_start, &settings.peek()));
            while let Ok((what, why)) = scene.recv::<(String, String)>().await {
                if what == "ended" {
                    break;
                }
                if let Some(now) = Shown::after(&what) {
                    shown.set(now);
                    if !logged.read().contains(&now) {
                        logged.write().push(now);
                        if let Some(line) = log_line(now, &why) {
                            eprintln!("{line}");
                        }
                    }
                }
            }
        });
    });

    // The scene keeps the last settings it was given, those that came while it was loading too.
    use_effect(move || {
        let settings = settings();
        if started() {
            let _ = document::eval(&scene_file::apply_script(&settings));
        }
    });

    rsx! {
        BombeLayer {
            running: controls.running(),
            shown: if drawn() { shown() } else { Shown::Off },
            start: starts(),
        }
    }
}

/// The layer and the overlay in front of it.
#[component]
pub(crate) fn BombeLayer(running: bool, shown: Shown, start: u32) -> Element {
    rsx! {
        div {
            class: if running { "bombe-overlay bombe-overlay-running" } else { "bombe-overlay" },
        }
        div {
            id: "bg-bombe-machine",
            class: if running { "bombe-bg-machine bombe-running" } else { "bombe-bg-machine" },
            "data-shown": shown.name(),
            "aria-hidden": "true",
            if matches!(shown, Shown::Waiting | Shown::Machine) {
                canvas {
                    key: "{start}",
                    id: scene_file::canvas_id(start),
                    class: if shown == Shown::Machine { "bombe-canvas bombe-canvas-drawn" } else { "bombe-canvas" },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
