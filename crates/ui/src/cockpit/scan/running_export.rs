//! The exports of the app (#1715): where each one is, and what it answered.
//!
//! An export of a large inspection takes a while, and nobody has to look at it. So the app holds
//! what an export says and not its panel: the export runs to its end when the panel goes, and the
//! panel shows where it is, or why it was refused, when it is back.
//!
//! All of it is held by the saved inspection's own id. "The latest" is another inspection as soon
//! as a new one is saved, and what was said of the old one is not true of it.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use camerata_api_types::export_progress::InspectionExports;
use camerata_api_types::review_view::WordsLeft;
use camerata_ui_core::export_progress::{Running, ASK_EVERY, MAY_LEAVE};
use camerata_ui_core::settings_place::SettingsField;
use dioxus::prelude::*;

use super::exports::{export_product_zip, ExportRefusal, ExportedPackage};
use super::package_place::Waiting;
use super::{Disposition, InspectionSignal};
use crate::cockpit::tree::ShellRefresh;

/// What the panel shows of the exports of one inspection.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct ExportState {
    /// The export that runs now.
    pub running: Signal<Option<Running>>,
    /// The last export's refusal, shown in full until the next export, and read by the "Reinstall
    /// <tool>" button when it is a changed Typst install (#709, #1115).
    pub refusal: Signal<Option<String>>,
    /// How many exports were refused, for the panel that is on the screen by then.
    pub refused: Signal<u32>,
    /// #1005: the refusal of an inspection with no key-value record, shown with its action. The
    /// package and the triage log share it: one record serves every export.
    pub needs_check: Signal<Option<String>>,
    /// The places of the last package that still sound like a certificate, until the next export.
    pub words_left: Signal<Option<WordsLeft>>,
    /// The package whose chosen place is in a repository, not written yet.
    pub waiting: Signal<Option<Waiting>>,
}

impl ExportState {
    /// Signals of the app, not of the panel that asks for them first.
    fn of_the_app() -> Self {
        Self {
            running: Signal::new_in_scope(None, ScopeId::ROOT),
            refusal: Signal::new_in_scope(None, ScopeId::ROOT),
            refused: Signal::new_in_scope(0, ScopeId::ROOT),
            needs_check: Signal::new_in_scope(None, ScopeId::ROOT),
            words_left: Signal::new_in_scope(None, ScopeId::ROOT),
            waiting: Signal::new_in_scope(None, ScopeId::ROOT),
        }
    }
}

/// The exports of the app, by project and inspection. The app holds one.
#[derive(Clone, Default)]
pub(in crate::cockpit) struct Exports(Rc<Held>);

/// What the operator typed for the next package of a project's inspection.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct ExportTexts {
    pub title: Signal<String>,
    pub prepared_by: Signal<String>,
    pub summary: Signal<String>,
}

impl ExportTexts {
    fn of_the_app() -> Self {
        let blank = || Signal::new_in_scope(String::new(), ScopeId::ROOT);
        Self {
            title: blank(),
            prepared_by: blank(),
            summary: blank(),
        }
    }
}

#[derive(Default)]
struct Held {
    states: RefCell<HashMap<Exported, ExportState>>,
    texts: RefCell<HashMap<Exported, ExportTexts>>,
    /// Summaries of each project that no inspection can offer any more.
    left_over: RefCell<HashMap<String, Signal<Vec<String>>>>,
    /// The saved id of each project's latest inspection, as the server last named it.
    latest: RefCell<HashMap<String, String>>,
    last_folder: OnceCell<Signal<Option<PathBuf>>>,
}

/// The project and the saved inspection of an export; no inspection when the server named none.
type Exported = (String, Option<String>);

impl Exports {
    /// What is known of the exports of `inspection`.
    pub fn of(&self, project_id: &str, inspection: Option<&str>) -> ExportState {
        *self
            .0
            .states
            .borrow_mut()
            .entry((project_id.to_string(), inspection.map(str::to_string)))
            .or_insert_with(ExportState::of_the_app)
    }

    /// The texts typed for `opened`, or for the project's latest inspection without it. Not by the
    /// saved id: that is known a moment after the panel is up, and a text would go with the change.
    pub fn texts(&self, project_id: &str, opened: Option<&str>) -> ExportTexts {
        *self
            .0
            .texts
            .borrow_mut()
            .entry((project_id.to_string(), opened.map(str::to_string)))
            .or_insert_with(ExportTexts::of_the_app)
    }

    /// A new inspection of the project has its report: what was typed for the latest one was typed
    /// for the one before.
    pub fn new_report(&self, project_id: &str) {
        let before = self.0.latest.borrow_mut().remove(project_id);
        self.summary_stays_with(project_id, before.as_deref());
    }

    /// The server names `inspection` as the project's latest. `true` when that is another one than
    /// before and a summary went with the one before.
    pub fn latest_is(&self, project_id: &str, inspection: &str) -> bool {
        let named = (project_id.to_string(), inspection.to_string());
        let before = self.0.latest.borrow_mut().insert(named.0, named.1);
        match before.filter(|before| before != inspection) {
            Some(before) => self.summary_stays_with(project_id, Some(&before)),
            None => false,
        }
    }

    /// A summary says what one inspection found, so it is never offered for the next: it is there
    /// when `before`, the one it was typed for, is opened. The title and the name are the
    /// project's and stay for the next one as well.
    fn summary_stays_with(&self, project_id: &str, before: Option<&str>) -> bool {
        let latest = (project_id.to_string(), None);
        let typed = self.0.texts.borrow().get(&latest).copied();
        let Some(mut typed) = typed.filter(|typed| !typed.summary.peek().is_empty()) else {
            return false;
        };
        let summary = typed.summary.peek().clone();
        if let Some(before) = before {
            let mut its = self.texts(project_id, Some(before));
            let there = its.summary.replace(summary.clone());
            if !there.is_empty() && there != summary {
                self.keep_to_copy(project_id, there);
            }
            its.title.set(typed.title.peek().clone());
            its.prepared_by.set(typed.prepared_by.peek().clone());
        } else {
            // The server never said which one it was typed for.
            self.keep_to_copy(project_id, summary);
        }
        typed.summary.set(String::new());
        true
    }

    fn keep_to_copy(&self, project_id: &str, summary: String) {
        let mut kept = self.left_over(project_id);
        if !kept.peek().contains(&summary) {
            kept.push(summary);
        }
    }

    /// The summaries of `project_id` that belong to an earlier inspection nobody can name, to copy.
    pub fn left_over(&self, project_id: &str) -> Signal<Vec<String>> {
        *self
            .0
            .left_over
            .borrow_mut()
            .entry(project_id.to_string())
            .or_insert_with(|| Signal::new_in_scope(Vec::new(), ScopeId::ROOT))
    }

    /// `project_id` has another client name: an export that was refused because of the old one says
    /// nothing true any more.
    pub fn client_name_changed(&self, project_id: &str) {
        for ((project, _), state) in self.0.states.borrow().iter() {
            let mut refusal = state.refusal;
            let named = refusal.peek().as_deref().and_then(SettingsField::named_in);
            if project == project_id && named == Some(SettingsField::ClientName) {
                refusal.set(None);
            }
        }
    }

    /// The folder the last package was saved in.
    pub fn last_folder(&self) -> Signal<Option<PathBuf>> {
        *self
            .0
            .last_folder
            .get_or_init(|| Signal::new_in_scope(None, ScopeId::ROOT))
    }
}

/// Ask the server about the exports of `inspection`, of the latest one without it, or about the one
/// export called `export`. `None` when it does not answer.
async fn ask(
    project_id: &str,
    inspection: Option<&str>,
    export: Option<&str>,
) -> Option<InspectionExports> {
    let url = format!(
        "{}/api/projects/{project_id}/product-export/progress",
        crate::bff_base()
    );
    let asked = reqwest::Client::new()
        .get(url)
        .query(&[("inspection", inspection), ("export", export)])
        .send();
    let answer = asked.await.and_then(reqwest::Response::error_for_status);
    answer.ok()?.json().await.ok()
}

/// The own id of the inspection the panel is about: the one that is `opened`, else the project's
/// latest, which only the server knows.
pub(super) async fn saved_id(project_id: &str, opened: Option<String>) -> Option<String> {
    match opened {
        Some(id) => Some(id),
        None if project_id.is_empty() => None,
        None => ask(project_id, None, None).await?.inspection,
    }
}

/// [`saved_id`] for as long as the panel is on the screen, asked again when another inspection
/// takes the place of the one it shows. `None` until the server has answered. `exports` hears which
/// one is the latest.
pub(super) fn use_saved_id(
    exports: &Exports,
    project_id: &str,
    opened: Option<String>,
) -> Signal<Option<String>> {
    let exports = exports.clone();
    let on_screen = try_use_context::<InspectionSignal>();
    let mut known = use_signal(|| opened.clone());
    let mut asked = use_hook(|| CopyValue::new(0u32));
    let project_id = project_id.to_string();
    use_effect(use_reactive(
        (&project_id, &opened),
        move |(project_id, opened)| {
            if let Some(inspection) = on_screen {
                let _ = inspection.0.read();
            }
            asked += 1;
            let this_one = *asked.peek();
            // What was said of the one before never stands here while the server is asked.
            if *known.peek() != opened {
                known.set(opened.clone());
            }
            let exports = exports.clone();
            spawn(async move {
                let is_latest = opened.is_none();
                let id = saved_id(&project_id, opened).await;
                if *asked.peek() != this_one {
                    return;
                }
                if let (true, Some(id)) = (is_latest, &id) {
                    exports.latest_is(&project_id, id);
                }
                if *known.peek() != id {
                    known.set(id);
                }
            });
        },
    ));
    known
}

/// An export checks the evidence again and may record holds the gate did not have (#559). When one
/// is refused, whichever screen started it, the screen that is up now reads the gate again, so the
/// panel and the table show them.
pub(super) fn use_reread_after_a_refusal(state: ExportState) {
    let refresh = try_use_context::<ShellRefresh>();
    let mut heard = use_hook(|| CopyValue::new(None));
    use_effect(use_reactive((&state.refused,), move |(refused,)| {
        let now = (refused, refused());
        let before = heard.replace(Some(now));
        if before.is_some_and(|(of, count)| of == refused && count != now.1) {
            if let Some(mut refresh) = refresh {
                refresh.0 += 1;
            }
        }
    }));
}

/// A name for an export that no other window gives one of its own.
fn name_of_its_own() -> String {
    use std::hash::{BuildHasher, Hasher};
    let random = || {
        let hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.finish()
    };
    format!("{:016x}{:016x}", random(), random())
}

/// Ask the server for the package, and say in `state` how far it is until it answers.
pub(super) async fn export_and_tell(
    project_id: &str,
    inspection: Option<&str>,
    dispositions: &HashMap<String, Disposition>,
    options: &camerata_ui_core::product_export::ProductExportOptions,
    state: ExportState,
) -> Result<ExportedPackage, ExportRefusal> {
    let name = name_of_its_own();
    tokio::select! {
        answer = export_product_zip(project_id, inspection, &name, dispositions, options) => answer,
        never = tell_progress(project_id, inspection, &name, state) => match never {},
    }
}

/// Ask how far the export is, again and again. A question without an answer changes nothing.
async fn tell_progress(
    project_id: &str,
    inspection: Option<&str>,
    name: &str,
    state: ExportState,
) -> std::convert::Infallible {
    let mut running = state.running;
    loop {
        tokio::time::sleep(ASK_EVERY).await;
        let now = ask(project_id, inspection, Some(name)).await;
        let known = *running.peek();
        let next = known.map(|known| known.told(now.and_then(|n| n.running)));
        if next != known {
            running.set(next);
        }
    }
}

/// What a running export is doing, under its button.
#[component]
pub(super) fn ExportProgressNote(running: Running) -> Element {
    rsx! {
        div { class: "export-progress", role: "status", id: "export-progress",
            p { class: "section-hint", {running.line()} }
            if running != Running::Saving {
                p { class: "section-hint", {MAY_LEAVE} }
            }
        }
    }
}
