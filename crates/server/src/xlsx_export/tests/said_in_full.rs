//! What the tables and the tickets have to say of a problem beside its own text, and what they may
//! not say of a rule.

use super::*;
use crate::review_view::test_support::{row, sealed};
use crate::scan_ledger::RuleTier;
use camerata_api_types::app_server::ComparedWith;
use camerata_api_types::audit::{
    ConventionObservedKind, DeviationKind, FindingKind, RuleConvention, StandardSource,
};

const RULE: &str = "ACME-FIRST-1";
const APP: &str = "acme/app";
const WEB: &str = "acme/web";

fn compared(line: usize) -> Option<ComparedWith> {
    Some(ComparedWith {
        repo: "acme/api".to_string(),
        path: "src/orders.js".to_string(),
        line,
    })
}

const ADVICE: &str = "Check who asks before the answer is built.";

/// The library with `RULE` and, when `advised`, its general advice.
fn library(advised: bool) -> camerata_rules::RuleSet {
    let mut rule = camerata_rules::bare_rule(RULE, "test-fixture");
    if advised {
        rule.options = vec![camerata_rules::RuleOption {
            id: "only".to_string(),
            label: "Only".to_string(),
            directive: "Check the owner.".to_string(),
            why: String::new(),
            remediation: Some(ADVICE.to_string()),
            finding_headline: None,
            finding_detail: None,
            escalation: None,
            effort: None,
            violates: false,
        }];
        rule.default_option = Some("only".to_string());
    }
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    set
}

/// A row of its own rule group, with a fix for its code.
fn in_group(group: usize, line: usize) -> Finding {
    let mut f = row(RULE, "src/a.ts", line, "high");
    f.group_path = vec![
        "cat:x".to_string(),
        format!("rule:{RULE}"),
        format!("sub:{RULE}/{group}"),
    ];
    f.fix_specific = Some(format!("Call ownerOnly() at the top of handler {group}."));
    f
}

fn reviewed_of(rows: Vec<Finding>, ruled: &[(usize, DispositionWire)]) -> ReviewedReport {
    let report = sealed(rows, |report| {
        let findings = report.findings.clone();
        report.tree.as_mut().unwrap().refresh_fixes(&findings);
    });
    let wires: HashMap<String, DispositionWire> = report
        .findings
        .iter()
        .filter_map(|f| {
            let (_, wire) = ruled.iter().find(|(line, _)| *line == f.line)?;
            Some((finding_key(f), wire.clone()))
        })
        .collect();
    assert_eq!(wires.len(), ruled.len());
    ReviewedReport::unreviewed(&report, &wires)
}

/// One ticket for two Fixes of a rule: what each has to be compared with, who still has to say yes,
/// and the advice of the rule, which is there once.
#[test]
fn the_ticket_of_several_fixes_says_what_the_ticket_of_one_would() {
    let mut first = in_group(1, 7);
    first.compared_with = compared(12);
    let rows = vec![first, in_group(2, 40)];
    let waits = DispositionWire {
        confirmed_by_client: false,
        ..wire("Ignored", "The risk is small")
    };
    let reviewed = reviewed_of(rows, &[(40, waits)]);
    let csv = tickets::tickets_csv(&reviewed, Some(&library(true)), &HashMap::new()).unwrap();
    let mut read = csv::Reader::from_reader(csv.as_slice());
    let tickets: Vec<csv::StringRecord> = read.records().map(Result::unwrap).collect();
    assert_eq!(tickets.len(), 1, "{tickets:?}");
    let text = tickets[0].iter().collect::<Vec<_>>().join("\n");
    let advice = format!("\n  {}: {ADVICE}", vocabulary::H_GENERAL_ADVICE);
    assert_eq!(text.matches(&advice).count(), 1, "{text}");
    for own in ["handler 1.", "handler 2."] {
        assert!(text.contains(own), "{own}\n{text}");
    }
    let other = "\n  Compared with: acme/api / src/orders.js, line 12";
    assert!(text.contains(other), "{text}");
    assert_eq!(text.matches("Compared with").count(), 1, "{text}");
    assert!(text.contains(&vocabulary::task_places_line(2)), "{text}");
    let client = vocabulary::waits_for_the_client_line(1, 1);
    assert!(text.contains(&format!("\n  {client}")), "{text}");
}

/// Two rules at one place, compared with two other places: a line for each.
#[test]
fn each_compared_place_stands_on_a_line_of_its_own() {
    let mut first = in_group(1, 7);
    first.compared_with = compared(12);
    let mut second = in_group(1, 7);
    second.rule_id = "ACME-SECOND-1".to_string();
    second.detail = "The answer names the owner.".to_string();
    second.compared_with = compared(30);
    let reviewed = reviewed_of(vec![first, second], &[]);
    let book = build_workbook(&reviewed, None, &empty_opts()).unwrap();
    let cells = column_by_header(&book, "All problems", "Also found at");
    let line = |n| format!("Compared with: acme/api / src/orders.js, line {n}");
    assert_eq!(cells, [format!("{}\n{}", line(12), line(30))]);
}

/// The result of `RULE` on Rules checked in a report of two repositories.
fn result_of_two(web: (bool, Option<&str>, usize)) -> String {
    let mut report = report_with(Vec::new(), vec![RULE]);
    report.repos = vec![APP.to_string(), WEB.to_string()];
    let tier = RuleTier::Architectural;
    report.ledger.record_rule(APP, RULE, tier, true, None, 4, 0);
    let (ran, why, files) = web;
    let why = why.map(str::to_string);
    report
        .ledger
        .record_rule(WEB, RULE, tier, ran, why, files, 0);
    let report = report.seal();
    let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
    let book = build_workbook(&reviewed, None, &empty_opts()).unwrap();
    cell_by_header(&book, "Rules checked", "Result", 1)
}

/// "Clean" of a rule that had nothing to look at in one of the repositories says so.
#[test]
fn a_rule_that_covers_one_of_two_repositories_is_clean_only_where_it_applies() {
    let first = |text: String| text.lines().next().unwrap().to_string();
    assert_eq!(first(result_of_two((true, None, 4))), "Clean");
    let part = result_of_two((true, None, 0));
    assert_eq!(first(part.clone()), "Clean where it applies", "{part}");
    let gap = first(result_of_two((false, Some("the tool did not start"), 0)));
    assert!(!gap.starts_with("Clean"), "{gap}");
}

fn departure(repo: &str, line: usize) -> Finding {
    let mut f = kinded(
        finding(RULE, "src/a.ts", line, "low"),
        FindingKind::Deviation(DeviationKind {
            deviating_sites: 1,
            assessed_sites: None,
            convention_option_id: None,
            convention_label: "One way".to_string(),
            standard_source: Some(StandardSource::RuleDefault),
            differs_from_default: None,
            following_sites: None,
        }),
    );
    f.repo = repo.to_string();
    f
}

/// The heading of a convention does not say "consistently" while places depart from it, in the row
/// of that repository and of no other.
#[test]
fn a_convention_that_places_depart_from_is_not_headed_as_followed_everywhere() {
    let title = "The codebase consistently follows \"One way\"";
    let convention = |repo: &str| {
        let mut f = kinded(
            finding(RULE, "src/a.ts", 1, "low"),
            FindingKind::ConventionObserved(ConventionObservedKind {
                convention_option_id: "one".to_string(),
                convention_label: "One way".to_string(),
                standard_source: None,
                differs_from_default: None,
                checked_places: None,
                other_places: 0,
                open_places: 0,
            }),
        );
        f.repo = repo.to_string();
        f.detail = format!("{title} \u{2014} {title} for {RULE}.");
        f
    };
    let mut report = report_with(
        vec![convention(APP), convention(WEB), departure(APP, 5)],
        vec![RULE],
    );
    report.repos = vec![APP.to_string(), WEB.to_string()];
    let report = report.seal();
    let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
    let (mut rows, _) = partition_rows(&reviewed, None, &HashMap::new());
    restate_the_places_departing(&mut rows);
    let head = |repo: &str| {
        let of = |r: &&FindingRow| {
            r.repo == repo && matches!(r.kind.0, Some(FindingKind::ConventionObserved(_)))
        };
        rows.iter().find(of).unwrap().headline.clone()
    };
    let departed = head(APP);
    assert!(departed.contains("mostly follows"), "{departed}");
    // A heading gets no sentence more.
    for word in ["consistently", "Departures sheet"] {
        assert!(!departed.contains(word), "{departed}");
    }
    assert!(head(WEB).starts_with(title), "{}", head(WEB));
}

/// "2 more places do it another way" counts the places of the group's own repository.
#[test]
fn a_departure_counts_the_other_ways_of_its_own_repository() {
    use camerata_api_types::audit::{CensusPlace, OptionCensus, StandardState};
    let record = |repo: &str, others: usize| RuleConvention {
        repo: repo.into(),
        rule_id: RULE.into(),
        options: vec![OptionCensus {
            option_id: "other".into(),
            label: "other".into(),
            violates: false,
            count: Some(others),
            places: (1..=others)
                .map(|line| CensusPlace {
                    path: "src/z.ts".into(),
                    line,
                    checked: true,
                    ..CensusPlace::default()
                })
                .collect(),
        }],
        standard: StandardState {
            option_id: Some("default".into()),
            source: StandardSource::RuleDefault,
            ..StandardState::default()
        },
        ..RuleConvention::default()
    };
    let mut report = report_with(vec![departure(APP, 5), departure(WEB, 5)], vec![RULE]);
    report.repos = vec![APP.to_string(), WEB.to_string()];
    report.conventions = vec![record(APP, 2), record(WEB, 5)];
    let report = report.seal();
    let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
    let (rows, _) = partition_rows(&reviewed, None, &HashMap::new());
    let live: Vec<&FindingRow> = rows.iter().collect();
    let notes: Vec<(String, String)> = build_deviation_groups(&live, Some(reviewed.report()), None)
        .into_iter()
        .map(|g| (g.repo, g.standard_note))
        .collect();
    for (repo, others) in [(APP, "2 more places do it"), (WEB, "5 more places do it")] {
        let (_, note) = notes.iter().find(|(r, _)| r == repo).unwrap();
        assert!(note.contains(others), "{repo}: {note}");
    }
}

/// Without a count the note says when the convention was seen: in this inspection or before.
#[test]
fn a_convention_seen_only_earlier_is_not_said_to_be_seen_now() {
    let note = |earlier| standard_note(earlier, None, "One way", 1, 0, None, None, None);
    assert_eq!(note(false), "Observed in your code. 1 place departs.");
    assert_eq!(
        note(true),
        "Observed in your code in the earlier inspection. 1 place departs."
    );
}

/// A report without a ledger: a rule whose only row says that the check did not finish is not
/// clean, and another row of the rule does not make it look unfinished.
#[test]
fn a_rule_whose_check_did_not_finish_is_not_clean_without_a_ledger() {
    use camerata_api_types::audit::NotAssessedKind;
    let result = |rows: Vec<Finding>| {
        let report = report_with(rows, vec![RULE]).seal();
        let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
        let book = build_workbook(&reviewed, None, &empty_opts()).unwrap();
        cell_by_header(&book, "Rules checked", "Result", 1)
    };
    let kinds = |kind| kinded(finding(RULE, "src/a.ts", 3, "low"), kind);
    assert_eq!(result(Vec::new()), "Clean");
    let unfinished = result(vec![kinds(FindingKind::NotAssessed(NotAssessedKind {
        reason: NotAssessedReason::PassFailed,
        reason_detail: "no answer".to_string(),
    }))]);
    assert_ne!(unfinished, "Clean");
}

/// A confirmed open question keeps the fix a person wrote for it, and says that there is none only
/// when nobody wrote one.
#[test]
fn a_confirmed_question_shows_the_fix_that_was_written_for_it() {
    let fix_of = |specific: Option<&str>| {
        let mut f = in_group(1, 7);
        f.rule_id = crate::ai_audit::OPEN_QUESTION_RULE.to_string();
        f.fix_specific = specific.map(str::to_string);
        let reviewed = reviewed_of(vec![f], &[(7, wire("Confirmed", "It is one"))]);
        let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
        let plan = subgroups::plan_facts(&reviewed, &rows, &deps, None);
        assert_eq!(plan.len(), 1);
        (plan[0].what_to_do().to_string(), plan[0].fix.clone())
    };
    let none = vocabulary::NO_FIX_WRITTEN.to_string();
    assert_eq!(fix_of(None), (none.clone(), none));
    assert_eq!(
        fix_of(Some("Close it.")),
        ("Close it.".to_string(), String::new())
    );
}

/// A rule that always runs and did not finish counts in the area it belongs to, also when it was
/// not selected and the area has nothing else.
#[tokio::test]
async fn a_rule_that_was_not_selected_and_not_finished_counts_in_its_own_area() {
    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let (secret, other) = ("SEC-NO-HARDCODED-SECRETS-1", "ARCH-DEAD-CODE-1");
    let area = |rule: &str| {
        let f = finding(rule, "src/a.ts", 1, "low");
        let report = report_with(vec![f], vec![]).seal();
        let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
        partition_rows(&reviewed, Some(&corpus), &HashMap::new()).0[0]
            .category
            .clone()
    };
    assert_ne!(area(secret), area(other), "the premise");
    let scorecard = |found: bool| {
        let rows = found.then(|| finding(secret, "src/k.ts", 2, "high"));
        let mut report = report_with(rows.into_iter().collect(), vec![other]);
        let tier = RuleTier::Architectural;
        let repo = "owner/repo";
        report
            .ledger
            .record_rule(repo, other, tier, true, None, 4, 0);
        let tier = RuleTier::Deterministic;
        let count = usize::from(found);
        report
            .ledger
            .record_rule(repo, secret, tier, true, None, 4, count);
        report
            .ledger
            .note_partial_rule(secret, repo, "2 files were too large");
        let report = report.seal();
        let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
        let (rows, deps) = partition_rows(&reviewed, Some(&corpus), &HashMap::new());
        scorecard::scorecard_rows(&reviewed, &rows, &deps, Some(&corpus))
    };
    let of = |rows: &[crate::report_export::CategoryRowJson], rule: &str| {
        let row = rows.iter().find(|r| r.category == area(rule)).unwrap();
        (row.rules_with_gap, row.rules_line.clone())
    };
    let rows = scorecard(false);
    let (gaps, line) = of(&rows, secret);
    assert_eq!(gaps, 1, "{line}");
    let (gaps, line) = of(&rows, other);
    assert_eq!(gaps, 0, "{line}");
    // Found something and did not finish: it is one of the checked ones, and said to have a gap.
    let (_, with) = of(&scorecard(true), secret);
    let (_, clean) = of(&scorecard(true), other);
    assert!(with.contains("not fully checked"), "{with}");
    assert!(!clean.contains("not fully checked"), "{clean}");
}

/// Of two problems of one rule at one place one is decided: they are two problems, not two rules.
#[test]
fn two_problems_of_one_rule_at_one_place_are_counted_as_problems() {
    let first = in_group(1, 7);
    let mut second = in_group(1, 7);
    second.detail = "Another thing altogether is wrong here.".to_string();
    let rows = |rule: &str| {
        let mut second = second.clone();
        second.rule_id = rule.to_string();
        let (rows, _) = partition_rows(
            &reviewed_of(vec![first.clone(), second], &[]),
            None,
            &HashMap::new(),
        );
        assert_eq!(rows.len(), 2);
        rows
    };
    let said = |mut rows: Vec<FindingRow>| {
        rows[0].disposition_kind = Some(Disposition::Confirmed);
        sheets::place_decision(&rows.iter().collect::<Vec<_>>())
    };
    let one_rule = said(rows(RULE));
    assert!(one_rule.starts_with("1 of 2 problems"), "{one_rule}");
    let two_rules = said(rows("ACME-SECOND-1"));
    assert!(two_rules.starts_with("1 of 2 rules"), "{two_rules}");
}

/// What the rows of a place say is said once: neither what the first row says already nor the same
/// words of two others.
#[test]
fn the_same_words_of_two_rows_at_a_place_are_listed_once() {
    let rows: Vec<Finding> = [7, 8, 9, 10].map(|line| in_group(1, line)).into();
    let (mut rows, _) = partition_rows(&reviewed_of(rows, &[]), None, &HashMap::new());
    for (row, says) in rows.iter_mut().zip(["own", "other", "other", "own"]) {
        row.headline = says.to_string();
        row.detail = says.to_string();
    }
    let members: Vec<&FindingRow> = rows.iter().collect();
    let listed: Vec<usize> = sheets::other_problems(members[0], &members)
        .iter()
        .map(|r| r.line)
        .collect();
    assert_eq!(listed, [members[1].line]);
}

/// Our own check whose rows a person judges is no outside tool.
#[test]
fn our_own_check_is_not_called_an_outside_tool() {
    use crate::report_export::how_checked::TOOL_PREFIX;
    let label = |tool: &str| sheets::source_label(&format!("{TOOL_PREFIX}{tool}"));
    let ours = label(crate::onboard::ARCH_PREVIEW_TOOL);
    assert_eq!(ours, vocabulary::SOURCE_DETERMINISTIC);
    let theirs = format!("{}clippy", vocabulary::SOURCE_TOOL_PREFIX);
    assert_eq!(label("clippy"), theirs);
}

/// "No patch yet" is said only of an advisory whose record names no fixed version, never of one
/// whose version could not be read.
#[test]
fn a_fixed_version_that_could_not_be_read_is_not_said_to_be_missing() {
    let advisory = |package: &str, unread: bool| {
        let mut f = finding(crate::dep_audit::DEP_AUDIT_RULE_ID, "Cargo.lock", 0, "high");
        f.snippet = package.to_string();
        f.status = "active".to_string();
        f.captures
            .insert("advisory".into(), format!("GHSA-{package}"));
        if unread {
            let could_not_be_read = "osv_fixed_unknown".to_string();
            f.captures.insert(could_not_be_read, "true".to_string());
        }
        f
    };
    let rows = vec![advisory("one", false), advisory("two", true)];
    let report = report_with(rows, vec![]).seal();
    let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
    let book = build_workbook(&reviewed, None, &empty_opts()).unwrap();
    let of = |header| column_by_header(&book, "Dependencies", header);
    let mut said: Vec<_> = of("Package").into_iter().zip(of("Fixed in")).collect();
    said.sort();
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    let expected = [
        pair("one", "(no patch yet)"),
        pair("two", "(see the advisory)"),
    ];
    assert_eq!(said, expected);
}

/// How many problems of a Fix wait for the client, in words that fit one, some and all of them.
#[test]
fn the_client_line_counts_what_waits() {
    let line = |w, of| {
        let text = vocabulary::waits_for_the_client_line(w, of);
        let (_, rest) = text.split_once("proposes to accept ").unwrap();
        rest.split_once('.').unwrap().0.to_string()
    };
    assert_eq!(line(1, 1), "this risk");
    assert_eq!(line(3, 3), "this risk in all 3 problems");
    assert_eq!(line(2, 3), "this risk in 2 of 3 problems");
}

/// The review line says how many places still wait, and nothing of it when none does.
#[test]
fn the_review_line_names_the_places_that_wait() {
    let line = |waiting_for_a_decision| {
        vocabulary::review_line(&crate::report_export::ReviewCounts {
            waiting_for_a_decision,
            ..Default::default()
        })
    };
    assert!(!line(0).contains("still wait"), "{}", line(0));
    assert!(line(1).contains(" 1 place still waits for"), "{}", line(1));
    assert!(line(2).contains(" 2 places still wait for"), "{}", line(2));
}

/// The dependencies file ends with its newest columns also when only a later row has them.
#[test]
fn the_newest_columns_of_the_dependencies_file_stay_last() {
    let rows = serde_json::json!([
        {"package": "one", "scope": "production"},
        {"package": "two", "scope": "development", "status": "carried-baseline"},
    ]);
    let head = |dataset| {
        let csv = String::from_utf8(json_array_to_csv(dataset, &rows).unwrap()).unwrap();
        csv.lines().next().unwrap().to_string()
    };
    assert_eq!(head(DS_DEPENDENCIES), "package,status,scope");
    assert_eq!(head("another"), "package,scope,status");
}

/// A place that one row of a problem names as its own is not said to be "also affected".
#[test]
fn a_place_a_row_names_itself_is_not_called_affected() {
    let reviewed = reviewed_of(vec![in_group(1, 7), in_group(1, 40)], &[]);
    let site = |consequence| {
        crate::onboard::MergedLocation::site(APP, "src/b.ts", 9, RULE, "again()", consequence)
    };
    let label = |of_the_second: Vec<_>| {
        let (mut rows, _) = partition_rows(&reviewed, None, &HashMap::new());
        rows[0].also_locations = vec![site(true)];
        rows[1].also_locations = of_the_second;
        let place = site(true).place(&rows[0].places.at[0]);
        let rows: Vec<&FindingRow> = rows.iter().collect();
        place_labels(&rows, &[place]).remove(0)
    };
    assert_eq!(label(Vec::new()), "src/b.ts:9 (also affected)");
    assert_eq!(label(vec![site(false)]), "src/b.ts:9");
}

/// The CSV folder lists the tables first and the tickets last.
#[test]
fn the_tickets_are_the_last_csv_file() {
    let reviewed = reviewed_of(vec![in_group(1, 7)], &[]);
    let csv = build_csv_exports(&reviewed, None, &empty_opts()).unwrap();
    assert!(csv.len() > 1);
    assert_eq!(csv.last().unwrap().0, tickets::TICKETS_CSV);
}
