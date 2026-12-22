//! The plan's Fixes on a large report: what folding them costs may not grow with their square
//! (#683). The review shell folds them after every decision.

use super::*;
use crate::review_tree::work_count;
use crate::review_view::test_support::{row, sealed};
use crate::review_view::work_meter::metered;

const FIXES: usize = 20_000;

/// The budget of one fold of 20,000 Fixes, in reference units of the work meter
/// (`review_view/work_meter.rs`). It costs about 720 units on a 4 core Linux machine.
const FOLD_BUDGET_UNITS: u64 = 1_700;

/// The rows and Fixes the review tree may look at in one fold: a few for each Fix, whatever the
/// machine (`review_tree/work_count.rs`). It looks at eight.
const VISITS_PER_FIX: u64 = 10;

#[test]
fn folding_twenty_thousand_fixes_stays_within_its_budget() {
    let rows: Vec<Finding> = (0..FIXES)
        .map(|i| {
            // Each rule group has one row in each of two repositories, so it is two Fixes and each
            // names the other as the same change.
            let group = i / 2;
            let rule = format!("RULE-{:03}", group % 200);
            let path = format!("src/f{group}.rs");
            let mut f = row(&rule, &path, 1 + group % 500, "medium");
            f.repo = ["acme/app", "acme/web"][i % 2].to_string();
            f.group_path = vec![
                format!("cat:cat{}", group % 10),
                format!("rule:{rule}"),
                format!("sub:{rule}/{group}"),
            ];
            f
        })
        .collect();
    let sealed = sealed(rows, |report| {
        report.repos = vec!["acme/app".to_string(), "acme/web".to_string()];
        let findings = report.findings.clone();
        report
            .tree
            .as_mut()
            .expect("a tree")
            .refresh_fixes(&findings);
    });
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let visits = || work_count::counts()[work_count::TOTAL];
    let before = visits();
    let fold = metered(|| subgroups::plan_facts(&reviewed, &rows, &deps, None));
    let visited = visits() - before;
    eprintln!(
        "{FIXES} Fixes: one fold cost {} reference units of a budget of {FOLD_BUDGET_UNITS} \
         ({:?} wall, not asserted) and {visited} visits",
        fold.units, fold.elapsed
    );
    assert_eq!(fold.value.len(), FIXES);
    assert!(fold
        .value
        .iter()
        .all(|f| f.to_do.len() == 1 && f.siblings.len() == 1));
    assert!(
        visited <= VISITS_PER_FIX * FIXES as u64,
        "one fold looked at {visited} rows and Fixes for {FIXES} Fixes"
    );
    assert!(
        fold.units <= FOLD_BUDGET_UNITS,
        "one fold cost {} reference units, over the budget of {FOLD_BUDGET_UNITS}",
        fold.units
    );
}
