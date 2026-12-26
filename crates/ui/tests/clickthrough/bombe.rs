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
const LOST: &str = "took the Bombe's canvas away";

/// Counts the frames the scene asks the browser for, apart from the scene's own count: the
/// harness and the app ask for frames too, but only the scene does so from WebAssembly.
const COUNT_FRAMES: &str = "window.sceneAskedFor = 0;
  const ask = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (f) => {
    if (new Error().stack.includes('wasm')) window.sceneAskedFor += 1;
    return ask(f);
  };";

/// Notes when the page first shows its projects, on the clock of `bombe-load`, the mark `host.js`
/// sets when the scene arrives.
const NOTE_PROJECTS: &str = "new MutationObserver(() => {
    if (!window.projectsAt && document.querySelector('.pg-list')) {
      window.projectsAt = performance.now();
    }
  }).observe(document, { subtree: true, childList: true });";

/// From now on every drawing call throws, as a web view does that has lost its graphics.
const DRAWING_THROWS: &str = "(() => { for (const call of ['drawArrays', 'drawElements', \
    'drawArraysInstanced', 'drawElementsInstanced']) \
    WebGL2RenderingContext.prototype[call] = () => { throw new Error('made to fail'); }; })()";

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

fn log_lines(stack: &Stack, about: &str) -> usize {
    stack
        .app_log()
        .lines()
        .filter(|line| line.contains(about))
        .count()
}

fn no_3d_lines(stack: &Stack) -> usize {
    log_lines(stack, NO_3D)
}

/// A number the page noted, in milliseconds since it was opened.
fn noted(stack: &Stack, expr: &str) -> f64 {
    stack
        .js(expr)
        .as_f64()
        .unwrap_or_else(|| panic!("the page has no {expr}"))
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

/// The plain background, one line in the log, nothing said to the user, no graphics memory held.
fn assert_plain(stack: &Stack) {
    wait_shown(stack, "plain");
    assert_eq!(canvases(stack), 0);
    assert_eq!(no_3d_lines(stack), 1, "{}", stack.app_log());
    assert_eq!(said_about_it(stack), Vec::<String>::new());
}

/// Keeps every graphics context the page makes, to ask later whether it was given back.
const KEEP_CONTEXTS: &str = "window.contexts = [];
  const own = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (...asked) {
    const context = own.apply(this, asked);
    if (asked[0] === 'webgl2' && context && !window.contexts.includes(context)) {
      window.contexts.push(context);
    }
    return context;
  };";

fn wait_contexts_given_back(stack: &Stack) {
    stack.wait_for(
        "every graphics context to be given back",
        "window.contexts.length > 0 && window.contexts.every((c) => c.isContextLost())",
    );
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
    // Long enough for a few frames drawn in software beside other tests.
    let stack = app(Duration::from_secs(15));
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
    // One judgement takes 30 frames, and one drawn in software can take a second.
    stack.wait_for_within(
        "the light effects to go off",
        "(async () => !JSON.parse((await window.camerataBombe.scene()).probe()).effects)()",
        Duration::from_secs(90),
    );
    // Still running, only plainer.
    wait_drawn(&stack, 2.0);

    choose(&stack, EFFECTS, "100");
    choose(&stack, MAX_FPS, "15");
    stack.wait_for(
        "the scene to take the new budget and try the light effects again",
        "(async () => { const p = JSON.parse((await window.camerataBombe.scene()).probe()); \
         return p.maxFps === 15 && p.effectsOffAboveMs === 100 && p.effects; })()",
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
    // A setting that comes right after the canvas, before anything is drawn on it again.
    stack.js(
        "document.querySelector('canvas').addEventListener('webglcontextrestored', () => \
         window.camerataBombe.apply([false, false, 24, 40, 0x1d3a6b, 0x21407a, 0xd4e7ff, 1]))",
    );
    stack.js("window.lose.restoreContext()");
    wait_shown(&stack, "machine");
    assert_eq!(number(&stack, "maxFps"), 24.0);
    assert_stands_still(&stack);
    assert_eq!(no_3d_lines(&stack), 0, "{}", stack.app_log());
    assert_eq!(log_lines(&stack, LOST), 1, "{}", stack.app_log());
}

/// The first screen comes first: the scene arrives once the projects are on screen, also when they
/// take a while.
#[test]
fn the_first_screen_does_not_wait_for_the_machine() {
    let stack =
        Stack::open_app_holding(Seed::Inspect, "/api/projects", Duration::from_millis(1500));
    stack.before_every_page(NOTE_PROJECTS);
    restart_with_the_bombe_on(&stack);
    // read at once: both were noted before the machine showed, and neither changes again.
    let projects = noted(&stack, "window.projectsAt");
    // read at once: as above.
    let scene = noted(
        &stack,
        "performance.getEntriesByName('bombe-load')[0].startTime",
    );
    assert!(
        scene > projects,
        "the scene came after {scene} ms, the projects after {projects} ms"
    );
}

/// A run does not wait for a quiet page: here the page's clock stands still, so neither the quiet
/// nor the end of the waiting ever comes.
#[test]
fn a_run_starts_the_machine_at_once() {
    let stack = app(Duration::ZERO);
    stack.before_every_page("const opened = Date.now(); Date.now = () => opened;");
    save(&stack, "enabled", "true");
    stack.reload();
    stack.wait_frames(20);
    wait_shown(&stack, "off");
    assert_eq!(stack.js("typeof window.camerataBombe"), "undefined");
    preview(&stack);
}

/// A drawing call that throws in the middle of a run must not leave the machine standing there,
/// lit and still. Nor does one that throws while a setting is taken over.
#[test]
fn a_drawing_call_that_throws_ends_in_the_plain_background() {
    let stack = app(Duration::ZERO);
    stack.before_every_page(KEEP_CONTEXTS);
    restart_with_the_bombe_on(&stack);
    preview(&stack);
    stack.js(DRAWING_THROWS);
    assert_plain(&stack);
    wait_contexts_given_back(&stack);
    // The app goes on, and switching the Bombe off and on again changes nothing.
    stack.click(TOGGLE, "ON");
    wait_shown(&stack, "off");
    stack.click(TOGGLE, "OFF");
    assert_plain(&stack);

    // Idle, by a setting: the still picture is drawn again for it.
    stack.reload();
    wait_shown(&stack, "machine");
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    stack.js(DRAWING_THROWS);
    stack.click(DRIFT, "OFF");
    wait_shown(&stack, "plain");
    assert_eq!(canvases(&stack), 0);
}

/// A graphics chip that takes the canvas away during a run and gives it back: the machine turns
/// again. The log says so in a line of its own, and a real failure after it is still logged.
#[test]
fn a_canvas_lost_during_a_run_comes_back_turning() {
    let stack = app(Duration::ZERO);
    restart_with_the_bombe_on(&stack);
    preview(&stack);
    stack.js(
        "(() => { window.lose = document.querySelector('canvas').getContext('webgl2') \
         .getExtension('WEBGL_lose_context'); window.lose.loseContext(); })()",
    );
    wait_shown(&stack, "waiting");
    stack.js("window.lose.restoreContext()");
    wait_shown(&stack, "machine");
    let clock = number(&stack, "clock");
    wait_drawn(&stack, 3.0);
    assert_eq!(scene(&stack, "running"), true);
    assert!(number(&stack, "clock") > clock, "the drums turn again");
    assert_eq!(log_lines(&stack, LOST), 1, "{}", stack.app_log());
    assert_eq!(no_3d_lines(&stack), 0, "{}", stack.app_log());

    stack.js(DRAWING_THROWS);
    assert_plain(&stack);
}

/// Settings that change while the scene is still being loaded count, and switching the Bombe off
/// gives the graphics memory back.
#[test]
fn settings_that_come_while_the_scene_loads_count_and_off_frees_the_memory() {
    let stack = app(Duration::ZERO);
    stack.before_every_page(KEEP_CONTEXTS);
    stack.before_every_page(
        "const own_instantiate = WebAssembly.instantiate;
         const let_it_load = new Promise((go) => { window.letItLoad = go; });
         WebAssembly.instantiate = async (...given) => {
           await let_it_load;
           return own_instantiate(...given);
         };",
    );
    save(&stack, "enabled", "true");
    stack.reload();
    wait_shown(&stack, "waiting");
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&SETTINGS);
    choose(&stack, MAX_FPS, "15");
    stack.click(DRIFT, "OFF");
    stack.wait_text(DRIFT, "ON");
    stack.click(PREVIEW, "Play Preview");
    wait_running(&stack, true);
    assert_eq!(
        stack.js("window.contexts.length"),
        0,
        "nothing is drawn yet"
    );

    stack.js("window.letItLoad()");
    wait_shown(&stack, "machine");
    assert_eq!(number(&stack, "maxFps"), 15.0);
    assert_eq!(scene(&stack, "running"), true);
    let still = number(&stack, "angle");
    wait_drawn(&stack, 5.0);
    assert_ne!(number(&stack, "angle"), still, "the camera drifts");

    stack.click(TOGGLE, "ON");
    wait_shown(&stack, "off");
    wait_contexts_given_back(&stack);
}

/// A run is seen on the machine itself: its lamps burn, and the layer comes forward.
#[test]
fn a_running_machine_lights_up() {
    // After each frame, while it is still on the canvas: how many pixels around the three lamps
    // are lamp yellow.
    const COUNT_LIT: &str = "const next = window.requestAnimationFrame.bind(window);
      window.requestAnimationFrame = (f) => next((now) => {
        f(now);
        const canvas = document.querySelector('canvas.bombe-canvas-drawn');
        if (!canvas) return;
        const copy = new OffscreenCanvas(canvas.width, canvas.height).getContext('2d');
        copy.drawImage(canvas, 0, 0);
        const { data } = copy.getImageData(0, 0, canvas.width >> 1, canvas.height >> 1);
        let lit = 0;
        for (let i = 0; i < data.length; i += 4) {
          if (data[i] > 180 && data[i] > data[i + 2] + 50) lit += 1;
        }
        if (data.some((v, i) => i % 4 !== 3 && v > 0)) window.lit = lit;
      });";
    let stack = app(Duration::ZERO);
    stack.before_every_page(COUNT_LIT);
    restart_with_the_bombe_on(&stack);
    let opacity = "getComputedStyle(document.querySelector('#bg-bombe-machine')).opacity";
    stack.wait_reads("how far back an idle layer stands", opacity, "0.5");
    // The still picture again, for a new window size.
    stack.set_window(1000, 700);
    stack.wait_reads("the lamps of an idle machine", "window.lit", 0);

    preview(&stack);
    stack.wait_for("the lamps to burn", "window.lit > 10");
    stack.wait_reads("how far the layer comes forward", opacity, "1");
}
