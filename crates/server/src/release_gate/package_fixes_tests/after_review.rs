//! What the review of the eight points found: a statement of who can use a problem that its text
//! denies, an upgrade named after an advisory that was ruled out, a box that starts with another
//! fix than the plan, and an order no test held.

use camerata_api_types::audit::{ConventionObservedKind, FindingKind, StandardSource};
use camerata_api_types::edits::{Edit, EditField};

use super::*;
use crate::dep_audit::DEP_AUDIT_RULE_ID;

fn confirmed(report: ScanReport) -> (Entries, AuditReportJson) {
    let all = decided(&report, |_| true, &wire("Confirmed", "read it in person"));
    written(report, &all)
}

fn in_bucket(bucket: &str) -> DispositionWire {
    DispositionWire {
        bucket: bucket.to_string(),
        ..wire("TechDebt", "planned with the client")
    }
}

// ── who can use a problem ─────────────────────────────────────────────────────────────────

#[test]
fn page_two_and_the_three_things_say_nothing_a_text_denies() {
    for said in [
        "The admin route checks the session but not the role. An unauthenticated caller gets a 401.",
        "Nobody can do this without logging in, but any role can approve its own invoice.",
    ] {
        let (entries, json) = confirmed(report_of(vec![row(
            "AI-ACCESS",
            "src/admin.ts",
            4,
            "critical",
            said,
        )]));
        let opening = &json.executive_summary.opening;
        assert!(!opening.contains("As the code reads"), "{said}: {opening}");
        let why = &json.three_things.items[0].why_here;
        assert!(!why.contains("sign in"), "{said}: {why}");
        agrees(&entries, &json);
    }
}

// ── the name of an upgrade ────────────────────────────────────────────────────────────────

pub(super) fn advisory(id: &str, fixed: &str) -> Finding {
    let mut f = row(DEP_AUDIT_RULE_ID, "package-lock.json", 0, "high", id);
    f.snippet = "lodash@4.17.0".to_string();
    f.captures.insert("advisory".to_string(), id.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), fixed.to_string());
    f
}

/// Two advisories of one package, grouped and named as an inspection stores them.
fn two_advisories() -> ScanReport {
    let mut report = report_of(vec![
        advisory("SYN-ADV-1", "4.17.21"),
        advisory("SYN-ADV-2", "4.18.0"),
    ]);
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    report
}

/// The name of the one Fix, its cause and what to do.
fn the_upgrade(entries: &Entries) -> [String; 3] {
    let plan = sheet(entries, v::FIX_PLAN);
    [v::H_FIX, v::H_WHAT_IS_WRONG, v::H_WHAT_TO_DO].map(|h| column(&plan, h)[0].clone())
}

#[test]
fn an_upgrade_is_named_by_the_advisories_that_are_left() {
    let report = two_advisories();
    let ruled_out = decided(
        &report,
        |f| f.detail.contains("SYN-ADV-2"),
        &wire("FalsePositive", "the function is not used"),
    );
    let (entries, json) = written(report, &ruled_out);
    let texts = the_upgrade(&entries);
    assert_eq!(texts[0], "Upgrade lodash from 4.17.0 to >= 4.17.21");
    assert!(texts[1].contains("4.17.21"), "{texts:?}");
    assert!(texts.iter().all(|t| !t.contains("4.18.0")), "{texts:?}");
    agrees(&entries, &json);
}

#[test]
fn a_saved_name_with_another_version_is_written_again() {
    let mut report = two_advisories();
    for node in &mut report.tree.as_mut().expect("a tree").nodes {
        node.label = node.label.replace("4.18.0", "4.17.9");
    }
    let (entries, json) = written(report, &HashMap::new());
    assert_eq!(
        the_upgrade(&entries)[0],
        "Upgrade lodash from 4.17.0 to >= 4.18.0"
    );
    agrees(&entries, &json);
}

/// The reviewer moves `f` to the group `name`.
pub(super) fn moved_to(name: &str, f: &Finding) -> Edit {
    Edit {
        id: format!("edit-{}", f.site_key),
        key: f.site_key.clone(),
        field: EditField::Subgroup,
        old: String::new(),
        new: name.to_string(),
        reason: "one upgrade".to_string(),
        by: "a reviewer".to_string(),
        at: "2026-11-04T09:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

/// The list of the app offers the names the package prints. A name that follows from a ruling is
/// one of them, so a problem moved to it joins that upgrade and makes no second one of its name.
/// The name saved before the ruling still finds its upgrade too.
#[test]
fn a_problem_moved_to_the_name_of_an_upgrade_joins_it_after_a_ruling() {
    let mut other = advisory("SYN-ADV-3", "6.2.0");
    other.snippet = "qs@6.0.1".to_string();
    let mut report = two_advisories();
    report.findings.push(other);
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    let ruled_out = decided(
        &report,
        |f| f.detail.contains("SYN-ADV-2"),
        &wire("FalsePositive", "the function is not used"),
    );
    let sealed = report.seal();
    let moved = (sealed.findings.iter().find(|f| f.snippet.starts_with("qs"))).expect("the row");
    let now = "Upgrade lodash from 4.17.0 to >= 4.17.21";
    for typed in [now, "Upgrade lodash from 4.17.0 to >= 4.18.0"] {
        let edits = [moved_to(typed, moved)];
        let reviewed = crate::report_export::apply_overlay(&sealed, &[], &edits, &[])
            .with_legacy_dispositions(ruled_out.clone());
        let (entries, json) = written_of(&reviewed, None);
        let plan = sheet(&entries, v::FIX_PLAN);
        let names = column(&plan, v::H_FIX);
        assert_eq!(names.len(), 1, "{typed}: {names:?}");
        if typed == now {
            assert_eq!(names[0], now);
        }
        agrees(&entries, &json);
    }
}

#[test]
fn the_name_a_reviewer_gave_an_upgrade_stays_and_is_never_compared() {
    let sealed = two_advisories().seal();
    let name = "Upgrade lodash to 4.18.1";
    let edits: Vec<Edit> = (sealed.findings.iter())
        .map(|f| moved_to(name, f))
        .collect();
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &edits, &[]);
    let (entries, json) = written_of(&reviewed, None);
    assert_eq!(the_upgrade(&entries)[0], name);
    agrees(&entries, &json);
}

// ── the three things are the start of the plan ────────────────────────────────────────────

/// The box starts with the plan's first fix of the code and holds the most urgent row of each.
fn box_is_the_start_of_the_plan(entries: &Entries, json: &AuditReportJson) {
    let plan = column(&sheet(entries, v::FIX_PLAN), v::H_FIX_ID);
    let three: Vec<&String> = json.three_things.items.iter().map(|i| &i.fix_id).collect();
    assert_eq!(three, plan.iter().take(three.len()).collect::<Vec<_>>());
    agrees(entries, json);
}

#[test]
fn two_problems_on_one_line_do_not_turn_the_box_round() {
    let of = |rule: &str, path: &str, effort: &str, words: &str| Finding {
        effort: Some(effort.to_string()),
        ..row(rule, path, 5, "high", words)
    };
    let (a, b) = ("The search is callable by anyone", "The total is wrong");
    let (entries, json) = confirmed(report_of(vec![
        of("AI-SYN-A", "src/f3.ts", "high", a),
        of("AI-SYN-A", "src/f7.ts", "high", a),
        of("AI-SYN-B", "src/f3.ts", "low", b),
        of("AI-SYN-B", "src/f9.ts", "low", b),
    ]));
    assert_eq!(json.three_things.items[0].path, "src/f3.ts");
    assert!(json.three_things.items[0].headline.contains("search"));
    box_is_the_start_of_the_plan(&entries, &json);
}

#[test]
fn a_critical_problem_set_to_later_on_a_line_that_is_first_leads_the_box() {
    let report = report_of(vec![
        row(
            "SYN-A-1",
            "src/pay.ts",
            5,
            "critical",
            "The amount is taken from the page",
        ),
        row("SYN-B-1", "src/pay.ts", 5, "high", "The total is wrong"),
        row("SYN-C-1", "src/list.ts", 9, "high", "The list has no limit"),
    ]);
    let mut decisions = decided(&report, |_| true, &wire("Confirmed", "read it"));
    decisions.extend(decided(
        &report,
        |f| f.rule_id == "SYN-A-1",
        &in_bucket("Later"),
    ));
    let (entries, json) = written(report, &decisions);
    assert_eq!(json.three_things.items[0].severity, "critical");
    box_is_the_start_of_the_plan(&entries, &json);
}

/// The random packages found this one: the reviewer wrote the fix on the second of two problems of
/// one rule on a line, and the first shows it under the name of their rule.
#[test]
fn a_fix_written_on_the_second_problem_of_a_rule_does_not_stop_the_package() {
    let of = |rule: &str, severity: &str, words: &str, fix: Option<&str>| Finding {
        fix_specific: fix.map(str::to_string),
        ..row(rule, "src/a.ts", 5, severity, words)
    };
    let (entries, json) = confirmed(report_of(vec![
        of("SYN-B-1", "high", "The list asks once per order", None),
        of(
            "SYN-B-1",
            "low",
            "The total is wrong",
            Some("Add it up once."),
        ),
        of(
            "SYN-C-1",
            "medium",
            "The text has no limit",
            Some("Cut it at 200."),
        ),
    ]));
    let all = sheet(&entries, v::ALL_PROBLEMS);
    let said = column(&all, v::H_WHAT_TO_DO_HERE);
    assert!(said[0].contains("Add it up once."), "{said:?}");
    let problems = super::super::fix_heading::problems(&entries, &json, &[]);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

/// A reviewer may begin a fix with the words the export joins two texts with.
#[test]
fn a_fix_that_begins_like_a_joined_one_does_not_stop_the_package() {
    let waived = crate::finding_status::WAIVED_INLINE;
    for (status, fix) in [
        (waived, "Also flagged as another rule: do that first"),
        ("", "Flagged as a risk: move it to the server"),
    ] {
        let mut beside = row("SYN-A-1", "src/a.ts", 5, "medium", "The name is kept");
        beside.status = status.to_string();
        beside.fix_specific = Some(fix.to_string());
        let open = row("SYN-B-1", "src/a.ts", 5, "high", "The total is wrong");
        let (entries, json) = confirmed(report_of(vec![open, beside]));
        let said = &column(&sheet(&entries, v::ALL_PROBLEMS), v::H_WHAT_TO_DO_HERE)[0];
        assert!(said.starts_with("Also flagged as a"), "{fix}: {said}");
        let problems = super::super::fix_heading::problems(&entries, &json, &[]);
        assert!(problems.is_empty(), "{fix}: {}", messages(&problems));
    }
}

/// The random packages found this one too: a convention set to Now stood in the box as a problem.
#[test]
fn a_convention_a_reviewer_scheduled_is_not_one_of_the_three() {
    let mut follows = row("SYN-CONVENTION-1", "src/list.ts", 4, "info", "");
    follows.detail =
        crate::conventions::followed_sentence("Named exports", "SYN-CONVENTION-1", 7, 0);
    follows.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "named".to_string(),
        convention_label: "Named exports".to_string(),
        standard_source: Some(StandardSource::Observed),
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: Some(7),
    }));
    let report = report_of(vec![follows]);
    let now = decided(&report, |_| true, &in_bucket("Now"));
    let (entries, json) = written(report, &now);
    assert!(json.three_things.items.is_empty());
    agrees(&entries, &json);
}

// ── the order ─────────────────────────────────────────────────────────────────────────────

#[test]
fn first_next_and_later_go_before_the_severity() {
    let report = report_of(vec![
        row(
            "SYN-A-1",
            "src/a.ts",
            5,
            "critical",
            "The amount is taken from the page",
        ),
        row("SYN-B-1", "src/b.ts", 5, "low", "The list is built twice"),
        // The same in everything but the place and the id.
        row("SYN-D-1", "src/d.ts", 5, "medium", "The date has no zone"),
        row("SYN-C-1", "src/c.ts", 5, "medium", "The text has no limit"),
    ]);
    let mut decisions = decided(&report, |f| f.path == "src/a.ts", &in_bucket("Later"));
    decisions.extend(decided(
        &report,
        |f| f.path == "src/b.ts",
        &in_bucket("Now"),
    ));
    let paths = |report: ScanReport| {
        let (entries, json) = written(report, &decisions);
        agrees(&entries, &json);
        // With a critical task only under Later nothing is to be done before anything else.
        let opening = json.executive_summary.opening;
        assert!(
            opening.starts_with("The code has critical problems: 1 critical task is open. "),
            "{opening}"
        );
        let rows = inspection(&entries)["findings"].as_array().unwrap().clone();
        let path_of = |fix: &String| {
            let row = rows.iter().find(|r| r["fix_id"] == fix.as_str());
            row.unwrap()["path"].as_str().unwrap().to_string()
        };
        let plan = column(&sheet(&entries, v::FIX_PLAN), v::H_FIX_ID);
        plan.iter().map(path_of).collect::<Vec<_>>()
    };
    let wanted = ["src/b.ts", "src/a.ts", "src/c.ts", "src/d.ts"];
    assert_eq!(paths(report.clone()), wanted);
    let mut turned = report;
    turned.findings.reverse();
    assert_eq!(paths(turned), wanted);
}

/// Page 2 speaks of the critical tasks as the Tasks sheet marks them: all First, some or none.
#[test]
fn page_2_says_which_critical_tasks_come_first() {
    let all = ["src/a.ts", "src/b.ts", "src/c.ts"];
    for (critical, first, said) in [
        (
            1,
            0,
            "The code has critical problems: 1 critical task is open. ",
        ),
        (
            1,
            1,
            "The code has critical problems: 1 critical task is open and should be done before \
             anything else. ",
        ),
        (
            3,
            0,
            "The code has critical problems: 3 critical tasks are open. ",
        ),
        (
            3,
            1,
            "3 critical tasks are open. Start with the ones marked First. ",
        ),
        (
            3,
            2,
            "3 critical tasks are open. Start with the ones marked First. ",
        ),
        (
            3,
            3,
            "The code has critical problems: 3 critical tasks are open and should be done before \
             anything else. ",
        ),
    ] {
        let mut rows: Vec<Finding> = (all[..critical]
            .iter()
            .zip(["SYN-A-1", "SYN-B-1", "SYN-C-1"]))
        .map(|(path, rule)| row(rule, path, 5, "critical", &format!("A fault of {rule}")))
        .collect();
        // What is less severe and goes first does not count.
        rows.push(row(
            "SYN-D-1",
            "src/d.ts",
            5,
            "low",
            "The list is built twice",
        ));
        let report = report_of(rows);
        let goes_first =
            |f: &Finding| all[..first].contains(&f.path.as_str()) || f.path == "src/d.ts";
        let mut decisions = decided(&report, goes_first, &in_bucket("Now"));
        decisions.extend(decided(&report, |f| !goes_first(f), &in_bucket("Later")));
        let (entries, mut json) = written(report, &decisions);
        let opening = &json.executive_summary.opening;
        assert!(
            opening.starts_with(said),
            "{first} of {critical}: {opening}"
        );
        agrees(&entries, &json);
        json.executive_summary.critical_first += 1;
        let problems = super::super::plan_check::plan_problems(&entries, &json);
        assert!(messages(&problems).contains("the Tasks sheet has"));
    }
}

/// One task can hold a critical fix for later and a small one that goes first. The sheet marks the
/// task First, and still nothing critical is to be done before anything else.
#[test]
fn a_critical_task_that_is_first_for_a_small_fix_does_not_go_before_anything_else() {
    let mut critical = row(
        "SYN-A-1",
        "src/a.ts",
        5,
        "critical",
        "The amount comes from the page",
    );
    let mut small = row(
        "SYN-A-1",
        "src/b.ts",
        5,
        "low",
        "The date comes from the page",
    );
    critical.repo = "acme/shop".to_string();
    small.repo = "acme/portal".to_string();
    let mut report = report_of(vec![critical, small]);
    report.repos = vec!["acme/portal".to_string(), "acme/shop".to_string()];
    let mut decisions = decided(&report, |f| f.path == "src/a.ts", &in_bucket("Later"));
    decisions.extend(decided(
        &report,
        |f| f.path == "src/b.ts",
        &in_bucket("Now"),
    ));
    let (entries, json) = written(report, &decisions);
    let tasks = sheet(&entries, v::TASKS);
    assert_eq!(column(&tasks, v::H_FIX_ORDER), ["First"]);
    assert_eq!(column(&tasks, v::H_SEVERITY), ["Critical"]);
    let opening = &json.executive_summary.opening;
    assert!(
        opening.starts_with("The code has critical problems: 1 critical task is open. "),
        "{opening}"
    );
    agrees(&entries, &json);
}
