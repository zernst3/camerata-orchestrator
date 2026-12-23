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
//! - at the end of the app engine path ([`ScanReport::settle_for_the_app`]), over the engine's
//!   final rows, which the app's scan screen reads (it is handed the report before the seal);
//! - at the seal ([`ScanReport::seal`]), over the engine's final rows;
//! - at every export and on the review screen, over the reviewed rows with the reviewer's rulings
//!   applied ([`crate::report_export::ReviewedReport`]), which the PDF, the workbook and
//!   `json/inspection.json` read.
//!
//! The ledger rows (the Not checked list, the workbook's Not checked sheet and `rules_not_run`)
//! and the pass disclosures (the app's Incomplete banner and the PDF's "Not checked in full in this
//! inspection" list) are both written again, so every surface says the same thing.

use std::path::PathBuf;

use super::{Finding, ScanReport};

impl ScanReport {
    /// The last steps of the app's engine path (`start_audit_job`, the one app scan path since
    /// #829), after the last stage that adds, merges or fits a row and before the report is saved for the
    /// app: the tool causes (after the group reviewer, which re-sorts the rows of a rule), the
    /// development-only advisories lowered before the Fixes are grouped (#692), the upgrade
    /// groups, then the Not reviewed rows written again from the rows the app shows (#937). One
    /// function, so no step is dropped or called on its own.
    pub(crate) fn settle_for_the_app(
        &mut self,
        corpus: Option<&camerata_rules::RuleSet>,
        sources: &[(String, PathBuf)],
    ) {
        crate::settle_tool_causes(self, corpus);
        crate::dep_scope::settle_dependency_scopes(self, sources);
        crate::dep_upgrade_groups::settle_dependency_upgrades(self, sources);
        self.restate_not_reviewed_rows(&|_| true);
    }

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
        let mut restated = self.ledger.restate_not_reviewed_rows(findings_under);
        let ledger = &self.ledger;
        let mut disclosed: Vec<(String, String)> = Vec::new();
        for disclosure in self.failed_passes.iter_mut().filter(|f| f.scope_note) {
            let Some((rule_id, text)) = disclosure.reason.split_once(": ") else {
                continue;
            };
            let (rule_id, text) = (rule_id.to_string(), text.to_string());
            let (rule_id, text) = (rule_id.as_str(), text.as_str());
            let saved = ledger.pass_not_run(rule_id, &disclosure.repo);
            let findings = findings_under(rule_id, &disclosure.repo);
            let pass = match nc::pass_of_not_reviewed_row(text) {
                Some(pass) => pass.to_string(),
                // #999, the mirror case: the line of a rule with no finding at the preview pass
                // ("<pass> did not run: <reason>") moves to the #911 text once a finding is filed
                // under the rule, as its ledger row does.
                None => match saved {
                    Some(saved)
                        if findings > 0
                            && saved.pass == disclosure.pass
                            && text.starts_with(&format!("{} did not run", saved.pass)) =>
                    {
                        saved.pass.clone()
                    }
                    _ => continue,
                },
            };
            let text =
                nc::not_reviewed_row_for_final_rows_because(&pass, findings, saved.map(|s| s.why));
            disclosure.reason = format!("{rule_id}: {text}");
            disclosed.push((rule_id.to_string(), disclosure.repo.clone()));
            restated += 1;
        }
        // #999, the mirror case for a tool that was started and failed: at the preview pass its
        // rule with no finding had a failed part and no line of its own. Once the rule reads the
        // #911 text it gets one, as a rule with findings at the preview pass does.
        let mut added: Vec<crate::ai_audit::FailedPass> = Vec::new();
        for entry in ledger.rules() {
            let (Some(saved), Some(text)) = (&entry.pass_not_run, &entry.skip_reason) else {
                continue;
            };
            if entry.ran || !nc::is_not_reviewed_with_findings_from_other_checks(text) {
                continue;
            }
            let repo = if entry.repo.is_empty() {
                self.repos.join(", ")
            } else {
                entry.repo.clone()
            };
            if disclosed
                .iter()
                .any(|(rule, r)| *rule == entry.rule_id && (*r == repo || entry.repo.is_empty()))
            {
                continue;
            }
            added.push(crate::ai_audit::FailedPass {
                repo,
                pass: saved.pass.clone(),
                reason: format!("{}: {text}", entry.rule_id),
                files_not_reviewed: 0,
                class: crate::ai_audit::FailureClass::Content,
                files: Vec::new(),
                attempts: Vec::new(),
                scope_note: true,
            });
        }
        restated += added.len();
        self.failed_passes.extend(added);
        // Two lines that said the same rule with different counts say the same thing now: the
        // banner and the PDF list it once. No path today carries an earlier report's line into a
        // run that writes it again (a resume builds its report afresh), so this guards a later one.
        let mut seen: Vec<crate::ai_audit::FailedPass> = Vec::new();
        self.failed_passes.retain(|f| {
            let restated_line = f.scope_note
                && f.reason
                    .split_once(": ")
                    .is_some_and(|(_, text)| nc::is_not_reviewed_row(text));
            if !restated_line || !seen.contains(f) {
                seen.push(f.clone());
                return true;
            }
            false
        });
        restated
    }
}
