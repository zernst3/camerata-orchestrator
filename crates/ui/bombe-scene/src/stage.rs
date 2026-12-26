//! The scene on its canvas: when a frame is drawn, and when none is.
//!
//! A frame is asked for in two cases only: the machine is running, or a still picture has to be
//! drawn again (the window changed its size, the system its wish for reduced motion, or the graphics
//! chip gave the canvas back).
//!
//! The page (`assets/bombe/host.js`) holds the frame callback, not this file: a JavaScript error
//! passes through WebAssembly without unwinding it, so only the page can catch one. After it, as after
//! a panic, the stage stays borrowed and draws nothing more. The event handlers below therefore draw
//! nothing themselves; they ask for a frame.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{EventTarget, HtmlCanvasElement, MediaQueryList, WebGl2RenderingContext};

use crate::budget::{FrameBudget, Pace};
use crate::colors::Colors;
use crate::motion::{self, Pose};
use crate::scene::Scene;

/// What the app asks for.
#[derive(Clone, Copy, PartialEq)]
pub struct Settings {
    pub running: bool,
    pub drift: bool,
    pub budget: FrameBudget,
    pub colors: Colors,
}

/// The most frames [`take_frame_log`] holds (an hour at 30 a second).
const LOG_LIMIT: usize = 108_000;

struct Stage {
    canvas: HtmlCanvasElement,
    gl: WebGl2RenderingContext,
    /// `None` while the graphics chip has taken the canvas away.
    scene: Option<Scene>,
    settings: Settings,
    reduced_motion: bool,
    /// Set for good once the budget was missed; another budget gives the effects a new try.
    effects_off: bool,
    pace: Pace,
    clock_s: f64,
    drift_s: f64,
    /// The one fixed frame of a picture, with its lamps lit or dark.
    held: Option<bool>,
    resized: bool,
    /// The graphics chip gave the canvas back: everything on it has to be built again.
    given_back: bool,
    /// Asks the page for a frame (`true`), or takes that back (`false`).
    frames: js_sys::Function,
    frame_asked: bool,
    frame_log: Vec<(f64, f64)>,
    listeners: Vec<Listener>,
}

thread_local! {
    static STAGE: RefCell<Option<Stage>> = const { RefCell::new(None) };
    /// Outside [`STAGE`], because a panic reports while the stage is borrowed.
    static REPORT: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
    static FRAMES_DRAWN: Cell<u32> = const { Cell::new(0) };
    static FRAMES_REQUESTED: Cell<u32> = const { Cell::new(0) };
}

/// An event handler that is taken off again when it is dropped.
struct Listener {
    target: EventTarget,
    event: &'static str,
    handler: Closure<dyn FnMut(web_sys::Event)>,
}

impl Listener {
    fn new(
        target: &EventTarget,
        event: &'static str,
        handler: impl FnMut(web_sys::Event) + 'static,
    ) -> Result<Self, String> {
        let handler = Closure::new(handler);
        target
            .add_event_listener_with_callback(event, handler.as_ref().unchecked_ref())
            .map_err(|_| format!("cannot listen for {event}"))?;
        Ok(Self {
            target: target.clone(),
            event,
            handler,
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self
            .target
            .remove_event_listener_with_callback(self.event, self.handler.as_ref().unchecked_ref());
    }
}

fn window() -> Result<web_sys::Window, String> {
    web_sys::window().ok_or_else(|| "no window".to_string())
}

fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map_or(0.0, |p| p.now())
}

fn report(what: &str, why: &str) {
    let report = REPORT.with(|r| r.try_borrow().ok().and_then(|r| r.clone()));
    if let Some(report) = report {
        let _ = report.call2(&JsValue::NULL, &what.into(), &why.into());
    }
}

/// Runs `f` on the stage, if there is one. After a panic the stage stays borrowed for good, and
/// everything that would touch it is left out from then on.
fn with_stage<R>(f: impl FnOnce(&mut Stage) -> R) -> Option<R> {
    STAGE.with(|stage| stage.try_borrow_mut().ok()?.as_mut().map(f))
}

fn context_of(canvas: &HtmlCanvasElement) -> Result<WebGl2RenderingContext, String> {
    let options = js_sys::Object::new();
    for (name, value) in [
        ("antialias", JsValue::FALSE),
        ("alpha", JsValue::FALSE),
        // A background is no reason to wake a second, hungrier graphics chip.
        ("powerPreference", "low-power".into()),
    ] {
        js_sys::Reflect::set(&options, &name.into(), &value)
            .map_err(|_| "cannot set the canvas options".to_string())?;
    }
    canvas
        .get_context_with_context_options("webgl2", &options)
        .ok()
        .flatten()
        .and_then(|context| context.dyn_into().ok())
        .ok_or_else(|| "this web view has no WebGL 2".to_string())
}

/// Builds the scene on `gl` at the canvas's size.
fn build(
    canvas: &HtmlCanvasElement,
    gl: &WebGl2RenderingContext,
    colors: &Colors,
) -> Result<Scene, String> {
    // Either one lets a half-float texture be drawn into, which every pass needs.
    let float = ["EXT_color_buffer_float", "EXT_color_buffer_half_float"]
        .map(|name| gl.get_extension(name).ok().flatten().is_some());
    if !float.contains(&true) {
        return Err("this graphics chip cannot draw into half-float textures".to_string());
    }
    let (width, height) = motion::drawing_size(canvas.client_width(), canvas.client_height());
    canvas.set_width(width);
    canvas.set_height(height);
    // three-d takes an `Arc`; a page has one thread, so nothing is ever shared across two.
    #[allow(clippy::arc_with_non_send_sync)]
    let glow = Arc::new(three_d::context::Context::from_webgl2_context(gl.clone()));
    let context = three_d::Context::from_gl_context(glow).map_err(|e| e.to_string())?;
    Scene::new(&context, width, height, colors)
}

impl Stage {
    fn effects(&self) -> bool {
        !self.effects_off
    }

    fn drifts(&self) -> bool {
        self.settings.drift && !self.reduced_motion
    }

    fn pose(&self) -> Pose {
        if self.held.is_some() || !self.drifts() {
            motion::REST
        } else {
            motion::drift(self.drift_s)
        }
    }

    fn runs(&self) -> bool {
        self.settings.running && self.held.is_none() && self.scene.is_some()
    }

    fn draw(&mut self) {
        let (pose, effects) = (self.pose(), self.effects());
        let (t, lamps) = match self.held {
            Some(lamps) => (motion::PICTURE_AT_S, lamps),
            None => (self.clock_s, self.settings.running),
        };
        let Some(scene) = self.scene.as_mut() else {
            return;
        };
        if std::mem::take(&mut self.resized) {
            let (width, height) =
                motion::drawing_size(self.canvas.client_width(), self.canvas.client_height());
            self.canvas.set_width(width);
            self.canvas.set_height(height);
            scene.resize(width, height);
        }
        scene.look_from(pose);
        scene.render(t, lamps, effects);
        FRAMES_DRAWN.with(|n| n.set(n.get().wrapping_add(1)));
    }

    /// Draws the first picture and makes sure the graphics chip took it.
    fn draw_checked(&mut self) -> Result<(), String> {
        self.draw();
        match self.gl.get_error() {
            WebGl2RenderingContext::NO_ERROR => Ok(()),
            error => Err(format!("the first picture failed (WebGL error {error:#x})")),
        }
    }

    fn request_frame(&mut self) {
        if std::mem::replace(&mut self.frame_asked, true) {
            return;
        }
        let _ = self.frames.call1(&JsValue::NULL, &JsValue::TRUE);
        FRAMES_REQUESTED.with(|n| n.set(n.get().wrapping_add(1)));
    }

    fn cancel_frame(&mut self) {
        if std::mem::take(&mut self.frame_asked) {
            let _ = self.frames.call1(&JsValue::NULL, &JsValue::FALSE);
        }
    }

    /// From here on the machine moves, or stands: starts the loop, or ends it with one still
    /// picture.
    fn settle(&mut self) {
        if self.given_back {
            // The frame that builds everything again is asked for already, and settles it.
            return;
        }
        if self.runs() {
            self.pace = Pace::starting(now_ms());
            self.request_frame();
        } else {
            self.cancel_frame();
            self.draw();
        }
    }

    /// The frame that was asked for. `true` when it brought the picture back on a returned canvas.
    fn on_frame(&mut self, now: f64) -> Result<bool, String> {
        self.frame_asked = false;
        if std::mem::take(&mut self.given_back) {
            self.scene = Some(build(&self.canvas, &self.gl, &self.settings.colors)?);
            self.draw_checked()?;
            if self.runs() {
                self.settle();
            }
            return Ok(true);
        }
        if !self.runs() {
            self.draw();
            return Ok(false);
        }
        let budget = self.settings.budget;
        if let Some(tick) = self.pace.tick(now, budget) {
            self.clock_s += tick.advance_s;
            if self.drifts() {
                self.drift_s += tick.advance_s;
            }
            let before = now_ms();
            self.draw();
            if self.frame_log.len() < LOG_LIMIT {
                self.frame_log.push((tick.interval_ms, now_ms() - before));
            }
            if self.effects() && self.pace.too_slow(tick.interval_ms, budget) {
                self.effects_off = true;
            }
        }
        self.request_frame();
        Ok(false)
    }

    fn apply(&mut self, next: Settings) -> Result<(), String> {
        let before = std::mem::replace(&mut self.settings, next);
        if before == next {
            return Ok(());
        }
        if before.budget != next.budget {
            self.effects_off = false;
        }
        if before.drift && !next.drift {
            self.drift_s = 0.0;
        }
        if before.colors != next.colors && self.scene.is_some() {
            self.scene = Some(build(&self.canvas, &self.gl, &next.colors)?);
        }
        // Still running: the next frame shows the change.
        if !(before.running && self.runs()) {
            self.settle();
        }
        Ok(())
    }
}

/// Leaves the plain background: the loop ends, the memory goes and the app hears why.
fn give_up(why: &str) {
    report("plain", why);
    stop();
}

fn listeners(
    canvas: &HtmlCanvasElement,
    motion: Option<&MediaQueryList>,
) -> Result<Vec<Listener>, String> {
    let mut all = vec![
        Listener::new(window()?.as_ref(), "resize", |_| {
            with_stage(|stage| {
                stage.resized = true;
                stage.request_frame();
            });
        })?,
        Listener::new(canvas.as_ref(), "webglcontextlost", |event| {
            // Without this the web view never gives the canvas back.
            event.prevent_default();
            with_stage(|stage| {
                stage.cancel_frame();
                stage.given_back = false;
                stage.scene = None;
            });
            report("hidden", "the graphics chip took the canvas away");
        })?,
        Listener::new(canvas.as_ref(), "webglcontextrestored", |_| {
            with_stage(|stage| {
                stage.given_back = true;
                stage.request_frame();
            });
        })?,
    ];
    if let Some(query) = motion {
        let asked = query.clone();
        all.push(Listener::new(query.as_ref(), "change", move |_| {
            with_stage(|stage| {
                stage.reduced_motion = asked.matches();
                stage.drift_s = 0.0;
                stage.request_frame();
            });
        })?);
    }
    Ok(all)
}

pub fn start(
    canvas: HtmlCanvasElement,
    report_to: js_sys::Function,
    frames: js_sys::Function,
    settings: Settings,
) -> Result<(), String> {
    stop();
    if STAGE.with(|stage| stage.try_borrow_mut().is_err()) {
        return Err("the drawing broke down earlier".to_string());
    }
    REPORT.with(|r| *r.borrow_mut() = Some(report_to));
    std::panic::set_hook(Box::new(|info| {
        report("plain", &format!("the drawing broke down: {info}"));
    }));
    let motion = window()?
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten();
    let gl = context_of(&canvas)?;
    let scene = build(&canvas, &gl, &settings.colors)?;
    let mut stage = Stage {
        listeners: listeners(&canvas, motion.as_ref())?,
        canvas,
        gl,
        scene: Some(scene),
        settings,
        reduced_motion: motion.is_some_and(|query| query.matches()),
        effects_off: false,
        pace: Pace::default(),
        clock_s: 0.0,
        drift_s: 0.0,
        held: None,
        resized: false,
        given_back: false,
        frames,
        frame_asked: false,
        frame_log: Vec::new(),
    };
    stage.draw_checked()?;
    if stage.runs() {
        stage.settle();
    }
    STAGE.with(|slot| *slot.borrow_mut() = Some(stage));
    report("drawn", "");
    Ok(())
}

pub fn on_frame(now: f64) {
    match with_stage(|stage| stage.on_frame(now)) {
        Some(Ok(true)) => report("drawn", ""),
        Some(Err(why)) => give_up(&why),
        Some(Ok(false)) | None => {}
    }
}

pub fn apply(settings: Settings) {
    if let Some(Err(why)) = with_stage(|stage| stage.apply(settings)) {
        give_up(&why);
    }
}

pub fn stop() {
    let stage = STAGE.with(|slot| slot.try_borrow_mut().ok().and_then(|mut slot| slot.take()));
    if let Some(mut stage) = stage {
        stage.cancel_frame();
        stage.listeners.clear();
        stage.scene = None;
        if let Ok(Some(context)) = stage.gl.get_extension("WEBGL_lose_context") {
            context
                .unchecked_into::<web_sys::WebglLoseContext>()
                .lose_context();
        }
    }
    REPORT.with(|r| {
        if let Ok(mut r) = r.try_borrow_mut() {
            *r = None;
        }
    });
}

pub fn hold_picture(running: bool) {
    with_stage(|stage| {
        stage.held = Some(running);
        stage.settle();
    });
}

pub fn probe() -> String {
    let (drawn, requested) = (
        FRAMES_DRAWN.with(Cell::get),
        FRAMES_REQUESTED.with(Cell::get),
    );
    let of_stage = with_stage(|stage| {
        let pose = stage.pose();
        let budget = stage.settings.budget;
        format!(
            r#""running":{},"effects":{},"reducedMotion":{},"clock":{:.3},"angle":{:.6},"lift":{:.6},"maxFps":{},"effectsOffAboveMs":{},"width":{},"height":{}"#,
            stage.runs(),
            stage.effects(),
            stage.reduced_motion,
            stage.clock_s,
            pose.angle,
            pose.lift,
            budget.max_fps,
            budget.effects_off_above_ms,
            stage.canvas.width(),
            stage.canvas.height(),
        )
    });
    let of_stage = of_stage.map_or(String::new(), |fields| format!(",{fields}"));
    format!(r#"{{"framesDrawn":{drawn},"framesRequested":{requested}{of_stage}}}"#)
}

pub fn take_frame_log() -> Vec<f64> {
    with_stage(|stage| {
        std::mem::take(&mut stage.frame_log)
            .into_iter()
            .flat_map(|(interval, submit)| [interval, submit])
            .collect()
    })
    .unwrap_or_default()
}

pub fn bench(seconds: f64, effects: bool) -> Vec<f64> {
    with_stage(|stage| {
        let saved = (stage.effects_off, stage.settings.running, stage.clock_s);
        stage.effects_off = !effects;
        stage.settings.running = true;
        let mut times = Vec::new();
        let mut pixel = [0u8; 4];
        let start = now_ms();
        while now_ms() - start < seconds * 1000.0 {
            let before = now_ms();
            stage.clock_s += 1.0 / 60.0;
            stage.draw();
            // Reading a pixel back waits until the chip is done.
            stage
                .gl
                .bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, None);
            let _ = stage.gl.read_pixels_with_opt_u8_array(
                0,
                0,
                1,
                1,
                WebGl2RenderingContext::RGBA,
                WebGl2RenderingContext::UNSIGNED_BYTE,
                Some(&mut pixel),
            );
            times.push(now_ms() - before);
        }
        (stage.effects_off, stage.settings.running, stage.clock_s) = saved;
        stage.pace = Pace::starting(now_ms());
        times
    })
    .unwrap_or_default()
}
