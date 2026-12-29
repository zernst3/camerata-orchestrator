//! #917: how the click-through presses a target, never blind. [`Stack::aim_and_press`] waits until
//! the target holds still with nothing on top of it, moves the pointer there, waits again (the
//! pointer's arrival can re-draw the page) and presses at that very point; [`PRESS_JS`]'s guard
//! stops any part of the press that would still reach something else that acts before the app's
//! listeners see it. `support.rs` marks the target and judges where the press went; see
//! `docs/UI_TESTING.md` (Pressing).

use std::time::{Duration, Instant};

use headless_chrome::browser::tab::point::Point;
use headless_chrome::protocol::cdp::Input;
use serde_json::Value;

use super::{Stack, PATIENCE};

/// #917: how many times the pointer is moved onto a target that the pointer's own arrival keeps
/// re-drawing somewhere else before the press is refused.
const POINTER_MOVES: usize = 4;

/// The longest single wait in the page for the target to hold still ([`Stack::aim`] waits up to
/// [`PATIENCE`] in steps of this).
const AIM_STEP: Duration = Duration::from_millis(1000);

/// The animation frames running in which the target must not move before the press (#917):
/// `T.STEADY` in [`PRESS_JS`].
const STEADY_FRAMES: u32 = 3;

/// Why a press was not made.
pub(super) enum Unpressed {
    /// The target and any copy of it went away before the press: mark it again.
    Gone(String),
    /// The test cannot go on: the message says why.
    Refused(String),
}

/// One mouse button event (the left button, one click) at `at`.
fn mouse_event(
    kind: Input::DispatchMouseEventTypeOption,
    at: (f64, f64),
) -> Input::DispatchMouseEvent {
    Input::DispatchMouseEvent {
        Type: kind,
        x: at.0,
        y: at.1,
        button: Some(Input::MouseButton::Left),
        click_count: Some(1),
        modifiers: None,
        timestamp: None,
        buttons: None,
        force: None,
        tangential_pressure: None,
        tilt_x: None,
        tilt_y: None,
        twist: None,
        delta_x: None,
        delta_y: None,
        pointer_Type: None,
    }
}

impl Stack {
    /// Move the pointer to the page point (`x`, `y`) and press nothing. The caller reads what is
    /// under it.
    pub fn move_to(&self, x: f64, y: f64) {
        self.tab
            .move_mouse_to_point(Point { x, y })
            .unwrap_or_else(|e| {
                panic!(
                    "{}",
                    self.with_chrome(format!("moving to ({x}, {y}) failed: {e}"))
                )
            });
    }

    /// Drag with the left button from the page point `from` to `to`: press, move in steps, release.
    /// The caller says what is under `from` and reads what the drag did.
    pub fn drag(&self, from: (f64, f64), to: (f64, f64)) {
        let call = |kind, at: (f64, f64)| {
            self.tab
                .call_method(mouse_event(kind, at))
                .unwrap_or_else(|e| {
                    panic!(
                        "{}",
                        self.with_chrome(format!("the mouse event at {at:?} failed: {e}"))
                    )
                });
        };
        self.tab
            .move_mouse_to_point(Point {
                x: from.0,
                y: from.1,
            })
            .unwrap_or_else(|e| {
                panic!(
                    "{}",
                    self.with_chrome(format!("moving to {from:?} failed: {e}"))
                )
            });
        call(Input::DispatchMouseEventTypeOption::MousePressed, from);
        let steps = 8;
        for i in 1..=steps {
            let t = f64::from(i) / f64::from(steps);
            let at = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            call(Input::DispatchMouseEventTypeOption::MouseMoved, at);
        }
        call(Input::DispatchMouseEventTypeOption::MouseReleased, to);
    }

    /// Aim at the marked target ([`Self::aim`]), move the pointer there, aim again (the pointer's
    /// arrival can re-draw the page) until the target holds still under the pointer, then press
    /// and release at that point. Returns where the press went ([`Self::press_verdict`]).
    pub(super) fn aim_and_press(&self, what: &str) -> Result<String, Unpressed> {
        let mut at = self.aim(what, false, None)?;
        // Each move puts the pointer where the target is now. The target moves again only if the
        // page re-draws it once more under the pointer; a page that keeps doing that is not one a
        // person could press either.
        for _ in 0..POINTER_MOVES {
            self.tab
                .move_mouse_to_point(Point { x: at.0, y: at.1 })
                .map_err(|e| {
                    Unpressed::Refused(self.with_chrome(format!("moving to {what} failed: {e}")))
                })?;
            let now = self.aim(what, true, Some(at))?;
            if now != at {
                at = now;
                continue;
            }
            if !self.js_bool(&format!("T.release({}, {})", at.0, at.1)) {
                // It moved between the last frame counted and this check: aim again.
                at = self.aim(what, true, Some(at))?;
                continue;
            }
            for kind in [
                Input::DispatchMouseEventTypeOption::MousePressed,
                Input::DispatchMouseEventTypeOption::MouseReleased,
            ] {
                self.tab.call_method(mouse_event(kind, at)).map_err(|e| {
                    Unpressed::Refused(self.with_chrome(format!("pressing {what} failed: {e}")))
                })?;
            }
            return Ok(self.press_verdict());
        }
        Err(Unpressed::Refused(format!(
            "the press on {what} was not made: the page moved it again each of the \
             {POINTER_MOVES} times the pointer arrived on it"
        )))
    }

    /// Wait until the marked target holds still with nothing on top of it (`T.aim`, in steps of at
    /// most [`AIM_STEP`] so no single DevTools call runs long), for at most [`PATIENCE`]. `fresh`
    /// counts the steady frames from now (the pointer has just moved). `pointer` is where the
    /// pointer is, once it has moved. The point to press, in the viewport's pixels.
    fn aim(
        &self,
        what: &str,
        fresh: bool,
        pointer: Option<(f64, f64)>,
    ) -> Result<(f64, f64), Unpressed> {
        let start = Instant::now();
        let mut fresh = fresh;
        loop {
            // An object comes back from the page by reference, so it is sent as JSON text.
            let seen: Value = serde_json::from_str(&self.js_string(&format!(
                "T.aim({}, {fresh}).then(JSON.stringify)",
                AIM_STEP.as_millis()
            )))
            .unwrap_or(Value::Null);
            fresh = false;
            let state = seen["state"].as_str().unwrap_or("");
            let point = (seen["x"].as_f64(), seen["y"].as_f64());
            let under = seen["under"].as_str().unwrap_or("");
            match state {
                "steady" => {
                    if let (Some(x), Some(y)) = point {
                        return Ok((x, y));
                    }
                }
                "gone" => {
                    // Once the pointer is on it, a target that goes with nothing in its place
                    // and something that acts under the pointer is not re-found: what the test
                    // meant to press is no longer clear.
                    if let (Some(_), Some(acts)) = (pointer, under.strip_prefix("stray:")) {
                        return Err(Unpressed::Refused(format!(
                            "the press on {what} was not made: the page re-drew when the pointer \
                             arrived, {what} went away with no copy in its place, and under the \
                             pointer now is {acts}, so the test cannot go on"
                        )));
                    }
                    return Err(Unpressed::Gone(format!(
                        "the marked element is gone: neither {what} nor a copy of it is on the page"
                    )));
                }
                _ => {}
            }
            if start.elapsed() > PATIENCE {
                let at = match point {
                    (Some(x), Some(y)) => format!(" at ({x:.0}, {y:.0})"),
                    _ => String::new(),
                };
                let why = match state {
                    "covered" => {
                        let cover = under
                            .strip_prefix("stray:")
                            .or_else(|| under.strip_prefix("inert:"))
                            .unwrap_or(under);
                        let kind = if under.starts_with("inert:") {
                            ", which does nothing when pressed"
                        } else {
                            ""
                        };
                        format!("{cover}{kind} is on top of it{at}")
                    }
                    "unseen" => format!(
                        "no part of it is inside the window, even scrolled into view (its box: \
                         left, top, width, height {}; the window: {})",
                        seen["box"].as_str().unwrap_or("?"),
                        seen["window"].as_str().unwrap_or("?")
                    ),
                    _ => format!(
                        "it did not hold still for {STEADY_FRAMES} animation frames running{at}"
                    ),
                };
                return Err(Unpressed::Refused(format!(
                    "the press on {what} was not made: after {PATIENCE:?}, {why}"
                )));
            }
        }
    }
}

/// The page's press helpers, added to `T` ([`super::HELPERS_JS`]) after every navigation.
pub(super) const PRESS_JS: &str = r#"
Object.assign(window.T, {
  // A copy the app re-drew in the target's place: the same control (`ident`) in a row with the
  // target's row text when twins share that identity.
  isCopy: (n) => {
    const T = window.T;
    if (!n || !n.tagName || T.ident(n) !== T.targetIdent) return false;
    if (!T.targetRow) return true;
    for (let a = n.parentElement; a; a = a.parentElement) if (T.row(a) === T.targetRow) return true;
    return false;
  },
  // The element the press is for now: the target, or the copy the app re-drew in its place (which
  // then becomes the target). Null when neither is on the page.
  current: () => {
    const T = window.T;
    if (T.target && T.target.isConnected) return T.target;
    const copy = [...document.getElementsByTagName(T.targetTag)].find((x) => T.isCopy(x));
    if (copy) T.bind(copy);
    return copy || null;
  },
  // Where a press on `n` would land, judged as `judge` judges a press (see there).
  at: (n) => {
    const path = [];
    for (let a = n; a; a = a.parentElement) path.push(a);
    return window.T.classify(path);
  },
  // A point of `n` is good when what is on top there is `n`, a node inside it, or a control
  // holding it (a press there is a press on `n`).
  hits: (n, on) => !!on && (on === n || n.contains(on) ||
    (on.contains(n) && on.matches(window.T.CONTROL))),
  // Where to press `n`: the middle of the part of its box inside the viewport or, when something
  // covers the middle, the first point of a 3 by 3 grid over that part where `n` is on top.
  pointOn: (n) => {
    const T = window.T;
    const r = n.getBoundingClientRect();
    const left = Math.max(r.left, 0), right = Math.min(r.right, window.innerWidth);
    const top = Math.max(r.top, 0), bottom = Math.min(r.bottom, window.innerHeight);
    if (right - left < 1 || bottom - top < 1) return { x: null, y: null, on: null, ok: false };
    const spots = [[0.5, 0.5]];
    for (const fy of [0.25, 0.5, 0.75]) for (const fx of [0.25, 0.5, 0.75]) spots.push([fx, fy]);
    for (const [fx, fy] of spots) {
      const x = left + (right - left) * fx, y = top + (bottom - top) * fy;
      const on = document.elementFromPoint(x, y);
      if (T.hits(n, on)) return { x, y, on, ok: true };
    }
    const x = (left + right) / 2, y = (top + bottom) / 2;
    return { x, y, on: document.elementFromPoint(x, y), ok: false };
  },
  // #917: wait, for at most `ms`, until the target holds still: its box, the point to press and
  // what is on top there the same for `STEADY` animation frames running, with the target on top.
  // `fresh` forgets the frames already counted (the pointer has just moved). The count carries
  // over between calls, so a caller can wait longer than one call in short steps.
  // - `{state: 'steady', x, y}`: press there;
  // - `{state: 'gone', under}`: neither the target nor a copy of it is on the page (`under`: what
  //   is now at the last point aimed at, judged as `at` judges it);
  // - `{state: 'covered', x, y, under}`: something else is on top of it;
  // - `{state: 'moving', x, y}`: it is on top, but it has not held still yet;
  // - `{state: 'unseen', box, window}`: no part of it is inside the viewport, even after it was
  //   scrolled into view.
  STEADY: 3, // STEADY_FRAMES in the Rust harness
  aim: async (ms, fresh) => {
    const T = window.T;
    if (fresh) { T.aimRuns = 0; T.aimKey = null; T.aimOn = null; }
    const until = performance.now() + ms;
    for (;;) {
      const n = T.current();
      if (!n) {
        const p = T.aimPoint;
        const under = p ? T.at(document.elementFromPoint(p.x, p.y)) : 'inert:nothing';
        return { state: 'gone', under };
      }
      const r = n.getBoundingClientRect();
      const p = T.pointOn(n);
      const key = [r.left, r.top, r.width, r.height, p.x, p.y].join(',');
      if (p.ok && key === T.aimKey && p.on === T.aimOn) T.aimRuns += 1;
      else T.aimRuns = p.ok ? 1 : 0;
      T.aimKey = key;
      T.aimOn = p.on;
      if (p.x !== null) T.aimPoint = { x: p.x, y: p.y };
      if (T.aimRuns >= T.STEADY) return { state: 'steady', x: p.x, y: p.y };
      if (performance.now() >= until) {
        if (p.x === null) {
          return { state: 'unseen', box: [r.left, r.top, r.width, r.height].map(Math.round)
            .join(', '), window: window.innerWidth + ' by ' + window.innerHeight };
        }
        if (!p.ok) return { state: 'covered', x: p.x, y: p.y, under: T.at(p.on) };
        return { state: 'moving', x: p.x, y: p.y };
      }
      // Out of the window (the app scrolled the page after the mark): back into view, and the
      // frames are counted again from there. The same when the target is inside the window but
      // something else is on top at every spot (`!p.ok`): a row in a bounded table scroller that
      // the scroller's own settling carried out of its box (a virtualized table re-measures the
      // rows it has just scrolled to, and the scroll it keeps moves them again). A reviewer
      // scrolls the table back; `scrollIntoView` scrolls every box between the target and the
      // window. A target nothing scrolls into the clear stays `covered` until the deadline, and
      // the press is refused naming what is on top.
      if (p.x === null || !p.ok) n.scrollIntoView({ block: 'center', inline: 'nearest' });
      await new Promise((done) => requestAnimationFrame(() => done()));
    }
  },
  // The last check before the press, in the same task that lets it go out: the target is still on
  // top at (x, y). From here on `guard` watches the press.
  release: (x, y) => {
    const T = window.T;
    const n = T.current();
    if (!n || !T.hits(n, document.elementFromPoint(x, y))) return false;
    T.pressing = true;
    return true;
  },
  // A press event the target would not get, while a press is out: stopped before the app sees it.
  guard: (ev) => {
    const T = window.T;
    if (!T.pressing || !ev.isTrusted || T.pressed) return;
    if (!T.blocked) {
      const verdict = T.judge(ev);
      if (!verdict.startsWith('stray:')) return;
      T.blocked = verdict.slice('stray:'.length);
    }
    ev.stopImmediatePropagation();
    ev.preventDefault();
  },
});
true
"#;
