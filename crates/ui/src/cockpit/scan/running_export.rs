//! The exports of the app (#1715): where each one is, and what it answered.
//!
//! An export of a large inspection takes a while, and nobody has to look at it. So the app holds
//! what an export says and not its panel: the export runs to its end when the panel goes, and the
//! panel shows where it is, or why it was refused, when it is back.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use camerata_api_types::export_progress::ExportProgress;
use camerata_api_types::review_view::WordsLeft;
use camerata_ui_core::export_progress::{Running, ASK_EVERY, MAY_LEAVE};
use dioxus::prelude::*;

use super::exports::{export_product_zip, inspection_query, ExportRefusal, ExportedPackage};
use super::Disposition;

/// What the panel shows of the exports of one inspection.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct ExportState {
    /// The export that runs now.
    pub running: Signal<Option<Running>>,
    /// The last export's refusal, shown in full until the next export, and read by the "Reinstall
    /// <tool>" button when it is a changed Typst install (#709, #1115).
    pub refusal: Signal<Option<String>>,
    /// #1005: the refusal of an inspection with no key-value record, shown with its action. The
    /// package and the triage log share it: one record serves every export.
    pub needs_check: Signal<Option<String>>,
    /// The places of the last package that still sound like a certificate, until the next export.
    pub words_left: Signal<Option<WordsLeft>>,
}

impl ExportState {
    /// Signals of the app, not of the panel that asks for them first.
    fn of_the_app() -> Self {
        Self {
            running: Signal::new_in_scope(None, ScopeId::ROOT),
            refusal: Signal::new_in_scope(None, ScopeId::ROOT),
            needs_check: Signal::new_in_scope(None, ScopeId::ROOT),
            words_left: Signal::new_in_scope(None, ScopeId::ROOT),
        }
    }
}

/// The exports of the app, by project and inspection. The app holds one.
#[derive(Clone, Default)]
pub(in crate::cockpit) struct Exports(Rc<RefCell<HashMap<Exported, ExportState>>>);

/// The project and the inspection of an export; no inspection is the latest.
type Exported = (String, Option<String>);

impl Exports {
    /// What is known of the exports of `inspection`, of the latest one without it.
    pub fn of(&self, project_id: &str, inspection: Option<&str>) -> ExportState {
        *self
            .0
            .borrow_mut()
            .entry((project_id.to_string(), inspection.map(str::to_string)))
            .or_insert_with(ExportState::of_the_app)
    }
}

/// Ask the server for the package, and say in `state` how far it is until it answers.
pub(super) async fn export_and_tell(
    project_id: &str,
    inspection: Option<&str>,
    dispositions: &HashMap<String, Disposition>,
    options: &camerata_ui_core::product_export::ProductExportOptions,
    state: ExportState,
) -> Result<ExportedPackage, ExportRefusal> {
    tokio::select! {
        answer = export_product_zip(project_id, inspection, dispositions, options) => answer,
        never = tell_progress(project_id, inspection, state) => match never {},
    }
}

/// Ask how far the export is, again and again. A question without an answer changes nothing.
async fn tell_progress(
    project_id: &str,
    inspection: Option<&str>,
    state: ExportState,
) -> std::convert::Infallible {
    let mut running = state.running;
    let http = reqwest::Client::new();
    let url = format!(
        "{}/api/projects/{project_id}/product-export/progress",
        crate::bff_base()
    );
    loop {
        tokio::time::sleep(ASK_EVERY).await;
        let asked = http.get(&url).query(&inspection_query(inspection)).send();
        let Ok(answer) = asked.await.and_then(reqwest::Response::error_for_status) else {
            continue;
        };
        let now: Option<ExportProgress> = answer.json().await.unwrap_or_default();
        let known = *running.peek();
        let next = known.map(|known| known.told(now));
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
