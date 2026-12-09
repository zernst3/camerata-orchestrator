//! `camerata schedule`: scheduled inspections (epic #271).
//!
//! `camerata schedule history <project>` prints one project's schedule history (#493): one row
//! per slot, newest first, with its trigger, when it was claimed, its outcome (the slot's latest
//! line), the reason sentence and the date it was released. "Claimed at" is UTC and says so;
//! "Released on" is the owner's local date, the date the flow's banner reads. It reads
//! `<data_dir>/camerata/schedule-history/<project>.jsonl` (`CAMERATA_DATA_DIR` moves it) and
//! changes nothing. It makes no model call and needs no network. The history is for the operator
//! only; nothing here goes into a client file.
//!
//! A line cut off part way (a write that never finished, wherever it sits) or a line that
//! cannot be read is skipped and named on stderr; the rows that read are still printed.
//!
//! `set`, `show`, `pause` and `resume` (#491) are in [`record`]. #499 and #505 add their
//! subcommands beside these.

pub mod record;

use std::path::Path;

use camerata_server::schedule_history::{ReadHistory, ScheduleHistoryStore};
use chrono::TimeZone;

/// What the command prints: the table to stdout, the notes to stderr.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rendered {
    pub stdout: String,
    pub stderr: String,
}

/// The empty state: no line for the project.
pub const NO_SLOT_YET: &str = "No slot has come due yet.";

/// The column headings, in order.
pub const COLUMNS: [&str; 6] = [
    "Slot",
    "Trigger",
    "Claimed at",
    "Outcome",
    "Reason",
    "Released on",
];

/// Render `read`, the history of `project` read from `file`, with "Released on" as a date in
/// `zone` (the command passes `chrono::Local`). Pure, so the table is tested without a file or
/// the machine's time zone.
pub fn render_history<Tz: TimeZone>(
    project: &str,
    file: &Path,
    read: &ReadHistory,
    zone: &Tz,
) -> Rendered {
    let mut out = Rendered::default();
    let rows = read.rows();
    if rows.is_empty() {
        out.stdout = format!("Schedule history for {project}: {NO_SLOT_YET}\n");
    } else {
        out.stdout = format!("Schedule history for {project}, newest first:\n");
        let mut table: Vec<[String; 6]> = vec![COLUMNS.map(str::to_string)];
        for row in &rows {
            table.push([
                row.slot.to_string(),
                row.trigger.label().to_string(),
                row.claimed_at.map_or_else(
                    || "-".to_string(),
                    |at| at.instant().format("%Y-%m-%d %H:%M UTC").to_string(),
                ),
                row.latest.label().to_string(),
                row.reason.clone(),
                row.released_at.map_or_else(
                    || "-".to_string(),
                    |at| at.date_in(zone).format("%Y-%m-%d").to_string(),
                ),
            ]);
        }
        let mut widths = [0usize; 6];
        for cells in &table {
            for (width, cell) in widths.iter_mut().zip(cells) {
                *width = (*width).max(cell.chars().count());
            }
        }
        for cells in &table {
            let mut text = String::new();
            for (i, cell) in cells.iter().enumerate() {
                if i + 1 == cells.len() {
                    text.push_str(cell);
                } else {
                    let pad = widths[i] - cell.chars().count();
                    text.push_str(cell);
                    text.push_str(&" ".repeat(pad + 2));
                }
            }
            out.stdout.push_str(text.trim_end());
            out.stdout.push('\n');
        }
    }
    let file = file.display();
    for bad in &read.unreadable {
        out.stderr.push_str(&format!(
            "Note: line {} of {file} could not be read and was skipped: {}\n",
            bad.line_number, bad.error
        ));
    }
    for torn in &read.torn {
        out.stderr.push_str(&format!(
            "Note: line {} of {file} was cut off part way by a write that never finished and \
             was skipped. Every other line is shown.\n",
            torn.line_number
        ));
    }
    for row in &rows {
        if let Some(refused) = &row.refused {
            out.stderr.push_str(&format!(
                "Note: slot {} has a line out of order: {refused} Its outcome is still its latest \
                 line.\n",
                row.slot
            ));
        }
    }
    out
}

/// `camerata schedule history <project>`.
pub async fn run_history(project: &str) -> anyhow::Result<Rendered> {
    let store = ScheduleHistoryStore::in_data_dir()?;
    let read = store.read(project).await?;
    Ok(render_history(
        project,
        &store.file_for(project),
        &read,
        &chrono::Local,
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use camerata_server::schedule_history::{
        parse_history, Event, HistoryLine, HistoryTime, MonthSlot, Outcome, Slot, Trigger,
    };
    use chrono::{TimeZone, Utc};

    use super::*;

    fn line(slot: &str, event: Event, day: u32, reason: &str) -> String {
        serde_json::to_string(&HistoryLine {
            slot: Slot::Month(MonthSlot::parse(slot).unwrap()),
            trigger: Trigger::Monthly,
            at: HistoryTime::new(Utc.with_ymd_and_hms(2026, 11, day, 9, 30, 0).unwrap()),
            run_id: None,
            event,
            reason: reason.to_string(),
        })
        .unwrap()
    }

    #[test]
    fn the_table_has_the_six_columns_in_order_and_pads_every_column_but_the_last() {
        let text = [
            line("2026-10", Event::Claimed, 1, "Claimed."),
            line(
                "2026-10",
                Event::Outcome(Outcome::NotRun),
                1,
                "Refused: no key.",
            ),
            line("2026-11", Event::Claimed, 3, "Claimed."),
        ]
        .join("\n");
        let read = parse_history(text.as_bytes());
        let out = render_history(
            "acme-shop",
            &PathBuf::from("/d/acme-shop.jsonl"),
            &read,
            &Utc,
        );
        assert_eq!(out.stderr, "");
        let lines: Vec<&str> = out.stdout.lines().collect();
        assert_eq!(lines[0], "Schedule history for acme-shop, newest first:");
        assert_eq!(
            lines[1],
            "Slot     Trigger  Claimed at            Outcome  Reason            Released on"
        );
        assert_eq!(
            lines[2],
            "2026-11  Monthly  2026-11-03 09:30 UTC  Claimed  Claimed.          -"
        );
        assert_eq!(
            lines[3],
            "2026-10  Monthly  2026-11-01 09:30 UTC  Not run  Refused: no key.  -"
        );
        assert_eq!(lines.len(), 4);
    }

    /// "Released on" is the date in the zone passed: a release at 01:30 UTC on 4 November is the
    /// evening of 3 November five hours west of UTC. "Claimed at" stays UTC and says so.
    #[test]
    fn released_on_is_the_date_in_the_owners_zone() {
        let text = [
            line("2026-10", Event::Claimed, 1, "Claimed."),
            line("2026-10", Event::Outcome(Outcome::Running), 1, "Started."),
            line(
                "2026-10",
                Event::Outcome(Outcome::WaitingForReview),
                2,
                "Draft.",
            ),
            line("2026-10", Event::Outcome(Outcome::SignedOff), 3, "Signed."),
            serde_json::to_string(&HistoryLine {
                slot: Slot::Month(MonthSlot::parse("2026-10").unwrap()),
                trigger: Trigger::Monthly,
                at: HistoryTime::new(Utc.with_ymd_and_hms(2026, 11, 4, 1, 30, 0).unwrap()),
                run_id: None,
                event: Event::Outcome(Outcome::Released),
                reason: "Released.".to_string(),
            })
            .unwrap(),
        ]
        .join("\n");
        let read = parse_history(text.as_bytes());
        let file = PathBuf::from("/d/p.jsonl");
        let west = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
        let row = |zone_out: Rendered| zone_out.stdout.lines().nth(2).unwrap().to_string();
        let local = row(render_history("p", &file, &read, &west));
        assert!(
            local.ends_with("Released  Released.  2026-11-03"),
            "{local}"
        );
        assert!(local.contains("2026-11-01 09:30 UTC"), "{local}");
        let utc = row(render_history("p", &file, &read, &Utc));
        assert!(utc.ends_with("2026-11-04"), "{utc}");
    }

    #[test]
    fn no_line_is_the_empty_state() {
        let out = render_history(
            "nobody",
            &PathBuf::from("/d/nobody.jsonl"),
            &ReadHistory::default(),
            &Utc,
        );
        assert_eq!(
            out.stdout,
            format!("Schedule history for nobody: {NO_SLOT_YET}\n")
        );
        assert_eq!(out.stderr, "");
    }

    #[test]
    fn a_torn_line_an_unreadable_line_and_a_broken_order_are_named_on_stderr() {
        let text = format!(
            "{}\nnot json\n{}\n{{\"slot\":",
            line("2026-11", Event::Claimed, 3, "Claimed."),
            line("2026-11", Event::Outcome(Outcome::Released), 4, "Released."),
        );
        let read = parse_history(text.as_bytes());
        let out = render_history("p", &PathBuf::from("/d/p.jsonl"), &read, &Utc);
        assert!(
            out.stdout.contains("Released  Released.  2026-11-04"),
            "{}",
            out.stdout
        );
        let notes: Vec<&str> = out.stderr.lines().collect();
        assert_eq!(notes.len(), 3, "{}", out.stderr);
        assert!(
            notes[0].starts_with("Note: line 2 of /d/p.jsonl could not be read and was skipped:"),
            "{}",
            notes[0]
        );
        assert_eq!(
            notes[1],
            "Note: line 4 of /d/p.jsonl was cut off part way by a write that never finished and was skipped. Every other line is shown."
        );
        assert_eq!(
            notes[2],
            "Note: slot 2026-11 has a line out of order: Released cannot follow Claimed. Its outcome is still its latest line."
        );
    }
}
