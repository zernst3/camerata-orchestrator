//! Reviewer edits, added findings, merges and splits, and the request and response shapes of
//! their routes (review-tree design section 5, amendment A6 step 2).
//!
//! Every edit is an OVERLAY on the sealed report: it lives in the server's edit store beside the
//! decision store and is applied at read time and at export (`report_export::apply_overlay`). The
//! sealed report never changes. The server (`camerata_server::edits`) and the review UI share
//! these types, so a route's real JSON output is the UI's input by construction.
//!
//! # Fields a reviewer can edit
//!
//! [`EditField::ALL`] is the one list. A test in the UI asserts each field has an edit control
//! and that an edit of each round-trips through the overlay into every export.

use serde::{Deserialize, Serialize};

use crate::audit::FindingKind;
use crate::decisions::Decision;

/// The closed category taxonomy the engine groups by: the one list. The server validates a
/// semantic merge against it and the review UI offers it in the category select.
pub const KNOWN_CATEGORIES: [&str; 12] = [
    "authorization",
    "authentication",
    "secret-exposure",
    "injection",
    "transport-security",
    "rls-policy",
    "resource-exposure",
    "input-validation",
    "error-handling",
    "arch-conformance",
    "testing-style",
    "performance",
];

/// A field of a finding row a reviewer can change before a client sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditField {
    /// The one-line title of the finding.
    Headline,
    /// The explanation under the title.
    Detail,
    /// The fix text for this site.
    Fix,
    /// Whether the fix is labelled a tailored or a standard fix.
    FixType,
    Severity,
    RuleId,
    /// What the row is (defect, deviation, convention, ...). The new value is the kind's tag, or
    /// the kind as JSON when it carries a payload.
    Kind,
    Category,
    /// The sub-group of the review tree the site sits in. A split is one such edit per moved
    /// site, all with the same new sub-group name and the same reason.
    Subgroup,
    /// The summary of a tree NODE (review UI spec U4). The only edit whose `key` is a node id and
    /// not a site key; its `fingerprint_at_edit` is the hash of the node field's base text in the
    /// reviewed tree before any node text edit (the model's summary for a sealed node, the
    /// split's own text for a node a split made), so a rerun that changes the model summary shows
    /// the edit as stale like any other.
    Summary,
    /// Why the Fix matters to the client's business (a tree NODE's text, like the summary): the
    /// Fix plan cell and the PDF read it.
    WhyBusiness,
    /// Why the Fix matters technically (a tree NODE's text): the Fix plan cell reads it; the PDF
    /// never does.
    WhyTechnical,
    /// The row's own business reason (the All problems cell). A site field.
    Business,
}

impl EditField {
    /// Every field a reviewer can edit, in the order a form lists them.
    pub const ALL: [EditField; 13] = [
        Self::Headline,
        Self::Detail,
        Self::Fix,
        Self::FixType,
        Self::Severity,
        Self::RuleId,
        Self::Kind,
        Self::Category,
        Self::Subgroup,
        Self::Summary,
        Self::WhyBusiness,
        Self::WhyTechnical,
        Self::Business,
    ];

    /// The name serde writes for this field.
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Headline => "headline",
            Self::Detail => "detail",
            Self::Fix => "fix",
            Self::FixType => "fix_type",
            Self::Severity => "severity",
            Self::RuleId => "rule_id",
            Self::Kind => "kind",
            Self::Category => "category",
            Self::Subgroup => "subgroup",
            Self::Summary => "summary",
            Self::WhyBusiness => "why_business",
            Self::WhyTechnical => "why_technical",
            Self::Business => "business",
        }
    }

    /// Whether the edit's `key` is a tree node id (a summary or a Fix's why text) and not a site
    /// key.
    pub fn is_node_scope(self) -> bool {
        matches!(self, Self::Summary | Self::WhyBusiness | Self::WhyTechnical)
    }
}

/// One stored edit of one field of one site. The store is append-only: two edits on one field are
/// both kept, and the later one applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub id: String,
    /// The site key of the row.
    pub key: String,
    pub field: EditField,
    /// The value the field had when the edit was made (what a stale edit is shown beside).
    pub old: String,
    pub new: String,
    pub reason: String,
    pub by: String,
    pub at: String,
    /// The inspection (entry id) the edit was made against.
    pub run_id: String,
    /// The fingerprint of the row's rule and snippet when the edit was made. An edit applies only
    /// to a row whose fingerprint is still this.
    pub fingerprint_at_edit: String,
    /// Set on load, never stored as true: the row this edit was made on is gone, moved or changed,
    /// so the edit is shown with its old value and is not applied.
    #[serde(default)]
    pub stale: bool,
    /// When a reviewer discarded this edit (or reapplied it as a new one). A discarded edit is
    /// kept for history and never applied.
    #[serde(default)]
    pub discarded_at: Option<String>,
    /// The stale edit this one reapplies, when it does.
    #[serde(default)]
    pub reapplied_from: Option<String>,
    /// The write this edit belongs to, when one severity was set for several rows at once: every
    /// edit of it has the same id here, so one undo takes them all back. An older version reads
    /// such an edit as one of its row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The group (a tree node id) the severity was set on, with [`Self::group`]. A decision on
    /// that same group covers the row too; one on any other group leaves the row alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_node: Option<String>,
}

impl Edit {
    /// An edit that has not been discarded.
    pub fn is_active(&self) -> bool {
        self.discarded_at.is_none()
    }
}

// ── Requests and responses ────────────────────────────────────────────────────────────────

/// `POST /api/projects/:id/edits`: one edit of one field of one site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewEditReq {
    pub key: String,
    pub field: EditField,
    pub new: String,
    /// Why the reviewer changed it. Required: an edit is the reviewer's claim that the engine's
    /// text was wrong.
    #[serde(default)]
    pub reason: String,
    /// Who edited; blank is recorded as `reviewer`.
    #[serde(default)]
    pub by: String,
    /// The inspection the reviewer was looking at; blank means the latest.
    #[serde(default)]
    pub run_id: String,
}

/// The reply to one edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRecorded {
    pub edit: Edit,
}

/// `POST /api/projects/:id/edits/split`: move sites to a sub-group of their own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitReq {
    /// The sites to move. Each must be a site of the latest inspection.
    pub keys: Vec<String>,
    /// The name of the sub-group the sites are moved to.
    pub subgroup: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub by: String,
}

/// The reply to a split: one edit per moved site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitRecorded {
    pub edits: Vec<Edit>,
}

/// `POST /api/projects/:id/edits/group-severity`: one severity for rows of a group, written
/// together or not at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupSeverityReq {
    /// The group (a Fix, a rule group, a rule or an area) whose rows these are.
    pub node: String,
    pub severity: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub run_id: String,
    /// The rows that change, each as the screen showed it.
    pub rows: Vec<SeveritySeen>,
}

/// One row of a [`GroupSeverityReq`] as its sender saw it. The server writes nothing when a row is
/// something else by now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeveritySeen {
    pub key: String,
    pub severity: String,
    /// The severity edit in force on the row (its id), blank for none. A severity a person set is
    /// replaced only when it is named here.
    #[serde(default)]
    pub edit: String,
}

/// The reply to a [`GroupSeverityReq`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupSeverityRecorded {
    /// What takes all of them back ([`Edit::group`]).
    pub group: String,
    /// One edit for each row that changed.
    pub edits: Vec<Edit>,
}

/// The reply to `POST /api/projects/:id/edits/groups/:group_id/discard`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditGroupDiscarded {
    pub edits: Vec<Edit>,
    /// The rows (`path:line`) whose severity was changed again since. They keep the later one.
    #[serde(default)]
    pub edited_since: Vec<String>,
}

/// How [`group_changed_words`] begins.
const GROUP_CHANGED_START: &str = "This group changed after you looked";

/// The refusal of a write over rows that are not as its sender saw them.
pub fn group_changed_words(rows: &[String]) -> String {
    let named: Vec<&str> = rows.iter().take(5).map(String::as_str).collect();
    let more = match rows.len().saturating_sub(5) {
        0 => String::new(),
        n => format!(", and {n} more"),
    };
    let colon = if named.is_empty() { "" } else { ": " };
    format!(
        "{GROUP_CHANGED_START}{colon}{}{more}. No severity was changed. Look again and save it \
         again.",
        named.join(", ")
    )
}

/// Whether `message` is that refusal, so the screen reads the rows again.
pub fn is_group_changed(message: &str) -> bool {
    message.contains(GROUP_CHANGED_START)
}

/// `POST /api/projects/:id/edits/:edit_id/reapply`: reapply a stale edit to the site it now
/// belongs to, as a new edit with the site's current fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReapplyReq {
    /// The site to reapply to when it is not the one the stale edit names. Blank means the site
    /// the stale edit's key moved to, when the engine found one.
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub by: String,
}

/// `POST /api/projects/:id/edits/:edit_id/discard`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DiscardReq {
    #[serde(default)]
    pub by: String,
}

/// The reply to a discard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditDiscarded {
    pub edit: Edit,
}

/// A stale edit and where its site went, when the engine found out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaleEditView {
    /// The edit, with `stale` set. Its `old` value is what the reviewer saw when they made it.
    pub edit: Edit,
    /// The key the site has now, when it moved (a neighbouring site of the same rule). Blank when
    /// the site is gone.
    #[serde(default)]
    pub current_key: String,
    /// The site's text now, so the reviewer can compare it with `edit.old` and `edit.new`.
    #[serde(default)]
    pub current_value: String,
}

/// `GET /api/projects/:id/edits`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EditsResp {
    /// Every stored edit, discarded ones included, in the order they were written.
    pub edits: Vec<Edit>,
    /// The edits that are not applied to the latest inspection because their site is gone, moved
    /// or changed.
    pub stale: Vec<StaleEditView>,
    /// The newest inspection (entry id), or blank when there is none.
    #[serde(default)]
    pub latest_run_id: String,
}

/// `POST /api/projects/:id/added-findings`: a finding the engine missed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddFindingReq {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub rule_id: String,
    pub severity: String,
    /// The offending code, quoted. It is checked against the file like any row.
    pub snippet: String,
    pub headline: String,
    pub detail: String,
    #[serde(default)]
    pub fix: String,
    /// What the row is. Required.
    #[serde(default)]
    pub kind: Option<FindingKind>,
    #[serde(default)]
    pub category: Option<String>,
    /// Why the reviewer added it.
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub by: String,
}

/// The reply to an added finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingAdded {
    /// The site key the row has.
    pub key: String,
    /// Whether the evidence check found the snippet near the line. When not, the row is held:
    /// the release gate refuses it until the reviewer decides it.
    pub evidence_verified: bool,
    /// Why the evidence check did not verify it, in words; blank when it did.
    #[serde(default)]
    pub evidence_note: String,
}

/// `POST /api/projects/:id/merge`: merge one site into another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeReq {
    /// The site that is merged away. It stays in the report with a pointer.
    pub key: String,
    /// The site it is merged into.
    pub target: String,
    /// Required.
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub by: String,
    /// The live decision the screen showed on the site that is merged away, blank or absent for
    /// none, as in [`crate::decisions::NewDecisionReq::seen_decision`] (#1713).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_decision: Option<String>,
    /// The stale decision the screen showed waiting on it, as in
    /// [`crate::decisions::NewDecisionReq::replaces`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    /// When the reviewer merged it (RFC3339). Blank means "now".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decided_at: String,
}

/// `POST /api/projects/:id/decisions/:decision_id/client-ack`: the client accepted an Ignored
/// finding, recorded after delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientAckReq {
    /// Who at the client acknowledged it.
    pub by: String,
    #[serde(default)]
    pub note: String,
}

/// The reply to a client acknowledgement: the decision as it now stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientAckRecorded {
    pub decision: Decision,
    /// Per-site records a node decision wrote that were acknowledged with it.
    pub also_acknowledged: usize,
}

/// The body of every refusal from the edit routes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditError {
    pub ok: bool,
    /// A short machine-readable reason (`reason_required`, `unknown_site`, `store_corrupt`, ...).
    pub code: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Edit {
        Edit {
            id: "edit-000001".into(),
            key: "acme/app\u{0}src/a.rs\u{0}abc\u{0}0".into(),
            field: EditField::FixType,
            old: "Standard fix".into(),
            new: "Tailored fix".into(),
            reason: "the fix names the right file".into(),
            by: "zach".into(),
            at: "2026-11-04T09:00:00Z".into(),
            run_id: "insp-1".into(),
            fingerprint_at_edit: "61727d97b8fb274a".into(),
            stale: false,
            discarded_at: None,
            reapplied_from: None,
            group: None,
            group_node: None,
        }
    }

    /// The tie of a group's edits is written only when there is one, and an edit without it (an
    /// older file) is read as one of its row.
    #[test]
    fn the_tie_of_a_group_is_written_only_where_there_is_one() {
        let tied = Edit {
            group: Some("group-edit-000001".into()),
            ..sample()
        };
        let mut json = serde_json::to_value(&tied).unwrap();
        assert_eq!(serde_json::from_value::<Edit>(json.clone()).unwrap(), tied);
        json.as_object_mut().unwrap().remove("group");
        assert_eq!(serde_json::from_value::<Edit>(json).unwrap(), sample());
    }

    #[test]
    fn a_group_that_changed_is_said_with_its_rows_and_known_by_its_words() {
        let rows: Vec<String> = (1..=7).map(|n| format!("a.rs:{n} is low now")).collect();
        let said = group_changed_words(&rows);
        assert!(said.contains(": a.rs:1 is low now, a.rs:2 is low now"));
        assert!(said.contains("a.rs:5 is low now, and 2 more. No severity was changed."));
        let bare = group_changed_words(&[]);
        assert!(bare.starts_with("This group changed after you looked. No severity"));
        assert!(is_group_changed(&said) && is_group_changed(&bare));
        assert!(!is_group_changed(
            "This group is not in the latest inspection."
        ));
    }

    /// The wire shape of an edit and of every editable field is pinned: a rename is a change to
    /// what the UI reads and the stored files hold, and must be made on purpose.
    #[test]
    fn the_edit_wire_shape_is_pinned() {
        assert_eq!(
            serde_json::to_value(sample()).unwrap(),
            serde_json::json!({
                "id": "edit-000001",
                "key": "acme/app\u{0}src/a.rs\u{0}abc\u{0}0",
                "field": "fix_type",
                "old": "Standard fix",
                "new": "Tailored fix",
                "reason": "the fix names the right file",
                "by": "zach",
                "at": "2026-11-04T09:00:00Z",
                "run_id": "insp-1",
                "fingerprint_at_edit": "61727d97b8fb274a",
                "stale": false,
                "discarded_at": null,
                "reapplied_from": null
            })
        );
        let names: Vec<String> = EditField::ALL
            .iter()
            .map(|f| {
                serde_json::to_value(f)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(
            names,
            [
                "headline",
                "detail",
                "fix",
                "fix_type",
                "severity",
                "rule_id",
                "kind",
                "category",
                "subgroup",
                "summary",
                "why_business",
                "why_technical",
                "business"
            ]
        );
        for f in EditField::ALL {
            assert_eq!(serde_json::to_value(f).unwrap(), f.wire_name());
        }
    }

    #[test]
    fn the_route_bodies_wire_shapes_are_pinned() {
        assert_eq!(
            serde_json::to_value(NewEditReq {
                key: "k".into(),
                field: EditField::Severity,
                new: "low".into(),
                reason: "r".into(),
                by: "zach".into(),
                run_id: "insp-1".into(),
            })
            .unwrap(),
            serde_json::json!({
                "key": "k", "field": "severity", "new": "low", "reason": "r",
                "by": "zach", "run_id": "insp-1"
            })
        );
        assert_eq!(
            serde_json::to_value(SplitReq {
                keys: vec!["a".into(), "b".into()],
                subgroup: "test fixtures".into(),
                reason: "different cause".into(),
                by: "zach".into(),
            })
            .unwrap(),
            serde_json::json!({
                "keys": ["a", "b"], "subgroup": "test fixtures",
                "reason": "different cause", "by": "zach"
            })
        );
        assert_eq!(
            serde_json::to_value(MergeReq {
                key: "a".into(),
                target: "b".into(),
                reason: "same cause".into(),
                by: "zach".into(),
                seen_decision: Some("dec-000001".into()),
                replaces: None,
                decided_at: "2026-11-05T08:00:00Z".into(),
            })
            .unwrap(),
            serde_json::json!({
                "key": "a", "target": "b", "reason": "same cause", "by": "zach",
                "seen_decision": "dec-000001", "decided_at": "2026-11-05T08:00:00Z"
            })
        );
        assert_eq!(
            serde_json::to_value(ClientAckReq {
                by: "cto@acme.test".into(),
                note: "accepted".into(),
            })
            .unwrap(),
            serde_json::json!({ "by": "cto@acme.test", "note": "accepted" })
        );
        assert_eq!(
            serde_json::to_value(FindingAdded {
                key: "k".into(),
                evidence_verified: false,
                evidence_note: "not found".into(),
            })
            .unwrap(),
            serde_json::json!({
                "key": "k", "evidence_verified": false, "evidence_note": "not found"
            })
        );
        assert_eq!(
            serde_json::to_value(EditsResp::default()).unwrap(),
            serde_json::json!({ "edits": [], "stale": [], "latest_run_id": "" })
        );
        assert_eq!(
            serde_json::to_value(EditError {
                ok: false,
                code: "reason_required".into(),
                message: "m".into(),
            })
            .unwrap(),
            serde_json::json!({ "ok": false, "code": "reason_required", "message": "m" })
        );
        let req: AddFindingReq = serde_json::from_value(serde_json::json!({
            "repo": "acme/app", "path": "src/a.rs", "line": 3, "rule_id": "SEC-1",
            "severity": "high", "snippet": "x", "headline": "h", "detail": "d",
            "kind": { "kind": "defect" }
        }))
        .unwrap();
        assert_eq!(req.kind, Some(FindingKind::Defect));
        assert!(req.fix.is_empty() && req.reason.is_empty());
    }
}
