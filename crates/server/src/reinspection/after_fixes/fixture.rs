//! Made-up delivered rows, changes and evidence for the tests and the example report. Every name,
//! path and commit is invented.

use std::collections::BTreeMap;

use super::evidence::{
    CheckedBy, DirectAnswer, Evidence, FileRead, FinalFile, RecordedFix, ReportDigest, RulesUsed,
    Verdict,
};
use super::statuses::{verify, ProblemStatus, Verification};
use crate::fix_record_agreement::RecordClaim;
use crate::reinspection::delivered::{
    DeliveredDecision, DeliveredList, DeliveredPlace, DeliveredRow, DeliveredRows, PlaceRole,
    Producer, RowId, Severity,
};
use crate::reinspection::diff_map::{DiffMap, Hunk};
use crate::reinspection::earlier::{
    CommitId, CommitPair, EarlierInspection, InspectionId, LinkPurpose, PackageHash,
};

pub(crate) const REPO: &str = "acme/shop";
pub(crate) const OTHER: &str = "acme/api";
pub(crate) const FROM: &str = "1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a";
pub(crate) const TO: &str = "2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b";
pub(crate) const RULES: &str = "sha256:0c0c0c0c0c0c0c0c";

pub(crate) fn commit(sha: &str) -> CommitId {
    CommitId::new(sha).expect("a full commit")
}

/// One case: the delivered rows, what git says changed and what the later inspection saw.
pub(crate) struct Case {
    pub original: EarlierInspection,
    pub delivered: DeliveredRows,
    kept: Vec<(String, String, Vec<Hunk>)>,
    removed: Vec<String>,
    added: Vec<String>,
    /// The added files of [`OTHER`], when the inspection has a second repository.
    added_elsewhere: Vec<String>,
    pub evidence: Evidence,
}

impl Case {
    pub(crate) fn new() -> Self {
        let package = PackageHash("5d".repeat(32));
        Self {
            original: EarlierInspection {
                inspection: InspectionId("insp-1".to_string()),
                package: package.clone(),
                purpose: LinkPurpose::AfterFixes,
                inspected_at: "2026-11-02T10:00:00Z".to_string(),
                released_at: "2026-11-05T12:00:00Z".to_string(),
                repos: vec![CommitPair {
                    repo: REPO.to_string(),
                    from: commit(FROM),
                    to: commit(TO),
                }],
                rules_fingerprint: "rules-1".to_string(),
                rule_digest: Some(RULES.to_string()),
            },
            delivered: DeliveredRows {
                package,
                released_at: "2026-11-05T12:00:00Z".to_string(),
                rows: Vec::new(),
            },
            kept: Vec::new(),
            removed: Vec::new(),
            added: Vec::new(),
            added_elsewhere: Vec::new(),
            evidence: Evidence {
                report: ReportDigest("sha256:of the final report".to_string()),
                inspected_at: "2026-12-20T09:00:00Z".to_string(),
                files: Vec::new(),
                found: Vec::new(),
                answers: Vec::new(),
                fixes: None,
                rules: RulesUsed {
                    digest: RULES.to_string(),
                    changed: Some(Vec::new()),
                },
            },
        }
    }

    /// A delivered problem.
    pub(crate) fn row(mut self, row: DeliveredRow) -> Self {
        self.delivered.rows.push(row);
        self
    }

    /// Lines of `path` changed: `old_len` lines from `old_start` became `new_len` from
    /// `new_start`.
    pub(crate) fn edited(self, path: &str, hunk: (usize, usize, usize, usize)) -> Self {
        self.renamed(path, path, &[hunk])
    }

    /// The file `from` is at `to` now, with these changed lines.
    pub(crate) fn renamed(
        mut self,
        from: &str,
        to: &str,
        hunks: &[(usize, usize, usize, usize)],
    ) -> Self {
        let hunks = hunks
            .iter()
            .map(|&(old_start, old_len, new_start, new_len)| Hunk {
                old_start,
                old_len,
                new_start,
                new_len,
            })
            .collect();
        self.kept.push((from.to_string(), to.to_string(), hunks));
        self
    }

    pub(crate) fn added_file(mut self, path: &str) -> Self {
        self.added.push(path.to_string());
        self
    }

    pub(crate) fn removed_file(mut self, path: &str) -> Self {
        self.removed.push(path.to_string());
        self
    }

    /// A file of the final commit, with its text.
    pub(crate) fn file(mut self, path: &str, read: FileRead, text: &str) -> Self {
        self.evidence.files.push(FinalFile {
            repo: REPO.to_string(),
            path: path.to_string(),
            read,
            text: Some(text.to_string()),
        });
        self
    }

    /// A file whose text was not handed in.
    pub(crate) fn file_without_text(mut self, path: &str, read: FileRead) -> Self {
        self = self.file(path, read, "");
        self.evidence.files.last_mut().expect("the file").text = None;
        self
    }

    /// A new file in a second repository of the inspection, read in full.
    pub(crate) fn file_elsewhere(mut self, path: &str, text: &str) -> Self {
        if self.added_elsewhere.is_empty() {
            self.original.repos.push(CommitPair {
                repo: OTHER.to_string(),
                from: commit(FROM),
                to: commit(TO),
            });
        }
        self.added_elsewhere.push(path.to_string());
        self = self.file(path, FileRead::InFull, text);
        self.evidence.files.last_mut().expect("the file").repo = OTHER.to_string();
        self
    }

    /// The later inspection reported this.
    pub(crate) fn found(mut self, row: DeliveredRow) -> Self {
        self.evidence.found.push(row);
        self
    }

    /// The direct check of place `place` of row `id`, quoting `quote`.
    pub(crate) fn answer(mut self, id: &str, place: usize, verdict: Verdict, quote: &str) -> Self {
        self.evidence.answers.push(DirectAnswer {
            row: RowId(id.to_string()),
            place,
            commit: commit(TO),
            by: CheckedBy::Question,
            verdict,
            quote: quote.to_string(),
            says: "One sentence that says why.".to_string(),
            old_code_unchanged: Some(false),
        });
        self
    }

    pub(crate) fn recorded(mut self, id: &str, claim: RecordClaim) -> Self {
        let line = match claim {
            RecordClaim::FixedAndMerged => "Fixed in Fix 3, Family F-2, merged at 2b2b2b2",
            RecordClaim::MergedNotVerified => {
                "Fix 3 in Family F-2, merged at 2b2b2b2, not verified"
            }
            RecordClaim::NotInMergedCode => "Not requested",
        };
        self.evidence
            .fixes
            .get_or_insert_default()
            .push(RecordedFix {
                row: RowId(id.to_string()),
                claim,
                line: line.to_string(),
            });
        self
    }

    pub(crate) fn map(&self) -> DiffMap {
        DiffMap::for_tests(&self.kept, &self.removed, &self.added)
    }

    pub(crate) fn verify(&self) -> Verification {
        let mut maps = BTreeMap::from([(REPO.to_string(), self.map())]);
        if !self.added_elsewhere.is_empty() {
            let other = DiffMap::for_tests(&[], &[], &self.added_elsewhere);
            maps.insert(OTHER.to_string(), other);
        }
        verify(&self.original, &self.delivered, &maps, &self.evidence).expect("verified")
    }

    /// The status of the only problem.
    pub(crate) fn only(&self) -> ProblemStatus {
        let mut problems = self.verify().problems;
        assert_eq!(problems.len(), 1);
        problems.remove(0)
    }
}

pub(crate) fn place(rule: &str, path: &str, line: usize, code: &str) -> DeliveredPlace {
    DeliveredPlace {
        role: PlaceRole::Own,
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        code: code.to_string(),
    }
}

/// A row with one place. Its headline is never the same twice, as a model writes it.
pub(crate) fn row(
    id: &str,
    severity: Severity,
    rule: &str,
    at: (&str, usize),
    code: &str,
) -> DeliveredRow {
    DeliveredRow {
        id: RowId(id.to_string()),
        site_key: format!("key-{id}"),
        list: DeliveredList::Findings,
        severity,
        kind: "defect".to_string(),
        headline: format!("Made-up problem {id}"),
        producer: Producer::Model,
        also_rules: Vec::new(),
        places: vec![place(rule, at.0, at.1, code)],
        carried_by: None,
        decision: None,
        engine_status: None,
    }
}

/// `row` as an entry of the package's dependency file.
pub(crate) fn advisory(mut row: DeliveredRow) -> DeliveredRow {
    row.list = DeliveredList::Dependencies;
    row.producer = Producer::TokenFree;
    row
}

pub(crate) fn decided(mut row: DeliveredRow, kind: &str, label: &str) -> DeliveredRow {
    row.decision = Some(DeliveredDecision {
        kind: kind.to_string(),
        label: label.to_string(),
    });
    row
}
