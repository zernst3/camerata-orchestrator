//! #333: a closing ruling that says what it is about. A ruling on the host's own rule
//! (`this_rule`) leaves the other rules at the place open as ONE promoted row carrying the
//! headline; a ruling on the whole place closes them with the host; a record from before the
//! field existed unfolds as it always did.

use camerata_api_types::audit::FindingKind;
use camerata_api_types::decisions::{Decision, DecisionState, RulingScope, Scope};

use super::{UNFOLDED_FROM_CAPTURE, UNFOLD_CLIENT_NOTE};
use crate::onboard::{Finding, MergedLocation, ScanReport};
use crate::report_export::overlay::apply_overlay;
use crate::report_export::{finding_key, ReviewedReport};
use crate::scan_ledger::RuleTier;

const RULE_A: &str = "ARCH-SERVER-AUTHZ-1";
const RULE_B: &str = "SEC-QUERY-INPUT-1";
const RULE_C: &str = "SEC-LOGGING-1";
const API: &str = "acme/api";
const HEADLINE: &str = "The handler changes a record without checking the caller";

fn report() -> ScanReport {
    let mut r = ScanReport::gated(&[API.to_string()]);
    r.gated = false;
    r.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    r.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    for rule in [RULE_A, RULE_B, RULE_C] {
        r.ledger
            .record_rule(API, rule, RuleTier::Semantic, true, None, 5, 1);
    }
    r
}

/// The host row for rule A at `src/admin.ts:40`, citing rules B and C at its own place.
fn host() -> Finding {
    Finding {
        repo: API.to_string(),
        path: "src/admin.ts".to_string(),
        line: 40,
        rule_id: RULE_A.to_string(),
        severity: "high".to_string(),
        snippet: "router.post(\"/admin/40\", handler)".to_string(),
        detail: format!(
            "{HEADLINE}{}Any signed-in user can change any record.",
            crate::ai_audit::HEADLINE_SEP
        ),
        kind: Some(FindingKind::Defect),
        also_matches: vec![RULE_B.to_string(), RULE_C.to_string()],
        ..Finding::default()
    }
}

fn ruling(key: &str, state: DecisionState, scope: Option<RulingScope>) -> Decision {
    Decision {
        ruling_scope: scope,
        id: format!("dec-{key:.6}"),
        key: key.to_string(),
        state,
        reason: "a reviewer's call".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "auditor".to_string(),
        decided_at: "2026-11-04T09:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

/// The rows the unfold added: the ones that name the row they came from.
fn added(reviewed: &ReviewedReport) -> Vec<&Finding> {
    reviewed
        .report()
        .findings
        .iter()
        .filter(|f| f.captures.contains_key(UNFOLDED_FROM_CAPTURE))
        .collect()
}

fn host_key(sealed: &crate::onboard::SealedReport) -> String {
    finding_key(
        sealed
            .findings
            .iter()
            .find(|f| f.rule_id == RULE_A)
            .unwrap(),
    )
}

#[test]
fn a_ruling_on_the_hosts_rule_leaves_one_promoted_row_carrying_the_headline() {
    for state in [DecisionState::FalsePositive, DecisionState::Ignored] {
        let mut r = report();
        r.findings.push(host());
        let sealed = r.seal();
        let key = host_key(&sealed);
        let reviewed = apply_overlay(
            &sealed,
            &[ruling(&key, state.clone(), Some(RulingScope::ThisRule))],
            &[],
            &[],
        );
        let rows = added(&reviewed);
        assert_eq!(
            rows.len(),
            1,
            "{state:?}: one promoted row, not one empty row per rule: {rows:#?}"
        );
        let promoted = rows[0];
        assert_eq!(
            (promoted.path.as_str(), promoted.line),
            ("src/admin.ts", 40),
            "at the host's own place"
        );
        assert_ne!(
            promoted.rule_id, RULE_A,
            "the ruled-out rule is not promoted"
        );
        assert!(
            promoted.detail.starts_with(HEADLINE),
            "the promoted row carries the headline: {}",
            promoted.detail
        );
        assert!(
            !promoted.detail.contains(UNFOLD_CLIENT_NOTE),
            "the promoted row reads as the problem it is: {}",
            promoted.detail
        );
        let mut all: Vec<&str> = promoted.also_matches.iter().map(String::as_str).collect();
        all.push(promoted.rule_id.as_str());
        all.sort_unstable();
        assert_eq!(
            all,
            vec![RULE_C, RULE_B],
            "the other rule stays as Also matches"
        );
        assert!(promoted.needs_review, "held for a decision");
        assert_eq!(promoted.snippet, host().snippet);
        assert_eq!(
            promoted.severity, "high",
            "the host's rating before the ruling"
        );
    }
}

#[test]
fn ruling_the_promoted_row_out_by_name_promotes_the_last_rule() {
    let mut r = report();
    r.findings.push(host());
    let sealed = r.seal();
    let key = host_key(&sealed);
    let first = apply_overlay(
        &sealed,
        &[ruling(
            &key,
            DecisionState::FalsePositive,
            Some(RulingScope::ThisRule),
        )],
        &[],
        &[],
    );
    let promoted = added(&first)[0].clone();
    let second = apply_overlay(
        &sealed,
        &[
            ruling(
                &key,
                DecisionState::FalsePositive,
                Some(RulingScope::ThisRule),
            ),
            ruling(
                &finding_key(&promoted),
                DecisionState::Ignored,
                Some(RulingScope::ThisRule),
            ),
        ],
        &[],
        &[],
    );
    let open: Vec<&Finding> = added(&second)
        .into_iter()
        .filter(|f| f.site_key != promoted.site_key)
        .collect();
    assert_eq!(open.len(), 1, "{open:#?}");
    assert_eq!(open[0].rule_id, promoted.also_matches[0]);
    assert!(open[0].also_matches.is_empty());
    assert!(open[0].detail.starts_with(HEADLINE));
}

#[test]
fn a_whole_place_ruling_closes_the_rules_at_the_place_but_not_another_place() {
    let mut r = report();
    let mut h = host();
    // A Medium host: a whole-place ruling may close what it cites (owner ruling 2026-11-30).
    h.severity = "medium".to_string();
    h.also_locations = vec![MergedLocation::site(
        API,
        "src/query.ts",
        7,
        RULE_B,
        "query(userInput)",
        false,
    )];
    r.findings.push(h);
    let sealed = r.seal();
    let key = host_key(&sealed);
    let reviewed = apply_overlay(
        &sealed,
        &[ruling(
            &key,
            DecisionState::FalsePositive,
            Some(RulingScope::WholePlace),
        )],
        &[],
        &[],
    );
    let rows = added(&reviewed);
    assert!(
        rows.iter().all(|f| f.path != "src/admin.ts"),
        "nothing is promoted at the ruled place: {rows:#?}"
    );
    assert_eq!(rows.len(), 1, "the other place stays open: {rows:#?}");
    assert_eq!((rows[0].path.as_str(), rows[0].line), ("src/query.ts", 7));
    assert!(
        rows[0].detail.starts_with(HEADLINE),
        "a place that recorded no headline inherits the host's: {}",
        rows[0].detail
    );
}

#[test]
fn a_legacy_record_still_unfolds_one_row_per_rule() {
    let mut r = report();
    r.findings.push(host());
    let sealed = r.seal();
    let key = host_key(&sealed);
    let reviewed = apply_overlay(
        &sealed,
        &[ruling(&key, DecisionState::FalsePositive, None)],
        &[],
        &[],
    );
    let mut rules: Vec<&str> = added(&reviewed)
        .iter()
        .map(|f| f.rule_id.as_str())
        .collect();
    rules.sort_unstable();
    assert_eq!(rules, vec![RULE_C, RULE_B]);
}

/// Owner ruling 2026-11-30: no ruling on the whole place when the row heading it is rated High or
/// Critical. A whole-place record on such a host (one written before the server refused it, or
/// brought in from elsewhere) never closes the rules it cites: they unfold as ONE promoted row, as
/// a ruling on the host's own rule would.
#[test]
fn a_whole_place_record_on_a_high_or_critical_host_closes_nothing_it_carries() {
    for severity in ["high", "critical"] {
        let mut r = report();
        let mut h = host();
        h.severity = severity.to_string();
        r.findings.push(h);
        let sealed = r.seal();
        let key = host_key(&sealed);
        let reviewed = apply_overlay(
            &sealed,
            &[ruling(
                &key,
                DecisionState::Ignored,
                Some(RulingScope::WholePlace),
            )],
            &[],
            &[],
        );
        let rows = added(&reviewed);
        assert_eq!(rows.len(), 1, "{severity}: one promoted row: {rows:#?}");
        assert_eq!((rows[0].path.as_str(), rows[0].line), ("src/admin.ts", 40));
        assert!(rows[0].needs_review, "held for a decision");
    }
}
