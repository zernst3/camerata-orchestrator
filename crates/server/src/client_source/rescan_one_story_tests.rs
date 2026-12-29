//! "Rescan changes" tells one story (#1839): no row of the changed files contradicts what the
//! inspection says of the whole repository, and nothing reads as clean that nobody checked.

use std::sync::Arc;

use super::rescan_judgment_tests::*;
use super::rescan_tests::{first_inspection, inspect_in_full, rig, Rig};
use super::test_support::REPO;
use crate::ai_audit::agent_finder::reply::{
    FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_SURE_CAPTURE,
};
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::cockpit_stop_resume_tests::StandIn;
use crate::onboard::{Finding, ScanReport, PRODUCED_TIER_CAPTURE};
use crate::scan_ledger::RuleTier;
use crate::test_git::{commit_all, write_file};

/// The two ways of [`WAYS`], and the line of a test that follows each.
pub(super) const OUTSIDE: (&str, &str) = (
    "mocks-replace-external-boundaries-not-own-domain-logic",
    "mock(\"mailer\")",
);
pub(super) const EVERYTHING: (&str, &str) =
    ("mocks-used-liberally-for-any-dependency", "mock(\"./own\")");

pub(super) fn agent() -> Arc<StandIn> {
    Arc::new(StandIn::counting(WAYS, &[OUTSIDE, EVERYTHING]))
}

/// A test file with one mock for each of `ways`.
pub(super) fn mocks(ways: &[(&str, &str)]) -> String {
    let lines = ways.iter().map(|(_, line)| format!("vi.{line};\n"));
    lines.collect()
}

/// A problem of [`PROBLEM_RULE`] that the reviewer only asked about, as an inspection saved it
/// whose code still raised such a row to critical.
fn question(path: &str) -> Finding {
    let mut f = Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line: 1,
        rule_id: PROBLEM_RULE.to_string(),
        severity: "critical".to_string(),
        snippet: "vi.mock".to_string(),
        detail: "Open to everyone: Any unauthenticated caller can delete every order.".to_string(),
        located: true,
        ..Finding::default()
    };
    let captures = [
        (PRODUCED_TIER_CAPTURE, "semantic"),
        (FINDER_PIECE_CAPTURE, "joints"),
        (FINDER_PROBLEM_CAPTURE, "9"),
        (FINDER_SURE_CAPTURE, "unsure"),
    ];
    for (name, value) in captures {
        f.captures.insert(name.to_string(), value.to_string());
    }
    let why = "Severity floor: unauthenticated access is always Critical.";
    crate::ai_audit::record_severity_adjustment(&mut f, "low", "critical", why);
    f
}

const PROBLEM_RULE: &str = CLEAN;

pub(super) async fn rescan_with(rig: &Rig, agent: Arc<StandIn>) -> ScanReport {
    let report = with_agent_override(agent.clone(), rescan(rig)).await;
    assert_eq!(agent.seen().len(), 1, "the changed files were read");
    report
}

/// The rows about the ways: the file, and what it says.
pub(super) fn said_of_the_ways(report: &ScanReport) -> Vec<(&str, &str)> {
    let rows = report.findings.iter();
    rows.filter(|f| f.repo == REPO && f.rule_id == WAYS)
        .map(|f| (f.path.as_str(), f.detail.as_str()))
        .collect()
}

/// The project's rules are `rules` too, and the Agent finder looks for them.
pub(super) fn select_with_the_agent(rig: &Rig, rules: &[&str]) {
    let projects = &rig.fx.state.projects;
    projects
        .update(&rig.fx.project_id, |p| {
            p.review.finder = camerata_api_types::project::ProjectFinder::Agent;
            for rule in rules {
                p.ruleset.selections.push(crate::project::RuleSelection {
                    rule_id: rule.to_string(),
                    ..Default::default()
                });
            }
        })
        .unwrap();
}

/// A commit that only deletes files: no file is read again, and the rescan says of the way what a
/// full inspection says, in the report and in the package.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_commit_that_only_deletes_files_keeps_the_row_about_the_way() {
    use camerata_api_types::audit::FindingKind;
    let file = |way: &str, n: usize| format!("src/{way}{n}.test.ts");
    for (outside, everything, gone) in [
        // The file whose line stood for the way.
        (6, 0, vec![file("outside", 1)]),
        // The only file that does it another way.
        (6, 1, vec![file("everything", 1)]),
        // Most of the files with the way of the code.
        (4, 2, (1..=3).map(|n| file("outside", n)).collect()),
    ] {
        let rig = rig();
        let dir = &rig.fx.checkout;
        for (way, name, n) in [
            (OUTSIDE, "outside", outside),
            (EVERYTHING, "everything", everything),
        ] {
            for i in 1..=n {
                write_file(dir, &file(name, i), &mocks(&[way]));
            }
        }
        commit_all(dir, "tests with mocks");
        select_with_the_agent(&rig, &[WAYS]);
        with_agent_override(agent(), inspect_in_full(&rig)).await;
        // The next incremental inspection reads the counts from the saved cache.
        let cache = rig.fx.state.scan_cache.get(&rig.fx.project_id).unwrap();
        let saved = cache.conventions_of(REPO).expect("counts are saved");
        assert!(saved.iter().any(|c| c.rule_id == WAYS), "{saved:?}");
        for path in &gone {
            std::fs::remove_file(dir.join(path)).unwrap();
        }
        commit_all(dir, "delete");
        let nobody = agent();
        let after = with_agent_override(nobody.clone(), rescan(&rig)).await;
        assert!(nobody.seen().is_empty(), "no file is read again");
        let about: Vec<_> = after
            .findings
            .iter()
            .filter(|f| f.repo == REPO && f.rule_id == WAYS)
            .cloned()
            .collect();
        let tier = |f: &Finding| f.captures.get(PRODUCED_TIER_CAPTURE).cloned();
        assert!(
            about.iter().all(|f| tier(f).as_deref() == Some("semantic")),
            "{about:?}"
        );
        if outside == 4 {
            let split = |f: &&Finding| matches!(f.kind, Some(FindingKind::NoConvention(_)));
            assert_eq!(about.iter().filter(split).count(), 1, "{about:?}");
            assert_eq!(about.len(), 3, "and the two places: {about:?}");
            // The package waits for a decision, which this row is there for.
            continue;
        }
        assert_eq!(about.len(), 1, "{about:?}");
        assert!(
            about[0].detail.contains("consistently follows"),
            "{about:?}"
        );
        let said = package_says(&after, WAYS).await;
        with_agent_override(agent(), inspect_in_full(&rig)).await;
        let full = latest(&rig);
        let of_the_full = said_of_the_ways(&full);
        assert_eq!(of_the_full.len(), 1, "{of_the_full:?}");
        assert_eq!(of_the_full[0].0, about[0].path);
        // The full one adds that the convention can be adopted.
        assert!(
            of_the_full[0].1.starts_with(&about[0].detail),
            "{of_the_full:?}"
        );
        assert_eq!(said, package_says(&full, WAYS).await);
    }
}

/// From an inspection to the package, with a file that changed, one that was deleted, one that was
/// renamed and those that did not change.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_a_deleted_a_renamed_and_an_unchanged_file_tell_one_story() {
    let rig = rig();
    let dir = &rig.fx.checkout;
    write_file(dir, "src/kept.test.ts", &mocks(&[OUTSIDE; 4]));
    write_file(dir, "src/before.test.ts", &mocks(&[OUTSIDE]));
    write_file(dir, "src/gone.test.ts", &mocks(&[EVERYTHING]));
    write_file(dir, "src/edited.test.ts", "// No mock yet.\n");
    commit_all(dir, "tests with mocks");
    select_with_the_agent(&rig, &[WAYS, PROBLEM_RULE]);
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    let mut before = latest(&rig);
    let said = said_of_the_ways(&before);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].0, "src/gone.test.ts");
    assert!(said[0].1.contains("Most of the code follows"), "{said:?}");
    let files = [
        "src/kept.test.ts",
        "src/before.test.ts",
        "src/gone.test.ts",
        "src/edited.test.ts",
    ];
    before.findings.extend(files.map(question));
    before
        .ledger
        .record_rule(REPO, PROBLEM_RULE, RuleTier::Semantic, true, None, 0, 4);
    let store = &rig.fx.state.inspections;
    assert!(store
        .update_latest_report(&rig.fx.project_id, before)
        .unwrap());

    std::fs::rename(
        dir.join("src/before.test.ts"),
        dir.join("src/after.test.ts"),
    )
    .unwrap();
    std::fs::remove_file(dir.join("src/gone.test.ts")).unwrap();
    write_file(dir, "src/edited.test.ts", &mocks(&[EVERYTHING]));
    commit_all(dir, "change, rename and delete");
    let after = rescan_with(&rig, agent()).await;

    // The way: five places follow it, one of them in the renamed file, and the edited one departs.
    let said = said_of_the_ways(&after);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].0, "src/edited.test.ts");
    assert!(said[0].1.contains("Most of the code follows"), "{said:?}");
    let record = |report: &ScanReport| {
        let mut all = report.conventions.iter();
        let c = all.find(|c| c.repo == REPO && c.rule_id == WAYS).unwrap();
        assert_eq!(c.standard.option_id.as_deref(), Some(OUTSIDE.0));
        (
            c.standard.conforming_places,
            c.standard.departing_places,
            c.assessed_places,
        )
    };
    assert_eq!(record(&after), (5, 1, Some(6)));

    // The problems: that of the unchanged file, with the severity of today's code, and no other.
    let of_the_rule = |f: &&Finding| f.repo == REPO && f.rule_id == PROBLEM_RULE;
    let kept: Vec<_> = after.findings.iter().filter(of_the_rule).collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].path, "src/kept.test.ts");
    assert_eq!(kept[0].severity, "low");
    let piece = &kept[0].captures[FINDER_PIECE_CAPTURE];
    assert!(
        piece.starts_with("joints^"),
        "not a part of this run: {piece}"
    );
    let entry = after.ledger.rule_for_repo(PROBLEM_RULE, REPO).unwrap();
    assert_eq!(entry.findings_emitted, 1);
    for rule in [WAYS, PROBLEM_RULE] {
        let said = package_says(&after, rule).await;
        assert!(said.starts_with("Found 1 place"), "{rule}: {said}");
    }

    // The next rescan rests on the counts of this one: with the edited file mended, every place
    // follows the way.
    write_file(dir, "src/edited.test.ts", &mocks(&[OUTSIDE]));
    commit_all(dir, "one way everywhere");
    let mended = rescan_with(&rig, agent()).await;
    let said = said_of_the_ways(&mended);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].1.contains("consistently follows"), "{said:?}");
    assert_eq!(record(&mended), (6, 0, Some(6)));
}

/// A repository that holds only what no inspection can read says nothing of any rule.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_repository_without_a_readable_file_is_not_checked() {
    let rig = rig();
    let lib = rig.fx.add_repo(LIB);
    std::fs::remove_file(lib.join("lib.rs")).unwrap();
    std::fs::write(lib.join("logo.png"), [0x89, b'P', b'N', b'G', 0, 1, 2]).unwrap();
    commit_all(&lib, "only a picture");
    first_inspection(&rig).await;
    let report = latest(&rig);
    let entry = report
        .ledger
        .rule_for_repo(super::rescan_tests::RULE, LIB)
        .expect("the rule is on record");
    assert!(!entry.ran, "{entry:?}");
    let outcomes =
        crate::report_export::rule_results::RuleOutcomes::of(&report, &Default::default());
    let of_the_rule = outcomes.get(super::rescan_tests::RULE).unwrap();
    let of = |repo: &str| of_the_rule.by_repo.iter().find(|r| r.repo == repo).unwrap();
    assert!(of(LIB).gap, "{of_the_rule:?}");
    assert!(!of(REPO).gap, "{of_the_rule:?}");
    let said = package_says(&report, super::rescan_tests::RULE).await;
    assert!(
        said.contains("not checked") || said.contains("Not checked"),
        "{said}"
    );
}

/// The notes of a rescan after one changed file.
pub(super) async fn notes_after(rig: &Rig, change: impl FnOnce(&std::path::Path)) -> Vec<String> {
    change(&rig.fx.checkout);
    commit_all(&rig.fx.checkout, "one change");
    let outcome = super::rescan::rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
        .await
        .expect("the delta starts");
    let super::rescan::RescanOutcome::Started { job_id, notes, .. } = outcome else {
        panic!("expected a job, got {outcome:?}");
    };
    super::rescan_tests::wait_for_job(&rig.fx, &job_id).await;
    notes
}

/// A row of a check took in another row, and the inspection did not save which one it was.
fn with_a_row_taken_in(report: &mut ScanReport) {
    let mut f = question("src/stable.ts");
    f.captures.insert(
        PRODUCED_TIER_CAPTURE.to_string(),
        "deterministic".to_string(),
    );
    f.flagged_by.push(crate::review_tree::FlaggedBy {
        rule_id: PROBLEM_RULE.to_string(),
        tool: None,
        site_key: "another-row".to_string(),
        path: f.path.clone(),
        line: 1,
    });
    report.findings.push(f);
}

/// The note does not claim that the other row is the AI review's: it can be another row of the
/// same check. And it says nothing where every file is read anyway.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_read_again_is_explained_only_where_others_are_not() {
    let rig = rig();
    inspected(&rig, with_a_row_taken_in).await;
    let change = |dir: &std::path::Path| write_file(dir, "src/changed.ts", "export {};\n");
    let notes = notes_after(&rig, change).await;
    let of_the_file: Vec<_> = notes.iter().filter(|n| n.contains("read again")).collect();
    assert_eq!(
        of_the_file,
        [
            "acme/app: 1 file that did not change is read again, because a check's finding there \
             took in another one, which may be the AI review's."
        ]
    );

    // Another model: nothing of the inspection is reused, so no file is special.
    let mut report = latest(&rig);
    report.findings.clear();
    with_a_row_taken_in(&mut report);
    let mut key = report.ledger.ai_key().cloned().unwrap_or_default();
    key.audit_model = "another-model".to_string();
    report.ledger.record_ai_key(key);
    let store = &rig.fx.state.inspections;
    assert!(store
        .update_latest_report(&rig.fx.project_id, report)
        .unwrap());
    let change = |dir: &std::path::Path| write_file(dir, "src/changed.ts", "export const a = 1;\n");
    let notes = notes_after(&rig, change).await;
    assert!(
        !notes.iter().any(|n| n.contains("did not change is")),
        "{notes:?}"
    );
}

/// With one repository the reason stands below the result, as each repository's own line does
/// with several. The commit only deletes a file, so nothing speaks of files read again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_not_counted_as_clean_says_why_with_one_repository_too() {
    let rig = rig();
    let projects = &rig.fx.state.projects;
    projects
        .update(&rig.fx.project_id, |p| {
            p.ruleset.selections.push(crate::project::RuleSelection {
                rule_id: WAYS.to_string(),
                ..Default::default()
            });
        })
        .unwrap();
    let mut report = first_inspection(&rig).await.report;
    with_way(&mut report, followed_way("src/stable.ts"));
    let store = &rig.fx.state.inspections;
    assert!(store
        .update_latest_report(&rig.fx.project_id, report)
        .unwrap());
    delete_and_commit(&rig, "src/stable.ts");
    let after = rescan(&rig).await;
    let said = package_says(&after, WAYS).await;
    let why =
        "Nothing to report, not counted as clean\nNot counted as clean: no problem was found, \
               and what the inspection of commit ";
    assert!(said.starts_with(why), "{said}");
    assert!(!said.contains("read again"), "{said}");
}

/// A row that names no file takes today's severity too, whether a file is read again or not.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_kept_row_without_a_file_has_the_severity_of_today() {
    for is_only_deleted in [false, true] {
        let rig = rig();
        inspected(&rig, |report| report.findings.push(question(""))).await;
        let after = if is_only_deleted {
            delete_and_commit(&rig, "src/changed.ts");
            rescan(&rig).await
        } else {
            change_and_rescan(&rig).await
        };
        let mut rows = after.findings.iter().filter(|f| f.rule_id == PROBLEM_RULE);
        let row = rows.next().expect("the row is kept");
        assert_eq!((row.path.as_str(), row.severity.as_str()), ("", "low"));
        assert!(rows.next().is_none());
    }
}

/// A check and the reviewer find the same line, so the inspection has one row. It saves which row
/// took in which, and the next rescan does not read the file again to find out.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_that_a_check_took_in_is_saved_with_the_inspection() {
    let rig = rig();
    let line = "  return db.query(\"SELECT * FROM orders WHERE city = '\" + city + \"'\");";
    let code = format!(
        "export function ordersOf(req: Request, res: Response) {{\n  const city = req.query.city;\n\
         {line}\n}}\n"
    );
    write_file(&rig.fx.checkout, "src/orders.ts", &code);
    commit_all(&rig.fx.checkout, "a query");
    let projects = &rig.fx.state.projects;
    projects
        .update(&rig.fx.project_id, |p| {
            p.ruleset.selections.push(crate::project::RuleSelection {
                rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
                ..Default::default()
            });
        })
        .unwrap();
    rig.answer(
        "ordersOf",
        &serde_json::json!({
            "findings": [{
                "path": "src/orders.ts",
                "line": 3,
                "severity": "critical",
                "rule": "SEC-NO-RAW-SQL-CONCAT-1",
                "title": "The city goes into the SQL text",
                "code": line.trim(),
                "detail": "Any caller can read every order.",
            }],
            "proposed_rules": [], "needs_files": []
        }),
    );
    let report = inspect_in_full(&rig).await.report;
    let of_the_file = |f: &&Finding| f.path == "src/orders.ts";
    let rows: Vec<_> = report.findings.iter().filter(of_the_file).collect();
    assert_eq!(rows.len(), 1, "{rows:#?}");
    let taken_in = report.ledger.joined().taken_in_by(rows[0]);
    let taken_in = taken_in.expect("the inspection says which row it was");
    assert_eq!(taken_in.len(), 1, "{:#?}", rows[0]);
    let change = |dir: &std::path::Path| write_file(dir, "src/changed.ts", "export {};\n");
    let notes = notes_after(&rig, change).await;
    assert!(!notes.iter().any(|n| n.contains("read again")), "{notes:?}");
}

/// What the AI review set aside in a file that did not change is not carried on, and the rescan
/// says so. After a second one nobody knows how many there were.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rescan_says_that_set_aside_notes_are_missing() {
    let rig = rig();
    inspected(&rig, |report| {
        for path in ["src/stable.ts", "src/stable.ts", "src/changed.ts"] {
            let mut f = question(path);
            crate::engine_discard::mark(&mut f, crate::engine_discard::NO_CONVENTION);
            report.discarded.push(f);
        }
    })
    .await;
    let entry = rig.fx.state.inspections.latest(&rig.fx.project_id).unwrap();
    let short: String = entry.sha_for(REPO).unwrap().chars().take(7).collect();
    let said = |notes: Vec<String>| {
        let of_the_repo = notes.into_iter().filter(|n| n.contains("set aside"));
        of_the_repo.collect::<Vec<_>>()
    };
    let change = |dir: &std::path::Path| write_file(dir, "src/changed.ts", "export {};\n");
    assert_eq!(
        said(notes_after(&rig, change).await),
        [format!(
            "acme/app: 2 notes that the AI review set aside in files that did not change are not \
             carried on. The inspection of commit {short} has them."
        )]
    );
    let shown = latest(&rig).message.unwrap_or_default();
    assert!(
        shown.contains("2 notes that the AI review set aside"),
        "{shown}"
    );
    let change = |dir: &std::path::Path| write_file(dir, "src/changed.ts", "export const a = 1;\n");
    let again = said(notes_after(&rig, change).await);
    assert!(
        again.contains(
            &"acme/app: notes that the AI review set aside in files that did not change are not \
              carried on. The last full inspection may have them."
                .to_string()
        ),
        "{again:?}"
    );
}
