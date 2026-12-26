//! The screenshots of the visual regression (#608): one Chrome per worker, driven over the DevTools
//! protocol, photographs each gallery page once it is ready to be photographed.
//!
//! Before #608 every screenshot was its own `chrome --screenshot` launch. That command photographs
//! the page the moment its `load` event fires, right after it resizes the window to the size asked
//! for, with no wait for a frame at that size, and when Chrome cannot take the picture it writes
//! no file and says why only on its own error output, which the test threw away. On a loaded Mac
//! that failed twice (2026-11-27 and 2026-11-28, a different state each time) with nothing to say
//! why. The gallery pages themselves hold nothing to wait for: no script (only the `-show-next`
//! copy carries one, which runs while the page parses, and the Bombe's pages, which say when their
//! picture is drawn), no image, no lazy content, no web font
//! that can load (every hostname is unresolvable, see visual.rs) and no animation (`FREEZE_STYLE`).
//! What they do have is tiles: a tile of a long page drawn before the page took its final shape
//! can keep stale pixels, so each page is hidden from its first paint and revealed once ready (#1145).
//!
//! The steps here are the ones that command takes, in its order and with its own calls (a new
//! target, the page loaded to its `load` event, `Browser.setContentsSize` to the exact size,
//! `Page.captureScreenshot` of a clip of that size at scale 1), so the pixels are the same, with
//! one step added before the capture: the page must be ready ([`READY_JS`]). Chrome's own words
//! are kept for any failure, with the step that failed.

use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use headless_chrome::protocol::cdp::{Browser as BrowserDomain, Emulation, Page, Target};
use headless_chrome::{Browser, Tab};

#[path = "../common/watchdog.rs"]
mod watchdog;
use watchdog::{watchdog, Killed};

#[path = "../common/browser_link.rs"]
mod browser_link;

use crate::compare::HIDE_STYLE_ID;
use browser_link::BrowserLink;

/// The watchdog shell's name in a process listing.
const WATCHDOG: &str = "visual-capture-watchdog";

/// How long one wait in the page for it to be ready may run before the test asks again (a
/// DevTools call that runs longer than the client allows is cut off).
const READY_STEP: Duration = Duration::from_secs(2);

/// Ready to photograph: everything below holds. It returns JSON text: `{"ready": true}`, or
/// `{"ready": false, "why": "..."}` naming the first that does not. It waits at most
/// `READY_STEP`; the caller asks again until the page is ready or its time runs out.
///  - the tab shows the page asked for (a `file:` address ending in its file name `name`), so the
///    gate can never photograph `about:blank` or another page;
///  - the page has loaded (`document.readyState` is `complete`);
///  - a picture the page draws itself (the Bombe, #1176) is there: its script says so in
///    `window.camerataPicture`, and says why when it could not be drawn;
///  - every font the page uses has loaded (`document.fonts.ready`);
///  - the viewport is the size asked for (the resize has been laid out);
///  - nothing moves: every animation and transition in `document.getAnimations()` that is still
///    running is settled, the finite ones finished (`finish()`: their end state, the page a
///    reader sees once it has moved) and the endless ones held at their start (`currentTime = 0`:
///    a still pose, as an endless one has no end; the pose is kept as the element's own style
///    with `commitStyles()` and the animation dropped, because a merely paused transform can go
///    on being drawn by Chrome's compositor at the moment the pause landed). A call that had to
///    settle any answers not ready, naming them, so the next call checks the settled page afresh;
///  - two animation frames have run with the layout unchanged between them and with no animation
///    running at their end: the second runs after the first has been drawn, so a frame of the page
///    at this size exists, and no layout was pending. An animation or transition that started
///    during them makes the answer not ready (the next call settles it): the page is never
///    photographed while something on it moves;
///  - the page is then revealed: `prepare_page` hides every gallery page from its first paint
///    (`HIDE_STYLE`), and the hiding style is removed here, once everything above holds, so the
///    page is drawn once in its final layout and never redrawn in place. Chrome draws a long page
///    in tiles, and a tile drawn while the page was still taking shape kept what it drew, which
///    differed by a few levels at the edges of rounded boxes and dotted underlines, in a different
///    run of rows each time, more often the more loaded the machine was (#1145: `queue/30k @1440`,
///    5 of 8 shots at 20 times slower). Repainting the page in place after the fact (round 2: a
///    one pixel shift and back) fixed that, but on a Mac it left four pixels at one panel's corner
///    drawn two ways at random, so nothing is repainted now. The page must have lost its hiding
///    style and its layout must be unchanged. A page that never had the style is ready as it is.
///
/// The gallery pages carry `FREEZE_STYLE`, so none of theirs ever runs and the settling leaves
/// them as they are; it holds the capture still for a page whose motion the freeze does not reach
/// (a script's animation, a style with higher precedence).
const READY_JS: &str = r#"(async (w, h, step, name, hideId) => {
  const late = new Promise((done) => setTimeout(() => done('late'), step));
  const frame = () => new Promise((done) => requestAnimationFrame(() => done('frame')));
  const say = (why) => JSON.stringify({ ready: false, why });
  if (location.protocol !== 'file:' || !decodeURIComponent(location.pathname).endsWith('/' + name)) {
    return say('the tab shows ' + location.href + ', not ' + name);
  }
  if (document.readyState !== 'complete') {
    const loaded = new Promise((done) => addEventListener('load', () => done('loaded'), { once: true }));
    if (await Promise.race([loaded, late]) === 'late') return say('the page has not finished loading');
  }
  if (window.camerataPicture !== undefined && window.camerataPicture !== 'drawn') {
    await Promise.race([frame(), late]);
    return say('the picture the page draws itself: ' + window.camerataPicture);
  }
  if (await Promise.race([document.fonts.ready.then(() => 'fonts'), late]) === 'late') {
    return say('a font is still loading');
  }
  if (innerWidth !== w || innerHeight !== h) {
    await Promise.race([frame(), late]);
    return say('the viewport is ' + innerWidth + ' by ' + innerHeight + ', not ' + w + ' by ' + h);
  }
  const moving = () => document.getAnimations().filter((a) => a.playState === 'running');
  const named = (list) => list
    .map((a) => a.animationName || a.transitionProperty || 'a script animation')
    .join(', ');
  const settling = moving();
  if (settling.length > 0) {
    for (const a of settling) {
      const endless = !a.effect || a.effect.getComputedTiming().endTime === Infinity;
      try {
        if (endless) {
          // Its pose at the start, kept as the element's own style; then the animation is
          // dropped. A paused one would stay with the compositor, which can go on drawing the
          // time the pause landed on rather than the start.
          a.currentTime = 0;
          a.commitStyles();
          a.cancel();
        } else {
          a.finish();
        }
      } catch (e) {
        // Not drawn (`commitStyles` needs a rendered element), or it cannot be finished: drop it.
        a.cancel();
      }
    }
    await Promise.race([frame(), late]);
    return say('still moving, now settled: ' + named(settling));
  }
  const layout = () => [document.documentElement.scrollWidth, document.documentElement.scrollHeight,
    JSON.stringify(document.body ? document.body.getBoundingClientRect() : null)].join(' ');
  const before = layout();
  for (let i = 0; i < 2; i++) {
    if (await Promise.race([frame(), late]) === 'late') return say('no frame was drawn');
  }
  const started = moving();
  if (started.length > 0) return say('started moving while checked: ' + named(started));
  if (layout() !== before) return say('the layout was still changing');
  // Reveal the page (#1145): `prepare_page` hides it from its first paint, so nothing has been
  // drawn yet, and it is drawn once, now, in the layout every check above has just seen. Nothing
  // is shifted or redrawn in place. A page that still has its hiding style after that is not
  // ready: it would be photographed blank.
  // The check is asked again until it answers ready, so a reveal made by an earlier ask is kept
  // on the window: this ask may find the hiding style already gone.
  const hide = document.getElementById(hideId);
  if (hide) {
    hide.remove();
    window.__camerataRevealed = true;
    for (let i = 0; i < 2; i++) {
      if (await Promise.race([frame(), late]) === 'late') return say('no frame was drawn after revealing');
    }
    if (document.getElementById(hideId)) return say('the page could not be revealed');
    const revealing = moving();
    if (revealing.length > 0) return say('started moving while revealing: ' + named(revealing));
    if (layout() !== before) return say('the layout changed when the page was revealed');
  }
  return JSON.stringify({ ready: true, revealed: window.__camerataRevealed === true });
})"#;

/// `CAMERATA_VISUAL_CPU_SLOWDOWN=<N>`: run every page N times slower than this machine can
/// (Chrome's own CPU throttling), as a loaded machine does (#608). Unset, or below 2, full speed. A
/// value that is not a number fails the run: a slowdown asked for and not applied proves nothing.
pub fn cpu_slowdown_from_env() -> Option<f64> {
    let raw = std::env::var("CAMERATA_VISUAL_CPU_SLOWDOWN").ok()?;
    let rate: f64 = raw.trim().parse().unwrap_or_else(|_| {
        panic!("CAMERATA_VISUAL_CPU_SLOWDOWN is {raw:?}, not a number (try 20)")
    });
    (rate >= 2.0).then_some(rate)
}

/// One headless Chrome, up for as many screenshots as its worker takes. Killed on drop, and by its
/// watchdog if the test process is killed before the drop can run: Chrome does not exit when its
/// DevTools client goes away, so without one a stopped run would leave it up for good (#775).
pub struct Chrome {
    browser: Browser,
    /// The browser-level connection that makes and disposes of each shot's browser context.
    link: BrowserLink,
    child: Child,
    /// Chrome's own error output, kept for the failure messages.
    log: PathBuf,
    /// How much slower than the machine every page runs ([`cpu_slowdown_from_env`]).
    slowdown: Option<f64>,
    /// How long one step (the launch, a page's load and readiness, the capture) may take.
    patience: Duration,
    /// Kills Chrome and every process started with its profile folder once this test process is
    /// gone. Dropped last, after Chrome itself.
    _watch: Killed,
}

impl Chrome {
    /// Start `chrome` headless with the flags every screenshot has always had (see visual.rs) and
    /// the DevTools protocol on a free port, in a fresh `profile` folder, its error output in
    /// `log`. Waits at most `patience` for it to say where its DevTools are.
    pub fn launch(
        chrome: &Path,
        profile: &Path,
        log: &Path,
        slowdown: Option<f64>,
        patience: Duration,
    ) -> Result<Self, String> {
        let _ = std::fs::remove_dir_all(profile);
        // The watchdog is up before Chrome is: if this process dies between the two, the profile
        // folder still names every Chrome process to kill.
        let early_watch = watchdog(WATCHDOG, &[], profile);
        let err =
            File::create(log).map_err(|e| format!("could not write {}: {e}", log.display()))?;
        // not a Camerata binary: Chrome.
        let child = Command::new(chrome)
            .args([
                "--headless=new",
                "--disable-gpu",
                "--hide-scrollbars",
                "--no-first-run",
                "--no-default-browser-check",
                // Pages must not depend on the network (see visual.rs).
                "--host-resolver-rules=MAP * ~NOTFOUND",
                "--force-device-scale-factor=1",
                // No startup copy of the app bundle: parallel launches race on it (visual.rs).
                "--disable-features=MacAppCodeSignClone",
                "--remote-debugging-port=0",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(err)
            .spawn()
            .map_err(|e| format!("Chrome did not start: {e}"))?;
        let watch = watchdog(WATCHDOG, &[child.id()], profile);
        drop(early_watch);
        // Killed on every early return from here on (before the watchdog, which drops after it).
        let mut guard = ChildGuard(Some(child));
        let url = wait_for_devtools(log, patience, guard.0.as_mut())?;
        let browser = Browser::connect_with_timeout(url.clone(), patience * 4)
            .map_err(|e| format!("could not connect to Chrome's DevTools: {e}"))?;
        let link = BrowserLink::open(&url, patience)?;
        let child = guard.0.take().ok_or("Chrome was lost")?;
        Ok(Self {
            browser,
            link,
            child,
            log: log.to_path_buf(),
            slowdown,
            patience,
            _watch: watch,
        })
    }

    /// Photograph `page` at `width` by `height` into `out` (a PNG), in a new tab of a browser
    /// context of its own, once it is ready ([`READY_JS`]). The tab is closed and the context
    /// disposed of after, on every path. A failure says which step failed and why, in Chrome's
    /// words where Chrome gave any.
    pub fn shoot(&self, page: &Path, width: u32, height: u32, out: &Path) -> Result<(), String> {
        self.shoot_telling(page, width, height, out).map(|_| ())
    }

    /// [`Self::shoot`], and what the shot was: its context, the one its tab was in, and what the
    /// page answered each time it was not yet ready.
    ///
    /// Each shot gets a fresh browser context (`Target.createBrowserContext`): nothing an earlier
    /// page left in the browser reaches it (storage, history and so `:visited` links, cache),
    /// as with the old capture's fresh Chrome per screenshot, while one Chrome serves the whole
    /// share of its worker.
    pub fn shoot_telling(
        &self,
        page: &Path,
        width: u32,
        height: u32,
        out: &Path,
    ) -> Result<Shot, String> {
        let context = ShotContext::make(&self.link)
            .map_err(|e| self.said("making the shot's browser context", &e))?;
        let shot = self.shoot_in_context(&context.id, page, width, height);
        let id = context.id.clone();
        let disposed = context
            .dispose()
            .map_err(|e| self.said("disposing of the shot's browser context", &e));
        let taken = shot?;
        disposed?;
        std::fs::write(out, taken.png)
            .map_err(|e| format!("could not write {}: {e}", out.display()))?;
        Ok(Shot {
            answers: taken.answers,
            context: id,
            tab_context: taken.tab_context,
        })
    }

    /// The browser contexts open in this Chrome now, apart from the default one.
    pub fn open_contexts(&self) -> Result<Vec<String>, String> {
        self.link.contexts()
    }

    /// A tab in `context`, the page photographed in it, the tab closed.
    fn shoot_in_context(
        &self,
        context: &str,
        page: &Path,
        width: u32,
        height: u32,
    ) -> Result<Taken, String> {
        let tab = self
            .browser
            .new_tab_with_options(Target::CreateTarget {
                url: "about:blank".to_string(),
                left: None,
                top: None,
                width: Some(width),
                height: Some(height),
                window_state: None,
                browser_context_id: Some(context.to_string()),
                enable_begin_frame_control: None,
                new_window: Some(true),
                background: None,
                for_tab: None,
                hidden: None,
            })
            .map_err(|e| self.said("opening a tab", &e.to_string()))?;
        let tab_context = tab.get_browser_context_id().ok().flatten();
        let shot = self.shoot_in(&tab, page, width, height);
        let _ = tab.close_target();
        let (png, answers) = shot?;
        Ok(Taken {
            png,
            answers,
            tab_context,
        })
    }

    fn shoot_in(
        &self,
        tab: &Arc<Tab>,
        page: &Path,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, Vec<String>), String> {
        tab.set_default_timeout(self.patience);
        if let Some(rate) = self.slowdown {
            tab.call_method(Emulation::SetCPUThrottlingRate { rate })
                .map_err(|e| self.said("slowing the page", &e.to_string()))?;
        }
        tab.navigate_to(&format!("file://{}", page.display()))
            .map_err(|e| self.said("loading the page", &e.to_string()))?;
        // The window's contents at exactly the size asked for, as `--screenshot` does.
        let window = tab
            .call_method(BrowserDomain::GetWindowForTarget { target_id: None })
            .map_err(|e| self.said("finding the tab's window", &e.to_string()))?;
        tab.call_method(BrowserDomain::SetContentsSize {
            window_id: window.window_id,
            width: Some(width),
            height: Some(height),
        })
        .map_err(|e| self.said("sizing the window", &e.to_string()))?;
        let answers = self.wait_until_ready(tab, page, width, height)?;
        let png = tab
            .capture_screenshot(
                Page::CaptureScreenshotFormatOption::Png,
                None,
                Some(Page::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: f64::from(width),
                    height: f64::from(height),
                    scale: 1.0,
                }),
                true,
            )
            .map_err(|e| self.said("taking the screenshot", &e.to_string()))?;
        Ok((png, answers))
    }

    /// Ask the tab whether it shows `page`, ready ([`READY_JS`]), until it does, for at most the
    /// patience. Returns why it was not ready each time it was not, in order.
    fn wait_until_ready(
        &self,
        tab: &Arc<Tab>,
        page: &Path,
        width: u32,
        height: u32,
    ) -> Result<Vec<String>, String> {
        let start = Instant::now();
        let mut answers = Vec::new();
        let name = page
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let call = format!(
            "{READY_JS}({width}, {height}, {}, {}, {})",
            READY_STEP.as_millis(),
            serde_json::Value::String(name),
            serde_json::Value::String(HIDE_STYLE_ID.to_string())
        );
        // A page prepared to be hidden must come back revealed: fail closed (#1145).
        let must_be_revealed = std::fs::read_to_string(page)
            .map(|html| html.contains(HIDE_STYLE_ID))
            .unwrap_or(false);
        loop {
            let answer = tab
                .evaluate(&call, true)
                .map_err(|e| self.said("asking the page whether it is ready", &e.to_string()))?;
            let text = answer
                .value
                .as_ref()
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let seen: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            if seen["ready"] == serde_json::Value::Bool(true) {
                // Fail closed: a hidden page that says it is ready without saying it was
                // revealed is not photographed (#1145).
                if must_be_revealed && seen["revealed"] != serde_json::Value::Bool(true) {
                    return Err(format!(
                        "the page said it was ready without saying it was revealed: {text}"
                    ));
                }
                return Ok(answers);
            }
            answers.push(
                seen["why"]
                    .as_str()
                    .unwrap_or("the page did not answer")
                    .to_string(),
            );
            if start.elapsed() > self.patience {
                let why = seen["why"].as_str().unwrap_or("the page did not answer");
                return Err(format!(
                    "the page was not ready to photograph after {:?}: {why}",
                    self.patience
                ));
            }
        }
    }

    /// `step` failed with Chrome's `error`, and the last lines Chrome wrote, if it has exited.
    fn said(&self, step: &str, error: &str) -> String {
        format!("{step} failed: {error}{}", last_words(&self.log))
    }
}

/// Chrome is killed here; the watchdog, a field, is dropped after this runs.
impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What one shot was ([`Chrome::shoot_telling`]).
pub struct Shot {
    /// What the page answered each time it was not yet ready, in order (the last answer, not
    /// listed, was ready).
    pub answers: Vec<String>,
    /// The browser context made for the shot (disposed of by now).
    pub context: String,
    /// The browser context the shot's tab reported being in.
    pub tab_context: Option<String>,
}

/// A photograph taken in a tab: the PNG, the readiness answers and the context the tab reported
/// being in.
struct Taken {
    png: Vec<u8>,
    answers: Vec<String>,
    tab_context: Option<String>,
}

/// A shot's browser context, disposed of when it drops if [`Self::dispose`] did not: on every
/// path, a panic included, so no context outlives its shot.
struct ShotContext<'a> {
    link: &'a BrowserLink,
    id: String,
    disposed: bool,
}

impl<'a> ShotContext<'a> {
    fn make(link: &'a BrowserLink) -> Result<Self, String> {
        Ok(Self {
            link,
            id: link.create_context()?,
            disposed: false,
        })
    }

    /// Dispose of it now, saying whether that worked.
    fn dispose(mut self) -> Result<(), String> {
        self.disposed = true;
        self.link.dispose_context(&self.id)
    }
}

impl Drop for ShotContext<'_> {
    fn drop(&mut self) {
        if !self.disposed {
            let _ = self.link.dispose_context(&self.id);
        }
    }
}

/// A Chrome process killed on drop unless it was taken.
struct ChildGuard(Option<Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Wait until Chrome writes `DevTools listening on ws://...` to `log`, for at most `patience`.
/// Fails at once, with Chrome's last words, if it exits first.
fn wait_for_devtools(
    log: &Path,
    patience: Duration,
    child: Option<&mut Child>,
) -> Result<String, String> {
    let child = child.ok_or("Chrome was lost")?;
    let start = Instant::now();
    loop {
        let mut text = String::new();
        if let Ok(mut f) = File::open(log) {
            let _ = f.read_to_string(&mut text);
        }
        if let Some(url) = text
            .lines()
            .find_map(|l| l.split("DevTools listening on ").nth(1))
        {
            return Ok(url.trim().to_string());
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "Chrome exited ({status}) before it opened its DevTools{}",
                last_words(log)
            ));
        }
        if start.elapsed() > patience {
            return Err(format!(
                "Chrome did not open its DevTools within {patience:?}{}",
                last_words(log)
            ));
        }
        // The launch writes the line once; there is nothing else to wait on but the file.
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The last lines Chrome wrote to its error output, for a failure message (empty when none).
fn last_words(log: &Path) -> String {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return String::new();
    }
    let tail = &lines[lines.len().saturating_sub(4)..];
    format!(" (Chrome's last words: {})", tail.join(" | "))
}
