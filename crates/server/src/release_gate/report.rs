//! What the release gate reports: the checks, the problems, and the fail-loud message.
//!
//! Nothing in this file can carry a secret value. Every [`Problem`] is built through
//! [`Problem::new`], which redacts its own text, so even a file name or a JSON key that is
//! itself secret-shaped, or a bug that hands in a raw value, cannot reach [`GateFailure`]'s
//! `Display` or the HTTP body.

use serde::Serialize;

/// The gate's checks, in the order they run and are reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckId {
    /// No secret value in any client-visible byte.
    Secrets,
    /// Exactly the promised files and datasets are in the package.
    DatasetSet,
    /// Every dataset's CSV agrees with its JSON; `json/inspection.json` agrees with `all-findings`.
    DatasetParity,
    /// The PDF's rows and `json/inspection.json`'s rows are the same set.
    RowParity,
    /// The PDF's rows and cover summary, the workbook's rows and Index summaries and the CSV
    /// agree with `json/all-findings.json` by severity AND kind (22d).
    Counts,
    /// No finding the model invented is junk: a placeholder title or rule id, no evidence, or an
    /// explanation that says to discard it (D1).
    Content,
    /// Every row whose quoted evidence was not found in the file carries a reviewer decision
    /// (M5). Runs over the in-memory rows, so a standalone audit of a zip cannot run it.
    EvidenceUnverified,
    /// Every merged row has a merge decision with a reason behind it, and every group decision has
    /// one per-site record for each site it covers (design 5.3).
    MergedWithoutDecision,
    /// A finding the engine threw out and the reviewer put back is decided before it ships
    /// (A12 item 2).
    RestoredWithoutDecision,
    /// A problem split out of one the reviewer ruled out has a decision of its own before it
    /// ships: the ruling on the first did not cover it.
    SplitOutWithoutDecision,
    /// A site the Engine Check (the reviewer's internal quality control of the engine) said No to
    /// carries a correction, a decision or a later edit before it ships (design A2b). An Engine
    /// Check file that cannot be read refuses too: with the verdicts unknown, no No can be ruled
    /// out. Its operator-facing name says "Engine Check"; the label the README prints does not,
    /// because the Engine Check never appears in a client output.
    EngineCheckNoWithoutCorrection,
    /// Every major finding (shown at critical or high severity, #1133), and every finding the
    /// finder was unsure of, carries a reviewer's decision before a client package leaves. The id
    /// keeps the word it had before the highs came in. Runs over the in-memory
    /// rows, like the evidence check.
    CriticalOrUnsureWithoutDecision,
    /// Every row ships at the severity the review table showed: no bound of its rule would still
    /// move it at export. A row that would move is refused before the package is made, never
    /// changed silently.
    SeverityAsShown,
    /// Every workbook sheet's footer carries the confidentiality line, naming the client, and
    /// it is the PDF's line.
    Marking,
    /// Every manifest hash equals the archive member's hash; every member is listed.
    Manifest,
    /// The README's provenance lines equal the manifest's.
    Provenance,
    /// The review screen holds no change the decision store has not accepted. An undo whose
    /// revoke has not landed would export the decision the reviewer took back.
    UnsyncedReviewerChanges,
    /// Every rule split between options with no convention carries the reviewer's decision (an
    /// option accepted, or the rule left to the client) before a client package leaves (Zach,
    /// 2026-11-20).
    SplitRuleWithoutDecision,
    /// One fix, one row (item #1): every row has a Fix, the tickets and the Fix plan list the same
    /// Fixes once each, the PDF's escalation list has one entry for each escalated place, and its
    /// top three are three distinct Fixes.
    FixParity,
    /// The framework references of every finding agree across `json/inspection.json`, the
    /// finding datasets (JSON and CSV) and the workbook's All problems and Fix plan sheets, and
    /// the disclaimer sits exactly where references are shown (#488). A package with no
    /// reference passes.
    FrameworkReferenceParity,
    /// No em dash, en dash or multiplication sign in any file a client receives: the PDF's text,
    /// every workbook string, every CSV and JSON file and the README.
    ClientTextStyle,
    /// The framework wording contract (#487, in the text style family): no file a client
    /// receives says a client is compliant or certified with a framework. A word of the
    /// contract's first list anywhere, or of its second list in a sentence that names a framework
    /// (`camerata_rules::framework_claim_hits`), is reported and never refuses the package
    /// ([`Self::only_warns`]): the fixed texts and the rules are held to the contract by the tests of
    /// this repository, and what the AI or the reviewer wrote is the reviewer's to change or accept
    /// (Zach, 2026-12-25). The client's own names and quoted code are not held to it.
    FrameworkClaimWords,
    /// No package, client or internal, carries the operator's rewrite advisory or one of its
    /// names (`camerata_api_types::rewrite_advisory`): owner ruling, fix or rewrite is the
    /// architect's call alone. Its label says neither, because the README a client reads lists it.
    InternalNotes,
    /// No file names a folder of the operator's own machine: the home directory, the state, scan
    /// copy and temp folders, or a repo's clone folder. Not `/home/` or the macOS home root as such: a
    /// client's code quotes paths like `/home/node`.
    OperatorPaths,
}

impl CheckId {
    /// Every check, in run order.
    pub const ALL: [CheckId; 24] = [
        CheckId::Secrets,
        CheckId::DatasetSet,
        CheckId::DatasetParity,
        CheckId::RowParity,
        CheckId::Counts,
        CheckId::Content,
        CheckId::EvidenceUnverified,
        CheckId::MergedWithoutDecision,
        CheckId::RestoredWithoutDecision,
        CheckId::SplitOutWithoutDecision,
        CheckId::EngineCheckNoWithoutCorrection,
        CheckId::CriticalOrUnsureWithoutDecision,
        CheckId::SeverityAsShown,
        CheckId::Marking,
        CheckId::Manifest,
        CheckId::Provenance,
        CheckId::UnsyncedReviewerChanges,
        CheckId::SplitRuleWithoutDecision,
        CheckId::FixParity,
        CheckId::FrameworkReferenceParity,
        CheckId::ClientTextStyle,
        CheckId::FrameworkClaimWords,
        CheckId::InternalNotes,
        CheckId::OperatorPaths,
    ];

    /// Whether a problem of this check is a reviewer decision that has not been made yet, and
    /// nothing else: it is cleared by deciding the rows in the app. Every other check (a secret
    /// in a file name, a parity or counts mismatch, a text style problem) needs a change to the
    /// package or the engine, not a decision.
    pub fn is_missing_decision(self) -> bool {
        matches!(
            self,
            CheckId::EvidenceUnverified
                | CheckId::MergedWithoutDecision
                | CheckId::RestoredWithoutDecision
                | CheckId::SplitOutWithoutDecision
                | CheckId::EngineCheckNoWithoutCorrection
                | CheckId::CriticalOrUnsureWithoutDecision
                | CheckId::SplitRuleWithoutDecision
        )
    }

    /// Whether a problem of this check is reported beside the package instead of refusing it.
    pub fn only_warns(self) -> bool {
        self == CheckId::FrameworkClaimWords
    }

    /// The name the operator reads (`[secrets]`, and the README's "Release checks" line).
    pub fn label(self) -> &'static str {
        match self {
            CheckId::Secrets => "secrets",
            CheckId::DatasetSet => "dataset set",
            CheckId::DatasetParity => "dataset parity",
            CheckId::RowParity => "row parity",
            CheckId::Counts => "severity and kind counts",
            CheckId::Content => "finding content",
            CheckId::EvidenceUnverified => "reviewer decision on unverified evidence",
            CheckId::MergedWithoutDecision => "decision records behind merged rows",
            CheckId::RestoredWithoutDecision => "reviewer decision on restored findings",
            CheckId::SplitOutWithoutDecision => "reviewer decision on split-out problems",
            CheckId::EngineCheckNoWithoutCorrection => "reviewer correction on flagged findings",
            CheckId::CriticalOrUnsureWithoutDecision => {
                "reviewer decision on major and unsure findings"
            }
            CheckId::SeverityAsShown => "severity as reviewed",
            CheckId::Marking => "confidentiality marking",
            CheckId::Manifest => "manifest",
            CheckId::Provenance => "provenance",
            CheckId::UnsyncedReviewerChanges => "unsynced reviewer changes",
            CheckId::SplitRuleWithoutDecision => "reviewer decision on split rules",
            CheckId::FixParity => "one fix per row",
            CheckId::FrameworkReferenceParity => "framework reference parity",
            CheckId::ClientTextStyle => "client text style",
            CheckId::FrameworkClaimWords => "framework claim words",
            CheckId::InternalNotes => "internal notes kept out",
            CheckId::OperatorPaths => "operator paths kept out",
        }
    }
}

/// The location a problem names when the Engine Check file cannot be read or parsed.
pub const ENGINE_CHECK_FILE_LOCATION: &str = "Engine Check file";

/// One fail-loud line. Never carries a secret: `evidence` is the redacted form only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// The file the problem is in (`json/inspection.json`, `camerata-...-findings.xlsx`, `PDF data`).
    pub file: String,
    /// Where in that file (`findings[0].fix_specific`, `sheet "All Findings" cell V2`).
    pub location: String,
    /// What is wrong, in a sentence (`Supabase secret key present in a client file`).
    pub message: String,
    /// The offending value in REDACTED form (`sb_secret_…WvXy (51 chars)`), when there is one.
    pub evidence: Option<String>,
}

impl Problem {
    /// Build a problem. Every field is redacted here, once, so no caller has to remember to.
    pub fn new(
        file: impl AsRef<str>,
        location: impl AsRef<str>,
        message: impl AsRef<str>,
        evidence: Option<String>,
    ) -> Self {
        let clean = |text: &str| camerata_secrets::redact_str_for_client(text).into_owned();
        Self {
            file: clean(file.as_ref()),
            location: clean(location.as_ref()),
            message: clean(message.as_ref()),
            evidence: evidence.map(|e| clean(&e)),
        }
    }
}

/// One check's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckOutcome {
    pub check: CheckId,
    pub problems: Vec<Problem>,
}

/// Which checks ran, in order, and what each found (all empty on success). Written to the
/// operator log and returned on success so an operator can see the gate ran.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GateReport {
    pub checks: Vec<CheckOutcome>,
}

impl GateReport {
    /// Record a check's problems. A check recorded twice (a pass over the package, then a pass
    /// over the archive) has its problems merged into the one outcome.
    pub fn record(&mut self, check: CheckId, problems: Vec<Problem>) {
        match self.checks.iter_mut().find(|o| o.check == check) {
            Some(existing) => existing.problems.extend(problems),
            None => self.checks.push(CheckOutcome { check, problems }),
        }
    }

    /// The outcomes in [`CheckId::ALL`] order, whatever order they were recorded in.
    pub fn sorted(mut self) -> Self {
        self.checks
            .sort_by_key(|o| CheckId::ALL.iter().position(|c| *c == o.check));
        self
    }

    /// Every problem that refuses the package, with the check that raised it.
    pub fn problems(&self) -> impl Iterator<Item = (CheckId, &Problem)> {
        self.all_problems().filter(|(check, _)| !check.only_warns())
    }

    /// Every problem that is reported and refuses nothing ([`CheckId::only_warns`]).
    pub fn warnings(&self) -> impl Iterator<Item = &Problem> {
        self.all_problems()
            .filter(|(check, _)| check.only_warns())
            .map(|(_, p)| p)
    }

    /// The warnings as an operator reads them on a command line, or `None` when there are none.
    pub fn warnings_text(&self) -> Option<String> {
        let lines: Vec<String> = self
            .warnings()
            .map(|p| {
                let around = p.evidence.as_deref().unwrap_or(&p.message);
                format!("  {} \u{203a} {}: {around}", p.file, p.location)
            })
            .collect();
        (!lines.is_empty()).then(|| {
            format!(
                "WARNING: the package holds words that sound like a certificate or gaps that were \
                 never filled in. Read these places before you send it:\n{}",
                lines.join("\n")
            )
        })
    }

    fn all_problems(&self) -> impl Iterator<Item = (CheckId, &Problem)> {
        self.checks
            .iter()
            .flat_map(|o| o.problems.iter().map(move |p| (o.check, p)))
    }

    /// The checks that refuse the package, in report order.
    pub fn blocking_checks(&self) -> Vec<CheckId> {
        self.checks
            .iter()
            .filter(|o| !o.problems.is_empty() && !o.check.only_warns())
            .map(|o| o.check)
            .collect()
    }

    /// True when every blocking check is a missing reviewer decision (and there is one): the
    /// block is cleared by deciding the named rows in the app.
    ///
    /// A problem that names an unreadable Engine Check file sits under the same check as the
    /// rows the Engine Check said No to, but it is not a decision anyone can make in the app: the
    /// file must be restored. It does not count.
    pub fn only_missing_decisions(&self) -> bool {
        let blocking = self.blocking_checks();
        !blocking.is_empty()
            && blocking.iter().all(|c| c.is_missing_decision())
            && !self.checks.iter().any(|o| {
                o.check == CheckId::EngineCheckNoWithoutCorrection
                    && o.problems
                        .iter()
                        .any(|p| p.location == ENGINE_CHECK_FILE_LOCATION)
            })
    }

    pub fn problem_count(&self) -> usize {
        self.problems().count()
    }

    pub fn is_clean(&self) -> bool {
        self.problem_count() == 0
    }

    /// The names of the checks that ran, for the success summary.
    pub fn check_names(&self) -> Vec<&'static str> {
        self.checks.iter().map(|o| o.check.label()).collect()
    }

    /// The HTTP body's `problems` array: `{check, file, location, message, evidence}`.
    pub fn problems_json(&self) -> serde_json::Value {
        serde_json::Value::Array(
            self.problems()
                .map(|(check, p)| {
                    serde_json::json!({
                        "check": check.label(),
                        "file": p.file,
                        "location": p.location,
                        "message": p.message,
                        "evidence": p.evidence,
                    })
                })
                .collect(),
        )
    }
}

/// The export was refused. Its `Display` is the operator-facing block (stderr for the CLI, the
/// HTTP body's `message`, the cockpit dialog).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateFailure {
    pub stem: String,
    pub report: GateReport,
}

impl GateFailure {
    /// The filename stem, redacted. The stem is derived from the repository name and commit, so
    /// it is client-controlled text like any other: a secret-shaped repo or branch name must not
    /// reach the failure block or the HTTP body through the one field no [`Problem`] wraps.
    pub fn stem_for_display(&self) -> String {
        camerata_secrets::redact_str_for_client(&self.stem).into_owned()
    }
}

impl std::fmt::Display for GateFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.report.problem_count();
        let noun = if count == 1 { "problem" } else { "problems" };
        writeln!(
            f,
            "EXPORT BLOCKED by the release gate for {} ({count} {noun})",
            self.stem_for_display()
        )?;
        for (check, p) in self.report.problems() {
            writeln!(
                f,
                "  [{:<12}] {} \u{203a} {}",
                check.label(),
                p.file,
                p.location
            )?;
            match &p.evidence {
                Some(evidence) => writeln!(f, "                 {}: {evidence}", p.message)?,
                None => writeln!(f, "                 {}", p.message)?,
            }
        }
        write!(
            f,
            "Nothing was written. Any value above is shown redacted; the finding's own file:line \
             names where it lives in the client's code. Fix the producer, rescan or re-export, \
             and the gate runs again."
        )
    }
}

impl std::error::Error for GateFailure {}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(checks: &[(CheckId, &str)]) -> GateReport {
        GateReport {
            checks: checks
                .iter()
                .map(|(check, location)| CheckOutcome {
                    check: *check,
                    problems: vec![Problem::new("f", *location, "m", None)],
                })
                .collect(),
        }
    }

    /// Every other check still refuses: a word of the wording contract is the only warning.
    #[test]
    fn a_word_that_sounds_like_a_certificate_is_a_warning_and_nothing_else_is() {
        for check in CheckId::ALL {
            let report = block(&[(check, "a.rs line 1")]);
            let warns = check == CheckId::FrameworkClaimWords;
            assert_eq!(report.is_clean(), warns, "{check:?}");
            assert_eq!(report.warnings().count(), usize::from(warns), "{check:?}");
            assert_eq!(report.problems().count(), usize::from(!warns), "{check:?}");
            assert_eq!(report.blocking_checks().is_empty(), warns, "{check:?}");
        }
        let both = block(&[
            (CheckId::FrameworkClaimWords, "a.rs line 1"),
            (CheckId::Secrets, "b.rs line 2"),
        ]);
        assert!(!both.is_clean());
        let failure = GateFailure {
            stem: "s".to_string(),
            report: both,
        };
        let said = failure.to_string();
        assert!(
            said.contains("(1 problem)") && !said.contains("a.rs"),
            "{said}"
        );
    }

    #[test]
    fn only_checks_that_wait_for_a_reviewer_decision_count_as_missing_decisions() {
        assert!(block(&[
            (CheckId::CriticalOrUnsureWithoutDecision, "a.rs line 1"),
            (CheckId::EvidenceUnverified, "b.rs line 2"),
        ])
        .only_missing_decisions());
        assert!(!block(&[(CheckId::Secrets, "a.rs")]).only_missing_decisions());
        assert!(!block(&[
            (CheckId::CriticalOrUnsureWithoutDecision, "a.rs line 1"),
            (CheckId::OperatorPaths, "x"),
        ])
        .only_missing_decisions());
        assert!(!GateReport::default().only_missing_decisions());
    }

    /// The same check holds the rows the Engine Check said No to (a decision) and the problem of an
    /// unreadable Engine Check file (a file to restore): the file is never a missing decision.
    #[test]
    fn an_unreadable_engine_check_file_is_not_a_missing_decision() {
        assert!(
            block(&[(CheckId::EngineCheckNoWithoutCorrection, "src/a.rs line 3")])
                .only_missing_decisions()
        );
        assert!(!block(&[(
            CheckId::EngineCheckNoWithoutCorrection,
            ENGINE_CHECK_FILE_LOCATION
        )])
        .only_missing_decisions());
        let mut mixed = block(&[(CheckId::EngineCheckNoWithoutCorrection, "src/a.rs line 3")]);
        mixed.checks[0]
            .problems
            .push(Problem::new("f", ENGINE_CHECK_FILE_LOCATION, "m", None));
        assert!(!mixed.only_missing_decisions());
    }
}
