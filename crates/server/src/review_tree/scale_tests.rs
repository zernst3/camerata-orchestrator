//! A synthetic 30,000-row report goes through the collapse, the grouping pass, the tree assembly
//! and the final keying, and the test checks the work stays linear in the rows (#1174).
//!
//! What the check covers: every counted site in `work_count` (the collapse's followers, the
//! grouping's pair tests, the rest of `group_semantic`, `write_links`, the tree assembly and the
//! keying, which includes the shared site key helper) and the whole-pipeline total, at three
//! sizes. Each site and the total must pass the same per-doubling growth check. Each pass runs on
//! its own thread under a 600 s watchdog that only stops a hang.

use std::time::Instant;

use super::work_count;
use super::*;
use crate::onboard::Finding;

const ROWS: usize = 30_000;

/// A loose watchdog over each pass: it only stops a pass that would otherwise run on, never a
/// speed bound (#1021); the speed check is the counted work. A pass takes about 5 s (15,000
/// rows) and 10 s (30,000) in a debug build when quiet, and one took 204 s under 16 busy loops on
/// 4 cores, so the old 120 s line failed with no bug; 600 s is the test budgets' value.
const WATCHDOG: std::time::Duration = std::time::Duration::from_secs(600);

/// 30,000 rows over 1,400 ordinary files (about 20 each), plus one 2,000-row generated file (the
/// large-file path), over 40 rules (a quarter of them model-named), with captured objects shared
/// across files (long lists in the inverted index) and every 50th row a duplicate of the one
/// before it (so the collapse has real work).
fn synthetic_report(n: usize) -> Vec<Finding> {
    let mut rows: Vec<Finding> = Vec::with_capacity(n);
    let big = n / 15;
    for i in 0..n {
        let (path, line) = if i < big {
            ("src/generated/big.rs".to_string(), 1 + i * 3)
        } else {
            let k = i - big;
            (
                format!("src/mod{}/file{}.rs", (k / 20) % 40, k / 20),
                1 + (k % 20) * 7,
            )
        };
        let rule = i % 40;
        let rule_id = if rule % 4 == 3 {
            format!("AI-MODEL-NAMED-{rule}")
        } else {
            format!("ARCH-SYNTH-RULE-{rule}-1")
        };
        let mut f = Finding {
            repo: format!("acme/svc{}", i % 3),
            path,
            line,
            rule_id,
            severity: ["low", "medium", "high"][i % 3].to_string(),
            snippet: format!("call_{i}(arg_{})", i % 97),
            detail: format!("synthetic finding number {i} about handler {}", i % 211),
            category: Some(
                [
                    "authorization",
                    "injection",
                    "arch-conformance",
                    "performance",
                ][i % 4]
                    .to_string(),
            ),
            ..Finding::default()
        };
        f.captures
            .insert("table".to_string(), format!("table_{}", i % 50));
        if i % 50 == 49 {
            // A duplicate of the previous row at the same place under the same rule.
            let prev: &Finding = &rows[i - 1];
            f.repo = prev.repo.clone();
            f.path = prev.path.clone();
            f.line = prev.line;
            f.rule_id = prev.rule_id.clone();
            f.snippet = prev.snippet.clone();
        }
        rows.push(f);
    }
    rows
}

fn run(n: usize) -> (std::time::Duration, [u64; work_count::COUNT]) {
    let rows = synthetic_report(n);
    assert_eq!(rows.len(), n);
    // One pass of the pipeline over `n` rows on its own thread under `WATCHDOG`. The rows are
    // built on the test thread; the work and the count run on the worker thread (the count is per
    // thread). Returns the pass's wall time (for the log only, never asserted) and the counts.
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let tools = ToolMap::builtin();
        // Counted from here: the rows above are made by the test, not by the code under test.
        work_count::reset();

        let t = Instant::now();
        let collapsed = collapse_identical(rows, &tools);
        let collapse_time = t.elapsed();
        assert_eq!(
            collapsed.rows.len() + collapsed.collapsed.len(),
            n,
            "rows_in == rows_out + collapsed"
        );
        assert!(!collapsed.collapsed.is_empty(), "the duplicates collapse");

        // Group per repo, as the scan does.
        let t = Instant::now();
        let mut by_repo: std::collections::BTreeMap<String, Vec<Finding>> = Default::default();
        for f in collapsed.rows {
            by_repo.entry(f.repo.clone()).or_default().push(f);
        }
        let mut alloc = SubgroupAllocator::new();
        let mut grouped: Vec<Finding> = Vec::new();
        let mut sub_nodes = Vec::new();
        for (_repo, repo_rows) in by_repo {
            let n = repo_rows.len();
            let (g, nodes) = group_semantic(repo_rows, &[], &tools, &mut alloc);
            assert_eq!(g.len(), n, "grouping returns every row");
            grouped.extend(g);
            sub_nodes.extend(nodes);
        }
        let group_time = t.elapsed();

        let t = Instant::now();
        let mut report = crate::onboard::build_report(
            vec!["acme/svc0".into(), "acme/svc1".into(), "acme/svc2".into()],
            Vec::new(),
            1,
            grouped,
        );
        report.tree = Some(ReviewTree {
            nodes: sub_nodes,
            ..ReviewTree::default()
        });
        report.attach_tree();
        report.assign_site_keys();
        let tree_time = t.elapsed();

        let counts = work_count::counts();
        let _ = done.send((
            report,
            collapsed.collapsed.len(),
            counts,
            collapse_time,
            group_time,
            tree_time,
        ));
    });
    let (report, collapsed, counts, collapse_time, group_time, tree_time) =
        finished.recv_timeout(WATCHDOG).unwrap_or_else(|e| match e {
            std::sync::mpsc::RecvTimeoutError::Timeout => {
                panic!("{n} rows did not finish within the {WATCHDOG:?} watchdog")
            }
            std::sync::mpsc::RecvTimeoutError::Disconnected => {
                panic!("{n} rows: the worker thread panicked before finishing")
            }
        });

    let tree = report.tree.as_ref().unwrap();
    // Full coverage and uniqueness: the union of every node's members is exactly the row keys,
    // no key is in two nodes and none in zero.
    super::tree_tests::assert_tree_covers_rows(&report.findings, tree);
    assert_eq!(
        report.findings.len(),
        n - n / 50,
        "rows_out == rows_in - collapsed"
    );
    assert!(report.findings.iter().all(|f| f.group_path.len() == 3));
    let total = collapse_time + group_time + tree_time;
    eprintln!(
        "{n}-row scale: collapse {collapse_time:?}, group {group_time:?}, tree+keys {tree_time:?}, total {total:?}; \
         {} rows out, {collapsed} collapsed, {} nodes",
        report.findings.len(),
        tree.nodes.len()
    );
    eprintln!("{n}-row scale work: {counts:?}");
    (total, counts)
}

/// The room a count gets over exactly twice the count at half the rows. Each count is a straight
/// line in the rows plus a small intercept: measured on the code as it stands, the largest
/// overshoot over twice the half-size count is 1,167 for the grouping pair tests (153,673 against
/// 2 x 76,253), then 441 for `write_links`, 123 for the collapse and 0 for the keying. The
/// `group_semantic` and tree assembly counts and the whole-pipeline total come in slightly under
/// twice because of a positive intercept. 1,500 is the largest overshoot with about a quarter to
/// spare. It is a fixed number, not a share of the count, so it cannot grow into the room a light
/// quadratic needs.
const FIXED_ALLOWANCE: u64 = 1_500;

/// Nothing in the review tree is quadratic, counted rather than timed (#1174). The argument is the
/// work counted at `ROWS / 4`, `ROWS / 2` and `ROWS` rows. Two checks, each on the exact counts,
/// which do not move with the load of the machine:
///
/// 1. Doubling the rows at most doubles the count, plus [`FIXED_ALLOWANCE`]. A quadratic more
///    than doubles it twice over (4 times), far past the allowance.
/// 2. The count the SECOND doubling adds is at most 2 percent over twice what the first doubling
///    added. A count `a * n + b` adds `a * n` then `2 * a * n` whatever `b` is, so a fixed
///    allowance cannot hide a growth in the step itself; a count with an `n * n` part adds four
///    times as much the second time.
fn assert_linear(site: &str, [smallest, middle, largest]: [u64; 3]) {
    assert!(
        smallest > 0,
        "{site}: nothing was counted at the smallest size, so nothing was proved"
    );
    assert!(
        middle <= 2 * smallest + FIXED_ALLOWANCE,
        "{site}: the count grew faster than linearly: {smallest} at {} rows, {middle} at {} rows",
        ROWS / 4,
        ROWS / 2
    );
    assert!(
        largest <= 2 * middle + FIXED_ALLOWANCE,
        "{site}: the count grew faster than linearly: {middle} at {} rows, {largest} at {ROWS} rows",
        ROWS / 2
    );
    let first_step = middle.saturating_sub(smallest);
    let second_step = largest.saturating_sub(middle);
    assert!(
        second_step * 50 <= first_step * 102,
        "{site}: the second doubling added {second_step}, more than twice the {first_step} the \
         first added ({smallest}, {middle}, {largest} at {}, {} and {ROWS} rows)",
        ROWS / 4,
        ROWS / 2
    );
}

#[test]
fn thirty_thousand_rows_collapse_group_and_build_a_tree_in_linear_work() {
    let (_, quarter) = run(ROWS / 4);
    let (_, half) = run(ROWS / 2);
    let (full_time, full) = run(ROWS);
    let sites = work_count::Site::ALL.map(work_count::Site::label);
    for (k, site) in sites.iter().enumerate() {
        assert_linear(site, [quarter[k], half[k], full[k]]);
    }
    let total = work_count::TOTAL;
    assert_linear(
        "whole pipeline total",
        [quarter[total], half[total], full[total]],
    );
    // Not a speed check: a watchdog far above the time it takes (about 15 s in a debug build),
    // which only stops a run that hangs. The growth is proved by the counts above, never by a
    // clock, so a loaded machine cannot fail it.
    // The pass time is logged by `run`; the 600 s watchdog is the only time bound (#1021).
    let _ = full_time;
}

/// The counts of a made-up cost `cost(rows)` at the three sizes the scale test runs.
fn counts_of(cost: impl Fn(u64) -> u64) -> [u64; 3] {
    [ROWS / 4, ROWS / 2, ROWS].map(|n| cost(n as u64))
}

#[test]
fn a_straight_line_with_the_measured_intercept_is_linear() {
    // The grouping's own counts: 5.1613 per row less 1,167.
    assert_linear(
        "line",
        counts_of(|n| (n * 51_613 / 10_000).saturating_sub(1_167)),
    );
    assert_linear("flat", counts_of(|_| 40));
}

#[test]
#[should_panic(expected = "grew faster than linearly")]
fn a_light_quadratic_part_fails_the_count() {
    // The same line plus one comparison per million row pairs (56, 225 and 900 on the three
    // sizes): about 0.6 percent of the work at the largest size.
    assert_linear(
        "light",
        counts_of(|n| (n * 51_613 / 10_000).saturating_sub(1_167) + n * n / 1_000_000),
    );
}

#[test]
#[should_panic(expected = "grew faster than linearly")]
fn comparing_every_row_with_every_other_row_fails_the_count() {
    assert_linear("every pair", counts_of(|n| n * n / 2));
}

#[test]
#[should_panic(expected = "the second doubling added")]
fn a_step_that_doubles_again_inside_the_allowance_fails_the_step_check() {
    // A low-slope count, like the collapse's: 100, 300 and 800 rows' worth of work. Every doubling
    // stays under twice the count plus the allowance (300 <= 1,700 and 800 <= 2,100), so the first
    // check passes it. The first doubling adds 200 and the second adds 500, more than the 400 a
    // straight line adds, so only the step check catches it.
    assert_linear("low slope", [100, 300, 800]);
}
