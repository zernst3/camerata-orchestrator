use super::*;

use camerata_ui_core::order_preset::{order_findings, order_rows, Grouping, OrderPreset};
use camerata_ui_core::pane_context::{ContextTarget, PaneContext};
use camerata_ui_core::stack::{is_stackable, rows_of_group, StackOrigin};
use camerata_ui_core::triage::focused_key;

// csv_field moved to camerata-ui-core::rules (shared by rules_csv there and findings_csv here).
pub(super) use camerata_ui_core::rules::csv_field;

// Scan-surface helpers (human_tokens, det_tool_label, default_finding_status)
// now live in the framework-agnostic core (RUST-HEADLESS-CORE-1); re-exported so the scan/cockpit
// call sites are unchanged. `default_finding_status` is re-exported via the triage block below
// (FindingView moved to core::triage), so it's not repeated here.
pub(super) use camerata_ui_core::scan::{det_tool_label, human_tokens};

// The onboarding-triage state machine + its data shapes now live in the framework-agnostic core
// (RUST-HEADLESS-CORE-1): FindingView, Disposition (+ its Default), TriageState, TechDebtBucket,
// finding_key, and the pure TriageModel + its TriageCounts tally. Re-exported so every existing
// scan/cockpit call site (and cockpit's `pub use scan::*`) is unchanged; the Dioxus layer keeps
// the signals, table effects, toasts, and rsx. (FindingView's `default_finding_status` serde
// provider lives with it in core::triage — re-exported from core::scan; not needed bare here.)
//
// `finding_state` is no longer re-exported: Pass 2 step 3 replaced this file's last caller (the
// hand-rolled disposition tally in `ScanResults`) with `TriageModel::counts`, and a re-export
// nothing imports is a warning, not an interface.
pub(super) use camerata_ui_core::triage::{
    finding_key, Disposition, FindingView, TechDebtBucket, TriageCounts, TriageModel, TriageState,
};

// Pass 2 step 1 (the pass-2 curator UI design notes): the five-kind taxonomy's
// surface routing, the Kind badge's wire tag, and the one-rule-one-surface invariant. All pure,
// all in core; this layer only renders them.
pub(super) use camerata_ui_core::triage::{
    findings_on_surface, kind_tag, rules_on_multiple_surfaces, surface_conflict_report,
    surface_counts, unspecified_kind_count, KindSurface, SURFACE_CONFLICT_MEANING,
};

// Pass 2, design §8: THE RULE HUB. `rule_hub` is the one join — everything this scan knows
// about one (repo, rule) — and `RuleHubView` is already the flat owned props shape, so the
// strip that renders it needs no second DTO. The conforming count comes through as two
// integers deliberately: the conforming sites are not in the data, only the counts.
pub(super) use camerata_ui_core::triage::RuleHubView;

// Pass 2 step 2: the MANUAL column sort over the curated default. `severity_sort_value` is the
// Severity column's cell value — the authored severity carrying its calibrated ladder position,
// because chorale sorts a column by exactly that value and chorale offers no sort-key hook. See
// the function's docs in core for why that is not a second calibration layer.
pub(super) use camerata_ui_core::triage::{severity_sort_value, severity_sort_values};

// Design §9.3: the CONFIDENCE column's cell value and its filter vocabulary, from the same
// closed set, so the two cannot drift. Structured fields only — `confidence_tag` is the
// replacement for a cell value that OR'd two flags with a regex over the model's English.
pub(super) use camerata_ui_core::triage::{confidence_tag, confidence_tags};

// Design §3/§9.2: the heading the ON-DEMAND reason prompt shows. It names the disposition AND
// the count, which the two always-visible textareas it replaces could not — a box beside a
// selection cannot say how many rows the button next to it will move.
pub(super) use camerata_ui_core::triage::bulk_reason_heading;

// Work order B.5/B.7: decision memory (what the draft already decided about a shape) and the
// progress strip's words. Both are pure and live in core; this layer draws them.
use camerata_ui_core::decision_memory::{
    prefill_reason, prior_decisions, shared_prefill, PriorDecision,
};

use camerata_ui_core::progress::{progress_text, FP_MEANING};

// Pass 2 step 2: the DEVIATION GROUP HEADER. `rule_group_label` is the header line the stacked
// view and the viewer name a group by (rule id, plus the structured sentence when the row is a
// deviation); `deviation_groups` is the same partition lifted out for the rule-level bulk
// actions on the Queue's rule headers. Both are pure and structured-fields-only — there is no prose
// path in either, and there must never be one.
pub(super) use camerata_ui_core::triage::{deviation_groups, rule_group_label, DeviationGroup};

pub(super) use camerata_ui_core::triage::{finding_location_label, repo_counts_line};

// Who made a finding: a deterministic check, a preview linter or the model.
use camerata_ui_core::viewer_find::Authority;

// Pass 2 step 4 (THE DOCKED DETAIL PANE, design §2 + the owner's Q5 ruling in §13). All pure
// and all in core: the row cursor that arrow keys drive, the SCOPED key handler (the whole of
// Q5's "only fire while the detail pane holds focus" clause lives in `pane_command`), and the
// five-second undo. This layer owns the focus signal, the keydown wiring and the rsx; it owns
// none of the rules.
use camerata_ui_core::palette::{
    entries as palette_entries, palette_gate, stale_note, PaletteAction, PaletteContext,
    PaletteEntry,
};

pub(super) use camerata_ui_core::triage::{
    deviation_headline, next_pane_focus, pane_command, pane_keys_armed, site_count, state_hotkey,
    KeyMods, MergedSiteView, PaneCommand, PaneFocus, RowCursor, UndoEntry, UndoOutcome,
};

// Pass 2, THE GATED CONVENTION COMMIT (design §3, Q3 + Q4 in §12/§13). Every rule about what
// is adoptable, what is adopted, what was actually OPENED and whether the gate is shut lives
// in `camerata_ui_core::adopt`, unit-tested with no VirtualDom. This layer owns the pixels,
// the two HTTP calls and the focus handling; it owns none of the decisions.
pub(super) use camerata_ui_core::adopt::{
    adoptable_conventions, adoption_key, commit_gate, merge_adoptions, saved_elsewhere,
    split_rules, AdoptableConvention, AdoptedRule, AdoptionModel, CommitPlan, ProjectRulesetView,
    SavedElsewhere, SplitRule,
};

mod audit_calls;
mod audit_jobs;
mod banners_panels;
mod cost_panel;
mod decision_desk;
mod detected_stacks;
mod exports;
mod findings_table;
mod inspection_run;
mod key_value_check;
mod onboard;
/// One figure for one run on every screen, in the pre-flight, the saved offer and the CLI.
#[cfg(test)]
mod one_figure_tests;
mod package_place;
mod preflight_panel;
mod propose;
mod queue_reread;
mod queue_table;
mod reinstall_button;
pub(crate) mod repo_address;
mod repo_health;
pub(crate) mod repo_picker;
mod rescan;
mod review_session;
mod rule_draft;
mod rule_options;
mod run_choices;
mod run_figures_panel;
mod run_session;
mod running_export;
mod running_inspection;
mod scan_results;
mod start_panel;
mod this_run;
mod view_buttons;
mod wire;
pub use audit_calls::*;
pub(crate) use audit_jobs::*;
pub use banners_panels::*;
pub use cost_panel::*;
pub(in crate::cockpit) use decision_desk::*;
pub(crate) use detected_stacks::*;
pub use exports::*;
pub use findings_table::*;
pub(crate) use inspection_run::*;
#[cfg(test)]
pub(in crate::cockpit) use onboard::MARK_SCHEDULE_HEALTH;
pub use onboard::*;
pub(crate) use preflight_panel::*;
pub use queue_table::*;
pub(crate) use reinstall_button::*;
pub use repo_health::*;
pub use rescan::*;
pub(crate) use review_session::*;
use rule_draft::*;
pub(crate) use rule_options::*;
pub(crate) use run_choices::*;
pub(crate) use run_figures_panel::*;
pub(crate) use run_session::*;
pub(in crate::cockpit) use running_export::Exports;
use running_export::{export_and_tell, ExportProgressNote, ExportState};
pub(in crate::cockpit) use running_inspection::*;
pub use scan_results::*;
pub(super) use start_panel::*;
pub(in crate::cockpit) use this_run::*;
pub(super) use wire::*;

/// The export dialog has no triage log box (the log left the client package) and offers it in an
/// operator files block instead.
#[cfg(test)]
mod export_dialog_triage_log_box;

#[cfg(test)]
mod export_panel_inspection_tests;
/// Held rows live in the triage table; the export panel keeps one line (work order E).
#[cfg(test)]
mod held_rows_tests;
#[cfg(test)]
mod reinstall_button_tests;
/// A running export says how far it is, and leaving the screen does not end it (#1715).
#[cfg(test)]
mod running_export_tests;

/// The Queue and the decision store agree: a decision made in Review reaches the Queue, so a group
/// action there never writes over it, and one the store did not take is said and sent again.
#[cfg(test)]
mod decision_store_agreement_tests;

/// Leaving the Inspection screen and coming back keeps the repositories that were picked.
#[cfg(test)]
mod picked_repos_tests;

/// #1007: the Queue table's bulk decisions say how many rows replaced an earlier decision.
#[cfg(test)]
mod replaced_note_tests;

/// A decision made while the results screen is still reading is never lost.
#[cfg(test)]
mod decision_load_tests;

/// The inspection setup's client-name field follows the project it is shown for. The field keeps
/// its own text while it is on screen, so without a key a switch from one project to another
/// reuses the first project's text and the next save posts it under the second project's id.
#[cfg(test)]
mod client_name_setup_follows_the_project;

/// The finding-detail modal's code context and recommended fix follow the finding they are given
/// (a lone `key:` on a plain child does not remount it).
#[cfg(test)]
mod finding_detail_follows_the_finding;

#[cfg(test)]
mod propose_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod settings_overlay_tests;

#[cfg(test)]
mod render_tests;

// ─────────────────────────────────────────────────────────────────────────────
// req_pass2_11 — THE DOCKED DETAIL PANE, rendered (design §2; Q5 ruling §13)
// ─────────────────────────────────────────────────────────────────────────────
//
// SSR cannot press a key, so the pane is a props-only component whose rendered output
// MANIFESTS the two things a keypress test could otherwise only assert about a helper: which
// row it is describing, and whether the keys are armed. The armed indicator is driven by
// `pane_keys_armed`, which is DEFINED as `pane_command(focus, "c", …).is_some()` — so a pane
// that renders "armed" while the handler would refuse is not reachable.
#[cfg(test)]
mod pane_render_tests;

#[cfg(test)]
mod convention_click_tests;
#[cfg(test)]
mod deep_report_refusal_tests;
#[cfg(test)]
mod delivery_triage_click_tests;
#[cfg(test)]
mod key_value_check_click_tests;
#[cfg(test)]
mod repo_address_tests;
#[cfg(test)]
mod repo_picker_tests;
#[cfg(test)]
mod rule_hub_tests;
// #816: a start refused on a short rule library, its Show and the Rules screen it opens.
#[cfg(test)]
mod rule_library_refusal_click_tests;
// #885: a rule index refusal shows its own fix and no backend and models hint.
#[cfg(test)]
mod rule_index_refusal_banner_tests;

// ─────────────────────────────────────────────────────────────────────────────
// req_pass2_14 — THE GATED CONVENTION COMMIT, rendered (design §3; Q3 + Q4)
// ─────────────────────────────────────────────────────────────────────────────
//
// SSR cannot type into an input or press a button, so everything here is a props-only
// component rendered in a state and read back out of the HTML — the same discipline the detail
// pane, the process gate and the group header were built on.
//
// What the pure half already proves, in `camerata_ui_core::adopt`'s own suite: that the gate
// refuses twelve near-misses, that the unopened count follows the open gesture one at a time,
// that a deviating convention is adoptable, and that the ruleset round trip preserves every
// field. What THIS module adds is the half that only a render can show: that the component
// actually consults those functions rather than describing them.
#[cfg(test)]
mod convention_commit_tests;
#[cfg(test)]
mod switched_off_parts_tests;

#[cfg(test)]
mod rule_draft_tests;

// ─────────────────────────────────────────────────────────────────────────────
// Work order B.4 — THE ORDER PRESETS, mounted
// ─────────────────────────────────────────────────────────────────────────────
//
// The ordering itself is unit-tested in `camerata_ui_core::order_preset`. These mount the real
// `FindingsTable` and check the three things only a mounted table can show: each preset cuts the
// rows and the groups the way it says, switching preset on a live table keeps the cursor on the
// same finding, and the choice is part of the draft.
#[cfg(test)]
mod order_preset_tests;

/// B.4 check 1, the reload half: a saved draft that names a preset brings the Queue back cut
/// that way, and the next save carries it. Mounts the real results view against a fake BFF.
#[cfg(test)]
mod order_preset_reload_tests;

// ─────────────────────────────────────────────────────────────────────────────
// Work order B.4 follow-ups: wording, focus, scroll, a decided row, an unknown draft value
// ─────────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod order_preset_followup_tests;

/// "Run what remains" after a scan run from the screen: every scan is a saved job, the saved id
/// enables the button and a click fetches the plan.
#[cfg(test)]
mod resume_button_tests;

/// A failed part offers the diagnostic bundle: the click asks the server to make it and the
/// banner shows where it was saved and its preview, or the server's reason.
#[cfg(test)]
mod diagnostic_bundle_button_tests;

/// The pre-start check: a file over the read limit is a warning and leaves Start on; a pattern
/// that matches nothing holds Start until it is fixed or removed.
#[cfg(test)]
mod over_limit_start_tests;

/// The Start panel acts on the shared ticks with no rules table on the page (#1591).
#[cfg(test)]
mod start_panel_tests;
// #1591: Start and Add rules send what the table shows while the saved draft is still being read.
#[cfg(test)]
mod start_while_loading_tests;

/// The Inspection screen tells the truth (work order C): per finder, the "This run" block, the
/// estimate, the Inspect button and the help behind "?".
#[cfg(test)]
mod inspection_screen_tests;

/// The line of numbers above the rules before anything was inspected.
#[cfg(test)]
mod numbers_line_tests;

/// The pre-flight before Start (#564): Inspect shows the plan, Start in the panel sends it, and
/// Start stays off when the server says it would refuse.
#[cfg(test)]
mod preflight_start_tests;

/// Loading the saved draft never turns an unreadable part into "nothing saved".
#[cfg(test)]
mod draft_load_tests;

/// The offer to Run what remains shows with the restored draft open (#1188).
#[cfg(test)]
mod restored_draft_offer_tests;

/// A draft save the server refuses is said on screen with its reason (#1579).
#[cfg(test)]
pub(crate) mod draft_save_error_tests;

/// The AI app chip and its "Found in" line (#370, #723), mounted over the real stack detection
/// of a temp repo.
#[cfg(test)]
mod ai_app_stack_tests;

/// The scan results panel names the repository on each coverage note (#894).
#[cfg(test)]
mod coverage_note_repo_tests;

/// The coverage list groups a note repeated across repos into one line (#1583).
mod coverage_groups;

/// The coverage list and the not-read files sit in collapsible, scrolling, aligned containers.
#[cfg(test)]
mod coverage_layout_tests;

#[cfg(test)]
mod job_of_project_tests;
#[cfg(test)]
#[path = "scan/review_session_tests.rs"]
mod review_session_tests;
#[cfg(test)]
#[path = "scan/run_chip_tests.rs"]
mod run_chip_tests;
#[cfg(test)]
#[path = "scan/run_session_tests.rs"]
mod run_session_tests;
