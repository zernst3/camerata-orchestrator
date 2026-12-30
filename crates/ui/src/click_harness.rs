//! Real-component click tests, shared (#788): mount a component in a `VirtualDom`, answer its
//! folder dialog through the scripted platform, and click its controls by their `data-control`
//! marks the way an operator clicks them. The scripted dialog can be installed once per test
//! binary, so every test that picks a folder goes through [`dialog`] here.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use camerata_ui::platform::{RecordingPlatform, Script};
use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::prelude::*;

/// The folder dialog every test in this binary answers through, installed once.
pub(crate) fn dialog() -> &'static Arc<RecordingPlatform> {
    static PLATFORM: OnceLock<Arc<RecordingPlatform>> = OnceLock::new();
    PLATFORM.get_or_init(|| {
        let platform = Arc::new(RecordingPlatform::new());
        assert!(
            camerata_ui::platform::install(platform.clone()).is_ok(),
            "another platform was installed before the scripted dialog"
        );
        platform
    })
}

/// The next folder dialog answers `folder`.
pub(crate) fn pick_next(folder: &str) {
    dialog().script(Script {
        folders: [Some(std::path::PathBuf::from(folder))].into(),
        ..Script::default()
    });
}

/// The turns a test gives a page: at least one, for the time asked, and then until the page has
/// nothing left to do by itself. On a busy machine the time can be over before the first turn, or
/// between a redraw and the effects that follow it; a press that was not handled yet then looks
/// like a press that did nothing. An answer still on its way from a server is no work of the page:
/// a test waits for what it shows.
pub(crate) struct PageTurns {
    until: tokio::time::Instant,
    idle: bool,
}

impl PageTurns {
    pub(crate) fn over(time: Duration) -> Self {
        Self {
            until: tokio::time::Instant::now() + time,
            idle: false,
        }
    }

    /// Wait for the page's next work, which the caller then draws. False when the turns are over.
    pub(crate) async fn next(&mut self, vdom: &mut VirtualDom) -> bool {
        if self.idle && tokio::time::Instant::now() >= self.until {
            return false;
        }
        let work = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        self.idle = work.is_err();
        true
    }
}

/// A mounted component and what it drew: its click listeners and its `data-control` and `data-test`
/// marks, and `tab:<name>`, `chip:<name>` and `area:<name>` for its `data-tab`, `data-chip` and
/// `data-area`.
pub(crate) struct Mounted {
    pub(crate) vdom: VirtualDom,
    listeners: Rc<RefCell<Vec<(String, ElementId)>>>,
    marks: Rc<RefCell<HashMap<ElementId, String>>>,
}

impl Mounted {
    pub(crate) fn mount_app(app: fn() -> Element) -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let mut vdom = VirtualDom::new(app);
        let edits = vdom.rebuild_to_vec();
        let this = Self {
            vdom,
            listeners: Rc::default(),
            marks: Rc::default(),
        };
        this.take(&edits);
        this
    }

    fn take(&self, m: &Mutations) {
        for edit in &m.edits {
            match edit {
                // The id of an element that has gone is given to a new one, which has neither its
                // mark nor its listeners: a click on the old mark would press the new element.
                Mutation::LoadTemplate { id, .. }
                | Mutation::AssignId { id, .. }
                | Mutation::CreatePlaceholder { id }
                | Mutation::CreateTextNode { id, .. } => {
                    self.marks.borrow_mut().remove(id);
                    self.listeners.borrow_mut().retain(|(_, at)| at != id);
                }
                Mutation::SetAttribute {
                    name: "data-control" | "data-test",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => {
                    self.marks.borrow_mut().insert(*id, text.clone());
                }
                // A status and a filter can have one name: `tab:<name>` and `chip:<name>`. A
                // group's head is `node:<token>`.
                Mutation::SetAttribute {
                    name: name @ ("data-chip" | "data-tab" | "data-area" | "data-node"),
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => {
                    let kind = name.trim_start_matches("data-");
                    self.marks
                        .borrow_mut()
                        .insert(*id, format!("{kind}:{text}"));
                }
                Mutation::NewEventListener { name, id } => {
                    self.listeners.borrow_mut().push((name.clone(), *id));
                }
                _ => {}
            }
        }
    }

    /// Let the page work for `ms` ([`PageTurns`]).
    pub(crate) async fn pump(&mut self, ms: u64) {
        let mut turns = PageTurns::over(Duration::from_millis(ms));
        while turns.next(&mut self.vdom).await {
            let edits = self.vdom.render_immediate_to_vec();
            self.take(&edits);
        }
    }

    /// Pump until the page satisfies `ready`, or fail with the page.
    pub(crate) async fn until(&mut self, what: &str, ready: impl Fn(&str) -> bool) -> String {
        let mut html = String::new();
        for _ in 0..80 {
            self.pump(50).await;
            html = dioxus_ssr::render(&self.vdom);
            if ready(&html) {
                return html;
            }
        }
        panic!("never reached: {what}\n{html}");
    }

    /// Type `text` into the most recently drawn input marked `data-control=<mark>`: its `oninput`
    /// handler gets the whole new value, as the browser sends it.
    pub(crate) fn type_text(&self, mark: &str, text: &str) {
        self.send_text("input", mark, text);
    }

    /// Choose `value` in the most recently drawn select marked `data-control=<mark>`.
    pub(crate) fn choose(&self, mark: &str, value: &str) {
        self.send_text("change", mark, value);
    }

    fn send_text(&self, event: &str, mark: &str, text: &str) {
        let marks = self.marks.borrow();
        let id = self
            .listeners
            .borrow()
            .iter()
            .rev()
            .find(|(name, id)| name == event && marks.get(id).is_some_and(|m| m == mark))
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no {event} {mark}: {marks:?}"));
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new(text.to_string(), Vec::new()),
        )));
        self.vdom
            .runtime()
            .handle_event(event, dioxus::dioxus_core::Event::new(data, true), id);
    }

    /// The regions that take keys once they have the focus, in the order they were drawn: the
    /// table, the side pane.
    pub(crate) fn keyed_regions(&self) -> Vec<ElementId> {
        let all = self.listeners.borrow();
        let mut ids: Vec<ElementId> = all
            .iter()
            .filter(|(n, id)| n == "focusin" && all.iter().any(|(m, o)| m == "keydown" && o == id))
            .map(|(_, id)| *id)
            .collect();
        ids.dedup();
        ids
    }

    /// Give `region` the focus and press `pressed` in it.
    pub(crate) fn press_key(&self, region: ElementId, pressed: Key) {
        self.send_key(region, pressed, false, Modifiers::empty());
    }

    /// The same with Shift held down.
    pub(crate) fn press_shift_and(&self, region: ElementId, pressed: Key) {
        self.send_key(region, pressed, false, Modifiers::SHIFT);
    }

    /// The press the keyboard sends by itself while `held` is held down in `region`.
    pub(crate) fn repeat_key(&self, region: ElementId, held: Key) {
        self.send_key(region, held, true, Modifiers::empty());
    }

    fn send_key(&self, region: ElementId, pressed: Key, repeats: bool, with: Modifiers) {
        let key = dioxus::html::SerializedKeyboardData::new(
            pressed,
            Code::Unidentified,
            dioxus::html::Location::Standard,
            repeats,
            with,
            false,
        );
        let focus: Box<dyn std::any::Any> = Box::new(dioxus::html::SerializedFocusData::default());
        for (name, data) in [("focusin", focus), ("keydown", Box::new(key))] {
            let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
            self.vdom.runtime().handle_event(
                name,
                dioxus::dioxus_core::Event::new(data, true),
                region,
            );
        }
    }

    /// How many elements listen for `event`, for one that carries no mark ([`Self::send_nth`]).
    pub(crate) fn listening(&self, event: &str) -> usize {
        let all = self.listeners.borrow();
        all.iter().filter(|(name, _)| name == event).count()
    }

    /// Send `event` to the `n`th element that listens for it, in the order they were drawn: a
    /// button without a mark, a choice or a field (`value` is what was picked or typed, or the key pressed).
    pub(crate) fn send_nth(&self, event: &str, n: usize, value: &str) {
        let id = self
            .listeners
            .borrow()
            .iter()
            .filter(|(name, _)| name == event)
            .nth(n)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("only {} listen for {event}", self.listening(event)));
        let data: Box<dyn std::any::Any> = if event == "click" {
            Box::new(dioxus::html::SerializedMouseData::default())
        } else if event == "keydown" {
            Box::new(dioxus::html::SerializedKeyboardData::new(
                value.parse().expect("a key"),
                Code::Unidentified,
                dioxus::html::Location::Standard,
                false,
                Modifiers::empty(),
                false,
            ))
        } else {
            Box::new(dioxus::html::SerializedFormData::new(
                value.to_string(),
                Vec::new(),
            ))
        };
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        self.vdom
            .runtime()
            .handle_event(event, dioxus::dioxus_core::Event::new(data, true), id);
    }

    /// Click the most recently drawn element with the mark `mark`.
    pub(crate) fn click(&self, mark: &str) {
        self.click_nth_last(mark, 0);
    }

    /// Click the element with the mark `mark` that was drawn `before` others with it.
    pub(crate) fn click_nth_last(&self, mark: &str, before: usize) {
        let marks = self.marks.borrow();
        let id = self
            .listeners
            .borrow()
            .iter()
            .rev()
            .filter(|(name, id)| name == "click" && marks.get(id).is_some_and(|m| m == mark))
            .nth(before)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no clickable {mark}: {marks:?}"));
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedMouseData::default(),
        )));
        self.vdom
            .runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(data, true), id);
    }
}

/// `server` has no saved draft. The Inspection screen waits until it knows that, so a stub server
/// under it must say so.
pub(crate) async fn no_draft_saved(server: &wiremock::MockServer) {
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/api/onboard/draft"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(serde_json::Value::Null))
        .mount(server)
        .await;
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// The only files under `crates/ui` that may install a platform: this harness, once for the
    /// test binary, and the liveview command, once for its own process.
    const INSTALLERS: [&str; 2] = ["src/click_harness.rs", "src/liveview.rs"];

    /// Every line of `source` that installs a platform, comment lines aside: a call or import of
    /// `platform::install`, or `install` taken from a `platform::{...}` import.
    fn installs(source: &str) -> Vec<usize> {
        source
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim_start().starts_with("//"))
            .filter(|(_, line)| {
                names_install(line)
                    || line.split_once("platform::{").is_some_and(|(_, rest)| {
                        rest.split(['}', ',', ' '])
                            .any(|name| name.trim() == "install")
                    })
            })
            .map(|(n, _)| n + 1)
            .collect()
    }

    /// Whether `line` names `platform::install` itself (not a longer name that starts with it).
    fn names_install(line: &str) -> bool {
        line.match_indices("platform::install").any(|(at, found)| {
            !line[at + found.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("a source folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Where a file other than the two installers installs a platform, `path:line` each.
    fn breaches(files: &[(String, String)]) -> Vec<String> {
        files
            .iter()
            .filter(|(path, _)| !INSTALLERS.contains(&path.as_str()))
            .flat_map(|(path, source)| {
                installs(source)
                    .into_iter()
                    .map(move |n| format!("{path}:{n}"))
            })
            .collect()
    }

    fn crate_sources() -> Vec<(String, String)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut paths = Vec::new();
        for dir in ["src", "tests"] {
            rust_files(&root.join(dir), &mut paths);
        }
        paths
            .into_iter()
            .map(|path| {
                let rel = path
                    .strip_prefix(root)
                    .expect("under the crate")
                    .to_string_lossy()
                    .replace('\\', "/");
                let source = std::fs::read_to_string(&path).expect("a readable source");
                (rel, source)
            })
            .collect()
    }

    /// #922: the platform is installed once per process. Plain `cargo test` runs this whole binary
    /// in one process, so a test that installs its own platform panics in whichever of it and
    /// [`super::dialog`] comes second. Every test scripts the dialog through [`super::dialog`].
    #[test]
    fn only_the_harness_and_liveview_install_a_platform() {
        let files = crate_sources();
        assert!(files.len() > 100, "the scan must see the crate");
        let found = breaches(&files);
        assert!(
            found.is_empty(),
            "script the dialog through click_harness::dialog() instead of installing a platform:\n{}",
            found.join("\n")
        );
    }

    /// The guard catches each way a test file could install a platform, and passes the two
    /// installers, the harness's callers and comments.
    #[test]
    fn a_platform_installed_outside_the_harness_is_caught() {
        for planted in [
            "    assert!(camerata_ui::platform::install(platform.clone()).is_ok());",
            "    let _ = platform::install(p);",
            "    use camerata_ui::platform::install;",
            "    use camerata_ui::platform::{install, RecordingPlatform};",
            "    use camerata_ui::platform::{RecordingPlatform, install};",
        ] {
            let files = [
                ("src/cockpit/new_tests.rs".to_string(), planted.to_string()),
                ("src/click_harness.rs".to_string(), planted.to_string()),
                ("src/liveview.rs".to_string(), planted.to_string()),
            ];
            assert_eq!(
                breaches(&files),
                vec!["src/cockpit/new_tests.rs:1".to_string()],
                "{planted}"
            );
        }
        for clean in [
            "    crate::click_harness::dialog().script(script);",
            "    // never camerata_ui::platform::install here",
            "    use camerata_ui::platform::{RecordingPlatform, Script};",
            "    let installed = platform::installed_name();",
        ] {
            let files = [("src/cockpit/new_tests.rs".to_string(), clean.to_string())];
            assert!(breaches(&files).is_empty(), "{clean}");
        }
    }
}
