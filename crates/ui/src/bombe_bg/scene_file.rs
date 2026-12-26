//! The built 3D scene and the scripts that drive it in the web view.
//!
//! `assets/bombe/scene.wasm` and `scene.js` are built from `bombe-scene/` by
//! `scripts/build-bombe-scene.sh` and checked in, so building the app takes no other tool and no
//! network. The tests below fail when they no longer match their source.

use base64::Engine as _;

use super::saved::FrameBudget;

const WASM: &[u8] = include_bytes!("../../assets/bombe/scene.wasm");
const GLUE: &str = include_str!("../../assets/bombe/scene.js");
const HOST: &str = include_str!("../../assets/bombe/host.js");

/// The id of the canvas for the `start`-th start. Ending the scene gives its canvas's graphics
/// memory back, after which nothing can be drawn on that canvas again, so each start has its own.
pub(super) fn canvas_id(start: u32) -> String {
    format!("bg-bombe-canvas-{start}")
}

/// The four values every colour of the scene follows (#1176, ruling 4). A theme fills them; there
/// is one today.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SceneColors {
    /// 0xRRGGBB: the machine's body. Its frame, its drum sides and the room follow it.
    pub cabinet: u32,
    /// 0xRRGGBB: the disc of a drum's face. Its ring, letters and hub follow it.
    pub drum_face: u32,
    /// 0xRRGGBB: the spotlight. The rim light and the beam follow it.
    pub light: u32,
    /// 0 for no shadows to 1 for full ones.
    pub shadow_strength: f32,
}

impl SceneColors {
    pub(crate) const TODAY: Self = Self {
        cabinet: 0x1d3a6b,
        drum_face: 0x21407a,
        light: 0xd4e7ff,
        shadow_strength: 1.0,
    };
}

/// Everything the scene is told, apart from its canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SceneSettings {
    pub running: bool,
    pub drift: bool,
    pub budget: FrameBudget,
    pub colors: SceneColors,
}

impl SceneSettings {
    /// The list `start` and `apply` take, in the order of the scene's `start` (`lib.rs`).
    fn as_js(&self) -> String {
        let Self {
            running,
            drift,
            budget,
            colors,
        } = self;
        format!(
            "[{running}, {drift}, {}, {}, {}, {}, {}, {}]",
            budget.max_fps,
            budget.effects_off_above_ms,
            colors.cabinet,
            colors.drum_face,
            colors.light,
            colors.shadow_strength,
        )
    }
}

/// Ends once the first screen is there and the page has not changed for half a second. Starting the
/// scene holds the page's only thread while the shaders are compiled, and a background must not make
/// the first screen wait for that. The first screen is the list of projects: until the app has heard
/// from its server the shell is missing, and then the list says that it is loading. A page that never
/// comes to rest is not waited for longer than ten seconds.
pub(super) const FIRST_SCREEN_SCRIPT: &str = "
await new Promise((quiet) => {
  const opened = Date.now();
  let changed = opened;
  const changes = new MutationObserver(() => { changed = Date.now(); });
  changes.observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
  const drawn = () => document.querySelector('.app-root')
    && ![...document.querySelectorAll('.pg-empty')].some((e) => e.textContent.startsWith('Loading'));
  const look = () => {
    const now = Date.now();
    if ((drawn() && now - changed >= 500) || now - opened >= 10000) {
      changes.disconnect();
      quiet();
    } else {
      setTimeout(look, 100);
    }
  };
  look();
});
return true;";

/// Puts the scene into the page. Half a megabyte of text, so it is sent once, and only to a page
/// that shows the Bombe.
pub(super) fn load_script() -> String {
    let wasm = base64::engine::general_purpose::STANDARD.encode(WASM);
    format!(
        "{HOST}\nwindow.camerataBombe.load(\"{wasm}\", () => {{\n{GLUE}\nreturn wasm_bindgen;\n}});\n"
    )
}

/// Starts drawing, sends every report to the app as `[what, why]` and lasts until the scene ends.
pub(super) fn start_script(start: u32, settings: &SceneSettings) -> String {
    format!(
        "await window.camerataBombe.start(\"{}\", {}, (what, why) => dioxus.send([what, why]));",
        canvas_id(start),
        settings.as_js()
    )
}

pub(super) fn apply_script(settings: &SceneSettings) -> String {
    format!(
        "if (window.camerataBombe) window.camerataBombe.apply({});",
        settings.as_js()
    )
}

pub(super) const STOP_SCRIPT: &str = "if (window.camerataBombe) window.camerataBombe.stop();";

/// For a page of the gallery: draws the one fixed frame, idle or running, and leaves what came of
/// it in `window.camerataPicture` (`pending`, `drawn` or the reason it failed), which the capture
/// waits for (`tests/visual/capture.rs`).
pub(crate) fn picture_script(running: bool) -> String {
    let settings = SceneSettings {
        running: false,
        drift: false,
        budget: FrameBudget::DEFAULT,
        colors: SceneColors::TODAY,
    };
    format!(
        "window.camerataPicture = 'pending';\n{}\nwindow.camerataBombe.start(\"{}\", {}, (what, why) => {{\n  \
         if (what === 'drawn') window.camerataBombe.hold({running});\n  \
         window.camerataPicture = what === 'drawn' ? 'drawn' : `failed: ${{why}}`;\n}});",
        load_script(),
        canvas_id(0),
        settings.as_js(),
    )
}

#[cfg(test)]
mod tests;
