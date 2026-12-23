//! The review rows say which rows the gate needs a decision on, and which of those the reviewer
//! decided on the row itself, so a batch plan on a screen leaves the same rows alone the server
//! does (#611). The gate view lists the same rows for the Queue.

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::review_view::SiteRow;

use super::test_support::{compose, row, sealed, Stores};
use crate::report_export::apply_overlay;

const RULE: &str = "PLAIN-1";
const RAISED: &str = "RAISED-1";

fn record(
    key: &str,
    id: &str,
    scope: Scope,
    parent: Option<&str>,
    applies_to: &[&str],
) -> Decision {
    Decision {
        ruling_scope: None,
        id: id.to_string(),
        key: key.to_string(),
        state: DecisionState::Confirmed,
        reason: "r".to_string(),
        scope,
        applies_to: applies_to.iter().map(|k| k.to_string()).collect(),
        except: Vec::new(),
        inherited_from: parent.map(str::to_string),
        decided_by: "reviewer".to_string(),
        decided_at: "2026-11-04T09:00:00Z".to_string(),
        run_id: super::test_support::RUN.to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

fn rows_of(page: Vec<SiteRow>, path: &str) -> SiteRow {
    page.into_iter().find(|r| r.path == path).unwrap()
}

#[test]
fn rows_say_what_needs_their_own_decision_and_what_was_decided_alone() {
    let mut floor = camerata_rules::bare_rule(RAISED, "test-fixture");
    floor.min_severity = Some("critical".to_string());
    let mut set = camerata_rules::RuleSet::default();
    set.push(floor);
    let rows = vec![
        row(RULE, "src/alone.rs", 1, "critical"),
        row(RULE, "src/with_group.rs", 2, "critical"),
        row(RULE, "src/plain.rs", 3, "medium"),
        row(RAISED, "src/raised.rs", 4, "medium"),
    ];
    let sealed = sealed(rows, |_| {});
    let key = |path: &str| {
        sealed
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key
            .clone()
    };
    let (alone, with_group, plain, raised) = (
        key("src/alone.rs"),
        key("src/with_group.rs"),
        key("src/plain.rs"),
        key("src/raised.rs"),
    );
    let records = vec![
        record(&alone, "dec-1", Scope::Site, None, &[]),
        record(&raised, "dec-2", Scope::Site, None, &[]),
        record(
            "sub:PLAIN-1/0",
            "dec-3",
            Scope::Node("sub:PLAIN-1/0".into()),
            None,
            &[&with_group],
        ),
        record(&with_group, "dec-3.00000", Scope::Site, Some("dec-3"), &[]),
    ];
    let reviewed = apply_overlay(&sealed, &records, &[], &[]);
    let stores = Stores {
        corpus: Some(set),
        ..Stores::default()
    };
    let (plain_page, raised_page, gate) = compose(&reviewed, &stores, |c| {
        (
            c.sites_page(&format!("rule:{RULE}"), None, 500)
                .unwrap()
                .rows,
            c.sites_page(&format!("rule:{RAISED}"), None, 500)
                .unwrap()
                .rows,
            c.export_gate(),
        )
    });
    let a = rows_of(plain_page.clone(), "src/alone.rs");
    assert!(a.needs_own_decision && a.decided_alone, "{a:?}");
    let g = rows_of(plain_page.clone(), "src/with_group.rs");
    assert!(
        g.needs_own_decision && !g.decided_alone,
        "decided with its group"
    );
    let p = rows_of(plain_page, "src/plain.rs");
    assert!(!p.needs_own_decision && !p.decided_alone);
    let r = rows_of(raised_page, "src/raised.rs");
    assert!(
        r.needs_own_decision && r.decided_alone,
        "critical only at export, decided alone: {r:?}"
    );
    let mut want = vec![alone, with_group, raised];
    want.sort();
    assert_eq!(gate.needs_own_decision, want);
    assert!(!gate.needs_own_decision.contains(&plain));
}
