#![allow(clippy::unwrap_used)]
//! Pixel-diff visual regression over the review gallery (review spec section 15, WO16, and U6).
//!
//! Every gallery state, at 1440 and 1000 wide, has an approved baseline PNG under
//! `tests/visual/baselines/<screen>-<state>-<width>.png`. `visual_regression_matches_baselines`
//! renders the gallery to a fresh folder under `target/`, screenshots every state with headless
//! Chrome, and fails on any change past `TOLERANCE`, listing each changed state and width. A
//! missing baseline, a baseline whose state no longer exists, a missing Chrome and a Chrome whose
//! major version differs from `baselines/CHROME_VERSION` are all failures, never skips.
//!
//! Run it with `scripts/visual-check.sh` (feature `visual-baselines`: the committed baselines are
//! macOS Chrome renders, so the default GitHub CI does not build this target). The UI checks
//! job (#1105) points `CAMERATA_VISUAL_BASELINES` at a folder of its own and runs this same test
//! against a Linux set it just approved, report only (`scripts/ci-visual-linux.sh`). After a reviewed change, re-approve
//! with `scripts/visual-approve.sh [screen/state ...]`. The pure comparison it uses lives in
//! `visual/compare.rs`, unit-tested without Chrome by `visual_compare.rs` in every default run.
//!
//! # Determinism
//!
//! The gallery pages link web fonts from Google Fonts. A network fetch would make a screenshot
//! depend on connectivity, so Chrome runs with every hostname unresolvable
//! (`--host-resolver-rules`); `file://` pages are unaffected and the pages draw with the CSS
//! font stack's local fallbacks. The baselines are therefore the local-font rendering on the
//! platform recorded in `CHROME_VERSION`, not the Inter rendering an agent sees by hand.
//!
//! # Screenshots (#608)
//!
//! Each of `WORKERS` workers drives one headless Chrome over the DevTools protocol for its whole
//! share of the states (`visual/capture.rs`), with the same flags and the same calls the old
//! one-launch-per-screenshot `chrome --screenshot` made, so the pixels are the same (all 198
//! images were checked identical to it). What changed: a page is photographed only once it is
//! ready (loaded, its fonts loaded, the viewport at the size asked for, every running animation
//! and transition settled, two animation frames run with the layout unchanged and nothing
//! moving, then the page revealed: every page is hidden from its first paint and drawn once, #1145), never on a fixed sleep; a failure names the state, the step that
//! failed and Chrome's own words; and a state that fails is tried once more on a fresh Chrome, as
//! a failed launch was before. `CAMERATA_VISUAL_CPU_SLOWDOWN=<N>` slows every page N times
//! (Chrome's CPU throttling) to show the capture holds on a loaded machine. A page is photographed
//! only once the tab shows it, so the gate can never photograph `about:blank`.
//!
//! Each screenshot runs in a browser context of its own (`Target.createBrowserContext`), disposed
//! of once its tab is closed, on every path, a failed shot included. Nothing one page leaves in
//! the browser (storage, history and so `:visited` links, cache) reaches the next, as with the
//! old fresh Chrome per screenshot, while each worker keeps its one Chrome.
//!
//! A worker's Chrome stays up across screenshots, and Chrome does not exit when its DevTools
//! client goes away, so each is watched as the click-through's are (#775,
//! `common/watchdog.rs`): killed on drop, and by a watchdog shell in its own process group (with
//! every process started with its profile folder) once the test process is gone, however it was
//! stopped. No screenshot Chrome outlives a stopped run.
//!
//! # Shards (#1105)
//!
//! `CAMERATA_VISUAL_SHARD=<i>/<n>` makes a run photograph only the `i`th of `n` slices of the sorted
//! states (`shard_states` in `visual/compare.rs`); the CI job runs the slices on several runners.
//! Each shard prints the whole gallery and its own slice (`visual-shard:` lines), and
//! `scripts/ui-shards.sh states` proves from the logs that every state was in exactly one shard.
//! A slice decides what is *stale* from the whole gallery (`stale_baselines`, given every state the
//! gallery rendered), never from itself: `visual_approve` on one slice removes no other slice's baseline.
//!
//! # Parallel launches
//!
//! Chrome on macOS copies its own app bundle into a temporary folder at every start
//! (`MacAppCodeSignClone`). With `WORKERS` launches at once those copies race, and a launch that
//! loses dies at load time with a missing framework and a "quit unexpectedly" dialog on the
//! desktop. Every Chrome launch therefore turns the copy off
//! (`--disable-features=MacAppCodeSignClone`); headless screenshots of local files do not need it.
//! Each launch also gets a fresh profile folder.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[path = "visual/compare.rs"]
mod compare;

#[path = "visual/capture.rs"]
mod capture;

use capture::{cpu_slowdown_from_env, Chrome};
use compare::*;

/// The window-to-viewport bar this Chrome loses to its own chrome, in pixels, as measured by the
/// 100vh probe (`measure_bar`) at both widths: 0 on Chrome 156 (macOS arm64), where a screenshot's
/// viewport is exactly its window (probe windows of 1000 to 8600 tall painted all their rows).
/// Every state is screenshotted in a window `MAX_CAPTURE_HEIGHT + bar` tall (`window_height`), so
/// its viewport is the whole screenshot, and `kept_height` then keeps the rows down to the last
/// painted content (at least `CAPTURE_HEIGHT`, at most `MAX_CAPTURE_HEIGHT`). History: a 1700-tall
/// window with the top 1400 rows compared left content in rows 1400 to 1699 painted but never
/// compared, and a 1400-tall window would have cut the same content off instead; neither compared
/// the bottom of a tall screen. If a Chrome build gives a window a bar, the test fails and says
/// so: re-measure, update this number in review, then re-approve.
const EXPECTED_BAR: u32 = 0;

/// Chrome processes run at once. The machine also builds Rust, so a few, not all cores.
const WORKERS: usize = 4;

/// One step of a screenshot (Chrome's launch, a page's load and readiness, the capture) must
/// finish inside this.
const CHROME_TIMEOUT: Duration = Duration::from_secs(90);

/// Measured on 2026-11-05 (Chrome 156.0.8078.80, macOS arm64, 112 images: 56 states at 1440 and
/// 1000): after `FREEZE_STYLE` stops the loading skeletons animating, a clean render compared with
/// the approved baselines had 0 pixels with a channel delta above 0 in every image, in two clean
/// renders (`visual_measure_noise`; the `visual_approve` run before it and the
/// `visual_regression_matches_baselines` run after it agree). The rule is therefore exact: no
/// channel delta, no changed pixel. Before the freeze the three loading states drifted by up to
/// 164,000 pixels and a channel delta of 14 between renders; that was animation timing, not
/// rendering noise, and it is fixed at the source rather than hidden in a tolerance. Never
/// widen this to let a real change pass; if a different Chrome build adds anti-aliasing noise,
/// measure it again with `visual_measure_noise` and write the new numbers here.
const TOLERANCE: Tolerance = Tolerance {
    max_channel_delta: 0,
    max_changed_pixels: 0,
};

/// Every `(screen, state)` page under a rendered gallery folder, sorted.
fn gallery_states(gallery: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for screen in std::fs::read_dir(gallery).unwrap().flatten() {
        if !screen.file_type().unwrap().is_dir() {
            continue;
        }
        let screen_name = screen.file_name().to_string_lossy().into_owned();
        if screen_name.starts_with('.') {
            continue;
        }
        for page in std::fs::read_dir(screen.path()).unwrap().flatten() {
            let path = page.path();
            if path.extension().and_then(|e| e.to_str()) == Some("html") {
                let state = path.file_stem().unwrap().to_string_lossy().into_owned();
                out.push((screen_name.clone(), state));
            }
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------------------------------------
// Chrome, the gallery and the screenshots
// ---------------------------------------------------------------------------------------------

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The baseline folder: the committed macOS set, or the folder `CAMERATA_VISUAL_BASELINES` names
/// (the Linux CI job's own set, #1105).
fn baselines_dir() -> PathBuf {
    baselines_dir_from(
        &manifest_dir().join("tests/visual/baselines"),
        std::env::var_os("CAMERATA_VISUAL_BASELINES"),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// The workspace `target/` folder (honours `CARGO_TARGET_DIR`).
fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| manifest_dir().join("../../target"), PathBuf::from)
}

/// Find Chrome: `CAMERATA_CHROME`, then the macOS app, then well-known names on `PATH`.
fn find_chrome() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("CAMERATA_CHROME") {
        let p = PathBuf::from(p);
        return if p.exists() {
            Ok(p)
        } else {
            Err(format!(
                "CAMERATA_CHROME is set to {} which does not exist",
                p.display()
            ))
        };
    }
    let mac = PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
    if mac.exists() {
        return Ok(mac);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    for name in [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
    ] {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(
        "Google Chrome was not found (looked at CAMERATA_CHROME, the macOS app and PATH)"
            .to_string(),
    )
}

fn installed_chrome() -> (PathBuf, String) {
    let chrome = find_chrome().unwrap_or_else(|e| {
        panic!("visual regression needs Chrome and does not skip: {e}. Install Chrome (or set CAMERATA_CHROME) and, if the version changed, re-approve after review with scripts/visual-approve.sh")
    });
    // not a Camerata binary: Chrome.
    let out = Command::new(&chrome)
        .arg("--version")
        .output()
        .unwrap_or_else(|e| panic!("could not run {}: {e}", chrome.display()));
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let version = parse_chrome_version(&text).unwrap_or_else(|| {
        panic!(
            "could not read a version from `{} --version`: {text:?}",
            chrome.display()
        )
    });
    (chrome, version)
}

/// Render the gallery with the real binary into a fresh `target/visual-run/<tag>` folder.
fn render_gallery(tag: &str) -> PathBuf {
    let dir = target_dir().join("visual-run").join(tag);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_camerata-ui"))
        // No test downloads (#587): every Camerata binary a test starts runs offline.
        .env("CAMERATA_OFFLINE", "1")
        .arg("gallery")
        .arg(&dir)
        .env("CAMERATA_NO_KEYCHAIN", "1")
        // A temp state folder: the real ones are never resolved or moved by a test (issue 342).
        .env("CAMERATA_STATE_DIR", dir.join("state"))
        .stdout(Stdio::null())
        .status()
        .expect("could not run the camerata-ui binary");
    assert!(status.success(), "`camerata-ui gallery` failed: {status}");
    for (screen, state) in gallery_states(&dir) {
        let page = dir.join(&screen).join(format!("{state}.html"));
        let html = std::fs::read_to_string(&page).unwrap();
        std::fs::write(&page, prepare_page(&html, &screen)).unwrap();
    }
    // The "Show next 500" row of `tree/30k`, thousands of rows below the cap: its own short
    // capture, so that row and its neighbours are compared (see `CAPPED`).
    let long = dir.join("tree/30k.html");
    let bottom = scrolled_to_show_next(&std::fs::read_to_string(&long).unwrap());
    std::fs::write(dir.join(format!("tree/30k{SHOW_NEXT_SUFFIX}.html")), bottom).unwrap();
    dir
}

/// The Chrome a worker photographs with: launched on first use, and again after a failure (a
/// Chrome that failed once is not trusted with the next page). Each launch gets a fresh profile
/// folder, so a launch never meets a profile another Chrome still holds.
struct Worker<'a> {
    chrome: &'a Path,
    gallery: &'a Path,
    name: String,
    /// How much slower than the machine every page runs (`CAMERATA_VISUAL_CPU_SLOWDOWN`).
    slowdown: Option<f64>,
    launches: usize,
    running: Option<Chrome>,
}

impl<'a> Worker<'a> {
    fn new(chrome: &'a Path, gallery: &'a Path, name: String, slowdown: Option<f64>) -> Self {
        Self {
            chrome,
            gallery,
            name,
            slowdown,
            launches: 0,
            running: None,
        }
    }

    /// Photograph `page` at `width` by `height` into `out` (see `capture.rs`).
    fn shoot(&mut self, page: &Path, width: u32, height: u32, out: &Path) -> Result<(), String> {
        if self.running.is_none() {
            self.launches += 1;
            let tag = format!("{}-{}", self.name, self.launches);
            self.running = Some(Chrome::launch(
                self.chrome,
                &self.gallery.join(format!(".chrome-profile-{tag}")),
                &self.gallery.join(format!(".chrome-{tag}.log")),
                self.slowdown,
                CHROME_TIMEOUT,
            )?);
        }
        let shot = self.running.as_ref().map_or_else(
            || Err("Chrome was lost".to_string()),
            |c| c.shoot(page, width, height, out),
        );
        if shot.is_err() {
            self.running = None;
        }
        shot
    }

    /// [`Self::shoot`], once more on a fresh Chrome if the first try failed (a launch can fail
    /// once under load). Both failures are kept for the message.
    fn shoot_with_retry(
        &mut self,
        page: &Path,
        width: u32,
        height: u32,
        out: &Path,
    ) -> Result<(), String> {
        let _ = std::fs::remove_file(out);
        let first = match self.shoot(page, width, height, out) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        self.shoot(page, width, height, out)
            .map_err(|again| format!("{first}; again on a fresh Chrome: {again}"))
    }
}

/// The two window heights: the tall one most states are photographed in, and the `CAPTURE_HEIGHT`
/// one for the short captures (`is_short`: `shell/*`, whose gradient background is drawn across
/// the viewport, and the `-show-next` pages), which must be photographed in a viewport of the height
/// that is kept.
#[derive(Clone, Copy)]
struct Windows {
    tall: u32,
    shell: u32,
}

impl Windows {
    fn for_state(self, screen: &str, state: &str) -> u32 {
        if is_short(&format!("{screen}/{state}")) {
            self.shell
        } else {
            self.tall
        }
    }
}

/// Screenshot `states` of a rendered gallery at every width into `shots`, a few Chromes at once.
/// Returns each stem that could not be captured, with why.
fn screenshot_all(
    chrome: &Path,
    gallery: &Path,
    shots: &Path,
    states: &[(String, String)],
    windows: Windows,
) -> Vec<String> {
    std::fs::create_dir_all(shots).unwrap();
    let jobs: Vec<(String, String, u32)> = states
        .iter()
        .flat_map(|(s, st)| WIDTHS.iter().map(move |w| (s.clone(), st.clone(), *w)))
        .collect();
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for worker in 0..WORKERS.min(jobs.len().max(1)) {
            let (jobs, next, failed) = (&jobs, &next, &failed);
            scope.spawn(move || {
                let mut photographer = Worker::new(
                    chrome,
                    gallery,
                    format!("w{worker}"),
                    cpu_slowdown_from_env(),
                );
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some((screen, state, w)) = jobs.get(i) else {
                        break;
                    };
                    let page = gallery.join(screen).join(format!("{state}.html"));
                    let out = shots.join(format!("{}.png", stem(screen, state, *w)));
                    let window = windows.for_state(screen, state);
                    if let Err(why) = photographer.shoot_with_retry(&page, *w, window, &out) {
                        failed
                            .lock()
                            .unwrap()
                            .push(format!("{}: {why}", stem(screen, state, *w)));
                    }
                }
            });
        }
    });
    failed.into_inner().unwrap()
}

/// Render and screenshot everything: the gallery folder, its states and the screenshot folder.
/// Screenshot the 100vh probe page at `width` in a window of `window` pixels and return how many
/// rows from the top it painted (the viewport height) and the screenshot's own height.
fn probe(chrome: &Path, gallery: &Path, width: u32, window: u32) -> (u32, u32) {
    let page = gallery.join("probe.html");
    std::fs::write(&page, PROBE_HTML).unwrap();
    let out = gallery.join(format!("probe-{width}-{window}.png"));
    let mut photographer = Worker::new(
        chrome,
        gallery,
        format!("probe-{width}-{window}"),
        cpu_slowdown_from_env(),
    );
    if let Err(why) = photographer.shoot_with_retry(&page, width, window, &out) {
        panic!("Chrome could not screenshot the viewport probe page: {why}");
    }
    let img = decode(&std::fs::read(&out).unwrap()).unwrap();
    (painted_rows(&img), img.height())
}

/// Measure the window-to-viewport bar with the probe at both widths (in a window far taller than
/// the capture, so the whole viewport shows) and fail if it is not `EXPECTED_BAR` or differs by
/// width.
fn measure_bar(chrome: &Path, gallery: &Path) -> u32 {
    let tall = MAX_CAPTURE_HEIGHT + 600;
    let bars: Vec<u32> = WIDTHS
        .iter()
        .map(|w| bar_from_probe(tall, probe(chrome, gallery, *w, tall).0))
        .collect();
    assert!(
        bars.iter().all(|b| *b == EXPECTED_BAR),
        "Chrome's window-to-viewport bar is {bars:?} pixels at widths {WIDTHS:?}, not the \
         EXPECTED_BAR of {EXPECTED_BAR} the baselines were laid out with: re-measure, update \
         EXPECTED_BAR in review, then re-approve with scripts/visual-approve.sh"
    );
    bars[0]
}

/// What a run rendered: its states (a shard's slice, or the whole gallery), the whole gallery, the
/// folder of screenshots and the states Chrome could not photograph.
struct Captured {
    states: Vec<(String, String)>,
    gallery: Vec<(String, String)>,
    shots: PathBuf,
    failed: Vec<String>,
}

fn capture(tag: &str) -> Captured {
    let (chrome, _) = installed_chrome();
    let gallery = render_gallery(tag);
    let bar = measure_bar(&chrome, &gallery);
    let windows = Windows {
        tall: window_height(MAX_CAPTURE_HEIGHT, bar),
        shell: window_height(CAPTURE_HEIGHT, bar),
    };
    // The proof the layout and the capture agree: in each window used, the probe's last painted
    // row is the window's last row, so the viewport is the whole screenshot and every row a state
    // paints (up to MAX_CAPTURE_HEIGHT; CAPTURE_HEIGHT for shell) is there to be kept and compared.
    for (window, rows) in [
        (windows.tall, MAX_CAPTURE_HEIGHT),
        (windows.shell, CAPTURE_HEIGHT),
    ] {
        for w in WIDTHS {
            let (painted, shot_height) = probe(&chrome, &gallery, w, window);
            assert_eq!(
                painted, rows,
                "at {w} wide a {window}-tall window paints {painted} rows, not the {rows} that are kept"
            );
            assert!(
                shot_height >= rows,
                "the probe screenshot is only {shot_height} rows tall"
            );
        }
    }
    let whole = gallery_states(&gallery);
    let states = states_of_this_run(whole.clone());
    let shots = gallery.join("shots");
    let failed = screenshot_all(&chrome, &gallery, &shots, &states, windows);
    Captured {
        states,
        gallery: whole,
        shots,
        failed,
    }
}

/// `CAMERATA_VISUAL_SHARD=<i>/<n>` (#1105, story 2): this run photographs, approves and checks only
/// its own slice of the gallery, so the CI job can run the slices on several runners at once. Unset
/// is the whole gallery; a value that is not a shard of the form `2/3` fails the run. The slice
/// is checked and approved against the baseline folder, but "stale" (a baseline whose state no longer
/// exists) is decided from the whole gallery (`Captured::gallery`), so a slice never flags or removes
/// the other slices' baselines.
fn shard_from_env() -> Option<Shard> {
    parse_shard(std::env::var("CAMERATA_VISUAL_SHARD").ok().as_deref())
        .unwrap_or_else(|e| panic!("{e}"))
}

/// All of `states`, or this shard's slice of them. A shard prints the whole gallery and its own
/// slice first (`shard_report`): `scripts/ui-shards.sh states` reads those lines from every shard's
/// log and proves each state is in exactly one shard.
fn states_of_this_run(all: Vec<(String, String)>) -> Vec<(String, String)> {
    let Some(shard) = shard_from_env() else {
        return all;
    };
    let mine = shard_states(&all, shard);
    for line in shard_report(shard, &all, &mine) {
        println!("{line}");
    }
    mine
}

fn assert_environment_matches_baselines() -> String {
    let (_, version) = installed_chrome();
    let recorded = std::fs::read_to_string(baselines_dir().join("CHROME_VERSION")).ok();
    if let Err(e) = check_environment(recorded.as_deref(), &version, &platform()) {
        panic!("visual regression cannot run: {e}");
    }
    version
}

// ---------------------------------------------------------------------------------------------
// The tests that drive Chrome
// ---------------------------------------------------------------------------------------------

#[test]
fn visual_regression_matches_baselines() {
    let started = Instant::now();
    assert_environment_matches_baselines();
    let Captured {
        states,
        gallery,
        shots,
        failed: capture_failed,
    } = capture("check");
    eprintln!(
        "visual: rendered and screenshotted in {:?}",
        started.elapsed()
    );
    assert!(
        capture_failed.is_empty(),
        "Chrome could not screenshot: {capture_failed:?}"
    );
    let diff_dir = target_dir().join("visual-diff");
    if diff_dir.exists() {
        std::fs::remove_dir_all(&diff_dir).unwrap();
    }
    let failures = check_states(
        &baselines_dir(),
        &shots,
        &states,
        &gallery,
        TOLERANCE,
        Some(&diff_dir),
    );
    if !failures.is_empty() {
        let mut msg = format!(
            "{} of {} screenshots differ from their approved baselines (review the diffs in {}, \
             then re-approve with scripts/visual-approve.sh [screen/state ...]):\n",
            failures.len(),
            states.len() * WIDTHS.len(),
            diff_dir.display()
        );
        for f in &failures {
            msg.push_str(&format!("  {}: {}\n", f.what, f.why));
        }
        panic!("{msg}");
    }
}

/// A page that draws itself after its `load` event: one 20-pixel row per animation frame, 40 rows,
/// each frame keeping the page busy for a while first, as a loaded machine is. `still` is the
/// same page with its 40 rows from the start.
fn drawing_page(still: bool) -> String {
    let rows = if still {
        (0..40)
            .map(|i| format!("<div class=\"row\">row {i}</div>"))
            .collect::<String>()
    } else {
        String::new()
    };
    let script = if still {
        String::new()
    } else {
        "<script>addEventListener('load', () => { let n = 0; const step = () => { \
           const until = performance.now() + 15; while (performance.now() < until) {} \
           const row = document.createElement('div'); row.className = 'row'; \
           row.textContent = 'row ' + n; document.body.appendChild(row); \
           if (++n < 40) requestAnimationFrame(step); }; requestAnimationFrame(step); });</script>"
            .to_string()
    };
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>body {{ margin: 0; \
         background: #121110; color: #f1ede9; font: 14px sans-serif; }} \
         .row {{ height: 20px; border-bottom: 1px solid #2e2a25; }}</style></head>\
         <body>{rows}{script}</body></html>"
    )
}

/// The pixels of a PNG file, for comparing two screenshots exactly.
fn pixels(png: &Path) -> image::RgbaImage {
    decode(&std::fs::read(png).unwrap()).unwrap()
}

/// #608: the screenshot waits until the page is ready to photograph, not only until its `load`
/// event. Taken at `load`, as `chrome --screenshot` takes it, this page is still drawing its rows.
#[test]
fn a_page_still_drawing_at_its_load_event_is_photographed_once_it_holds_still() {
    let (chrome, _) = installed_chrome();
    let dir = target_dir().join("visual-run").join("readiness");
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    let mut photographer = Worker::new(&chrome, &dir, "readiness".to_string(), None);
    for (name, still) in [("drawing", false), ("still", true)] {
        let page = dir.join(format!("{name}.html"));
        std::fs::write(&page, drawing_page(still)).unwrap();
        if let Err(why) = photographer.shoot_with_retry(
            &page,
            1000,
            CAPTURE_HEIGHT,
            &dir.join(format!("{name}.png")),
        ) {
            panic!("Chrome could not screenshot the {name} page: {why}");
        }
    }
    assert!(
        pixels(&dir.join("drawing.png")) == pixels(&dir.join("still.png")),
        "the page that draws its rows after its load event was photographed before it had drawn \
         them all (compare {} with {})",
        dir.join("drawing.png").display(),
        dir.join("still.png").display()
    );
}

/// A page still moving when it is photographed, without `FREEZE_STYLE`: a half-black square that
/// spins for ever (an infinite CSS animation) and a red square that turns green over a minute (a
/// CSS transition, started a frame after `load`). `still` is the same page settled, with no
/// motion at all: the square unturned, the other already green.
fn moving_page(still: bool) -> String {
    let (spin, fade, script) = if still {
        ("", "background: #00ff00;", "")
    } else {
        (
            "animation: spin 1s linear infinite;",
            "background: #ff0000; transition: background-color 60s linear;",
            "<script>addEventListener('load', () => requestAnimationFrame(() => \
             document.getElementById('fade').classList.add('on')));</script>",
        )
    };
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>body {{ margin: 0; \
         background: #ffffff; }} #spin {{ width: 200px; height: 200px; background: \
         linear-gradient(90deg, #000000 50%, #ffffff 50%); {spin} }} @keyframes spin {{ to {{ \
         transform: rotate(360deg); }} }} #fade {{ width: 200px; height: 200px; {fade} }} \
         #fade.on {{ background: #00ff00; }}</style></head><body><div id=\"spin\"></div>\
         <div id=\"fade\"></div>{script}</body></html>"
    )
}

/// The ready step settles what still moves before the page is photographed: the transition at its
/// end, the endless spin at its start, so the shot is the settled page's. The page first answers
/// that it is not ready, naming what was moving. Without the settling, the shot is taken
/// mid-transition and at whatever angle the spin had reached.
#[test]
fn a_page_still_animating_is_photographed_settled_and_says_so_first() {
    let (chrome, _) = installed_chrome();
    let dir = target_dir().join("visual-run").join("settling");
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    let photographer = Chrome::launch(
        &chrome,
        &dir.join(".chrome-profile-settling"),
        &dir.join(".chrome-settling.log"),
        cpu_slowdown_from_env(),
        CHROME_TIMEOUT,
    )
    .unwrap_or_else(|why| panic!("Chrome did not start: {why}"));
    let mut answers = Vec::new();
    for (name, still) in [("moving", false), ("still", true)] {
        let page = dir.join(format!("{name}.html"));
        std::fs::write(&page, moving_page(still)).unwrap();
        let told = photographer
            .shoot_telling(
                &page,
                1000,
                CAPTURE_HEIGHT,
                &dir.join(format!("{name}.png")),
            )
            .unwrap_or_else(|why| panic!("Chrome could not screenshot the {name} page: {why}"));
        answers.push(told.answers);
    }
    assert!(
        answers[0].first().is_some_and(|a| a.contains("spin")),
        "the moving page answered it was ready while its square was still spinning (its \
         answers before ready: {:?})",
        answers[0]
    );
    assert!(
        pixels(&dir.join("moving.png")) == pixels(&dir.join("still.png")),
        "the moving page was photographed unsettled (mid-transition, or its endless spin turned): \
         compare {} with {}",
        dir.join("moving.png").display(),
        dir.join("still.png").display()
    );
}

/// A page that shows whether an earlier page left state behind in its browser: it writes a mark
/// to `localStorage` and draws its square red if a mark was already there, green if not.
const MARKING_PAGE: &str = "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>body { \
    margin: 0; background: #ffffff; } #mark { width: 200px; height: 200px; background: \
    #00ff00; } #mark.seen { background: #ff0000; }</style></head><body><div id=\"mark\"></div>\
    <script>if (localStorage.getItem('camerata-visual-mark')) { \
    document.getElementById('mark').className = 'seen'; } \
    localStorage.setItem('camerata-visual-mark', 'set');</script></body></html>";

/// Each shot runs in a browser context of its own, disposed of after it, also when the shot
/// fails: nothing one page leaves behind in the browser (storage, history and `:visited` links,
/// cache) reaches the next. The same page photographed twice by one Chrome is the same pixels
/// (the second shot does not find the first one's mark); each shot's tab was in the context made
/// for it, a different one each time; and no context is left open after a shot, whether it was
/// taken or failed.
#[test]
fn each_shot_runs_in_a_browser_context_of_its_own_disposed_of_even_when_it_fails() {
    let (chrome, _) = installed_chrome();
    let dir = target_dir().join("visual-run").join("contexts");
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    let photographer = Chrome::launch(
        &chrome,
        &dir.join(".chrome-profile-contexts"),
        &dir.join(".chrome-contexts.log"),
        cpu_slowdown_from_env(),
        CHROME_TIMEOUT,
    )
    .unwrap_or_else(|why| panic!("Chrome did not start: {why}"));
    let page = dir.join("marking.html");
    std::fs::write(&page, MARKING_PAGE).unwrap();
    let left_open = || {
        photographer
            .open_contexts()
            .unwrap_or_else(|why| panic!("Chrome did not list its browser contexts: {why}"))
    };
    let mut contexts = Vec::new();
    for name in ["first", "second"] {
        let shot = photographer
            .shoot_telling(
                &page,
                1000,
                CAPTURE_HEIGHT,
                &dir.join(format!("{name}.png")),
            )
            .unwrap_or_else(|why| panic!("Chrome could not screenshot the {name} shot: {why}"));
        assert_eq!(
            shot.tab_context.as_deref(),
            Some(shot.context.as_str()),
            "the {name} shot's tab was not in the browser context made for it"
        );
        assert_eq!(
            left_open(),
            Vec::<String>::new(),
            "the {name} shot left its browser context open"
        );
        contexts.push(shot.context);
    }
    assert_ne!(
        contexts[0], contexts[1],
        "the two shots ran in the same browser context"
    );
    let failed = photographer.shoot_telling(
        &dir.join("no-such-page.html"),
        1000,
        CAPTURE_HEIGHT,
        &dir.join("failed.png"),
    );
    let why = failed.err().expect("a missing page cannot be photographed");
    assert!(
        why.contains("loading the page"),
        "the shot should fail inside its tab, after its context was made: {why}"
    );
    assert_eq!(
        left_open(),
        Vec::<String>::new(),
        "the failed shot left its browser context open ({why})"
    );
    assert!(
        pixels(&dir.join("first.png")) == pixels(&dir.join("second.png")),
        "the second shot of the same page found what the first one left in the browser (its square \
         is red): compare {} with {}",
        dir.join("first.png").display(),
        dir.join("second.png").display()
    );
}

/// #608: the two states Chrome could not screenshot on a loaded Mac, photographed with every page
/// running 20 times slower than this machine can (Chrome's CPU throttling) and at full speed: both
/// are taken, and they are the same pixels.
#[test]
fn the_states_chrome_failed_on_are_photographed_the_same_twenty_times_slower() {
    let (chrome, _) = installed_chrome();
    let gallery = render_gallery("slowed");
    let mut fast = Worker::new(&chrome, &gallery, "fast".to_string(), None);
    let mut slow = Worker::new(&chrome, &gallery, "slow".to_string(), Some(20.0));
    for (screen, state) in [
        ("inspection", "start-agent"),
        ("detail", "new-since-decision"),
    ] {
        let page = gallery.join(screen).join(format!("{state}.html"));
        for w in WIDTHS {
            let name = stem(screen, state, w);
            let (at_speed, slowed) = (
                gallery.join(format!("{name}-fast.png")),
                gallery.join(format!("{name}-slow.png")),
            );
            for (photographer, out) in [(&mut fast, &at_speed), (&mut slow, &slowed)] {
                if let Err(why) = photographer.shoot_with_retry(&page, w, MAX_CAPTURE_HEIGHT, out) {
                    panic!("Chrome could not screenshot {name}: {why}");
                }
            }
            assert!(
                pixels(&at_speed) == pixels(&slowed),
                "{name} differs when the page runs 20 times slower: compare {} with {}",
                at_speed.display(),
                slowed.display()
            );
        }
    }
}

/// The prepared `queue/30k` page of a rendered gallery, photographed at 1440 wide in the tall
/// window by `photographer` into `out`.
fn shoot_queue_30k(photographer: &mut Worker, page: &Path, out: &Path) {
    if let Err(why) = photographer.shoot_with_retry(page, 1440, MAX_CAPTURE_HEIGHT, out) {
        panic!("Chrome could not screenshot queue/30k: {why}");
    }
}

/// #1145: `queue/30k @1440` failed a gate with no change to it: about 300 pixels of the rows' edges
/// differed by a few levels. The page was laid out the same every time; its rows were drawn in
/// tiles, and a tile drawn while the page was still taking shape kept what it drew, which
/// nothing asked to redraw. Photographed right after "ready", on a loaded machine (every page 20
/// times slower here), most shots differed from the one taken at speed, in a different run of rows
/// each time. Every page is now hidden from its first paint and revealed once ready, so it is
/// drawn once in its final layout. Eight loaded shots and one at speed must be the same pixels,
/// and the tolerance stays at no changed pixel.
#[test]
fn queue_30k_is_photographed_the_same_pixels_loaded_or_not() {
    let (chrome, _) = installed_chrome();
    let gallery = render_gallery("queue-30k-loaded");
    let page = gallery.join("queue/30k.html");
    let mut fast = Worker::new(&chrome, &gallery, "fast".to_string(), None);
    let mut slow = Worker::new(&chrome, &gallery, "slow".to_string(), Some(20.0));
    let at_speed = gallery.join("queue-30k-fast.png");
    shoot_queue_30k(&mut fast, &page, &at_speed);
    let expected = pixels(&at_speed);
    let mut drifted = Vec::new();
    for i in 0..8 {
        let out = gallery.join(format!("queue-30k-slow-{i}.png"));
        shoot_queue_30k(&mut slow, &page, &out);
        let (delta, changed) = pixel_stats(&expected, &pixels(&out), 0);
        if changed > 0 {
            drifted.push(format!(
                "{}: {changed} pixels changed, largest channel delta {delta}",
                out.display()
            ));
        }
    }
    assert!(
        drifted.is_empty(),
        "queue/30k photographed 20 times slower differs from the shot at speed (compare with {}):\n{}",
        at_speed.display(),
        drifted.join("\n")
    );
}

/// #1145, the twin of the test above: making the capture steady must not make the check blind.
/// The same page with the corner of its Ask buttons one pixel rounder than the app draws them is
/// photographed the same way and must be flagged at the tolerance the gate uses.
#[test]
fn a_one_pixel_style_change_on_the_ask_buttons_still_fails_the_check() {
    let (chrome, _) = installed_chrome();
    let gallery = render_gallery("queue-30k-twin");
    let page = gallery.join("queue/30k.html");
    let html = std::fs::read_to_string(&page).unwrap();
    // The app draws these corners 8px round (`.btn-edit-sm`); the changed copy draws them 9px.
    let changed_page = gallery.join("queue/30k-ask-corner.html");
    let style = "<style>.btn-ask { border-radius: 9px !important; }</style>";
    let at = html.find("</head>").expect("the page has a head");
    std::fs::write(
        &changed_page,
        format!("{}{style}{}", &html[..at], &html[at..]),
    )
    .unwrap();
    let mut photographer = Worker::new(&chrome, &gallery, "twin".to_string(), None);
    let (before, after) = (
        gallery.join("ask-before.png"),
        gallery.join("ask-after.png"),
    );
    shoot_queue_30k(&mut photographer, &page, &before);
    shoot_queue_30k(&mut photographer, &changed_page, &after);
    let (delta, changed) = pixel_stats(&pixels(&before), &pixels(&after), 0);
    assert!(
        delta > TOLERANCE.max_channel_delta && changed > TOLERANCE.max_changed_pixels,
        "a 1px corner change on the Ask buttons went unseen: {changed} pixels changed, largest \
         channel delta {delta} (compare {} with {})",
        before.display(),
        after.display()
    );
}

/// The style `prepare_page` adds so a page paints nothing until the capture reveals it (#1145),
/// written out here so a test page is hidden whatever `prepare_page` does.
const HIDE: &str = "<style id=\"camerata-hide-until-ready\">*, *::before, *::after \
    { visibility: hidden !important; }</style>";

/// A page with a green 20 pixel square at the top left, `head` extra head markup.
fn square_page(head: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>body {{ margin: 0; \
         background: #121110; }} #m {{ width: 20px; height: 20px; background: #00ff00; }}</style>\
         {head}</head><body><div id=\"m\"></div></body></html>"
    )
}

/// Write `html` as `page.html` under a fresh folder and photograph it at 1000 by `CAPTURE_HEIGHT`.
fn photograph_test_page(tag: &str, html: &str) -> (PathBuf, Result<image::RgbaImage, String>) {
    let (chrome, _) = installed_chrome();
    let dir = target_dir().join("visual-run").join(tag);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    let page = dir.join("page.html");
    std::fs::write(&page, html).unwrap();
    // A short patience: a page that never becomes ready must fail the shot in seconds.
    let launched = capture::Chrome::launch(
        &chrome,
        &dir.join(".profile"),
        &dir.join(".chrome.log"),
        None,
        Duration::from_secs(20),
    )
    .unwrap_or_else(|e| panic!("Chrome did not start: {e}"));
    let out = dir.join("page.png");
    let shot = launched
        .shoot(&page, 1000, CAPTURE_HEIGHT, &out)
        .map(|()| pixels(&out));
    (dir, shot)
}

/// #1145 round 3: a page is hidden from its first paint and revealed once, when it is ready, so
/// everything is drawn once in its final layout. (Round 2 repainted the page in place by shifting
/// it; on a Mac that left four corner pixels of one panel drawn two ways, at random. Nothing is
/// shifted or redrawn now.) The page here is hidden by `HIDE`; the photograph must show it.
#[test]
fn a_page_hidden_until_ready_is_photographed_revealed() {
    let (dir, shot) = photograph_test_page("hidden-revealed", &square_page(HIDE));
    let img = shot.unwrap_or_else(|e| panic!("the page could not be photographed: {e}"));
    assert_eq!(
        img.get_pixel(10, 10).0,
        [0, 255, 0, 255],
        "the page was photographed while still hidden ({})",
        dir.display()
    );
}

/// #1145 round 3, fail closed: a page that cannot be revealed (here a script puts its hiding
/// style back) is not photographed: the shot fails, naming why, instead of photographing blank.
#[test]
fn a_page_that_cannot_be_revealed_is_not_photographed() {
    let html = square_page(&format!(
        "{HIDE}<script>new MutationObserver(() => {{ if (!document.getElementById(\
         'camerata-hide-until-ready')) {{ document.head.insertAdjacentHTML('beforeend', \
         {HIDE:?}); }} }}).observe(document.head, {{ childList: true }});</script>"
    ));
    let (dir, shot) = photograph_test_page("hidden-stuck", &html);
    let why = shot.err().unwrap_or_else(|| {
        panic!(
            "a page that cannot be revealed was photographed ({})",
            dir.display()
        )
    });
    assert!(
        why.contains("could not be revealed"),
        "the shot failed, but not for the reveal: {why}"
    );
}

/// #1145 round 3: `findings/held-rows @1000` came out two ways at random on a Mac (four pixels at
/// the corner of the detail panel, where it meets the right edge of the viewport, a delta of 1).
/// It is stable on Linux, so this cannot be red here; it is the check that fails on the Mac while
/// the state is unstable: eight shots in one run, each in a fresh tab, all the same pixels.
#[test]
fn findings_held_rows_at_1000_is_photographed_the_same_pixels_every_time() {
    let (chrome, _) = installed_chrome();
    let gallery = render_gallery("held-rows-repeat");
    let page = gallery.join("findings/held-rows.html");
    let mut photographer = Worker::new(&chrome, &gallery, "held".to_string(), None);
    let first = gallery.join("held-rows-0.png");
    if let Err(why) = photographer.shoot_with_retry(&page, 1000, MAX_CAPTURE_HEIGHT, &first) {
        panic!("Chrome could not screenshot findings/held-rows: {why}");
    }
    let expected = pixels(&first);
    let mut drifted = Vec::new();
    for i in 1..8 {
        let out = gallery.join(format!("held-rows-{i}.png"));
        if let Err(why) = photographer.shoot_with_retry(&page, 1000, MAX_CAPTURE_HEIGHT, &out) {
            panic!("Chrome could not screenshot findings/held-rows: {why}");
        }
        let (delta, changed) = pixel_stats(&expected, &pixels(&out), 0);
        if changed > 0 {
            drifted.push(format!(
                "{}: {changed} pixels changed, largest channel delta {delta}",
                out.display()
            ));
        }
    }
    assert!(
        drifted.is_empty(),
        "findings/held-rows at 1000 is photographed more than one way (compare with {}):\n{}",
        first.display(),
        drifted.join("\n")
    );
}

/// Re-approve baselines. Driven by `scripts/visual-approve.sh`, never by the default run.
/// `CAMERATA_VISUAL_APPROVE_STATES` is a space-separated list of `screen/state`; empty means all.
/// A baseline is rewritten only when it is missing or its image differs past the tolerance (or
/// the Chrome version changed, which re-approves everything), so a re-approval touches exactly
/// the files whose pixels changed; `CAMERATA_VISUAL_APPROVE_FORCE=1` rewrites every selected one.
#[test]
#[ignore = "re-approves baselines; run it through scripts/visual-approve.sh"]
fn visual_approve() {
    let (chrome, version) = installed_chrome();
    let _ = chrome;
    let baselines = baselines_dir();
    std::fs::create_dir_all(&baselines).unwrap();
    let wanted: Vec<String> = std::env::var("CAMERATA_VISUAL_APPROVE_STATES")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let Captured {
        states,
        gallery,
        shots,
        failed: capture_failed,
    } = capture("approve");
    assert!(
        capture_failed.is_empty(),
        "Chrome could not screenshot: {capture_failed:?}"
    );
    for w in &wanted {
        assert!(
            gallery.iter().any(|(s, st)| format!("{s}/{st}") == *w),
            "unknown state {w:?}; states look like screen/state, for example tree/markers"
        );
    }
    // In a shard a named state may belong to another slice: say so plainly, so an approve that
    // wrote nothing for it is not mistaken for "unchanged".
    if let Some(shard) = shard_from_env() {
        for id in named_in_other_slice(&wanted, &states, &gallery) {
            println!(
                "visual-approve: {id} is in another shard's slice, not in shard {}/{}; \
                 nothing was approved for it here (run it in the shard that holds it, or without \
                 CAMERATA_VISUAL_SHARD)",
                shard.index, shard.of
            );
        }
    }
    let recorded = std::fs::read_to_string(baselines.join("CHROME_VERSION")).ok();
    let environment_changed =
        check_environment(recorded.as_deref(), &version, &platform()).is_err();
    let all = wanted.is_empty();
    // A state that runs past the cap without being named in CAPPED (or a named one that no
    // longer does) is not approved: its bottom would be compared from nowhere.
    let mut cap_failures = Vec::new();
    for (screen, state) in &states {
        let id = format!("{screen}/{state}");
        if !all && !wanted.contains(&id) {
            continue;
        }
        for w in WIDTHS {
            let name = stem(screen, state, w);
            let actual = std::fs::read(shots.join(format!("{name}.png"))).unwrap();
            let (_, reaches_cap) = compare_shot(&id, None, &actual, TOLERANCE);
            if let Some(why) = cap_failure(&id, reaches_cap) {
                cap_failures.push(format!("{id} @{w}: {why}"));
            }
        }
    }
    assert!(
        cap_failures.is_empty(),
        "nothing was approved:\n{}",
        cap_failures.join("\n")
    );
    let mut written = Vec::new();
    let mut unchanged = 0usize;
    for (screen, state) in &states {
        let id = format!("{screen}/{state}");
        if !all && !wanted.contains(&id) {
            continue;
        }
        for w in WIDTHS {
            let name = stem(screen, state, w);
            let actual = std::fs::read(shots.join(format!("{name}.png"))).unwrap();
            let target = baselines.join(format!("{name}.png"));
            let existing = std::fs::read(&target).ok();
            let differs = environment_changed
                || std::env::var_os("CAMERATA_VISUAL_APPROVE_FORCE").is_some()
                || compare(&id, existing.as_deref(), &actual, TOLERANCE) != Verdict::Match;
            if differs {
                std::fs::write(&target, normalize_screenshot(&id, &actual).unwrap()).unwrap();
                written.push(format!("{name}.png"));
            } else {
                unchanged += 1;
            }
        }
    }
    let mut removed = Vec::new();
    if all {
        // Read against the WHOLE gallery: a shard approving its slice removes nothing that belongs
        // to another slice.
        for stale in stale_baselines(&baselines, &gallery) {
            std::fs::remove_file(baselines.join(format!("{stale}.png"))).unwrap();
            removed.push(format!("{stale}.png"));
        }
    }
    std::fs::write(
        baselines.join("CHROME_VERSION"),
        version_file_content(&version),
    )
    .unwrap();
    println!("visual-approve: Chrome {version} on {}", platform());
    println!("visual-approve: {} baseline(s) written:", written.len());
    for f in &written {
        println!("  written  {f}");
    }
    for f in &removed {
        println!("  removed  {f} (its state no longer exists)");
    }
    println!("visual-approve: {unchanged} unchanged (within tolerance)");
}

/// Measure screenshot noise: render everything again and print, against the committed baselines,
/// how many pixels differ by more than each channel threshold. Used to choose `TOLERANCE`.
#[test]
#[ignore = "diagnostic: prints per-image render noise against the baselines"]
fn visual_measure_noise() {
    let Captured {
        shots,
        failed: capture_failed,
        ..
    } = capture("measure");
    assert!(
        capture_failed.is_empty(),
        "Chrome could not screenshot: {capture_failed:?}"
    );
    let thresholds = [0u8, 1, 2, 3, 4, 6, 8, 12, 16, 32];
    let mut worst_delta = 0u8;
    let mut worst_pixels = vec![0usize; thresholds.len()];
    let mut images = 0usize;
    for stem in png_stems(&shots) {
        let a = decode(&std::fs::read(shots.join(format!("{stem}.png"))).unwrap()).unwrap();
        let Ok(bytes) = std::fs::read(baselines_dir().join(format!("{stem}.png"))) else {
            println!("noise: {stem}: no baseline");
            continue;
        };
        let b = decode(&bytes).unwrap();
        if a.dimensions() != b.dimensions() {
            println!(
                "noise: {stem}: SIZE DIFFERS {:?} vs {:?}",
                a.dimensions(),
                b.dimensions()
            );
            continue;
        }
        images += 1;
        let mut line = format!("noise: {stem}:");
        for (i, t) in thresholds.iter().enumerate() {
            let (max_delta, over) = pixel_stats(&a, &b, *t);
            worst_delta = worst_delta.max(max_delta);
            worst_pixels[i] = worst_pixels[i].max(over);
            if over > 0 {
                line.push_str(&format!(" >{t}:{over}"));
            }
        }
        println!("{line}");
    }
    println!("noise: {images} images compared");
    println!("noise: largest channel delta anywhere: {worst_delta}");
    for (t, p) in thresholds.iter().zip(&worst_pixels) {
        println!("noise: worst image has {p} pixels with a channel delta above {t}");
    }
}
