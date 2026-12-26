//! The sentences a run saved before PR 1123 (#1107, #1129, #1133) carries, in today's words.
//!
//! An inspection keeps the text its producers wrote when it ran: a rule's skip reason, a
//! not-assessed row's reason, a detector's message, a coverage note. Exporting an earlier
//! inspection is a bar step (A10), so the export reads that saved text through [`todays_words`]
//! and a client never reads the old "scan" wording. The saved data is never rewritten: this is
//! the export's reading of it, the same way the ledger's readers take a saved run's words and
//! today's alike (`scan_ledger::is_advisory_note`, `scan_ledger::is_out_of_scope_skip`).
//!
//! Each pair is a saved sentence or phrase, word for word from the producers before this
//! change, and the words today's producer writes in its place. A whole sentence comes before
//! a phrase inside it; a longer phrase comes before a shorter one it holds.

use std::borrow::Cow;

use crate::scan_ledger::{
    ADVISORY_PARTIAL_NOTE, ADVISORY_PARTIAL_NOTE_BEFORE_1129, ADVISORY_UNAVAILABLE_NOTE,
    ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129, DETERMINISTIC_DESELECTED_REASON,
};

/// The saved words and today's, in the order [`todays_words`] applies them.
pub(crate) const BEFORE_THIS_BUILD: [(&str, &str); 20] = [
    // The clone judgment's two ledger notes.
    (
        ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129,
        ADVISORY_UNAVAILABLE_NOTE,
    ),
    (ADVISORY_PARTIAL_NOTE_BEFORE_1129, ADVISORY_PARTIAL_NOTE),
    // The router's notes for a rule routed to no file.
    ("this scan's file set", "this inspection's file set"),
    // The Supabase RLS checker's platform-managed table message.
    (
        "This scan cannot confirm the live RLS state",
        "This inspection cannot confirm the live RLS state",
    ),
    // The convention rows.
    (
        "This scan did not record where.",
        "This inspection did not record where.",
    ),
    ("observed this scan", "observed in this inspection"),
    // The reasons a rule did not run.
    (
        "deterministic scan deselected for this run",
        DETERMINISTIC_DESELECTED_REASON,
    ),
    ("deterministic-only scan", "deterministic-only inspection"),
    (
        "did not fully run this scan",
        "did not fully run in this inspection",
    ),
    ("did not run this scan", "did not run in this inspection"),
    (
        "were not assessed this scan",
        "were not assessed in this inspection",
    ),
    (
        "could not be evaluated this scan",
        "could not be evaluated in this inspection",
    ),
    (
        " this scan (no selected rule routed",
        " in this inspection (no selected rule routed",
    ),
    ("assessed per scan", "assessed per inspection"),
    // The clone judgment's rows, the runtime and dependency notes, the preview tools' rows.
    ("during this scan", "during this inspection"),
    ("in this scan", "in this inspection"),
    (
        "so the scan read the first",
        "so the inspection read the first",
    ),
    ("at scan time", "at the time of the inspection"),
    (
        "no scan-time preview tool available this run",
        "no preview tool available in this inspection",
    ),
    ("any scanned repo", "any inspected repo"),
];

/// `text` with every saved sentence of [`BEFORE_THIS_BUILD`] in today's words. Borrows `text`
/// unchanged when it holds none, the common case.
pub(crate) fn todays_words(text: &str) -> Cow<'_, str> {
    if !text.contains("scan") {
        return Cow::Borrowed(text);
    }
    let mut out = Cow::Borrowed(text);
    for (before, today) in BEFORE_THIS_BUILD {
        if out.contains(before) {
            out = Cow::Owned(out.replace(before, today));
        }
    }
    out
}

/// [`todays_words`] over an owned `text`, in place.
pub(crate) fn put_in_todays_words(text: &mut String) {
    if let Cow::Owned(today) = todays_words(text) {
        *text = today;
    }
}

/// A saved report's engine-written text in today's words: each finding's detail (and a
/// not-assessed row's reason), the coverage notes, the run's messages and the ledger's reasons and
/// notes. Called on the copy an export reads ([`crate::onboard::SealedReport::in_todays_words`]
/// and `report_export::sanitize_report_findings`), never on the stored run.
pub(crate) fn put_report_in_todays_words(report: &mut crate::onboard::ScanReport) {
    for f in report.findings.iter_mut() {
        put_finding_in_todays_words(f);
    }
    for note in report.coverage_notes.iter_mut() {
        put_in_todays_words(&mut note.message);
    }
    for text in [&mut report.message, &mut report.ai_blocked_reason]
        .into_iter()
        .flatten()
    {
        put_in_todays_words(text);
    }
    report.ledger.put_saved_texts_in_todays_words();
}

/// A saved finding's engine-written text in today's words: its detail and, for a not-assessed
/// row, the reason it carries twice (its `reason_detail` and its `snippet`, which the row's
/// producer cut from that reason). A not-assessed row's snippet is the engine's words, never the
/// client's code; it is also an input to the row's site key, so the key is fixed first and the
/// row keeps its identity and its decisions.
fn put_finding_in_todays_words(f: &mut crate::onboard::Finding) {
    crate::ai_audit::agent_finder::unsettled::in_todays_words(f);
    put_in_todays_words(&mut f.detail);
    if let Some(camerata_api_types::audit::FindingKind::NotAssessed(kind)) = f.kind.as_mut() {
        put_in_todays_words(&mut kind.reason_detail);
        if let Cow::Owned(today) = todays_words(&f.snippet) {
            if f.site_key.is_empty() {
                f.site_key = crate::report_export::finding_key(f);
            }
            f.snippet = today;
        }
    }
}

#[cfg(test)]
#[path = "saved_words_tests.rs"]
mod tests;
