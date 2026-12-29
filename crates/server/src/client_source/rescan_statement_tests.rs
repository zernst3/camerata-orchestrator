//! "Rescan changes" and what the reviewer says of a rule: that its own text names the very fault
//! (#1839). The statement moves a problem to that rule, and one that only stands there by it speaks
//! for its own places and never for the whole app.

use std::sync::Arc;

use super::rescan_judgment_tests::*;
use super::rescan_one_story_tests::*;
use super::rescan_tests::{inspect_in_full, rig, Rig};
use crate::ai_audit::agent_finder::reply::FINDER_RULE_BY_ITSELF_CAPTURE;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::cockpit_stop_resume_tests::StandIn;
use crate::onboard::{Finding, ScanReport};
use crate::test_git::{commit_all, write_file};

const ERRORS: &str = "JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1";
const CENTRAL: (&str, &str) = (
    "errors-flow-to-one-central-error-handling-middleware",
    "errors.next(",
);
const BY_HAND: (&str, &str) = (
    "each-route-handles-its-own-errors-with-local-try",
    "errors.answer(",
);
const CONSENT: &str = "UI-CONSENT-GATED-1";
/// Always wrong.
const TOO_EARLY: (&str, &str) = (
    "third-party-analytics-and-tracking-scripts-initi",
    "tracker.early(",
);

/// It counts the ways of both rules and reports the one route that departs, as a problem of both.
/// With the statement, the text of [`CONSENT`] names that fault.
fn agent(is_stated: bool) -> Arc<StandIn> {
    let counting =
        StandIn::counting(ERRORS, &[CENTRAL, BY_HAND]).and_counting(CONSENT, &[TOO_EARLY]);
    let cited = [(ERRORS, false), (CONSENT, is_stated)];
    Arc::new(counting.and_reporting(BY_HAND.1, &cited))
}

/// The app breaks [`CONSENT`] in `src/b.ts`, and the problem is in `src/a.ts`.
async fn inspected(is_stated: bool) -> Rig {
    let rig = rig();
    let dir = &rig.fx.checkout;
    let (next, by_hand) = (CENTRAL.1, BY_HAND.1);
    let routes = format!("{next}1);\n{by_hand}2);\n{next}3);\n{next}4);\n{next}5);\n");
    write_file(dir, "src/a.ts", &routes);
    write_file(dir, "src/b.ts", &trackers(""));
    commit_all(dir, "routes and trackers");
    select_with_the_agent(&rig, &[ERRORS, CONSENT]);
    with_agent_override(agent(is_stated), inspect_in_full(&rig)).await;
    rig
}

fn trackers(another_line: &str) -> String {
    let start = TOO_EARLY.1;
    format!("{start}1);\n{start}2);\n{start}3);\n{another_line}")
}

/// The rows of [`CONSENT`]: the place and the severity, and whether it is the reviewer's problem.
fn of_the_consent(report: &ScanReport) -> Vec<(String, usize, String, bool)> {
    let of_the_rule = report.findings.iter().filter(|f| f.rule_id == CONSENT);
    let mut rows: Vec<_> = of_the_rule
        .map(|f| {
            let place = (f.path.clone(), f.line, f.severity.clone());
            let is_a_problem = crate::conventions::is_finder_row(f);
            (place.0, place.1, place.2, is_a_problem)
        })
        .collect();
    rows.sort();
    rows
}

/// The file with the row for the whole app is read again, and its places are still wrong.
async fn after_another_line(rig: &Rig, is_stated: bool) -> ScanReport {
    let text = trackers("export const more = 1;\n");
    write_file(&rig.fx.checkout, "src/b.ts", &text);
    commit_all(&rig.fx.checkout, "another line");
    with_agent_override(agent(is_stated), rescan(rig)).await
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_problem_that_the_statement_moved_does_not_speak_for_the_app_in_a_rescan_either() {
    for is_stated in [false, true] {
        let rig = inspected(is_stated).await;
        let full = latest(&rig);
        let app = ("src/b.ts".to_string(), 1, "high".to_string(), false);
        let problem = ("src/a.ts".to_string(), 2, "critical".to_string(), true);
        let expect = match is_stated {
            true => vec![problem, app],
            false => vec![app],
        };
        assert_eq!(of_the_consent(&full), expect, "in full, {is_stated}");
        let after = after_another_line(&rig, is_stated).await;
        assert_eq!(of_the_consent(&after), expect, "rescan, {is_stated}");
    }
}

/// An inspection saved before the rows had the note: nobody knows whether a problem that is cited to
/// several rules stands under its rule only by the statement. The row for the whole app stays then.
/// It can be one too many, and the full inspection that takes it away again is the same one that
/// writes the note.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_problem_saved_without_the_note_leaves_the_row_for_the_app() {
    let rig = inspected(true).await;
    let mut saved = latest(&rig);
    let has_note = |f: &Finding| f.captures.contains_key(FINDER_RULE_BY_ITSELF_CAPTURE);
    assert!(saved.findings.iter().any(has_note));
    assert_eq!(of_the_consent(&saved).len(), 2);
    for f in &mut saved.findings {
        f.captures.remove(FINDER_RULE_BY_ITSELF_CAPTURE);
    }
    let expect = of_the_consent(&saved);
    let store = &rig.fx.state.inspections;
    let is_kept = store.update_latest_report(&rig.fx.project_id, saved);
    assert!(is_kept.unwrap());
    let after = after_another_line(&rig, true).await;
    assert_eq!(of_the_consent(&after), expect);
}
