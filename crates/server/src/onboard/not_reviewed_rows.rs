//! #937: the Not reviewed row of a rule whose tool did not run but which has findings from another
//! check (#911) chooses singular or plural from the FINAL rows, never from the count the preview
//! pass took.
//!
//! The preview pass writes the row with the findings it saw then. Later stages change how many
//! findings sit under the rule: rule fit files a finder row under it, the duplicate check merges
//! two of its rows into one, and a reviewer rules one out. So the row is written again here, from
//! the rows an export reads, by the one builder
//! ([`camerata_api_types::not_checked::not_reviewed_row_for_final_rows`]):
//!
//! - at the seal ([`ScanReport::seal`]), over the engine's final rows, which the app's scan screen
//!   reads;
//! - at every export and on the review screen, over the reviewed rows with the reviewer's rulings
//!   applied ([`crate::report_export::ReviewedReport`]), which the PDF, the workbook and
//!   `json/inspection.json` read.
//!
//! The ledger rows (the Not checked list, the workbook's Not checked sheet and `rules_not_run`)
//! and the pass disclosures (the app's Incomplete banner and the PDF's "Not run this inspection"
//! list) are both written again, so every surface says the same thing.

use super::{Finding, ScanReport};

impl ScanReport {
    /// Write every Not reviewed row about findings from another check again from the final rows
    /// (see the module doc). `counted` says whether a row counts as a finding at all: every row at
    /// the seal; at an export, every row a reviewer has not ruled out. A row counts under a rule
    /// when it grounds to the rule as the preview pass counted it
    /// ([`crate::finding_grounds_to`]: its own rule, its tool's floor rule or
    /// a rule merged into it) or when rule fit filed it under the rule. Returns how many rows
    /// carry the text, so a caller with none can skip the work.
    pub(crate) fn restate_not_reviewed_rows(
        &mut self,
        counted: &dyn Fn(&Finding) -> bool,
    ) -> usize {
        use camerata_api_types::not_checked as nc;
        let findings = &self.findings;
        let repos = &self.repos;
        // `repo` empty, or a name that is no single repo of the report (a disclosure of a row
        // that belongs to no single repo names them all), covers every repo.
        let findings_under = |rule_id: &str, repo: &str| -> usize {
            let one_repo = !repo.is_empty() && repos.iter().any(|r| r == repo);
            findings
                .iter()
                .filter(|f| counted(f))
                .filter(|f| !one_repo || f.repo == repo)
                .filter(|f| {
                    crate::finding_grounds_to(f, rule_id)
                        || crate::rule_fit::fitted_rule(f) == Some(rule_id)
                })
                .count()
        };
        let mut restated = self.ledger.restate_not_reviewed_rows(&findings_under);
        for disclosure in self.failed_passes.iter_mut().filter(|f| f.scope_note) {
            let Some((rule_id, text)) = disclosure.reason.split_once(": ") else {
                continue;
            };
            let Some(pass) = nc::pass_of_not_reviewed_row(text) else {
                continue;
            };
            let text = nc::not_reviewed_row_for_final_rows(
                pass,
                findings_under(rule_id, &disclosure.repo),
            );
            disclosure.reason = format!("{rule_id}: {text}");
            restated += 1;
        }
        restated
    }
}
