//! The review's speed on a saved inspection of 8,500 findings in 13 repositories (#1172).

use serde_json::json;

use super::work_meter::metered;
use saved::{Saved, BIG_RULE_ROWS, FINDINGS};

pub(crate) mod saved;

/// The budget of the Tree lane's next read after a decision (the tree, then the rows of the open
/// rule), in reference units of the work meter (`work_meter.rs`). Quiet, it costs about 315 units on
/// a 4 core Linux machine (about 0.8 s of wall time in a debug build). With nothing kept between
/// reads it cost about 1,430.
const TREE_LANE_BUDGET_UNITS: u64 = 750;

/// The read a reviewer waits for after every decision. It costs the overlay and the two views, and
/// never the sealing of the report under them.
#[tokio::test]
async fn the_tree_lane_after_a_decision_on_8500_findings_reads_within_its_budget() {
    let saved = Saved::new();
    let rows = saved.rows();
    assert_eq!(rows.len(), FINDINGS);
    let of_rule: Vec<&str> = rows
        .iter()
        .filter(|f| f.rule_id == saved.big_rule)
        .map(|f| f.site_key.as_str())
        .collect();
    assert_eq!(of_rule.len(), BIG_RULE_ROWS);
    let latest = saved.state.inspections.latest(&saved.project_id);
    let inspection = latest.expect("saved").id;
    let node = format!("rule:{}", saved.big_rule);
    let lane = || {
        let kept = crate::kept_review::review(&saved.state, &saved.project_id, &inspection)
            .expect("a review");
        kept.compose(|c| {
            (
                c.tree(),
                c.sites_page(&node, None, 500).expect("the rule's rows"),
            )
        })
    };
    lane();
    // Three decisions, the cheapest read held to the budget: the noise of one run taken out.
    let mut cheapest = u64::MAX;
    for (done, key) in of_rule.iter().take(3).enumerate() {
        let decision = json!({ "scope": "site", "key": key, "state": "confirmed", "reason": "" });
        saved.send("decisions", decision).await;
        let read = metered(lane);
        let (_, page) = &read.value;
        let decided = page.rows.iter().filter(|r| r.decision.is_some()).count();
        assert_eq!(decided, done + 1, "every decision so far is on the page");
        eprintln!(
            "{FINDINGS} findings: the Tree lane after a decision cost {} reference units of a \
             budget of {TREE_LANE_BUDGET_UNITS} ({:?} wall, not asserted)",
            read.units, read.elapsed
        );
        cheapest = cheapest.min(read.units);
    }
    assert!(
        cheapest <= TREE_LANE_BUDGET_UNITS,
        "the cheapest of three reads cost {cheapest} reference units, over the budget of \
         {TREE_LANE_BUDGET_UNITS}"
    );
    assert_eq!(
        saved.state.kept_reviews.seals(),
        1,
        "one report, sealed once"
    );
}

/// The budget of the review shell after a decision on the made-up saved inspection, in reference
/// units of the work meter. It costs about 2,500 to 3,000 units on a 4 core Linux machine (about
/// 10 s of wall time in a debug build, most of it the redaction of every row's text, and about 1 s
/// in a release build). Before #683 it cost about 8,500.
const SHELL_BUDGET_UNITS: u64 = 5_000;

/// The shell counts the Fixes and the Tasks over the whole report after every decision, so what it
/// costs may not grow with the square of the Fixes (#683).
#[tokio::test]
async fn the_shell_after_a_decision_on_8500_findings_reads_within_its_budget() {
    let saved = Saved::new();
    let rows = saved.rows();
    assert_eq!(rows.len(), FINDINGS);
    let latest = saved.state.inspections.latest(&saved.project_id);
    let inspection = latest.expect("saved").id;
    let shell = || {
        crate::kept_review::review(&saved.state, &saved.project_id, &inspection)
            .expect("a review")
            .compose(|c| c.shell())
    };
    shell();
    let mut cheapest = u64::MAX;
    for (done, row) in rows.iter().take(3).enumerate() {
        let decision =
            json!({ "scope": "site", "key": row.site_key, "state": "confirmed", "reason": "" });
        saved.send("decisions", decision).await;
        let read = metered(shell);
        assert_eq!(read.value.counts.confirmed, done + 1);
        assert!(read.value.fixes.to_do > 5_000, "{:?}", read.value.fixes);
        assert!(read.value.tasks.total > 0, "{:?}", read.value.tasks);
        eprintln!(
            "{FINDINGS} findings: the shell after a decision cost {} reference units of a budget \
             of {SHELL_BUDGET_UNITS} ({:?} wall, not asserted), {:?}",
            read.units, read.elapsed, read.value.fixes
        );
        cheapest = cheapest.min(read.units);
    }
    assert!(
        cheapest <= SHELL_BUDGET_UNITS,
        "the cheapest of three shells cost {cheapest} reference units, over the budget of \
         {SHELL_BUDGET_UNITS}"
    );
}
