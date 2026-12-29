//! The in-app code viewer (`WORK_ORDER_REVIEW_SPEED.md` section A, build step 2).
//!
//! A full-window overlay over the Queue that shows the file a finding lives in, as it was at
//! the inspected commit, and lets the curator decide the finding without leaving the code.
//!
//! Two components, split the way the detail pane is split:
//!
//! * [`CodeViewer`] is props-only. It chooses words and pixels and nothing else, so SSR tests can
//!   render every state (loading, code, each refusal, the banners, the gutter, the band).
//! * [`CodeViewerHost`] owns the signals and the I/O: the fetch, the cache, the scroll, the
//!   prompts. It makes no judgment. Every decision (which key means what, which finding is
//!   next, where the cursor goes after a disposition) is a pure function in
//!   `camerata_ui_core::viewer`, unit-tested without a browser.
//!
//! ## One cursor
//!
//! The viewer never has a "current finding" of its own. [`CodeViewerHost`] is handed the
//! finding the Queue's `RowCursor` is on, and every navigation writes to that cursor. The host
//! is keyed by the finding's key AND rendered as a list of one (Dioxus honours `key` only among
//! the children of a list), so a new finding is a fresh host: scroll, prompts and the fetch all
//! start clean, and a cached file paints on the first frame.
//!
//! ## One disposition path
//!
//! A disposition key in the viewer calls the SAME `apply_disposition` callback the pane's keys
//! and buttons call. The viewer adds only what is its own: the reason prompt (kept apart from the
//! pane's, which would steal focus) and the "advance within this file" rule.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use camerata_ui_core::decide_now::{MayDecide, NEXT_FINDING_JUST_CAME};
use camerata_ui_core::decision_memory::{prefill_reason, prior_decisions};
use camerata_ui_core::kept_text::{HalfTyped, TextOf};
use camerata_ui_core::triage::{
    finding_key, finding_state, Disposition, FindingView, KeyMods, RowCursor, TriageState,
    UndoEntry,
};
use camerata_ui_core::viewer::{
    advance_after_disposition, allowed_in_reference_view, back_step, block_for, block_from_context,
    clears_search, close_target, cut_line, file_findings, finding_position, finish_disposition,
    gutter_marks, hub_close_focus, line_at_scroll, line_label, more_chars_label, page_request,
    parse_goto_line, prefetch_target, push_history, scroll_top_for_line, scrolled, severity_class,
    spacers, step_file_in_group, step_in_file, viewer_code_keys_armed, viewer_command,
    viewer_focus, viewer_keys_armed, virtual_range, BackStep, BannerKind, BlockView, CloseTarget,
    FileKey, FileStep, FocusReturn, GutterMark, HistoryEntry, OpenSurfaces, SessionCopy,
    SourceFileView, SourceOutcome, ViewerCache, ViewerCommand, ViewerFocus, CODE_LINE_H_PX,
    KEY_ROWS, MAX_LINE_CHARS, OVERSCAN_LINES, SCROLL_QUANTUM_LINES, SHA_CONFLICT_NOTE,
};
use camerata_ui_core::viewer_find::{
    cycle_match, first_match_from, location_plan, mark_matches, move_selection, permalink,
    popover_view, search_key, search_status, search_view, segments_text, symbol_prefill, Authority,
    LocationPlan, Mark, PopoverView, RefHit, RefsOutcome, SearchKey, SymbolRefsView,
};
use chorale_core::GroupKey;
use chorale_dioxus::UseTableHandle;
use dioxus::prelude::*;

use super::decide_guard::{is_held_to_decide, use_decide_guard, DecideGuard};
use super::kept_texts::Closed;
use super::scan::{kind_chip_parts, undo_banner_of, RuleHubRequest};

/// The DOM id of the viewer's focusable root. The keydown handler lives here.
pub(super) const VIEWER_ID: &str = "camerata-code-viewer";
/// The marks of the reason prompt over the code: its field and its button.
pub(super) const PROMPT_REASON: &str = "camerata-viewer-reason";
pub(super) const PROMPT_COMMIT: &str = "camerata-viewer-commit";
/// The DOM id of the viewer's Undo button (the pane has its own Undo beside it).
pub(super) const VIEWER_UNDO_ID: &str = "camerata-viewer-undo";
/// The DOM id of the scroll container.
pub(super) const SCROLL_ID: &str = "camerata-code-scroll";

/// What the viewer assumes of its viewport until the DOM says otherwise.
const DEFAULT_VIEWPORT_PX: f64 = 900.0;

/// A finding key made safe for an HTML attribute (the key joins its parts with NUL).
pub(super) fn dom_key(key: &str) -> String {
    key.replace('\0', "|")
}

/// Ask another surface to open the viewer on a finding, by key. Provided as context by the
/// results view; the Queue consumes it. The finding modal's "Open in viewer" button writes it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ViewerRequest(pub Signal<Option<String>>);

// ── The request ──────────────────────────────────────────────────────────────────────────

/// `GET /api/onboard/source-file`. `None` when the server cannot be reached or does not answer
/// with JSON. A refusal is an ANSWER (a status and a reason), not a `None`; the 400 for a path
/// outside the repo carries one too, so the body is read whatever the HTTP status.
pub(super) async fn fetch_source_file(
    repo: &str,
    path: &str,
    sha: Option<&str>,
    around: Option<usize>,
    project: Option<&str>,
) -> Option<SourceFileView> {
    let mut params = vec![("repo", repo.to_string()), ("path", path.to_string())];
    if let Some(sha) = sha.filter(|s| !s.is_empty()) {
        params.push(("sha", sha.to_string()));
    }
    if let Some(line) = around {
        params.push(("around", line.to_string()));
    }
    if let Some(project) = project.filter(|p| !p.is_empty()) {
        params.push(("project", project.to_string()));
    }
    let resp = reqwest::Client::new()
        .get(format!("{}/api/onboard/source-file", crate::bff_base()))
        .query(&params)
        .send()
        .await
        .ok()?;
    let value: serde_json::Value = resp.json().await.ok()?;
    let mut view: SourceFileView = serde_json::from_value(value).ok()?;
    // The server's `block` is for the line it was asked about; remember which that was.
    view.requested_around = around;
    Some(view)
}

/// The enclosing block of one line, from the small `finding-context` endpoint. Used when the file
/// came from the cache (fetched for another finding's line), so the band marks THIS finding's code
/// without refetching the whole file.
pub(super) async fn fetch_block(
    repo: &str,
    path: &str,
    line: usize,
    sha: Option<&str>,
    project: Option<&str>,
) -> Option<BlockView> {
    let mut params = vec![
        ("repo", repo.to_string()),
        ("path", path.to_string()),
        ("line", line.to_string()),
    ];
    if let Some(sha) = sha.filter(|s| !s.is_empty()) {
        params.push(("sha", sha.to_string()));
    }
    if let Some(project) = project.filter(|p| !p.is_empty()) {
        params.push(("project", project.to_string()));
    }
    let resp = reqwest::Client::new()
        .get(format!("{}/api/onboard/finding-context", crate::bff_base()))
        .query(&params)
        .send()
        .await
        .ok()?;
    let v: serde_json::Value = resp.json().await.ok()?;
    if v.get("status").and_then(|s| s.as_str()) != Some("ok") {
        return None;
    }
    block_from_context(
        usize::try_from(v.get("start_line")?.as_u64()?).ok()?,
        v.get("lines")?.as_array()?.len(),
        v.get("kind").and_then(|k| k.as_str()).unwrap_or(""),
    )
}

/// `GET /api/onboard/symbol-refs`. `None` when the server cannot be reached or does not answer
/// with JSON. A refusal (a deleted source, an unknown repo, an invalid symbol) is an ANSWER with
/// a status and a reason where the server sends one, so the list can say why it is empty.
pub(super) async fn fetch_symbol_refs(
    repo: &str,
    symbol: &str,
    sha: Option<&str>,
    project: Option<&str>,
) -> Option<SymbolRefsView> {
    let mut params = vec![("repo", repo.to_string()), ("symbol", symbol.to_string())];
    if let Some(sha) = sha.filter(|s| !s.is_empty()) {
        params.push(("sha", sha.to_string()));
    }
    if let Some(project) = project.filter(|p| !p.is_empty()) {
        params.push(("project", project.to_string()));
    }
    let resp = reqwest::Client::new()
        .get(format!("{}/api/onboard/symbol-refs", crate::bff_base()))
        .query(&params)
        .send()
        .await
        .ok()?;
    let status = resp.status();
    let value: serde_json::Value = resp.json().await.ok()?;
    let mut view: SymbolRefsView = serde_json::from_value(value.clone()).ok()?;
    if view.status.is_empty() {
        // A 400 refusal carries `{ok:false, code, message}`, not a status.
        view.status = "invalid".to_string();
        view.reason = value
            .get("message")
            .and_then(|m| m.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("The search was refused ({status})"));
    }
    if view.symbol.is_empty() {
        view.symbol = symbol.to_string();
    }
    Some(view)
}

#[cfg(test)]
use camerata_ui::platform::bridge_copy_script;

/// Copy `text`, through the clipboard bridge's own channel when it is installed and else the
/// page-script fallback every other "Copy" in the app uses (both are the platform's); `true` when
/// something took it.
async fn copy_text(text: &str) -> bool {
    camerata_ui::platform::current().copy_text(text).await
}

mod code_viewer;
mod host;
mod props;
mod render_code;

pub(in crate::cockpit) use code_viewer::*;
pub(in crate::cockpit) use host::*;
pub(in crate::cockpit) use props::*;
pub(in crate::cockpit) use render_code::*;

#[cfg(test)]
#[path = "viewer/tests/host_tests.rs"]
mod host_tests;

#[cfg(test)]
#[path = "viewer/tests/navigation_tests.rs"]
mod navigation_tests;

#[cfg(test)]
#[path = "viewer/tests/network_tests.rs"]
mod network_tests;

#[cfg(test)]
#[path = "viewer/tests/render_tests.rs"]
mod render_tests;

#[cfg(test)]
#[path = "viewer/tests/wiring_tests.rs"]
mod wiring_tests;
