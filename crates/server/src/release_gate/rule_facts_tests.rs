//! What a package says of a rule follows from facts that nothing overwrites: did the rule run in
//! each repo, on how much of it, what was found there and what was ruled out.
//!
//! One report holds a rule for every combination of those facts, and the expectation of each rule
//! is worked out here from the facts alone. Every surface of the package (the PDF data, the
//! workbook, the CSV and JSON files) is then read back and compared with it, and the numbers with
//! each other and with the rows of the Not checked sheet.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::archive::xlsx_sheet_grid;
use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::{Finding, ScanReport};
use crate::report_export::rule_results::{work, RuleOutcomes};
use crate::report_export::{finding_key, DispositionWire, ReviewedReport};
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::audit::{
    ConventionObservedKind, FindingKind, NotAssessedKind, NotAssessedReason,
};
use camerata_api_types::package_paths::{csv_path, json_path, DS_COVERAGE};

const API: &str = "acme/api";
const WEB: &str = "acme/web";
/// A rule nobody selected, that the engine always runs and that did not run.
const ALWAYS_RUN: &str = "ARCH-NOT-SELECTED-2";

/// How much of one repo the rule was checked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ran {
    InFull,
    InPart,
    NotRun,
    NothingInScope,
    NotApplicable,
    JudgedHarmless,
    /// The ledger has no entry for the rule in the repo.
    NotRecorded,
}

const RAN: [Ran; 7] = [
    Ran::InFull,
    Ran::InPart,
    Ran::NotRun,
    Ran::NothingInScope,
    Ran::NotApplicable,
    Ran::JudgedHarmless,
    Ran::NotRecorded,
];

/// What the rule has in one repo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    Nothing,
    Problem,
    ProblemRuledOut,
    /// A problem the client accepts as a risk: found, and not open.
    ProblemAccepted,
    Convention,
    /// A problem, and a row that says the check could not be completed in the same repo.
    ProblemAndUnread,
}

const FOUND: [Found; 6] = [
    Found::Nothing,
    Found::Problem,
    Found::ProblemRuledOut,
    Found::ProblemAccepted,
    Found::Convention,
    Found::ProblemAndUnread,
];

type Facts = Vec<(Ran, Found)>;

/// The result and the gap a rule must have, from its facts alone.
fn expected(facts: &Facts) -> (&'static str, bool) {
    let any = |of: &[Ran]| facts.iter().any(|(ran, _)| of.contains(ran));
    let gap = any(&[Ran::InPart, Ran::NotRun, Ran::NotRecorded])
        || facts.iter().any(|(_, f)| *f == Found::ProblemAndUnread);
    let ran = any(&[Ran::InFull, Ran::InPart, Ran::JudgedHarmless]);
    let result = if facts.iter().any(|(_, found)| {
        matches!(
            found,
            Found::Problem | Found::ProblemAccepted | Found::ProblemAndUnread
        )
    }) {
        "found"
    } else if gap && ran {
        "partly_checked"
    } else if gap {
        "not_checked"
    } else if any(&[Ran::JudgedHarmless])
        || (any(&[Ran::InFull]) && facts.iter().any(|(_, f)| *f == Found::Convention))
    {
        "not_shown_clean"
    } else if any(&[Ran::InFull]) {
        "clean"
    } else {
        "nothing_to_check"
    };
    (result, gap)
}

/// How many places with a problem the rule has.
fn problems(facts: &Facts) -> usize {
    let is_one = |found: &Found| {
        matches!(
            found,
            Found::Problem | Found::ProblemAccepted | Found::ProblemAndUnread
        )
    };
    facts.iter().filter(|(_, found)| is_one(found)).count()
}

/// The number the rule's row gives: its problems, and only where it has none the conventions it
/// was seen as.
fn places(facts: &Facts) -> usize {
    match problems(facts) {
        0 => facts
            .iter()
            .filter(|(_, found)| *found == Found::Convention)
            .count(),
        n => n,
    }
}

/// How the ledger names the repos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entries {
    /// One entry for each rule and repo, as a run writes them today.
    ByRepo,
    /// One entry for each rule that names no repo, as a run saved before that holds them.
    Shared,
}

fn record(report: &mut ScanReport, repo: &str, rule: &str, ran: Ran, emitted: usize) {
    let l = &mut report.ledger;
    let (did_run, reason, files) = match ran {
        Ran::NotRecorded => return,
        Ran::NotRun => (
            false,
            Some("the spend limit stopped the review".to_string()),
            0,
        ),
        Ran::NothingInScope => (
            false,
            Some("no file in this inspection's file set is one this rule applies to".to_string()),
            0,
        ),
        Ran::NotApplicable => {
            l.note_not_applicable_rule(repo, rule);
            (true, None, 10)
        }
        Ran::JudgedHarmless => {
            l.note_not_a_problem_rule(repo, rule);
            (true, None, 10)
        }
        Ran::InFull => (true, None, 10),
        Ran::InPart => (true, None, 4),
    };
    l.record_rule(
        repo,
        rule,
        RuleTier::Semantic,
        did_run,
        reason,
        files,
        emitted,
    );
    if ran == Ran::InPart {
        l.note_partial_rule(rule, repo, "read 4 of 10 files");
    }
}

/// A report with one selected rule for each entry of `rules`, reviewed with the rulings its facts
/// name.
fn reviewed_of(
    repos: &[&str],
    rules: &BTreeMap<String, Facts>,
    entries: Entries,
) -> ReviewedReport {
    let mut report = scan_report();
    report.repos = repos.iter().map(ToString::to_string).collect();
    report.findings.clear();
    report.provenance.audited_rule_ids = rules.keys().cloned().collect();
    let mut ruled: HashMap<String, DispositionWire> = HashMap::new();
    for (rule, facts) in rules {
        for (repo, (ran, found)) in repos.iter().zip(facts) {
            if *found != Found::Nothing {
                let mut f = Finding {
                    repo: repo.to_string(),
                    path: format!("src/{}.rs", rule.to_ascii_lowercase()),
                    line: 12,
                    rule_id: rule.clone(),
                    severity: "medium".to_string(),
                    snippet: format!("call_{rule}()"),
                    detail: "a made-up problem".to_string(),
                    ..Finding::default()
                };
                if *found == Found::Convention {
                    f.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
                        convention_option_id: "one".to_string(),
                        convention_label: "One way".to_string(),
                        standard_source: None,
                        differs_from_default: None,
                        other_places: 0,
                        open_places: 0,
                        checked_places: None,
                    }));
                }
                let ruling = match found {
                    Found::ProblemRuledOut => Some("FalsePositive"),
                    Found::ProblemAccepted => Some("Ignored"),
                    _ => None,
                };
                if let Some(state) = ruling {
                    ruled.insert(
                        finding_key(&f),
                        DispositionWire {
                            state: state.to_string(),
                            confirmed_by_client: state == "Ignored",
                            reason: "the code is never reached".to_string(),
                            ..DispositionWire::default()
                        },
                    );
                }
                if *found == Found::ProblemAndUnread {
                    report.findings.push(Finding {
                        path: "config.json".to_string(),
                        line: 0,
                        severity: "info".to_string(),
                        snippet: String::new(),
                        detail: "a file it names was not read".to_string(),
                        kind: Some(FindingKind::NotAssessed(NotAssessedKind {
                            reason: NotAssessedReason::PassFailed,
                            reason_detail: "a file it names was not read".to_string(),
                        })),
                        ..f.clone()
                    });
                }
                report.findings.push(f);
            }
            if entries == Entries::ByRepo {
                record(
                    &mut report,
                    repo,
                    rule,
                    *ran,
                    usize::from(*found != Found::Nothing),
                );
            }
        }
        if entries == Entries::Shared {
            let emitted = facts.iter().filter(|(_, f)| *f != Found::Nothing).count();
            record(&mut report, "", rule, facts[0].0, emitted);
        }
    }
    // A rule the engine always runs and nobody selected: checked, so no number counts it. With it
    // the ledger always holds a rule, also when every selected rule has no entry.
    record(&mut report, repos[0], "ARCH-NOT-SELECTED-1", Ran::InFull, 0);
    if rules.len() > 1 {
        // Another that did not run: the sheet names it, so every number counts it.
        record(&mut report, repos[0], ALWAYS_RUN, Ran::NotRun, 0);
    }
    ReviewedReport::unreviewed(&report.seal(), &ruled)
}

fn package_of(reviewed: &ReviewedReport) -> ProductPackage {
    let options = client_options();
    let json = crate::report_export::build_report_json(reviewed, None, &options);
    let data = crate::report_export::render_data_json(&json).expect("data.json renders");
    let pdf = b"%PDF-1.7 stand-in for the gate tests".to_vec();
    assemble_package(reviewed, None, &options, "acme", (json, data, pdf))
        .expect("the package assembles")
}

fn grid(package: &ProductPackage, sheet: &str) -> Vec<Vec<String>> {
    xlsx_sheet_grid(&package.xlsx, sheet).expect("the sheet reads")
}

/// Each row of a sheet as (Rule id, the cell under `header`).
fn by_rule(package: &ProductPackage, sheet: &str, header: &str) -> Vec<(String, String)> {
    let grid = grid(package, sheet);
    let at = |h: &str| grid[0].iter().position(|c| c == h).expect("the column");
    let (id, cell) = (at(v::H_RULE_ID), at(header));
    let get = |r: &Vec<String>, i: usize| r.get(i).cloned().unwrap_or_default();
    grid.iter()
        .skip(1)
        .map(|r| (get(r, id), get(r, cell)))
        .collect()
}

fn coverage_json(package: &ProductPackage) -> Vec<serde_json::Value> {
    let name = json_path(DS_COVERAGE);
    let (_, bytes) = package
        .datasets
        .iter()
        .find(|(n, _)| *n == name)
        .expect("the coverage file");
    serde_json::from_slice(bytes).expect("it parses")
}

fn start_line(package: &ProductPackage) -> String {
    grid(package, v::START_HERE)
        .into_iter()
        .flatten()
        .find(|c| c.starts_with("We checked ") || c.starts_with("No rules were recorded"))
        .expect("the line")
}

/// Every surface of the package of `rules` says what the facts say, with the same numbers.
fn assert_true_everywhere(repos: &[&str], rules: &BTreeMap<String, Facts>, entries: Entries) {
    let reviewed = reviewed_of(repos, rules, entries);
    let package = package_of(&reviewed);
    let json = &package.report_json;
    let want: BTreeMap<&str, (&str, bool)> = rules
        .iter()
        .map(|(id, facts)| (id.as_str(), expected(facts)))
        .collect();
    let gaps: BTreeSet<&str> = want
        .iter()
        .filter(|(_, w)| w.1)
        .map(|(id, _)| *id)
        .chain([ALWAYS_RUN])
        .collect();
    let count = |of: &[&str]| want.values().filter(|w| of.contains(&w.0)).count();
    let checked = count(&["found", "clean", "not_shown_clean"]);
    let mut wrong: Vec<String> = Vec::new();

    // The coverage files.
    for row in coverage_json(&package) {
        let id = row["rule_id"].as_str().unwrap_or_default();
        let got = (
            row["result"].as_str().unwrap_or_default(),
            row["not_fully_checked"].as_bool().unwrap_or_default(),
        );
        if got != want[id] {
            wrong.push(format!("json {:?}: {got:?}, not {:?}", rules[id], want[id]));
        }
        let count = row["findings_count"].as_u64().map(|n| n as usize);
        if Some(places(&rules[id])) != count {
            wrong.push(format!("json {:?}: {count:?} places", rules[id]));
        }
    }
    let csv_name = csv_path(DS_COVERAGE);
    let (_, bytes) = package
        .datasets
        .iter()
        .find(|(n, _)| *n == csv_name)
        .expect("the coverage CSV");
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let head = reader.headers().expect("a header").clone();
    let at = |h: &str| head.iter().position(|c| c == h).expect("the column");
    let (id_at, result_at, gap_at) = (at("rule_id"), at("result"), at("not_fully_checked"));
    let count_at = at("findings_count");
    let mut csv_rows = 0;
    for row in reader.records().map(|r| r.expect("a row")) {
        csv_rows += 1;
        let id = &row[id_at];
        if (&row[result_at], &row[gap_at] == "true") != want[id] {
            wrong.push(format!("csv {:?}: {row:?}", rules[id]));
        }
        if places(&rules[id]).to_string() != row[count_at] {
            wrong.push(format!("csv {:?}: {} places", rules[id], &row[count_at]));
        }
    }
    assert_eq!(csv_rows, rules.len());

    // The Rules checked sheet.
    let results = by_rule(&package, v::RULES_CHECKED, v::H_RESULT);
    for (id, result) in results.iter().filter(|(id, _)| !id.is_empty()) {
        let (word, gap) = want[id.as_str()];
        let first = result.lines().next().unwrap_or_default();
        let says_gap =
            result.contains("ot fully checked") || first == "Not reviewed in every service";
        if first.starts_with("Clean") != (word == "clean") || says_gap != gap {
            wrong.push(format!("sheet {:?}: {result:?}", rules[id]));
        }
        if first.starts_with("Found") != (word == "found") {
            wrong.push(format!("sheet {:?}: {result:?} is not {word}", rules[id]));
        }
        // The whole text of a rule with problems, but for the lines of the single repos.
        let n = problems(&rules[id]);
        if n > 0 {
            let mut text = format!("Found {n} {}", if n == 1 { "place" } else { "places" });
            if gap {
                text.push_str("\nNot fully checked, see the Not checked sheet");
            }
            let of_repos = result
                .strip_prefix(&text)
                .map(|rest| rest.is_empty() || (repos.len() > 1 && rest.starts_with("\nacme/")));
            if of_repos != Some(true) {
                wrong.push(format!("sheet {:?}: {result:?}, not {text:?}", rules[id]));
            }
        }
    }

    // The Not checked sheet and the list of the PDF data.
    let listed = by_rule(&package, v::NOT_CHECKED, v::H_GAP);
    let named: Vec<&str> = listed
        .iter()
        .filter(|(_, g)| v::GAPS_COUNTED.contains(&g.as_str()))
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(named, gaps.iter().copied().collect::<Vec<_>>());
    let of_rules: Vec<&str> = listed
        .iter()
        .filter(|(_, g)| g != v::GAP_RULE_COULD_NOT_COMPLETE)
        .map(|(id, _)| id.as_str())
        .filter(|id| !id.is_empty())
        .collect();
    let of_pdf: Vec<&str> = json
        .rules_not_run
        .iter()
        .map(|r| r.rule_id.as_str())
        .collect();
    assert_eq!(of_rules, of_pdf);

    // The healthy list: the rules checked in full.
    for rule in &json.whats_healthy.rules {
        if gaps.contains(rule.rule_id.as_str()) {
            wrong.push(format!("healthy {:?}", rules[&rule.rule_id]));
        }
    }

    // One number each, on every surface.
    let sum = |f: fn(&crate::report_export::CategoryRowJson) -> usize| -> usize {
        json.scorecard.rows.iter().map(f).sum()
    };
    let inspection: serde_json::Value =
        serde_json::from_slice(&package.findings_json).expect("inspection.json parses");
    let of_file = |key: &str| inspection["counts"]["other"][key].as_u64().unwrap_or(9999) as usize;
    assert_eq!(json.counts.other.rules_with_gap, gaps.len(), "counts");
    assert_eq!(of_file("rules_with_gap"), gaps.len(), "inspection.json");
    assert_eq!(sum(|r| r.rules_with_gap), gaps.len(), "scorecard");
    assert_eq!(json.counts.other.rules_checked, checked, "counts");
    assert_eq!(of_file("rules_checked"), checked, "inspection.json");
    assert_eq!(sum(|r| r.audited_rules), checked, "scorecard");
    assert_eq!(sum(|r| r.clean_rules), count(&["clean"]), "scorecard");
    // Rules checked says of such a rule that there is nothing to report, so the scorecard does not
    // say that it reported something.
    let nothing_reported = (want.iter())
        .filter(|(id, w)| w.0 == "not_shown_clean" && places(&rules[**id]) == 0)
        .count();
    let said = |r: &crate::report_export::CategoryRowJson| {
        let parts = r.rules_line.split([':', ',']);
        let number = |part: &str| {
            part.trim()
                .strip_suffix(" not counted as clean")?
                .parse::<usize>()
                .ok()
        };
        parts.filter_map(number).sum::<usize>()
    };
    assert_eq!(sum(said), nothing_reported, "scorecard");
    let line = start_line(&package);
    assert!(
        checked == 0 || line.starts_with(&format!("We checked {checked} rule")),
        "{line}"
    );
    assert!(
        gaps.is_empty() != line.contains("could not be fully checked"),
        "{line}"
    );
    assert!(
        gaps.is_empty()
            || line.contains(&format!(" {} could not be fully checked", gaps.len()))
            || line.contains(&format!(" {} rule could not be fully checked", gaps.len()))
            || line.contains(&format!(" {} rules could not be fully checked", gaps.len())),
        "{line}"
    );
    // The README states no number of rules, so it has none to be wrong about.
    for claim in [
        "rules checked:",
        "rules were checked",
        "rules came back clean",
    ] {
        assert!(!package.readme.contains(claim), "{claim}");
    }
    assert!(
        package.rule_claim_problems.is_empty(),
        "the gate: {:?}",
        package.rule_claim_problems
    );
    assert!(
        wrong.is_empty(),
        "{} wrong for {entries:?}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// One rule for each entry, named by its place in the list.
fn numbered(all: impl IntoIterator<Item = Facts>) -> BTreeMap<String, Facts> {
    all.into_iter()
        .enumerate()
        .map(|(i, facts)| (format!("ARCH-MADE-UP-{i:04}"), facts))
        .collect()
}

fn one_repo() -> Vec<(Ran, Found)> {
    RAN.iter()
        .flat_map(|ran| FOUND.iter().map(move |found| (*ran, *found)))
        .collect()
}

#[test]
fn every_combination_in_one_repo_reads_the_same_on_every_surface() {
    let rules = numbered(one_repo().into_iter().map(|c| vec![c]));
    assert_eq!(rules.len(), RAN.len() * FOUND.len());
    assert_true_everywhere(&[API], &rules, Entries::ByRepo);
}

#[test]
fn every_combination_in_two_repos_reads_the_same_on_every_surface() {
    let rules = numbered(
        one_repo()
            .into_iter()
            .flat_map(|a| one_repo().into_iter().map(move |b| vec![a, b])),
    );
    assert_eq!(rules.len(), (RAN.len() * FOUND.len()).pow(2));
    assert_true_everywhere(&[API, WEB], &rules, Entries::ByRepo);
}

/// A run saved before the entries were kept by repo: the one entry speaks for every repo.
#[test]
fn every_combination_of_an_old_ledger_reads_the_same_on_every_surface() {
    let one = numbered(one_repo().into_iter().map(|c| vec![c]));
    assert_true_everywhere(&[API], &one, Entries::Shared);
    let two = numbered(RAN.iter().flat_map(|ran| {
        FOUND
            .iter()
            .flat_map(move |a| FOUND.iter().map(move |b| vec![(*ran, *a), (*ran, *b)]))
    }));
    assert_eq!(two.len(), RAN.len() * FOUND.len().pow(2));
    assert_true_everywhere(&[API, WEB], &two, Entries::Shared);
}

/// Each combination alone in a package: the status of its area and the sentences that depend on
/// there being no other rule.
#[test]
fn an_area_reads_clean_only_when_its_one_rule_was_checked_in_full() {
    for a in one_repo() {
        for b in [
            None,
            Some((Ran::InFull, Found::Nothing)),
            Some((Ran::NotRun, Found::Nothing)),
        ] {
            let facts: Facts = std::iter::once(a).chain(b).collect();
            let repos = &[API, WEB][..facts.len()];
            let rules = numbered([facts.clone()]);
            let json = crate::report_export::build_report_json(
                &reviewed_of(repos, &rules, Entries::ByRepo),
                None,
                &client_options(),
            );
            let row = &json.scorecard.rows[0];
            let want = match expected(&facts) {
                ("found", _)
                    if facts
                        .iter()
                        .any(|(_, f)| matches!(f, Found::Problem | Found::ProblemAndUnread)) =>
                {
                    "Attention"
                }
                ("found", true) => "Partly checked",
                ("partly_checked", _) => "Partly checked",
                ("not_checked", _) => "Not checked",
                ("nothing_to_check", _) => "Nothing to check",
                _ => "Clean",
            };
            assert_eq!(row.status, want, "{facts:?}: {row:?}");
            let gap = expected(&facts).1;
            assert_eq!(
                row.rules_line.contains("1 not fully checked"),
                gap,
                "{facts:?}: {}",
                row.rules_line
            );
        }
    }
}

/// A row that absorbed another place of its own rule: ruling the row out answers for both, so the
/// rule has no place left to report.
#[test]
fn a_ruling_answers_for_the_places_of_its_own_rule_merged_into_the_row() {
    let mut report = scan_report();
    let f = &mut report.findings[0];
    let (repo, rule) = (f.repo.clone(), f.rule_id.clone());
    f.also_locations = vec![crate::onboard::MergedLocation::site(
        repo.clone(),
        "src/other.rs".to_string(),
        3,
        rule.clone(),
        "format!(\"select {}\", y)".to_string(),
        false,
    )];
    let ruled = HashMap::from([(
        finding_key(f),
        DispositionWire {
            state: "FalsePositive".to_string(),
            reason: "the text is fixed".to_string(),
            ..DispositionWire::default()
        },
    )]);
    record(&mut report, &repo, &rule, Ran::InFull, 2);
    let package = package_of(&ReviewedReport::unreviewed(&report.seal(), &ruled));
    let row = &coverage_json(&package)[0];
    assert_eq!(
        (&row["result"], &row["findings_count"]),
        (&"clean".into(), &0.into())
    );
    let results = by_rule(&package, v::RULES_CHECKED, v::H_RESULT);
    assert_eq!(results[0], (rule, "Clean".to_string()));
}

/// The deterministic checks off, then the model review of the same rules, as a run records them.
#[test]
fn the_model_review_never_hides_that_the_deterministic_checks_were_off() {
    let mut report = scan_report();
    let rule = report.findings[0].rule_id.clone();
    report.findings.clear();
    let repo = report.repos[0].clone();
    let deselected = crate::scan_ledger::DETERMINISTIC_DESELECTED_REASON.to_string();
    let l = &mut report.ledger;
    l.record_rule(
        &repo,
        &rule,
        RuleTier::Deterministic,
        false,
        Some(deselected),
        0,
        0,
    );
    l.record_rule(&repo, &rule, RuleTier::Semantic, true, None, 10, 0);
    // A saved run says so too.
    let saved = serde_json::to_string(&report).expect("it saves");
    let report: ScanReport = serde_json::from_str(&saved).expect("it loads");
    let json = crate::report_export::build_report_json(
        &ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &client_options(),
    );
    let note = &json.methodology.deterministic_note;
    assert!(
        note.starts_with("The deterministic checks did not run in this inspection. "),
        "{note}"
    );
}

/// A made-up report of `repos` repos, `rules` rules with a full ledger and `findings` findings.
fn sized(repos: usize, rules: usize, findings: usize) -> ScanReport {
    let mut report = scan_report();
    report.repos = (0..repos).map(|r| format!("acme/service-{r:02}")).collect();
    let rule = |i: usize| format!("ARCH-MADE-UP-{:04}", i % rules);
    report.provenance.audited_rule_ids = (0..rules).map(rule).collect();
    report.findings = (0..findings)
        .map(|i| Finding {
            repo: report.repos[i % repos].clone(),
            path: format!("src/file_{i:05}.rs"),
            line: i + 1,
            rule_id: rule(i),
            severity: "low".to_string(),
            snippet: format!("call_{i}()"),
            detail: "a made-up problem".to_string(),
            ..Finding::default()
        })
        .collect();
    for repo in report.repos.clone() {
        for r in 0..rules {
            record(&mut report, &repo, &rule(r), Ran::InFull, 1);
        }
    }
    report
}

/// At the size of a full inspection the findings are read once for each rule, never again for each
/// repo. The work is counted, not timed.
#[test]
fn the_rules_are_worked_out_in_one_pass_at_full_size() {
    let report = sized(13, 200, 8_500);
    work::reset();
    let outcomes = RuleOutcomes::of(&report, &HashMap::new());
    assert_eq!(
        outcomes.tally().map(|t| (t.checked, t.found)),
        Some((200, 200))
    );
    assert_eq!(
        work::seen(),
        (1, 200, 200 * 8_500),
        "passes, rules and rows"
    );
}

/// Every surface of an export reads that one pass, whatever the size.
#[test]
fn an_export_works_the_rules_out_once() {
    let reviewed = ReviewedReport::unreviewed(&sized(13, 20, 60).seal(), &HashMap::new());
    work::reset();
    let package = package_of(&reviewed);
    assert_eq!(package.report_json.counts.other.rules_checked, 20);
    assert_eq!(work::seen(), (1, 20, 20 * 60), "passes, rules and rows");
}

/// A rule the engine always runs, not selected, that found something and read part of the code: the
/// sentence that counts it among the rules not fully checked counts it among the ones that found
/// something too.
#[test]
fn the_first_line_counts_an_unselected_rule_in_both_of_its_numbers() {
    let rules = numbered([vec![(Ran::InPart, Found::Problem)]]);
    let reviewed = reviewed_of(&[API], &rules, Entries::ByRepo);
    let mut report: ScanReport = (**reviewed.report()).clone();
    let mut f = report.findings[0].clone();
    f.rule_id = ALWAYS_RUN.to_string();
    f.path = "src/always.rs".to_string();
    f.site_key = String::new();
    report.findings.push(f);
    record(&mut report, API, ALWAYS_RUN, Ran::InPart, 1);
    let package = package_of(&ReviewedReport::unreviewed(&report.seal(), &HashMap::new()));
    assert_eq!(
        start_line(&package),
        "We checked 1 rule against this codebase, and every one found something to look at. 2 \
         rules could not be fully checked in this inspection and are named on the Not checked \
         sheet, with the reason; 2 of them also found something."
    );
}
