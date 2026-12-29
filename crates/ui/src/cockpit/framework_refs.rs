//! The Framework references block (#762): under a finding's fix text, the framework items the
//! finding relates to and the fixed disclaimer, exactly as the client reads them in the package.
//!
//! Every surface draws the same [`FrameworkRefs`] component:
//!
//! - the review lanes' site detail (Tree, Escalations), from the row's own
//!   `SiteRow::framework_references`;
//! - the Queue's detail pane, its full detail modal and the Rule Hub, which read the scan's own
//!   rows, from the inspection's snapshot view ([`SnapshotFrameworkReferences`]) that
//!   [`use_provide_snapshot_refs`] reads once per inspection and shares as context.
//!
//! Both come from the server, which reads them from the rule snapshot the inspection ran with,
//! never the current library. What the block shows is decided in
//! `camerata_ui_core::framework_refs`; this component chooses pixels. It holds no control: the
//! block is never editable, and a reference links nowhere.

use crate::cockpit::long_text::RuleWords;
use camerata_api_types::review_view::{FrameworkReferencesView, SnapshotFrameworkReferences};
use camerata_ui_core::framework_refs::block;
use dioxus::prelude::*;

/// What a surface shows for one finding or one rule.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum RefsShown {
    /// No reference (an unmapped finding or rule), or nothing read yet: no block at all.
    #[default]
    Nothing,
    /// The references and the disclaimer.
    Block(FrameworkReferencesView),
    /// The inspection's references could not be read: one plain sentence, so the reviewer never
    /// takes a missing block for an unmapped finding.
    Unreadable(String),
}

impl RefsShown {
    /// A row's own references (the review lanes).
    pub(crate) fn of(view: Option<FrameworkReferencesView>) -> Self {
        view.map_or(Self::Nothing, Self::Block)
    }
}

/// The sentence shown when the references could not be read.
pub(crate) fn unreadable_sentence(reason: &str) -> String {
    format!("The framework references of this inspection could not be read. {reason}")
}

/// The block. `modal` draws it in the Queue pane's and the modals' style (a label over the
/// text); otherwise in the site detail's (label beside value).
#[component]
pub(crate) fn FrameworkRefs(shown: RefsShown, #[props(default)] modal: bool) -> Element {
    match shown {
        RefsShown::Nothing => rsx! {},
        RefsShown::Unreadable(reason) => {
            let sentence = unreadable_sentence(&reason);
            rsx! {
                p { class: "framework-refs-unreadable", role: "status", RuleWords { text: sentence } }
            }
        }
        RefsShown::Block(view) => {
            let Some(b) = block(Some(&view)) else {
                return rsx! {};
            };
            let list = rsx! {
                ul { class: "framework-refs-list",
                    for line in b.lines.iter() {
                        li { key: "{line.text}", class: "framework-refs-item", title: "{line.title}", "{line.text}" }
                    }
                }
                p { class: "framework-refs-note", "{b.disclaimer}" }
            };
            if modal {
                rsx! {
                    div { class: "framework-refs framework-refs-modal", "data-framework-refs": "true",
                        p { class: "rule-modal-label", "{b.heading}" }
                        {list}
                    }
                }
            } else {
                rsx! {
                    div { class: "site-detail-line framework-refs", "data-framework-refs": "true",
                        span { class: "site-detail-label", "{b.heading}" }
                        div { class: "site-detail-value", {list} }
                    }
                }
            }
        }
    }
}

// ── The snapshot view, for the screens that read the scan's own rows ─────────────────────────

/// What the screen knows of its inspection's references.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum SnapshotState {
    /// Not read yet, no inspection to read them for, or the screen shows another run than the
    /// project's served inspection: no block anywhere.
    #[default]
    Unread,
    Read(SnapshotFrameworkReferences),
    /// The read was refused or failed, or the inspection's rules could not be used, in plain
    /// words.
    Unreadable(String),
}

impl SnapshotState {
    /// What the row `site_key` shows.
    pub(crate) fn for_site(&self, site_key: &str) -> RefsShown {
        match self {
            Self::Unread => RefsShown::Nothing,
            Self::Read(v) => RefsShown::of(v.for_site(site_key)),
            Self::Unreadable(reason) => RefsShown::Unreadable(reason.clone()),
        }
    }

    /// What the rule `rule_id` shows.
    pub(crate) fn for_rule(&self, rule_id: &str) -> RefsShown {
        match self {
            Self::Unread => RefsShown::Nothing,
            Self::Read(v) => RefsShown::of(v.for_rule(rule_id)),
            Self::Unreadable(reason) => RefsShown::Unreadable(reason.clone()),
        }
    }
}

/// The screen's [`SnapshotState`], shared as context.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct SnapshotRefs(pub Signal<SnapshotState>);

/// What the screen knows of its references, or [`SnapshotState::Unread`] with no provider.
pub(crate) fn use_snapshot_refs() -> SnapshotState {
    try_use_context::<SnapshotRefs>()
        .map(|s| s.0.read().clone())
        .unwrap_or_default()
}

/// Read the references of the inspection the screen shows (project `project_id`, scan run
/// `run_id`) once, and again when either changes, and share them with the screen below.
pub(crate) fn use_provide_snapshot_refs(project_id: String, run_id: Option<String>) {
    let mut state = use_context_provider(|| SnapshotRefs(Signal::new(SnapshotState::Unread))).0;
    let read = use_resource(use_reactive(
        (&project_id, &run_id),
        |(project_id, run_id)| async move {
            match run_id {
                Some(run_id) if !project_id.is_empty() => {
                    fetch_snapshot(&crate::bff_base(), &project_id, &run_id).await
                }
                _ => SnapshotState::Unread,
            }
        },
    ));
    use_effect(move || {
        let now = read.read().clone().unwrap_or_default();
        if *state.peek() != now {
            state.set(now);
        }
    });
}

/// `GET /api/projects/:id/review/framework-references`, as the screen showing scan run `run_id`
/// reads it.
pub(crate) async fn fetch_snapshot(base: &str, project_id: &str, run_id: &str) -> SnapshotState {
    let url = format!("{base}/api/projects/{project_id}/review/framework-references");
    let resp = match reqwest::Client::new().get(url).send().await {
        Ok(r) => r,
        Err(e) => {
            return SnapshotState::Unreadable(format!("The app could not reach its server ({e})."))
        }
    };
    let status = resp.status().as_u16();
    let body = resp.bytes().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        // A project with no inspection has nothing to show and nothing to export.
        let no_inspection = serde_json::from_slice::<serde_json::Value>(&body)
            .is_ok_and(|v| v.get("code").and_then(|c| c.as_str()) == Some("no_inspection"));
        if no_inspection {
            return SnapshotState::Unread;
        }
        return SnapshotState::Unreadable(camerata_ui::review_io::refusal_message(status, &body));
    }
    match serde_json::from_slice::<SnapshotFrameworkReferences>(&body) {
        // The references of another run than the one on screen would be the wrong ones.
        Ok(v) if v.run_id != run_id => SnapshotState::Unread,
        // Rules that cannot be used map nothing: the screen says so, so no finding reads as
        // unmapped.
        Ok(SnapshotFrameworkReferences {
            problem: Some(problem),
            ..
        }) => SnapshotState::Unreadable(problem),
        Ok(v) => SnapshotState::Read(v),
        Err(e) => SnapshotState::Unreadable(format!(
            "The server answered in a form this app does not read ({e})."
        )),
    }
}

/// The block of the row `site_key`, from the screen's snapshot view (the Queue's full detail
/// modal).
#[component]
pub(crate) fn SiteFrameworkRefs(site_key: String) -> Element {
    let shown = use_snapshot_refs().for_site(&site_key);
    rsx! { FrameworkRefs { shown, modal: true } }
}

/// The block of a row of the one table: the references the row carries. A row with none is
/// unmapped, unless the inspection's references could not be read: then it says that.
#[component]
pub(crate) fn RowFrameworkRefs(own: Option<FrameworkReferencesView>) -> Element {
    let unread = match use_snapshot_refs() {
        SnapshotState::Unreadable(reason) => RefsShown::Unreadable(reason),
        _ => RefsShown::Nothing,
    };
    let shown = own.map_or(unread, RefsShown::Block);
    rsx! { FrameworkRefs { shown } }
}

/// The block of the rule `rule_id`, from the screen's snapshot view (the Rule Hub).
#[component]
pub(crate) fn RuleFrameworkRefs(rule_id: String) -> Element {
    let shown = use_snapshot_refs().for_rule(&rule_id);
    rsx! { FrameworkRefs { shown, modal: true } }
}

#[cfg(test)]
mod tests;
