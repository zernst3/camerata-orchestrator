//! The Bombe background's 3D scene: a codebreaking machine in a dark room, under one spotlight.
//!
//! Compiled to WebAssembly by `scripts/build-bombe-scene.sh`; the app embeds the result
//! (`crates/ui/assets/bombe/`) and drives it from `crates/ui/src/bombe_bg.rs`. The app hands over a
//! canvas and a few numbers. This crate owns the picture, the loop and everything that ends the
//! loop: with "running" off, one still picture is drawn and no `requestAnimationFrame` is left.
//!
//! Files: `scene.rs` (room, machine, passes), `light.rs`, `post.rs`, `dial.rs` and `geom.rs` draw;
//! `stage.rs` is the loop; `budget.rs`, `motion.rs` and `colors.rs` are plain arithmetic that the
//! app's own tests compile too.

mod budget;
mod colors;
mod dial;
mod geom;
mod light;
mod motion;
mod post;
mod scene;
mod stage;

use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use budget::FrameBudget;
use colors::Colors;
use stage::Settings;

/// The digest of the sources this file was built from. The app's tests look for it in the file.
const SOURCE: &str = match option_env!("BOMBE_SCENE_SOURCE") {
    Some(digest) => digest,
    None => "unstamped",
};

/// The digest of the sources this file was built from.
#[wasm_bindgen]
pub fn source() -> String {
    SOURCE.to_string()
}

#[allow(clippy::too_many_arguments)] // one flat list, so the page needs no object of its own
fn settings(
    running: bool,
    drift: bool,
    max_fps: f64,
    effects_off_above_ms: f64,
    cabinet: u32,
    drum_face: u32,
    light: u32,
    shadow_strength: f32,
) -> Settings {
    Settings {
        running,
        drift,
        budget: FrameBudget::from_saved(max_fps, effects_off_above_ms),
        colors: Colors {
            cabinet,
            drum_face,
            light,
            shadow_strength,
        },
    }
}

/// Takes the canvas, builds the scene and draws its first picture. `report` is called with two
/// texts, what happened and why: `drawn` once the picture is there, `hidden` when the graphics
/// chip took the canvas away for now and `plain` when nothing can be drawn any more. `frames` is
/// called with `true` to ask for one call of [`on_frame`] at the next refresh of the screen, and with
/// `false` to take that back.
///
/// # Errors
/// When this machine cannot draw it. Nothing is left running then.
#[allow(clippy::too_many_arguments)]
#[wasm_bindgen]
pub fn start(
    canvas: HtmlCanvasElement,
    report: js_sys::Function,
    frames: js_sys::Function,
    running: bool,
    drift: bool,
    max_fps: f64,
    effects_off_above_ms: f64,
    cabinet: u32,
    drum_face: u32,
    light: u32,
    shadow_strength: f32,
) -> Result<(), JsValue> {
    let settings = settings(
        running,
        drift,
        max_fps,
        effects_off_above_ms,
        cabinet,
        drum_face,
        light,
        shadow_strength,
    );
    stage::start(canvas, report, frames, settings).map_err(|why| JsValue::from_str(&why))
}

/// The frame `frames` was asked for, at the time the browser gives it.
#[wasm_bindgen]
pub fn on_frame(now: f64) {
    stage::on_frame(now);
}

/// Changes what [`start`] was given, all but the canvas.
#[allow(clippy::too_many_arguments)]
#[wasm_bindgen]
pub fn apply(
    running: bool,
    drift: bool,
    max_fps: f64,
    effects_off_above_ms: f64,
    cabinet: u32,
    drum_face: u32,
    light: u32,
    shadow_strength: f32,
) {
    stage::apply(settings(
        running,
        drift,
        max_fps,
        effects_off_above_ms,
        cabinet,
        drum_face,
        light,
        shadow_strength,
    ));
}

/// Ends the loop and gives the graphics memory back.
#[wasm_bindgen]
pub fn stop() {
    stage::stop();
}

/// Draws the one fixed frame that pictures show and stays on it, whatever the settings say.
#[wasm_bindgen]
pub fn hold_picture(running: bool) {
    stage::hold_picture(running);
}

/// What the scene is doing, as JSON, for the tests and the measurements.
#[wasm_bindgen]
pub fn probe() -> String {
    stage::probe()
}

/// The drawn frames since the last call, two numbers each: the time since the frame before and
/// the time the drawing calls took, in milliseconds.
#[wasm_bindgen]
pub fn take_frame_log() -> Vec<f64> {
    stage::take_frame_log()
}

/// Draws frames back to back for `seconds`, waiting for the graphics chip after each one. The
/// time each took, in milliseconds.
#[wasm_bindgen]
pub fn bench(seconds: f64, effects: bool) -> Vec<f64> {
    stage::bench(seconds, effects)
}
