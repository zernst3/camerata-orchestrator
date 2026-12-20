//! #333: once the row heading a place is ruled out by name, the place is headed by the next rule
//! with no closing ruling: the ONE promoted row. The queue, the tree's sites and the site detail
//! read it from here, so they agree.

use camerata_api_types::decisions::{Decision, DecisionState, RulingScope, Scope};
use camerata_api_types::review::{EscalationCandidate, EscalationReason};

use super::test_support::{compose, row, sealed, Stores, RUN};
use crate::report_export::apply_overlay;

/// Three rules at `src/a.rs:5` (best first by rank: SEC-A, SEC-B, SEC-C), each an escalation
/// candidate. No row is major (critical or high): a major head needs a decision of its own and a
/// place ruling leaves it out (#1133), and these stories are about a place ruling on its carrier.
fn place() -> crate::onboard::SealedReport {
    let rows = vec![
        row("SEC-A", "src/a.rs", 5, "medium"),
        row("SEC-B", "src/a.rs", 5, "medium"),
        row("SEC-C", "src/a.rs", 5, "low"),
    ];
    sealed(rows, |report| {
        let keys: Vec<(String, String)> = report
            .findings
            .iter()
            .map(|f| (f.site_key.clone(), f.rule_id.clone()))
            .collect();
        let tree = report.tree.as_mut().unwrap();
        tree.candidates = keys
            .iter()
            .enumerate()
            .map(|(i, (key, rule))| EscalationCandidate {
                key: key.clone(),
                node_id: format!("rule:{rule}"),
                reason: EscalationReason::UnauthenticatedReach,
                severity: "high".to_string(),
                stage2_rank: i as u32 + 1,
                global_rank: i as u32 + 1,
                stage2_severity: None,
                slot: 0,
                escalated: false,
                over_budget_reason: None,
                why: "reachable without signing in".to_string(),
                held: false,
                lane: Default::default(),
            })
            .collect();
    })
}

fn ruled_out(id: &str, key: &str, state: DecisionState) -> Decision {
    Decision {
        ruling_scope: Some(RulingScope::ThisRule),
        id: id.to_string(),
        key: key.to_string(),
        state,
        reason: "the input is a constant".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "auditor".to_string(),
        decided_at: "2026-11-30T09:00:00Z".to_string(),
        run_id: RUN.to_string(),
        engine_version: "0.0.0".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

fn key_of(sealed: &crate::onboard::SealedReport, rule: &str) -> String {
    sealed
        .findings
        .iter()
        .find(|f| f.rule_id == rule)
        .unwrap()
        .site_key
        .clone()
}

fn reviewed(
    sealed: &crate::onboard::SealedReport,
    decisions: &[Decision],
) -> crate::report_export::ReviewedReport {
    apply_overlay(
        &crate::report_export::re_mark_line(sealed, &Stores::default().settings, None),
        decisions,
        &[],
        &[],
    )
}

#[test]
fn a_carrier_ruled_out_by_name_hands_its_place_to_one_promoted_row() {
    let sealed = place();
    let (a, b, c) = (
        key_of(&sealed, "SEC-A"),
        key_of(&sealed, "SEC-B"),
        key_of(&sealed, "SEC-C"),
    );
    let r = reviewed(
        &sealed,
        &[ruled_out("d-1", &a, DecisionState::FalsePositive)],
    );
    let (queue, page_a, page_b, page_c) = compose(&r, &Stores::default(), |v| {
        (
            v.queue(true, 0, 100),
            v.sites_page("rule:SEC-A", None, 500).unwrap(),
            v.sites_page("rule:SEC-B", None, 500).unwrap(),
            v.sites_page("rule:SEC-C", None, 500).unwrap(),
        )
    });

    // The queue: one row for the place, headed by the promoted rule, carrying the last one.
    let rows: Vec<_> = queue
        .escalated
        .iter()
        .chain(&queue.below)
        .filter(|q| q.site.path == "src/a.rs")
        .collect();
    assert_eq!(rows.len(), 1, "one row per place");
    let head = &rows[0].site;
    assert_eq!(head.site_key, b, "the promoted rule heads the place");
    assert!(head.carried_by.is_none());
    let carried: Vec<&str> = head.carries.iter().map(|x| x.site_key.as_str()).collect();
    assert_eq!(
        carried,
        [c.as_str()],
        "it carries the open rule, not the ruled-out one"
    );

    // The tree's sites agree.
    let row_a = page_a.rows.iter().find(|x| x.site_key == a).unwrap();
    assert!(
        row_a.carries.is_empty(),
        "the ruled-out row carries nothing"
    );
    assert!(row_a.carried_by.is_none(), "and is carried by nothing");
    let row_b = page_b.rows.iter().find(|x| x.site_key == b).unwrap();
    assert!(row_b.carried_by.is_none());
    assert_eq!(row_b.carries.len(), 1);
    let row_c = page_c.rows.iter().find(|x| x.site_key == c).unwrap();
    let by = row_c
        .carried_by
        .as_ref()
        .expect("carried by the promoted row");
    assert_eq!(
        (by.site_key.as_str(), by.rule_id.as_str()),
        (b.as_str(), "SEC-B")
    );
}

#[test]
fn ruling_the_promoted_row_out_promotes_the_next_and_a_rule_ruled_out_alone_stays_out() {
    let sealed = place();
    let (a, b, c) = (
        key_of(&sealed, "SEC-A"),
        key_of(&sealed, "SEC-B"),
        key_of(&sealed, "SEC-C"),
    );
    let r = reviewed(
        &sealed,
        &[
            ruled_out("d-1", &a, DecisionState::FalsePositive),
            ruled_out("d-2", &b, DecisionState::Ignored),
        ],
    );
    let queue = compose(&r, &Stores::default(), |v| v.queue(true, 0, 100));
    let head = &queue
        .escalated
        .iter()
        .chain(&queue.below)
        .find(|q| q.site.path == "src/a.rs")
        .unwrap()
        .site;
    assert_eq!(head.site_key, c);
    assert!(head.carries.is_empty(), "nothing open is left to carry");

    // A carried rule ruled out on its own while the carrier is open: the carrier still heads.
    let r = reviewed(
        &sealed,
        &[ruled_out("d-1", &b, DecisionState::FalsePositive)],
    );
    let queue = compose(&r, &Stores::default(), |v| v.queue(true, 0, 100));
    let head = &queue
        .escalated
        .iter()
        .chain(&queue.below)
        .find(|q| q.site.path == "src/a.rs")
        .unwrap()
        .site;
    assert_eq!(head.site_key, a, "the open carrier keeps the place");
    assert_eq!(
        head.carries.len(),
        2,
        "it still lists both, with their decisions"
    );
}

/// The queue the server answers for this place before and after the carrier is ruled out by name,
/// as the app's queue test reads it (`crates/ui/src/cockpit/queue/ruling_tests.rs`), so that test
/// drives the server's real shape, not a hand-built page. Rewrite it with
/// `UPDATE_PROMOTED_QUEUE=1` after a change made on purpose, and review the diff.
pub(crate) const PROMOTED_QUEUE: &str = "tests/fixtures/promoted_place_queue.json";

#[test]
fn the_apps_queue_fixture_is_the_servers_real_answer() {
    let sealed = place();
    let a = key_of(&sealed, "SEC-A");
    let before = compose(&reviewed(&sealed, &[]), &Stores::default(), |v| {
        v.queue(true, 0, 100)
    });
    let ruling = ruled_out("dec-000001", &a, DecisionState::FalsePositive);
    let after = compose(&reviewed(&sealed, &[ruling]), &Stores::default(), |v| {
        v.queue(true, 0, 100)
    });
    let rendered = format!(
        "{}\n",
        serde_json::to_string_pretty(&serde_json::json!({ "before": before, "after": after }))
            .unwrap()
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(PROMOTED_QUEUE);
    if std::env::var("UPDATE_PROMOTED_QUEUE").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &rendered).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!("no fixture at {PROMOTED_QUEUE}; run with UPDATE_PROMOTED_QUEUE=1")
    });
    assert_eq!(
        rendered, want,
        "the server's queue for a promoted place changed; review it and rewrite {PROMOTED_QUEUE} \
         with UPDATE_PROMOTED_QUEUE=1"
    );
}

/// Review round 2, item 3: the package heads a place with the same row the app does. A closing
/// ruling (False positive OR Ignored) takes a row off the place in the export too, so an Ignored
/// carrier ruled out by name no longer heads it: the promoted row does, and carries what is open.
#[test]
fn the_export_heads_a_place_with_the_row_the_app_promotes() {
    let sealed = place();
    let (a, b, c) = (
        key_of(&sealed, "SEC-A"),
        key_of(&sealed, "SEC-B"),
        key_of(&sealed, "SEC-C"),
    );
    let id = crate::report_export::site_id;
    // (what, the decisions, the head, each other row with the head it names in the package)
    type Case<'a> = (&'a str, Vec<Decision>, &'a str, Vec<(&'a str, String)>);
    let cases: [Case; 3] = [
        (
            "the carrier ignored by name",
            vec![ruled_out("d-1", &a, DecisionState::Ignored)],
            b.as_str(),
            vec![(a.as_str(), String::new()), (c.as_str(), id(&b))],
        ),
        (
            "the carrier a false positive",
            vec![ruled_out("d-1", &a, DecisionState::FalsePositive)],
            b.as_str(),
            vec![(a.as_str(), String::new()), (c.as_str(), id(&b))],
        ),
        (
            "the carrier ignored, then the promoted row",
            vec![
                ruled_out("d-1", &a, DecisionState::Ignored),
                ruled_out("d-2", &b, DecisionState::Ignored),
            ],
            c.as_str(),
            vec![(a.as_str(), String::new()), (b.as_str(), String::new())],
        ),
    ];
    for (what, decisions, head, carried_by) in cases {
        let r = reviewed(&sealed, &decisions);
        // The app's head.
        let queue = compose(&r, &Stores::default(), |v| v.queue(true, 0, 100));
        let app_head = queue
            .escalated
            .iter()
            .chain(&queue.below)
            .find(|q| q.site.path == "src/a.rs")
            .map(|q| q.site.site_key.clone())
            .unwrap();
        assert_eq!(app_head, head, "{what}: the app's head");
        // The export's.
        let facts = crate::report_export::RowFactsIndex::new(&r);
        let row = |key: &str| {
            r.report()
                .findings
                .iter()
                .find(|f| f.site_key == key)
                .unwrap()
        };
        assert_eq!(
            facts.facts(row(head)).carried_by,
            "",
            "{what}: the head is carried by nothing"
        );
        for (key, by) in carried_by {
            assert_eq!(
                facts.facts(row(key)).carried_by,
                by,
                "{what}: {} in the package",
                row(key).rule_id
            );
        }
    }
}
