//! #1176, clicked through on the whole app (#757): the Bombe behind the app, in 3D.
//!
//! The other click-throughs run with it off (`support.rs`, `BOMBE_OFF`); these switch it on as a
//! person does. Chrome draws the scene in software here, so nothing in this file says how fast it
//! is: what is measured is how many frames were asked for and drawn (`probe` in
//! `bombe-scene/src/stage.rs`), which no machine changes. The load is a real one: Propose rules,
//! which holds the same `LoadingGuard` as every AI call, with its request held back for a while.

use std::time::Duration;

use headless_chrome::protocol::cdp::Emulation;
use serde_json::Value;

use super::full_app::INSPECTION;
use super::support::{js_str, Screen, Seed, Stack};

const SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".bombe-settings-section", "Background Animation"),
    boot_reads: &["/api/credentials"],
};

const TOGGLE: &str = ".bombe-settings-section .bombe-toggle-btn";
const PREVIEW: &str = ".bombe-preview-btn";
const DRIFT: &str = "[data-control='bombe-drift']";
const MAX_FPS: &str = "[data-control='bombe-max-fps']";
const EFFECTS: &str = "[data-control='bombe-effects-off']";
const NO_3D: &str = "no 3D drawing for the Bombe";

/// Counts the frames the scene asks the browser for, apart from the scene's own count: the
/// harness and the app ask for frames too, but only the scene does so from WebAssembly.
const COUNT_FRAMES: &str = "window.sceneAskedFor = 0;
  const ask = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (f) => {
    if (new Error().stack.includes('wasm')) window.sceneAskedFor += 1;
    return ask(f);
  };";

/// Notes when the page first shows its projects and when the layer first runs, on the clock of
/// `bombe-load`, the mark `host.js` sets when the scene arrives.
const NOTE_TIMES: &str = "window.firstSeen = {};
  new MutationObserver(() => {
    for (const [what, selector] of [['projects', '.pg-list'], ['running', '.bombe-running']]) {
      if (!(what in window.firstSeen) && document.querySelector(selector)) {
        window.firstSeen[what] = performance.now();
      }
    }
  }).observe(document, { subtree: true, childList: true, attributes: true });";

/// The app with a load of `load` on Propose rules.
fn app(load: Duration) -> Stack {
    let stack = Stack::open_app_holding(Seed::Inspect, "/api/onboard/scan", load);
    stack.before_every_page(COUNT_FRAMES);
    stack
}

fn save(stack: &Stack, key: &str, value: &str) {
    stack.js(&format!(
        "localStorage.setItem('camerata.bombe.{key}', '{value}')"
    ));
}

fn saved(stack: &Stack, key: &str) -> Value {
    stack.js(&format!("localStorage.getItem('camerata.bombe.{key}')"))
}

/// Start the app again with the Bombe saved as on, up to its first picture.
fn restart_with_the_bombe_on(stack: &Stack) {
    save(stack, "enabled", "true");
    stack.reload();
    wait_shown(stack, "machine");
}

fn wait_shown(stack: &Stack, shown: &str) {
    stack.wait_reads(
        "what the background shows",
        "document.querySelector('#bg-bombe-machine').dataset.shown",
        shown,
    );
}

fn wait_running(stack: &Stack, running: bool) {
    stack.wait_reads(
        "whether the Bombe runs",
        "document.querySelectorAll('.bombe-running, .bombe-overlay-running').length",
        if running { 2 } else { 0 },
    );
}

/// One number or flag of what the scene says it is doing.
fn scene(stack: &Stack, field: &str) -> Value {
    stack.js(&format!(
        "(async () => JSON.parse((await window.camerataBombe.scene()).probe()).{field})()"
    ))
}

fn number(stack: &Stack, field: &str) -> f64 {
    scene(stack, field)
        .as_f64()
        .unwrap_or_else(|| panic!("the scene says no {field}"))
}

/// Wait until the scene has drawn `more` frames from now on.
fn wait_drawn(stack: &Stack, more: f64) {
    let from = number(stack, "framesDrawn");
    stack.wait_for(
        &format!("the scene to draw {more} more frames"),
        &format!(
            "(async () => JSON.parse((await window.camerataBombe.scene()).probe()).framesDrawn >= {})()",
            from + more
        ),
    );
}

fn frames(stack: &Stack) -> (f64, f64, f64) {
    (
        number(stack, "framesDrawn"),
        number(stack, "framesRequested"),
        stack.js("window.sceneAskedFor").as_f64().unwrap(),
    )
}

/// The canvases on the page: none when the Bombe is off or cannot be drawn.
fn canvases(stack: &Stack) -> Value {
    stack.js("document.querySelectorAll('canvas').length")
}

/// Nothing is drawn and nothing is asked for while the page itself draws 20 frames: few enough that
/// a loop that went on by mistake, drawn in software, fails here and not on the wait.
fn assert_stands_still(stack: &Stack) {
    let before = frames(stack);
    stack.wait_frames(20);
    assert_eq!(frames(stack), before, "an idle Bombe costs nothing");
}

fn no_3d_lines(stack: &Stack) -> usize {
    stack
        .app_log()
        .lines()
        .filter(|line| line.contains(NO_3D))
        .count()
}

/// A number the page noted, in milliseconds since it was opened.
fn noted(stack: &Stack, expr: &str) -> f64 {
    stack
        .js(expr)
        .as_f64()
        .unwrap_or_else(|| panic!("the page has no {expr}"))
}

fn scene_arrived(stack: &Stack) -> f64 {
    noted(
        stack,
        "performance.getEntriesByName('bombe-load')[0].startTime",
    )
}

/// Settings, with the preview running and the machine drawn.
fn preview(stack: &Stack) {
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    stack.click(PREVIEW, "Play Preview");
    wait_running(stack, true);
    wait_shown(stack, "machine");
    wait_drawn(stack, 2.0);
}

/// The toasts about the Bombe or its drawing: there must be none, whatever happens to it.
fn said_about_it(stack: &Stack) -> Vec<String> {
    let mut toasts = stack.toasts();
    toasts.retain(|t| {
        ["Bombe", "3D", "WebGL", "draw"]
            .iter()
            .any(|w| t.contains(w))
    });
    toasts.extend(stack.error_toasts());
    toasts
}

fn choose(stack: &Stack, select: &str, value: &str) {
    stack.js(&format!(
        "(() => {{ const s = document.querySelector({}); s.value = '{value}'; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); }})()",
        js_str(select)
    ));
}

/// Rulings 2 and 8: idle is one still picture with no frame loop; a load runs the machine and its
/// end stops it. Off by default in this harness: not even the scene reaches the page.
#[test]
fn an_idle_bombe_asks_for_no_frame_and_a_load_runs_it_until_it_ends() {
    let stack = app(Duration::from_secs(6));
    wait_shown(&stack, "off");
    assert_eq!(canvases(&stack), 0);
    assert_eq!(
        stack.js("typeof window.camerataBombe"),
        "undefined",
        "a page with the Bombe off never gets the scene"
    );

    restart_with_the_bombe_on(&stack);
    wait_running(&stack, false);
    let (drawn, requested, asked) = frames(&stack);
    assert_eq!((drawn, requested, asked), (1.0, 0.0, 0.0), "one picture");
    assert_stands_still(&stack);
    assert_eq!(scene(&stack, "running"), false);

    stack.open_project("Acme Portal", &INSPECTION);
    stack.add_repository();
    stack.press_propose_rules();
    wait_running(&stack, true);
    wait_drawn(&stack, 3.0);
    assert_eq!(scene(&stack, "running"), true);
    assert!(number(&stack, "clock") > 0.0, "the drums turn");

    stack.wait_for_propose_on();
    wait_running(&stack, false);
    stack.wait_for(
        "the loop to end",
        "(async () => !JSON.parse((await window.camerataBombe.scene()).probe()).running)()",
    );
    assert_stands_still(&stack);
    assert_eq!(no_3d_lines(&stack), 0);
    stack.assert_no_model_calls();
}

/// The regression test of #1176: off in the real settings leaves no machine, a load included; on
/// brings it back, running during a load. Both survive a restart of the app.
#[test]
fn off_in_settings_leaves_no_machine_and_on_brings_it_back_over_a_restart() {
    let stack = app(Duration::from_secs(5));
    restart_with_the_bombe_on(&stack);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    stack.wait_text(TOGGLE, "ON");
    stack.click(TOGGLE, "ON");
    stack.wait_text(TOGGLE, "OFF");
    wait_shown(&stack, "off");
    assert_eq!(canvases(&stack), 0);
    assert_eq!(saved(&stack, "enabled"), "false");

    // The app starts again in the middle of it: the switch is still off, and never written over.
    stack.reload();
    stack.open_project("Acme Portal", &INSPECTION);
    stack.add_repository();
    stack.press_propose_rules();
    stack.wait_for_propose_off();
    stack.wait_frames(10);
    wait_running(&stack, false);
    assert_eq!(canvases(&stack), 0, "no machine, even during a load");
    stack.wait_for_propose_on();
    stack.open_screen(&SETTINGS);
    stack.wait_text(TOGGLE, "OFF");
    assert_eq!(saved(&stack, "enabled"), "false");

    // On again, by keyboard.
    stack.js(&format!(
        "document.querySelector({}).focus()",
        js_str(TOGGLE)
    ));
    stack.key("Enter");
    stack.wait_text(TOGGLE, "ON");
    wait_shown(&stack, "machine");
    assert_eq!(saved(&stack, "enabled"), "true");
    stack.open_screen(&INSPECTION);
    stack.press_propose_rules();
    wait_running(&stack, true);
    wait_drawn(&stack, 2.0);

    // Restarted in the middle of that load: nothing loads any more, so it stands still.
    stack.reload();
    wait_shown(&stack, "machine");
    wait_running(&stack, false);
    assert_stands_still(&stack);
}

/// Preview runs the machine without a load and is never saved; switching the Bombe off ends it.
/// Pressing the switch faster than the scene starts leaves one machine, in the state shown last.
#[test]
fn preview_runs_it_and_fast_presses_leave_one_machine() {
    let stack = app(Duration::ZERO);
    restart_with_the_bombe_on(&stack);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    stack.click(PREVIEW, "Play Preview");
    stack.wait_text(PREVIEW, "Pause Preview");
    wait_running(&stack, true);
    wait_drawn(&stack, 2.0);
    stack.click(PREVIEW, "Pause Preview");
    wait_running(&stack, false);
    stack.wait_text(PREVIEW, "Play Preview");

    stack.click(PREVIEW, "Play Preview");
    wait_running(&stack, true);
    stack.click(TOGGLE, "ON");
    wait_shown(&stack, "off");
    wait_running(&stack, false);
    stack.wait_for(
        "Preview to be switched off with it",
        &format!("document.querySelector({}).disabled", js_str(PREVIEW)),
    );

    for _ in 0..7 {
        stack.js(&format!(
            "document.querySelector({}).click()",
            js_str(TOGGLE)
        ));
    }
    stack.wait_text(TOGGLE, "ON");
    wait_shown(&stack, "machine");
    wait_running(&stack, false);
    assert_eq!(canvases(&stack), 1);
    assert_eq!(saved(&stack, "enabled"), "true");
    assert_stands_still(&stack);
    assert_eq!(no_3d_lines(&stack), 0, "{}", stack.app_log());

    stack.click(PREVIEW, "Play Preview");
    wait_running(&stack, true);
    stack.reload();
    wait_shown(&stack, "machine");
    wait_running(&stack, false);
}

/// Ruling 3: a web view that cannot draw it shows the plain background, writes one line and says
/// nothing to the user, and a machine that broke while it was drawn does not stay half drawn.
#[test]
fn without_3d_the_background_is_plain_and_the_log_has_one_line() {
    let cases = [
        (
            "no WebGL 2",
            "const own = HTMLCanvasElement.prototype.getContext;
             HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
               return kind === 'webgl2' ? null : own.call(this, kind, ...rest); };",
        ),
        (
            "no half-float drawing",
            "WebGL2RenderingContext.prototype.getExtension = () => null;",
        ),
        (
            "a first picture that fails",
            "WebGL2RenderingContext.prototype.getError = () => 1285;",
        ),
    ];
    for (what, broken) in cases {
        let stack = app(Duration::ZERO);
        stack.before_every_page(broken);
        save(&stack, "enabled", "true");
        stack.reload();
        wait_shown(&stack, "plain");
        assert_eq!(canvases(&stack), 0, "{what}");
        assert_eq!(no_3d_lines(&stack), 1, "{what}: {}", stack.app_log());
        assert_eq!(said_about_it(&stack), Vec::<String>::new(), "{what}");

        // The settings still work, a preview included, and add no second line.
        stack.open_project("Acme Portal", &INSPECTION);
        stack.open_screen(&SETTINGS);
        stack.click(PREVIEW, "Play Preview");
        wait_running(&stack, true);
        stack.click(TOGGLE, "ON");
        wait_shown(&stack, "off");
        stack.click(TOGGLE, "OFF");
        wait_shown(&stack, "plain");
        assert_eq!(canvases(&stack), 0, "{what}");
        assert_eq!(no_3d_lines(&stack), 1, "{what}: {}", stack.app_log());
        assert_eq!(said_about_it(&stack), Vec::<String>::new(), "{what}");
    }
}

/// Ruling 5: the camera drifts only when the setting asks for it, and never while the system asks
/// for reduced motion; the drums go on stepping either way.
#[test]
fn the_camera_drifts_only_when_asked_and_never_with_reduced_motion() {
    let stack = app(Duration::ZERO);
    restart_with_the_bombe_on(&stack);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    stack.wait_text(DRIFT, "OFF");
    stack.click(PREVIEW, "Play Preview");
    wait_drawn(&stack, 3.0);
    let still = number(&stack, "angle");
    wait_drawn(&stack, 3.0);
    assert_eq!(number(&stack, "angle"), still, "off by default");

    stack.click(DRIFT, "OFF");
    stack.wait_text(DRIFT, "ON");
    assert_eq!(saved(&stack, "drift"), "true");
    wait_drawn(&stack, 5.0);
    assert_ne!(number(&stack, "angle"), still, "the camera moves");

    reduced_motion(&stack, true);
    stack.wait_for(
        "the scene to hear of reduced motion",
        "(async () => JSON.parse((await window.camerataBombe.scene()).probe()).reducedMotion)()",
    );
    let clock = number(&stack, "clock");
    for _ in 0..3 {
        wait_drawn(&stack, 2.0);
        assert_eq!(number(&stack, "angle"), still, "reduced motion: no drift");
    }
    assert!(number(&stack, "clock") > clock, "the drums still step");

    // The setting is kept over a restart, and so is the system's wish.
    stack.reload();
    wait_shown(&stack, "machine");
    assert_eq!(scene(&stack, "reducedMotion"), true);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    stack.wait_text(DRIFT, "ON");
}

fn reduced_motion(stack: &Stack, reduce: bool) {
    stack
        .tab
        .call_method(Emulation::SetEmulatedMedia {
            media: None,
            features: Some(vec![Emulation::MediaFeature {
                name: "prefers-reduced-motion".to_string(),
                value: if reduce { "reduce" } else { "no-preference" }.to_string(),
            }]),
        })
        .expect("Chrome sets the wish");
}

/// Ruling 6: the budget is a setting. No more frames than it allows, and no light effects once
/// frames take longer than it allows. Every frame here is made to come 80 ms after it was asked for.
#[test]
fn the_frame_budget_is_kept_and_saved() {
    let stack = app(Duration::ZERO);
    stack.before_every_page(
        "const next = window.requestAnimationFrame.bind(window);
         window.requestAnimationFrame = (f) => new Error().stack.includes('wasm')
           ? setTimeout(() => next(f), 80) : next(f);",
    );
    restart_with_the_bombe_on(&stack);
    assert_eq!(number(&stack, "maxFps"), 30.0);
    assert_eq!(number(&stack, "effectsOffAboveMs"), 40.0);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    assert_eq!(scene(&stack, "effects"), true);
    stack.click(PREVIEW, "Play Preview");
    stack.wait_for(
        "the light effects to go off",
        "(async () => !JSON.parse((await window.camerataBombe.scene()).probe()).effects)()",
    );
    // Still running, only plainer.
    wait_drawn(&stack, 2.0);

    choose(&stack, EFFECTS, "100");
    choose(&stack, MAX_FPS, "15");
    stack.wait_for(
        "the scene to take the new budget",
        "(async () => { const p = JSON.parse((await window.camerataBombe.scene()).probe()); \
         return p.maxFps === 15 && p.effectsOffAboveMs === 100; })()",
    );
    assert_eq!(saved(&stack, "max_fps"), "15");
    assert_eq!(saved(&stack, "effects_off_above_ms"), "100");

    stack.reload();
    wait_shown(&stack, "machine");
    assert_eq!(number(&stack, "maxFps"), 15.0);
    assert_eq!(number(&stack, "effectsOffAboveMs"), 100.0);
}

/// At most the frames a second the setting allows, however fast the page itself draws.
#[test]
fn a_running_bombe_draws_no_more_frames_than_allowed() {
    let stack = app(Duration::ZERO);
    save(&stack, "max_fps", "15");
    restart_with_the_bombe_on(&stack);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    stack.click(PREVIEW, "Play Preview");
    wait_running(&stack, true);
    // The page's own clock and the scene's count, read together.
    let read = "(async () => [performance.now(), \
        JSON.parse((await window.camerataBombe.scene()).probe()).framesDrawn])()";
    let at = |stack: &Stack| -> (f64, f64) {
        let both = stack.js(&format!("{read}.then(JSON.stringify)"));
        serde_json::from_str(both.as_str().unwrap()).unwrap()
    };
    wait_drawn(&stack, 1.0);
    let (from, first) = at(&stack);
    wait_drawn(&stack, 10.0);
    let (to, last) = at(&stack);
    let allowed = (to - from) / 1000.0 * 15.0 + 1.5;
    assert!(
        last - first <= allowed,
        "{} frames, {allowed} allowed",
        last - first
    );
}

/// A window of another size and a graphics chip that takes the canvas away and gives it back: one
/// new picture each, no loop, and nothing half drawn in between.
#[test]
fn a_resize_and_a_lost_canvas_each_end_in_one_whole_picture() {
    let stack = app(Duration::ZERO);
    restart_with_the_bombe_on(&stack);
    let (drawn, _, _) = frames(&stack);
    stack.set_window(1000, 700);
    stack.wait_for(
        "the picture at the new size",
        "(async () => { const p = JSON.parse((await window.camerataBombe.scene()).probe()); \
         return p.width === 1000 && p.height === 700; })()",
    );
    assert!(number(&stack, "framesDrawn") > drawn);
    assert_stands_still(&stack);

    stack.js(
        "(() => { window.lose = document.querySelector('canvas').getContext('webgl2') \
         .getExtension('WEBGL_lose_context'); window.lose.loseContext(); })()",
    );
    wait_shown(&stack, "waiting");
    assert_eq!(
        stack.js("getComputedStyle(document.querySelector('canvas')).visibility"),
        "hidden"
    );
    stack.js("window.lose.restoreContext()");
    wait_shown(&stack, "machine");
    assert_stands_still(&stack);
    assert_eq!(no_3d_lines(&stack), 1, "{}", stack.app_log());
}

/// The first screen comes first: the scene arrives once the projects are on screen, also when they
/// take a while.
#[test]
fn the_first_screen_does_not_wait_for_the_machine() {
    let stack =
        Stack::open_app_holding(Seed::Inspect, "/api/projects", Duration::from_millis(1500));
    stack.before_every_page(NOTE_TIMES);
    restart_with_the_bombe_on(&stack);
    let (projects, scene) = (
        noted(&stack, "window.firstSeen.projects"),
        scene_arrived(&stack),
    );
    assert!(
        scene > projects,
        "the scene came after {scene} ms, the projects after {projects} ms"
    );
}

/// A run does not wait for a quiet page: here the page never is.
#[test]
fn a_run_starts_the_machine_at_once() {
    let stack = app(Duration::ZERO);
    stack.before_every_page(NOTE_TIMES);
    stack.before_every_page(
        "setInterval(() => document.body && document.body.setAttribute('data-busy', Date.now()), 50);",
    );
    save(&stack, "enabled", "true");
    stack.reload();
    preview(&stack);
    let (running, scene) = (
        noted(&stack, "window.firstSeen.running"),
        scene_arrived(&stack),
    );
    assert!(
        scene < running + 2000.0,
        "the run began after {running} ms, the scene came after {scene} ms"
    );
}
