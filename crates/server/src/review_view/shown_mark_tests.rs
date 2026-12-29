//! The tree says when what a reviewer put on a row under a node changed. An edit moves no other
//! count, nor does a decision in place of another, and the review table reads a group again only
//! when its node changed: without the mark the table went on showing the text from before the edit.

use camerata_api_types::decisions::{ClientAck, Decision, DecisionState, Scope};
use camerata_api_types::edits::{Edit, EditField};

use super::test_support::{compose, row, sealed, Stores};
use crate::ai_audit::title_and_explanation;
use crate::edits::ClientText;
use crate::onboard::{Finding, SealedReport};
use crate::report_export::apply_overlay;

const EDITED: &str = "SEC-EDITED-1";
const OTHER: &str = "SEC-OTHER-1";

fn headline(id: &str, f: &Finding, new: &str) -> Edit {
    Edit {
        id: id.to_string(),
        key: f.site_key.clone(),
        field: EditField::Headline,
        old: String::new(),
        new: new.to_string(),
        reason: "clearer words".to_string(),
        by: "reviewer".to_string(),
        at: "2026-12-27T10:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

fn decision(id: &str, f: &Finding, state: DecisionState) -> Decision {
    Decision {
        ruling_scope: None,
        id: id.to_string(),
        key: f.site_key.clone(),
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

/// What stands on the rows: decisions, live edits and texts written for the client.
#[derive(Default)]
struct Put {
    decisions: Vec<Decision>,
    edits: Vec<Edit>,
    texts: Vec<ClientText>,
}

/// The mark of the node of `rule`, and of the area above it.
fn marks(report: &SealedReport, put: &Put, rule: &str) -> (u32, u32) {
    let reviewed =
        apply_overlay(report, &put.decisions, &put.edits, &[]).with_client_texts(&put.texts);
    let stores = Stores {
        edits: put.edits.clone(),
        ..Stores::default()
    };
    let tree = compose(&reviewed, &stores, |c| c.tree());
    let of = |id: &str| {
        let node = tree.nodes.iter().find(|n| n.id == id);
        node.unwrap_or_else(|| panic!("no node {id}")).clone()
    };
    let node = of(&format!("rule:{rule}"));
    let area = of(node.parent.as_deref().expect("an area"));
    (node.counts.shown_mark, area.counts.shown_mark)
}

fn two_rules() -> (SealedReport, Finding) {
    let rows = vec![
        row(EDITED, "src/a.rs", 7, "medium"),
        row(OTHER, "src/b.rs", 9, "medium"),
    ];
    let report = sealed(rows, |_| {});
    let edited = report.findings.iter().find(|f| f.rule_id == EDITED);
    let edited = edited.expect("the row").clone();
    (report, edited)
}

#[test]
fn an_edit_of_a_text_marks_the_nodes_above_it_and_no_other() {
    let (report, edited) = two_rules();
    let edits = |edits: Vec<Edit>| Put {
        edits,
        ..Put::default()
    };
    assert_eq!(marks(&report, &Put::default(), EDITED), (0, 0));

    let first = headline("edit-000001", &edited, "Shorter");
    let once = marks(&report, &edits(vec![first.clone()]), EDITED);
    assert_ne!(once.0, 0, "the rule");
    assert_ne!(once.1, 0, "the area");
    let other = marks(&report, &edits(vec![first.clone()]), OTHER);
    assert_eq!(other.0, 0, "a rule without an edit");

    let second = headline("edit-000002", &edited, "Shorter still");
    let twice = marks(&report, &edits(vec![first, second]), EDITED);
    assert_ne!(twice, once, "a second edit of the same row");
}

#[test]
fn a_decision_in_place_of_another_moves_the_mark() {
    let (report, edited) = two_rules();
    let decided = |id: &str, state: DecisionState| {
        let decision = decision(id, &edited, state);
        marks(
            &report,
            &Put {
                decisions: vec![decision],
                ..Put::default()
            },
            EDITED,
        )
    };
    let confirmed = decided("dec-000001", DecisionState::Confirmed);
    let refused = decided("dec-000002", DecisionState::FalsePositive);
    assert_ne!(confirmed.0, 0);
    assert_ne!(confirmed, refused);
}

#[test]
fn a_reason_rewritten_for_the_client_and_the_clients_word_move_the_mark() {
    let (report, edited) = two_rules();
    let mark = |change: fn(&mut Decision)| {
        let mut d = decision("dec-000001", &edited, DecisionState::Ignored);
        change(&mut d);
        let put = Put {
            decisions: vec![d],
            ..Put::default()
        };
        marks(&report, &put, EDITED)
    };
    let before = mark(|_| {});
    assert_ne!(before, mark(|d| d.reason = "Other words".to_string()));
    let confirmed = mark(|d| {
        d.confirmed_by_client = Some(ClientAck {
            by: "the client".to_string(),
            at: "2026-12-27T10:00:00Z".to_string(),
            note: String::new(),
        });
    });
    assert_ne!(before, confirmed);
}

#[test]
fn a_text_written_for_the_client_moves_the_mark() {
    let (report, edited) = two_rules();
    let title = title_and_explanation(&edited).0;
    assert!(!title.is_empty(), "the row has a title");
    let shown = title.to_string();
    let texts = |new: Option<&str>| Put {
        texts: vec![ClientText {
            shown: shown.clone(),
            new: new.map(str::to_string),
            accepted: true,
            by: "reviewer".to_string(),
            at: "2026-12-27T10:00:00Z".to_string(),
            run_id: "insp-1".to_string(),
        }],
        ..Put::default()
    };
    let accepted = marks(&report, &texts(None), EDITED);
    assert_eq!(accepted.0, 0, "the text stays as it was");
    let written = marks(&report, &texts(Some("Words the client reads")), EDITED);
    assert_ne!(written.0, 0);
    assert_ne!(written, marks(&report, &texts(Some("Other words")), EDITED));
    let long = "Words the client reads ".repeat(12);
    let long = marks(&report, &texts(Some(long.trim())), EDITED);
    assert_ne!(long.0, 0, "a title longer than the screen shows");
}

#[test]
fn a_tree_without_an_edit_is_written_as_before() {
    let report = sealed(vec![row(EDITED, "src/a.rs", 7, "medium")], |_| {});
    let reviewed = apply_overlay(&report, &[], &[], &[]);
    let tree = compose(&reviewed, &Stores::default(), |c| c.tree());
    let json = serde_json::to_string(&tree).expect("json");
    assert!(!json.contains("shown_mark"), "{json}");
}
