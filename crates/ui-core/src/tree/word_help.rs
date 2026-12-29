//! What the triage table says when a person points at a word: the word's sentence first, then what
//! the reviewer said about this row.
//!
//! The sentences are the one list of [`camerata_api_types::triage_words`]; this file only puts
//! them together for a cell, a chip or a flag.

use camerata_api_types::review::{DisagreementField, EscalationReason};
use camerata_api_types::review_view::{Marker, SiteRow};
use camerata_api_types::triage_words::{
    self as words, flag_hover, hold_sentence, kind_word, marker_sentence, outlier_sentence,
    stage1_words, stage2_word, ColumnWord, Stage1Answer, STAGE2_EMPTY, STAGE2_OTHER_SEVERITY,
};

use super::{escalation_rank_of, stage1_cell, stage2_cell};

/// The heads of the one table that explain themselves, each with its hover text. The table has no
/// Confidence column, so that word is not here.
pub fn head_hovers() -> Vec<(&'static str, &'static str)> {
    [ColumnWord::Kind, ColumnWord::Stage1, ColumnWord::Stage2]
        .map(|c| (c.label(), c.sentence()))
        .to_vec()
}

/// The hover of a Stage 1 cell: what the answer and the effort mean, then the cell in full words
/// with the first AI reviewer's own reason (`? low effort: the caller is not in view`).
pub fn stage1_hover(row: &SiteRow) -> String {
    let mut lines: Vec<String> = stage1_words(row)
        .iter()
        .map(|w| w.sentence.to_string())
        .collect();
    if Stage1Answer::of(&row.stage1.real) != Stage1Answer::Unread {
        let has_effort = row.stage1.effort.as_deref().is_some_and(|e| !e.is_empty());
        let cell = if has_effort {
            format!("{} effort", stage1_cell(row))
        } else {
            stage1_cell(row)
        };
        lines.push(with_reason(&cell, &row.stage1.reason));
    }
    lines.join("\n")
}

/// The hover of a Stage 2 cell: what the phrase means, then the phrase with the second AI
/// reviewer's own reason for it. An empty cell says what empty means.
pub fn stage2_hover(row: &SiteRow) -> String {
    let Some(word) = stage2_word(row) else {
        return empty_stage2_hover(row);
    };
    // The reason of the phrase the cell shows: an outlier's own, when the row is no candidate.
    let why = row.stage2.as_ref().map_or("", |s| {
        if words::escalation_of(row).is_some() {
            s.why.as_str()
        } else {
            s.outlier_why.as_str()
        }
    });
    format!("{}\n{}", word.sentence, with_reason(&stage2_cell(row), why))
}

/// The hover of an empty Stage 2 cell: what is known about the row although the cell is empty,
/// else what an empty cell means.
fn empty_stage2_hover(row: &SiteRow) -> String {
    let mut known: Vec<&str> = Vec::new();
    // The engine marks outliers too, and those have no reason in this column.
    if row.markers.contains(&Marker::Outlier) {
        known.push(marker_sentence(Marker::Outlier));
    }
    // One step off in the severity puts the row on no list; the detail says it (`severity_note`).
    let another_severity = row.stage2.as_ref().is_some_and(|s| {
        s.disagreements
            .iter()
            .any(|d| d.field == DisagreementField::Severity)
    });
    if another_severity {
        known.push(STAGE2_OTHER_SEVERITY);
    }
    if known.is_empty() {
        known.push(STAGE2_EMPTY);
    }
    known.join("\n")
}

/// The hover of a Kind chip: its label, which a narrow column cuts, and its sentence.
pub fn kind_hover(tag: &str) -> String {
    let (label, sentence) = kind_word(tag);
    format!("{label}: {sentence}")
}

/// The hover of a group's flags, each as its sentence and then the flag itself.
pub fn flags_hover(flags: &[String]) -> String {
    flags
        .iter()
        .map(|f| flag_hover(f))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The hover of the lock: why the row stops the export and what this hold asks for.
pub(super) fn held_tip(row: &SiteRow) -> String {
    match row.held {
        Some(h) => format!(
            "{}\nHeld for: {}. {}",
            marker_sentence(Marker::Held),
            h.phrase(),
            hold_sentence(h)
        ),
        None => marker_sentence(Marker::Held).to_string(),
    }
}

/// The hover of an ESC chip: what the chip asks, then the reason with its own sentence and rank.
pub(super) fn escalation_tip(row: &SiteRow, over: bool) -> String {
    let marker = if over {
        Marker::OverBudget
    } else {
        Marker::Escalated
    };
    let mut tip = marker_sentence(marker).to_string();
    if let Some(reason) = words::escalation_of(row) {
        tip.push_str(&format!(
            "\n{}: {}",
            words::capitalised(EscalationReason::phrase(reason)),
            words::escalation_sentence(reason)
        ));
    }
    if let Some(rank) = escalation_rank_of(row) {
        tip.push_str(&format!("\nIt is number {rank} on that list."));
    }
    tip
}

/// The hover of an outlier chip: what its reason means (what any outlier is, when it has none),
/// then the reviewer's own words.
pub(super) fn outlier_tip(row: &SiteRow) -> String {
    let stage2 = row.stage2.as_ref();
    let mut tip = stage2
        .and_then(|s| s.outlier_reason)
        .map(|r| format!("{}\n", outlier_sentence(r)))
        .unwrap_or_default();
    tip.push_str(marker_sentence(Marker::Outlier));
    if let Some(why) = stage2
        .map(|s| s.outlier_why.trim())
        .filter(|w| !w.is_empty())
    {
        tip.push_str(&format!("\n{why}"));
    }
    tip
}

fn with_reason(cell: &str, reason: &str) -> String {
    match reason.trim() {
        "" => cell.to_string(),
        reason => format!("{cell}: {reason}"),
    }
}

#[cfg(test)]
mod tests;
