//! Throwaway spike for issue #1176: a spotlit machine in a dark room, drawn by
//! the `three-d` crate compiled to WebAssembly.
//!
//! The page owns nothing but a canvas. Rust owns the render loop, and the loop
//! only exists while "running" is on: when it is off, one still frame is drawn
//! and no `requestAnimationFrame` chain is left behind.

mod dial;
mod geom;
mod light;
mod post;
mod scene;

use std::cell::{Cell, RefCell};
use three_d::Context;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

/// The frame budget. A setting with defaults, honoured by the render loop.
#[derive(Clone, Copy)]
struct FrameBudget {
    /// Upper bound on drawn frames per second while running. 0 means "every vsync".
    max_fps: f64,
    /// If the measured mean frame interval (over 30 drawn frames) is above this
    /// many milliseconds, the post effects are switched off until the user turns
    /// them back on. The default is 40 ms, that is, "cannot hold 25 fps".
    skip_effects_above_ms: f64,
}

impl Default for FrameBudget {
    fn default() -> Self {
        Self { max_fps: 30.0, skip_effects_above_ms: 40.0 }
    }
}

struct App {
    gl: WebGl2RenderingContext,
    scene: scene::Scene,
    running: bool,
    effects_wanted: bool,
    effects_auto_off: bool,
    budget: FrameBudget,
    sim_time: f64,
    last_tick: f64,
    last_draw: f64,
    intervals: Vec<f64>,
    raf_handle: Option<i32>,
    /// (interval since previous drawn frame, CPU ms spent submitting it)
    frame_log: Vec<(f64, f64)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static LOOP: RefCell<Option<Closure<dyn FnMut(f64)>>> = const { RefCell::new(None) };
    static FRAMES_DRAWN: Cell<u32> = const { Cell::new(0) };
    static RAF_REQUESTS: Cell<u32> = const { Cell::new(0) };
}

fn window() -> web_sys::Window {
    web_sys::window().expect("window")
}
fn now() -> f64 {
    window().performance().expect("performance").now()
}
fn js_err<E: std::fmt::Display>(e: E) -> JsValue {
    JsValue::from_str(&e.to_string())
}

impl App {
    fn effects_on(&self) -> bool {
        self.effects_wanted && !self.effects_auto_off
    }

    fn draw(&mut self) {
        let effects = self.effects_on();
        self.scene.render(self.sim_time, self.running, effects);
        FRAMES_DRAWN.with(|c| c.set(c.get() + 1));
    }
}

fn request_frame(app: &mut App) {
    LOOP.with(|l| {
        if let Some(cb) = l.borrow().as_ref() {
            let id = window()
                .request_animation_frame(cb.as_ref().unchecked_ref())
                .ok();
            RAF_REQUESTS.with(|c| c.set(c.get() + 1));
            app.raf_handle = id;
        }
    });
}

fn on_frame(ts: f64) {
    APP.with(|a| {
        let mut guard = a.borrow_mut();
        let Some(app) = guard.as_mut() else { return };
        app.raf_handle = None;
        if !app.running {
            return;
        }
        // Honour the frame cap: skip drawing when we are ahead of the budget.
        let min_gap = if app.budget.max_fps > 0.0 { 1000.0 / app.budget.max_fps - 2.0 } else { 0.0 };
        if ts - app.last_draw >= min_gap {
            let dt = ts - app.last_tick;
            app.sim_time += dt.min(100.0) / 1000.0;
            app.last_tick = ts;
            let interval = ts - app.last_draw;
            app.last_draw = ts;
            let t0 = now();
            app.draw();
            let cpu = now() - t0;
            if app.frame_log.len() < 100_000 {
                app.frame_log.push((interval, cpu));
            }
            if app.effects_on() {
                app.intervals.push(interval);
                if app.intervals.len() >= 30 {
                    let mean = app.intervals.iter().sum::<f64>() / app.intervals.len() as f64;
                    if mean > app.budget.skip_effects_above_ms {
                        app.effects_auto_off = true;
                    }
                    app.intervals.clear();
                }
            }
        }
        request_frame(app);
    });
}

/// Creates the WebGL2 context on the canvas, builds the scene and draws one still frame.
#[wasm_bindgen]
pub fn init(canvas_id: &str, width: u32, height: u32) -> Result<(), JsValue> {
    let canvas: HtmlCanvasElement = window()
        .document()
        .and_then(|d| d.get_element_by_id(canvas_id))
        .ok_or_else(|| js_err("canvas not found"))?
        .dyn_into()?;
    canvas.set_width(width);
    canvas.set_height(height);
    let opts = js_sys::Object::new();
    js_sys::Reflect::set(&opts, &"antialias".into(), &false.into())?;
    js_sys::Reflect::set(&opts, &"alpha".into(), &false.into())?;
    js_sys::Reflect::set(&opts, &"powerPreference".into(), &"high-performance".into())?;
    let gl: WebGl2RenderingContext = canvas
        .get_context_with_context_options("webgl2", &opts)?
        .ok_or_else(|| js_err("no webgl2"))?
        .dyn_into()?;
    // Render targets in half float need this extension.
    gl.get_extension("EXT_color_buffer_float")?;
    gl.get_extension("EXT_color_buffer_half_float")?;
    let ctx = three_d::context::Context::from_webgl2_context(gl.clone());
    let ctx = Context::from_gl_context(std::sync::Arc::new(ctx)).map_err(js_err)?;
    let scene = scene::Scene::new(&ctx, width, height).map_err(js_err)?;
    let mut app = App {
        gl,
        scene,
        running: false,
        effects_wanted: true,
        effects_auto_off: false,
        budget: FrameBudget::default(),
        sim_time: 0.0,
        last_tick: 0.0,
        last_draw: 0.0,
        intervals: Vec::new(),
        raf_handle: None,
        frame_log: Vec::new(),
    };
    LOOP.with(|l| *l.borrow_mut() = Some(Closure::new(on_frame)));
    app.draw();
    APP.with(|a| *a.borrow_mut() = Some(app));
    Ok(())
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.borrow_mut().as_mut().map(f))
}

/// Starts or stops the loop. Stopping cancels the pending frame and draws one still frame.
#[wasm_bindgen]
pub fn set_running(on: bool) {
    with_app(|app| {
        if on == app.running {
            return;
        }
        app.running = on;
        if on {
            let t = now();
            app.last_tick = t;
            app.last_draw = t;
            app.intervals.clear();
            request_frame(app);
        } else {
            if let Some(id) = app.raf_handle.take() {
                let _ = window().cancel_animation_frame(id);
            }
            app.draw();
        }
    });
}

/// Turns bloom and depth of field on or off and redraws a still frame when idle.
#[wasm_bindgen]
pub fn set_effects(on: bool) {
    with_app(|app| {
        app.effects_wanted = on;
        app.effects_auto_off = false;
        app.intervals.clear();
        if !app.running {
            app.draw();
        }
    });
}

/// Frame budget: max frames per second (0 = every vsync) and the skip-effects threshold in ms.
#[wasm_bindgen]
pub fn set_budget(max_fps: f64, skip_effects_above_ms: f64) {
    with_app(|app| app.budget = FrameBudget { max_fps, skip_effects_above_ms });
}

/// [max_fps, skip_effects_above_ms, effects_auto_off (0/1), effects_wanted (0/1)]
#[wasm_bindgen]
pub fn budget_state() -> Vec<f64> {
    with_app(|app| {
        vec![
            app.budget.max_fps,
            app.budget.skip_effects_above_ms,
            app.effects_auto_off as u8 as f64,
            app.effects_wanted as u8 as f64,
        ]
    })
    .unwrap_or_default()
}

/// [frames drawn, requestAnimationFrame calls made by the loop]
#[wasm_bindgen]
pub fn counters() -> Vec<u32> {
    vec![FRAMES_DRAWN.with(Cell::get), RAF_REQUESTS.with(Cell::get)]
}

/// Tuning hook: set a named number.
#[wasm_bindgen]
pub fn set_param(name: &str, value: f32) {
    with_app(|app| {
        let p = &mut app.scene.params;
        match name {
            "key" => p.key_intensity = value,
            "rim" => p.rim_intensity = value,
            "fill" => p.fill_intensity = value,
            "hemi" => p.hemi_intensity = value,
            "bloom" => p.bloom_strength = value,
            "bloom_threshold" => p.bloom_threshold = value,
            "dof" => p.dof_scale = value,
            "dof_max" => p.dof_max_px = value,
            "beam" => p.beam_gain = value,
            "lamp" => p.lamp_glow = value,
            _ => {}
        }
        if !app.running {
            app.draw();
        }
    });
}

/// Draws one frame at simulation time `t` seconds (for screenshots).
#[wasm_bindgen]
pub fn draw_at(t: f64, running: bool) {
    with_app(|app| {
        app.sim_time = t;
        let was = app.running;
        app.running = running;
        app.draw();
        app.running = was;
    });
}

/// Benchmark: draws frames back to back for `seconds`, waiting for the GPU after each
/// one by reading a pixel back. Returns the per-frame wall time in milliseconds.
#[wasm_bindgen]
pub fn bench(seconds: f64, effects: bool) -> Vec<f64> {
    with_app(|app| {
        let saved = (app.effects_wanted, app.effects_auto_off, app.running);
        app.effects_wanted = effects;
        app.effects_auto_off = false;
        app.running = true;
        let mut times = Vec::new();
        let start = now();
        let mut buf = [0u8; 4];
        let mut t = 0.0;
        while now() - start < seconds * 1000.0 {
            let t0 = now();
            t += 1.0 / 60.0;
            app.sim_time = t;
            app.draw();
            app.gl.bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, None);
            let _ = app.gl.read_pixels_with_opt_u8_array(
                0, 0, 1, 1,
                WebGl2RenderingContext::RGBA,
                WebGl2RenderingContext::UNSIGNED_BYTE,
                Some(&mut buf),
            );
            times.push(now() - t0);
        }
        app.effects_wanted = saved.0;
        app.effects_auto_off = saved.1;
        app.running = saved.2;
        times
    })
    .unwrap_or_default()
}

/// Returns and clears the log of drawn frames as flat pairs:
/// [interval_ms, cpu_submit_ms, interval_ms, cpu_submit_ms, ...]
#[wasm_bindgen]
pub fn take_frame_log() -> Vec<f64> {
    with_app(|app| {
        let flat = app.frame_log.iter().flat_map(|(a, b)| [*a, *b]).collect();
        app.frame_log.clear();
        flat
    })
    .unwrap_or_default()
}
