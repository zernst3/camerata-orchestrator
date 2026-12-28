//! What "Rescan changes" says where the AI review had nothing to read again (#1839): of a rule
//! whose files did not change, and of a repository none of whose files did. It says what the
//! inspection said, in the package and in the next rescan.

use std::path::Path;
use std::sync::Arc;

use super::rescan_judgment_tests::*;
use super::rescan_one_story_tests::*;
use super::rescan_tests::{inspect_in_full, rig, Rig};
use super::test_support::REPO;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::cockpit_stop_resume_tests::StandIn;
use crate::onboard::ScanReport;
use crate::report_export::coverage_gaps::repos_without_ai_review;
use crate::test_git::{commit_all, git, write_file};
use crate::xlsx_export::vocabulary as v;

const PYTHON: &str = "PYTHON-TYPE-HINTS-1";
const TYPED: (&str, &str) = ("annotate-without-checker", "def typed(");
const UNTYPED: (&str, &str) = ("no-type-hints", "def plain(");

fn agent_of_two_languages() -> Arc<StandIn> {
    let mocks = StandIn::counting(WAYS, &[OUTSIDE, EVERYTHING]);
    Arc::new(mocks.and_counting(PYTHON, &[TYPED, UNTYPED]))
}

async fn corpus() -> camerata_rules::RuleSet {
    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    corpus
}

/// What the package says of `rule`: the result, the way chosen and the place that shows it on the
/// sheet "Rules checked", then every row about it on the sheet "Not checked".
async fn cells_of(report: &ScanReport, rule: &str) -> Vec<String> {
    let package = package_of(report, &corpus().await);
    let rules = package.column(v::RULES_CHECKED, v::H_RULE_ID);
    let at = rules.iter().position(|id| id == rule).expect("the rule");
    let mut cells: Vec<String> = [v::H_RESULT, v::H_ALTERNATIVE_APPLIED, v::H_EVIDENCE]
        .iter()
        .map(|column| package.column(v::RULES_CHECKED, column).remove(at))
        .collect();
    let not_checked = package.sheet(v::NOT_CHECKED).into_iter();
    cells.extend(
        not_checked
            .filter(|row| row.iter().any(|cell| cell == rule))
            .map(|row| row.join(" | ")),
    );
    cells
}

async fn inspected_with(rig: &Rig, files: &[(&str, String)], rules: &[&str]) -> ScanReport {
    for (path, text) in files {
        write_file(&rig.fx.checkout, path, text);
    }
    commit_all(&rig.fx.checkout, "the code");
    select_with_the_agent(rig, rules);
    with_agent_override(agent_of_two_languages(), inspect_in_full(rig)).await;
    latest(rig)
}

fn rows_about<'a>(report: &'a ScanReport, rule: &str) -> Vec<(&'a str, &'a str)> {
    let rows = report.findings.iter().filter(|f| f.rule_id == rule);
    rows.map(|f| (f.path.as_str(), f.detail.as_str())).collect()
}

/// Must-fix 1: a README changes, so no file of the rule is read again. The review's row that says
/// so is no place that departs from the way.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_readme_adds_no_problem() {
    let one_way = [("src/a.test.ts", mocks(&[OUTSIDE; 4]))];
    let a_departure = [
        ("src/a.test.ts", mocks(&[OUTSIDE; 5])),
        ("src/b.test.ts", mocks(&[EVERYTHING])),
    ];
    let two_languages = [
        ("src/a.test.ts", mocks(&[OUTSIDE; 5])),
        ("src/b.test.ts", mocks(&[EVERYTHING])),
        ("src/typed.py", "def typed(a: int) -> int:\n".repeat(4)),
    ];
    for (files, rules, found) in [
        (&one_way[..], &[WAYS][..], &["Clean"][..]),
        (&a_departure[..], &[WAYS][..], &["Found 1 place"][..]),
        (
            &two_languages[..],
            &[WAYS, PYTHON][..],
            &["Found 1 place", "Clean"][..],
        ),
    ] {
        let rig = rig();
        let before = inspected_with(&rig, files, rules).await;
        let mut said = Vec::new();
        for (rule, found) in rules.iter().zip(found) {
            let cells = cells_of(&before, rule).await;
            if *found != "Clean" {
                assert!(cells[0].starts_with(found), "{rule}: {cells:?}");
            } else {
                assert!(!cells[0].starts_with("Found"), "{rule}: {cells:?}");
                let rows = rows_about(&before, rule);
                assert!(rows[0].1.contains("consistently follows"), "{rows:?}");
            }
            said.push(cells);
        }
        // The next rescan rests on what this one saved.
        for text in ["one\n", "two\n"] {
            write_file(&rig.fx.checkout, "README.md", text);
            commit_all(&rig.fx.checkout, "the README");
            let after = rescan_with(&rig, agent_of_two_languages()).await;
            for (rule, said) in rules.iter().zip(&said) {
                assert_eq!(&cells_of(&after, rule).await, said, "{rule}, {text}");
                let (is, was) = (rows_about(&after, rule), rows_about(&before, rule));
                assert_eq!(is.len(), was.len(), "{is:?}");
                for ((path, is), (old_path, was)) in is.iter().zip(&was) {
                    assert_eq!(path, old_path);
                    // The full one adds that the convention can be adopted.
                    assert!(was.starts_with(is), "{is}\n{was}");
                }
            }
        }
    }
}

/// The three commits that leave the AI review nothing to read.
fn nothing_to_read(dir: &Path, which: &str) {
    match which {
        "a commit without a change" => {
            git(dir, &["commit", "--allow-empty", "-m", "nothing"]);
            return;
        }
        "a new image" => {
            std::fs::write(dir.join("logo.png"), [0x89, b'P', b'N', b'G', 0, 1]).unwrap();
        }
        _ => std::fs::remove_file(dir.join("src/stable.ts")).unwrap(),
    }
    commit_all(dir, which);
}

/// Must-fix 2: a rescan that has no file to read carries the AI review of every file on, so the
/// package does not say that the review did not run and the next rescan reads the changes alone.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rescan_with_nothing_to_read_is_reviewed() {
    for which in ["a commit without a change", "a new image", "a deleted file"] {
        let rig = rig();
        let files = [
            ("src/a.test.ts", mocks(&[OUTSIDE; 40])),
            ("src/b.test.ts", mocks(&[EVERYTHING; 13])),
        ];
        let before = inspected_with(&rig, &files, &[WAYS]).await;
        assert!(repos_without_ai_review(&before).is_empty());
        let sentence = "AI review (all passes)";
        let not_checked = |report: &ScanReport, corpus: &camerata_rules::RuleSet| {
            let rows = package_of(report, corpus).sheet(v::NOT_CHECKED).into_iter();
            let rows = rows.map(|row| row.join(" | "));
            rows.filter(|row| row.contains(sentence))
                .collect::<Vec<_>>()
        };
        let corpus = corpus().await;

        nothing_to_read(&rig.fx.checkout, which);
        let nobody = agent();
        let after = with_agent_override(nobody.clone(), rescan(&rig)).await;
        assert!(nobody.seen().is_empty(), "{which}: no file is read again");
        assert_eq!(after.provenance.audit_model, None, "{which}");
        assert!(repos_without_ai_review(&after).is_empty(), "{which}");
        let rows = not_checked(&after, &corpus);
        assert!(rows.is_empty(), "{which}: {rows:?}");
        if which == "a new image" {
            // Nothing was counted in it, so every count is as it was.
            let (mut is, mut was) = (said_of_the_ways(&after), said_of_the_ways(&before));
            is.sort();
            was.sort();
            assert_eq!(is, was);
        }

        // The next one carries on what this one carried on. `rescan` checks that files were.
        write_file(&rig.fx.checkout, "src/changed.ts", "export {};\n");
        commit_all(&rig.fx.checkout, "one change");
        let next = rescan_with(&rig, agent()).await;
        assert_eq!(next.ledger.incremental().unwrap().changed, 1, "{which}");
        let said = next.message.clone().unwrap_or_default();
        assert!(!said.contains("incomplete"), "{which}: {said}");
        assert!(repos_without_ai_review(&next).is_empty(), "{which}");

        // A review that did not run still says so, whatever the run carried on.
        let mut blocked = after.clone();
        blocked.ai_blocked_reason = Some("not allowed".to_string());
        assert_eq!(repos_without_ai_review(&blocked), [REPO], "{which}");
        let mut off = after.clone();
        off.ledger = Default::default();
        assert_eq!(repos_without_ai_review(&off), [REPO], "{which}");
        assert!(!not_checked(&off, &corpus).is_empty(), "{which}");
    }
}

/// An inspection whose AI review did not run stays one: the package says so, and a rescan with no
/// change to read reads the whole repository instead of carrying nothing on as reviewed.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_review_that_did_not_run_is_not_carried_on() {
    let rig = rig();
    let files = [("src/a.test.ts", mocks(&[OUTSIDE; 4]))];
    let mut report = inspected_with(&rig, &files, &[WAYS]).await;
    report.provenance.audit_model = None;
    assert_eq!(repos_without_ai_review(&report), [REPO]);
    // One of two repositories was read in full and no model was asked: nobody reviewed that one.
    report
        .ledger
        .record_incremental(crate::scan_ledger::IncrementalCarry {
            carried_files: report.ledger.input().files_scanned - 1,
            judgments_carried: true,
            conventions_carried: true,
            ..Default::default()
        });
    assert_eq!(repos_without_ai_review(&report), [REPO]);
    let store = &rig.fx.state.inspections;
    assert!(store
        .update_latest_report(&rig.fx.project_id, report)
        .unwrap());
    git(
        &rig.fx.checkout,
        &["commit", "--allow-empty", "-m", "nothing"],
    );
    let agent = agent();
    let started = super::rescan::rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO);
    let outcome = with_agent_override(agent.clone(), async {
        let outcome = started.await.expect("the delta starts");
        let super::rescan::RescanOutcome::Started { job_id, .. } = &outcome else {
            panic!("expected a job, got {outcome:?}");
        };
        super::rescan_tests::wait_for_job(&rig.fx, job_id).await
    })
    .await;
    assert_eq!(outcome, "done");
    assert!(!agent.seen().is_empty(), "every file is read");
    assert!(latest(&rig).ledger.incremental().is_none());
}

/// Counted places that nobody listed are of the earlier inspection after a file is gone, but what
/// most of the code does is still known when the listed ones settle it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn most_of_the_code_still_follows_what_enough_listed_places_show() {
    let rig = rig();
    let files = [
        ("src/a.test.ts", mocks(&[OUTSIDE; 12])),
        ("src/b.test.ts", mocks(&[EVERYTHING])),
    ];
    let before = inspected_with(&rig, &files, &[WAYS]).await;
    delete_and_commit(&rig, "src/stable.ts");
    let after = with_agent_override(agent(), rescan(&rig)).await;
    let record = after.conventions.iter().find(|c| c.rule_id == WAYS);
    assert!(record.unwrap().counted_earlier, "ten of the 12 are listed");
    let said = said_of_the_ways(&after);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].1.contains("Most of the code follows \""),
        "{said:?}"
    );
    assert_eq!(said, said_of_the_ways(&before));
}

/// The sheet "Rules checked" gives the way chosen for a rule and the place that shows it, and "Not
/// checked" how many files a rule for one language was checked against. After a rescan they say
/// what a full inspection of the same code says.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_way_chosen_and_the_files_checked_are_those_of_the_repository() {
    let rig = rig();
    let dir = rig.fx.checkout.clone();
    let files = [
        ("src/a.test.ts", mocks(&[OUTSIDE])),
        ("src/b.test.ts", mocks(&[OUTSIDE; 4])),
        ("src/typed.py", "def typed(a: int) -> int:\n".repeat(3)),
        (
            "src/typed_too.py",
            "def typed(b: int) -> int:\n".to_string(),
        ),
    ];
    let rules = [WAYS, PYTHON];
    let before = inspected_with(&rig, &files, &rules).await;
    let changes: [(&str, &dyn Fn()); 4] = [
        ("another language", &|| {
            write_file(&dir, "README.md", "# The app\n");
        }),
        ("a file of the rule", &|| {
            write_file(&dir, "src/changed.ts", "export const a = 3;\n");
        }),
        ("the file that shows the way", &|| {
            std::fs::remove_file(dir.join("src/a.test.ts")).unwrap();
        }),
        ("a new file with another place", &|| {
            write_file(&dir, "src/c.test.ts", &mocks(&[OUTSIDE; 2]));
        }),
    ];
    let mut rescanned = Vec::new();
    for (what, change) in &changes {
        change();
        commit_all(&dir, what);
        with_agent_override(agent_of_two_languages(), rescan(&rig)).await;
        rescanned.push(latest(&rig));
    }
    for rule in rules {
        let was = cells_of(&before, rule).await;
        assert!(!was[1].is_empty() && !was[2].is_empty(), "{was:?}");
        if rule == WAYS {
            assert!(
                was[3].contains("Checked 5 of 9 files (all files)"),
                "{was:?}"
            );
        }
        assert_eq!(cells_of(&rescanned[0], rule).await, was, "{rule}");
    }
    let gone = cells_of(&rescanned[2], WAYS).await;
    assert!(gone[2].starts_with("src/b.test.ts:"), "{gone:?}");

    with_agent_override(agent_of_two_languages(), inspect_in_full(&rig)).await;
    let full = latest(&rig);
    let last = rescanned.last().unwrap();
    for rule in rules {
        assert_eq!(cells_of(last, rule).await, cells_of(&full, rule).await);
    }
    let sites = |report: &ScanReport| {
        let recs = report.recommendations.values();
        let mut all: Vec<_> = recs
            .map(|r| {
                let says = r.recommendation_reasoning.clone();
                (r.rule_id.clone(), r.assessed_sites, r.other_sites, says)
            })
            .collect();
        all.sort();
        all
    };
    assert_eq!(sites(last), sites(&full));
}

/// The evidence of the AI review is its own words. It goes with every file that it names, whatever
/// form it has, and another place that was counted is given.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn evidence_goes_with_every_file_it_names() {
    const PLACE: &str = "src/a.test.ts";
    let mut wrong = Vec::new();
    for form in [
        "src/a.test.ts:1-2: mocks the mailer",
        "src/a.test.ts",
        "`src/a.test.ts:1`: mocks the mailer",
        "src/a.test.ts:1 (mocks the mailer)",
        "src/b.test.ts:1, src/a.test.ts:1",
    ] {
        for is_deleted in [true, false] {
            let rig = rig();
            let files = [
                (PLACE, mocks(&[OUTSIDE])),
                ("src/b.test.ts", mocks(&[OUTSIDE; 4])),
            ];
            let mut before = inspected_with(&rig, &files, &[WAYS]).await;
            // A rescan reads the second list, and a package the first.
            let by_rule = before.recommendations.values_mut();
            for rec in by_rule.chain(&mut before.recommendations_by_repo) {
                rec.evidence = Some(form.to_string());
            }
            assert_eq!(cells_of(&before, WAYS).await[2], form.replace('`', ""));
            let store = &rig.fx.state.inspections;
            assert!(store
                .update_latest_report(&rig.fx.project_id, before)
                .unwrap());

            if is_deleted {
                delete_and_commit(&rig, PLACE);
            } else {
                write_file(&rig.fx.checkout, PLACE, "export const none = 1;\n");
                commit_all(&rig.fx.checkout, "the place is gone");
            }
            for which in ["first", "next"] {
                let after = with_agent_override(agent(), rescan(&rig)).await;
                let evidence = cells_of(&after, WAYS).await.remove(2);
                if evidence.contains(PLACE) || !evidence.starts_with("src/b.test.ts:") {
                    wrong.push(format!(
                        "{form}, deleted: {is_deleted}, {which}: {evidence}"
                    ));
                }
                write_file(&rig.fx.checkout, "README.md", which);
                commit_all(&rig.fx.checkout, "the README");
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Nobody recorded what the earlier inspection made of the rule, so no rescan counts the files
/// that did not change.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn files_that_nobody_recorded_are_not_counted_as_checked() {
    let rig = rig();
    let files = [("src/a.test.ts", mocks(&[OUTSIDE; 4]))];
    let mut before = inspected_with(&rig, &files, &[WAYS]).await;
    before
        .ledger
        .record_incremental(crate::scan_ledger::IncrementalCarry {
            carried_files: 3,
            judgments_carried: false,
            conventions_carried: true,
            ..Default::default()
        });
    let store = &rig.fx.state.inspections;
    assert!(store
        .update_latest_report(&rig.fx.project_id, before)
        .unwrap());
    for text in [
        "export const a = 3;\n",
        "export const a = 4;\n",
        "export const a = 5;\n",
    ] {
        write_file(&rig.fx.checkout, "src/changed.ts", text);
        write_file(&rig.fx.checkout, "README.md", text);
        commit_all(&rig.fx.checkout, "a file of the rule and another one");
        let after = rescan_with(&rig, agent()).await;
        let said = cells_of(&after, WAYS).await.join("\n");
        assert!(said.contains("did not record"), "{said}");
        assert!(
            said.contains("changed since the earlier inspection"),
            "{said}"
        );
        assert!(!said.contains("(all files)"), "{said}");
    }
}

const PARAMS: &str = "ARCH-TYPED-PATH-PARAMS-1";
const CHECKED_ID: (&str, &str) = ("typed-extraction", "params.typed(");
/// Always wrong.
const RAW_ID: (&str, &str) = ("raw-strings-throughout", "params.raw(");

/// The app does it a way that is always wrong, which is one row at one place. When that file is
/// deleted, and when the app then leaves that way, a rescan has the rows of a full inspection.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_way_that_is_always_wrong_has_the_rows_of_a_full_inspection() {
    let rig = rig();
    let dir = rig.fx.checkout.clone();
    let route = |(_, call): (&str, &str)| format!("export const id = {call}\"id\");\n");
    let agent = || Arc::new(StandIn::counting(PARAMS, &[CHECKED_ID, RAW_ID]));
    for name in ["a", "b", "c", "d"] {
        write_file(&dir, &format!("src/{name}.ts"), &route(RAW_ID));
    }
    commit_all(&dir, "the routes");
    select_with_the_agent(&rig, &[PARAMS]);
    with_agent_override(agent(), inspect_in_full(&rig)).await;

    let rows = |report: &ScanReport| {
        let of_the_rule = report.findings.iter().filter(|f| f.rule_id == PARAMS);
        let mut rows: Vec<_> = of_the_rule
            .map(|f| {
                let kind = format!("{:?}", f.kind);
                (f.path.clone(), f.severity.clone(), f.needs_review, kind)
            })
            .collect();
        rows.sort();
        rows
    };
    let paths = |report: &ScanReport| -> Vec<String> {
        rows(report).into_iter().map(|(path, ..)| path).collect()
    };
    assert_eq!(paths(&latest(&rig)), ["src/a.ts"]);

    std::fs::remove_file(dir.join("src/a.ts")).unwrap();
    commit_all(&dir, "a route is gone");
    let deleted = with_agent_override(agent(), rescan(&rig)).await;
    assert_eq!(paths(&deleted), ["src/b.ts"]);
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    assert_eq!(rows(&deleted), rows(&latest(&rig)));

    write_file(&dir, "src/b.ts", &route(CHECKED_ID));
    write_file(&dir, "src/c.ts", &route(CHECKED_ID));
    write_file(&dir, "src/e.ts", &route(RAW_ID));
    commit_all(&dir, "two routes are mended and a new one is wrong");
    let left = with_agent_override(agent(), rescan(&rig)).await;
    for path in ["src/d.ts", "src/e.ts"] {
        assert!(
            paths(&left).contains(&path.to_string()),
            "{:?}",
            rows(&left)
        );
    }
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    let full = latest(&rig);
    let of_places = |report: &ScanReport| {
        let mut rows = rows(report);
        rows.retain(|(path, ..)| !path.is_empty());
        rows
    };
    assert_eq!(of_places(&left), of_places(&full));
}

/// Wrong places are mended one after the other. After each rescan the problems and the sheet "Rules
/// checked" are those of a full inspection of the same code, and nobody has to choose a way first.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn mending_a_way_that_is_always_wrong_tells_what_a_full_inspection_tells() {
    type Code<'a> = &'a [(&'a str, &'a [(&'static str, &'static str)])];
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
    let agent = || Arc::new(StandIn::counting(PARAMS, &[CHECKED_ID, RAW_ID]));
    let write = |dir: &Path, code: Code| {
        for (path, ways) in code {
            let lines = ways.iter().enumerate();
            let lines =
                lines.map(|(i, (_, call))| format!("export const id{i} = {call}\"id\");\n"));
            let text: String = lines.collect();
            write_file(dir, path, &format!("{text}// {path}\n"));
        }
        commit_all(dir, "the routes");
    };
    let problems = |report: &ScanReport| {
        let of_the_rule = report.findings.iter().filter(|f| f.rule_id == PARAMS);
        let mut rows: Vec<_> = of_the_rule
            .map(|f| {
                let place = (f.path.clone(), f.line);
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
    let mut wrong = Vec::new();
    for (what, before, steps) in cases {
        let rig = rig();
        write(&rig.fx.checkout, before);
        select_with_the_agent(&rig, &[PARAMS]);
        with_agent_override(agent(), inspect_in_full(&rig)).await;
        let mut rescans = Vec::new();
        for step in steps {
            write(&rig.fx.checkout, step);
            rescans.push(with_agent_override(agent(), rescan(&rig)).await);
        }
        // No later step touches a route, so one full inspection is the measure of all of them.
        with_agent_override(agent(), inspect_in_full(&rig)).await;
        let full = latest(&rig);
        for (n, after) in rescans.iter().enumerate() {
            let (is, should) = (problems(after), problems(&full));
            if is != should {
                wrong.push(format!(
                    "{what}, rescan {n}:\n{is:#?}\nin full:\n{should:#?}"
                ));
            }
            let (is, should) = (cells_of(after, PARAMS).await, cells_of(&full, PARAMS).await);
            if is[..3] != should[..3] {
                wrong.push(format!("{what}, rescan {n}: {is:?}, in full: {should:?}"));
            }
            if !crate::conventions::split_rules_without_choice(&after.conventions).is_empty() {
                wrong.push(format!("{what}, rescan {n}: somebody has to choose a way"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
