//! Places of a way that is always wrong are mended one after the other, over one or more runs of
//! "Rescan changes" (#1839). The report and the sheet "Rules checked" are then those of a full
//! inspection of the same code.

use std::path::Path;
use std::sync::Arc;

use super::rescan_judgment_tests::*;
use super::rescan_not_read_tests::{cells_of, CHECKED_ID, PARAMS, RAW_ID};
use super::rescan_one_story_tests::*;
use super::rescan_tests::{inspect_in_full, rig};
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::cockpit_stop_resume_tests::StandIn;
use crate::onboard::ScanReport;
use crate::test_git::{commit_all, write_file};

/// An option of a rule and the start of a line that follows it.
type Way = (&'static str, &'static str);
/// Files with the way of each of their lines.
type Code<'a> = &'a [(&'a str, &'a [Way])];

fn write(dir: &Path, code: Code) {
    for (path, ways) in code {
        let lines = ways.iter().enumerate();
        let lines = lines.map(|(i, (_, call))| format!("export const id{i} = {call}\"id\");\n"));
        let text: String = lines.collect();
        write_file(dir, path, &format!("{text}// {path}\n"));
    }
    commit_all(dir, "the routes");
}

/// Where the report `after` of a rescan and the one of a full inspection differ about `rule`.
async fn differences(rule: &str, after: &ScanReport, full: &ScanReport) -> Vec<String> {
    let rows = |report: &ScanReport| {
        let of_the_rule = report.findings.iter().filter(|f| f.rule_id == rule);
        let mut rows: Vec<_> = of_the_rule
            .map(|f| {
                let place = (f.path.clone(), f.line, f.snippet.clone());
                (
                    place,
                    f.severity.clone(),
                    f.in_test,
                    f.needs_review,
                    f.detail.clone(),
                )
            })
            .collect();
        rows.sort();
        rows
    };
    let mut found = Vec::new();
    let (is, should) = (rows(after), rows(full));
    if is != should {
        found.push(format!("{is:#?}\nin full:\n{should:#?}"));
    }
    let (is, should) = (cells_of(after, rule).await, cells_of(full, rule).await);
    if is[..3] != should[..3] {
        found.push(format!("{is:?}, in full: {should:?}"));
    }
    if !crate::conventions::split_rules_without_choice(&after.conventions).is_empty() {
        found.push("somebody has to choose a way".to_string());
    }
    found
}

/// The reports of a rescan after each of `steps`, and of a full inspection after the last one.
async fn rescanned(
    rule: &'static str,
    ways: &[Way],
    before: Code<'_>,
    steps: &[Code<'_>],
) -> (Vec<ScanReport>, ScanReport) {
    let agent = || Arc::new(StandIn::counting(rule, ways));
    let rig = rig();
    write(&rig.fx.checkout, before);
    select_with_the_agent(&rig, &[rule]);
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    let mut rescans = Vec::new();
    for step in steps {
        write(&rig.fx.checkout, step);
        rescans.push(with_agent_override(agent(), rescan(&rig)).await);
    }
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    (rescans, latest(&rig))
}

/// After each rescan nobody has to choose a way first.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn mending_a_way_that_is_always_wrong_tells_what_a_full_inspection_tells() {
    const A: &str = "src/a.ts";
    const B: &str = "src/b.ts";
    const C: &str = "src/c.ts";
    const TEST: &str = "src/c.test.ts";
    const TWO_WRONG: &[(&str, &str)] = &[RAW_ID, RAW_ID];
    let cases: [(&str, Code, &[Code]); 4] = [
        (
            "one place of a file is mended",
            &[(A, TWO_WRONG), (B, TWO_WRONG), (C, TWO_WRONG)],
            &[&[(C, &[CHECKED_ID, RAW_ID])], &[("src/d.ts", &[])]],
        ),
        (
            "all are mended",
            &[(A, &[RAW_ID]), (B, &[RAW_ID]), (C, &[RAW_ID])],
            &[&[(A, &[CHECKED_ID]), (B, &[CHECKED_ID]), (C, &[CHECKED_ID])]],
        ),
        (
            "half of them are mended",
            &[(A, TWO_WRONG), (B, TWO_WRONG)],
            &[&[(A, &[CHECKED_ID, CHECKED_ID])], &[("src/d.ts", &[])]],
        ),
        (
            "one that is left is in a test file",
            &[(A, &[RAW_ID]), (B, &[RAW_ID]), (TEST, &[RAW_ID])],
            &[
                &[(A, &[CHECKED_ID]), (B, &[CHECKED_ID])],
                &[("src/e.ts", &[])],
            ],
        ),
    ];
    let mut wrong = Vec::new();
    for (what, before, steps) in cases {
        // No later step touches a route, so one full inspection is the measure of all of them.
        let (rescans, full) = rescanned(PARAMS, &[CHECKED_ID, RAW_ID], before, steps).await;
        for (n, after) in rescans.iter().enumerate() {
            let found = differences(PARAMS, after, &full).await;
            wrong.extend(found.iter().map(|d| format!("{what}, rescan {n}: {d}")));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const EXPRESS: &str = "JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1";

/// Two of four places are mended, then the other two. The first rescan goes by the rule's default.
/// The second finds the other accepted way everywhere, or a mix of the two. It reads the first files,
/// since the row about a way stands at the first place that was read.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn mending_in_two_rescans_tells_what_a_full_inspection_tells() {
    const BY_HAND: Way = ("parse-in-handler", "params.byHand(");
    let rules: [(&'static str, [Way; 3]); 2] = [
        (PARAMS, [CHECKED_ID, BY_HAND, RAW_ID]),
        (
            EXPRESS,
            [
                (
                    "errors-flow-to-one-central-error-handling-middleware",
                    "errors.next(",
                ),
                (
                    "each-route-handles-its-own-errors-with-local-try",
                    "errors.answer(",
                ),
                (
                    "errors-in-a-route-leave-the-request-without-an-answer",
                    "errors.lose(",
                ),
            ],
        ),
    ];
    let mut wrong = Vec::new();
    for (rule, ways) in rules {
        let [default, other, always_wrong] = ways;
        let before = ["src/a.ts", "src/b.ts", "src/c.ts", "src/d.ts"].map(|p| (p, [always_wrong]));
        let before = before.each_ref().map(|(p, ways)| (*p, &ways[..]));
        for (what, first, second) in [
            ("the other way", [other], [other]),
            ("a mix, the default first", [default], [other]),
            ("a mix, the default last", [other], [default]),
        ] {
            let steps: [Code; 2] = [
                &[("src/c.ts", &first), ("src/d.ts", &first)],
                &[("src/a.ts", &second), ("src/b.ts", &second)],
            ];
            let (rescans, full) = rescanned(rule, &ways, &before, &steps).await;
            let found = differences(rule, &rescans[1], &full).await;
            wrong.extend(found.iter().map(|d| format!("{rule}, {what}: {d}")));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
