//! "Ask about this finding" (#454): the one action every row of the review screens carries, in
//! the tree, the escalation queue, the Flat view's five tables and the stacked group view.
//!
//! The button writes the app's ask signal (`main.rs` provides it; the chat bubble reads it) with
//! the row's site key and the project open on screen ([`ReviewProject`], provided by the review
//! shell). The chat then opens focused on that row and reads everything else about it from the
//! server by the key (`GET /api/projects/:id/chat/finding?key=`): the row sends only its key and
//! the identity the chat shows (rule, file and line), never the text the model reads.
//!
//! The views that draw it stay props only: the button reads two contexts, writes one signal and
//! does no I/O. Mounted without them (the gallery), it draws and does nothing.

use camerata_api_types::review_view::SiteRow;
use camerata_ui::review_io::ReviewProject;
use camerata_ui_core::triage::{finding_key, FindingView};
use dioxus::prelude::*;

use crate::chat::{words, FindingContext, RowChatMarks};

/// The button's label, title and accessible name.
pub(crate) const ASK_LABEL: &str = "Ask";
pub(crate) const ASK_TITLE: &str = "Ask about this finding: open the chat focused on this row";

/// What the button sends about its row: the site key, and the identity the chat shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct AskTarget {
    pub site_key: String,
    pub rule_id: String,
    pub severity: String,
    pub repo: String,
    pub path: String,
    pub line: usize,
}

impl AskTarget {
    /// A site row of the tree, the escalation queue or the site detail.
    pub(crate) fn of_site(row: &SiteRow) -> Self {
        Self {
            site_key: row.site_key.clone(),
            rule_id: row.rule_id.clone(),
            severity: row.severity.clone(),
            repo: row.repo.clone(),
            path: row.path.clone(),
            line: row.line,
        }
    }

    /// A row of the Flat view's tables or a card of the stacked view. The key is the one the
    /// server gave the row ([`finding_key`] falls back only for a report older than keys).
    pub(crate) fn of_finding(f: &FindingView) -> Self {
        Self {
            site_key: finding_key(f),
            rule_id: f.rule_id.clone(),
            severity: f.severity.clone(),
            repo: f.repo.clone(),
            path: f.path.clone(),
            line: f.line,
        }
    }

    /// The chat's focused finding for this row in `project_id`, the `serial`-th ask. The text the
    /// model reads is NOT here: the chat reads it from the server by the key.
    pub(crate) fn finding(&self, project_id: &str, serial: u64) -> FindingContext {
        FindingContext {
            rule_id: self.rule_id.clone(),
            severity: self.severity.clone(),
            path: self.path.clone(),
            line: self.line,
            repo: self.repo.clone(),
            project_id: project_id.to_string(),
            site_key: self.site_key.clone(),
            serial,
            ..FindingContext::default()
        }
    }
}

/// Ask about `target`: write the chat's ask signal, which opens the chat focused on the row. Each
/// ask carries a new serial, so asking about the same row again (after closing the chat) opens it
/// again. Does nothing without the signal or the project (a view mounted on its own).
pub(crate) fn ask_about(
    signal: Option<Signal<Option<FindingContext>>>,
    project: Option<&ReviewProject>,
    target: &AskTarget,
) {
    let (Some(mut signal), Some(project)) = (signal, project) else {
        return;
    };
    if project.0.trim().is_empty() || target.site_key.is_empty() {
        return;
    }
    let serial = signal.peek().as_ref().map_or(0, |f| f.serial) + 1;
    signal.set(Some(target.finding(&project.0, serial)));
}

/// The row action: a small button like the rows' other actions (`btn-edit-sm`). A click asks and
/// goes no further, so it never moves the row's cursor or ticks its checkbox.
#[component]
pub(crate) fn AskButton(target: AskTarget) -> Element {
    let signal = try_use_context::<Signal<Option<FindingContext>>>();
    let project = try_use_context::<ReviewProject>();
    let token = camerata_ui_core::tree::dom_token(&target.site_key);
    // A row that has a conversation says so quietly: a dot, and how much was asked on hover.
    let marks = try_use_context::<RowChatMarks>();
    let held = marks.zip(project.as_ref()).and_then(|(marks, project)| {
        let marks = marks.now.read();
        marks.of_row(&project.0, &target.site_key).map(words)
    });
    let class = match held {
        Some(_) => "btn-edit-sm btn-ask btn-ask-held",
        None => "btn-edit-sm btn-ask",
    };
    let title = match held {
        Some(asked) => format!("Go on with the chat about this finding: {asked}"),
        None => ASK_TITLE.to_string(),
    };
    rsx! {
        button {
            class,
            r#type: "button",
            title: "{title}",
            "aria-label": "{title}",
            "data-test": "ask-{token}",
            onclick: move |e| {
                e.stop_propagation();
                ask_about(signal, project.as_ref(), &target);
            },
            "{ASK_LABEL}"
        }
    }
}

#[cfg(test)]
pub(crate) mod chats_stub;
#[cfg(test)]
mod row_chat_meanwhile_tests;
#[cfg(test)]
mod row_chat_tests;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
