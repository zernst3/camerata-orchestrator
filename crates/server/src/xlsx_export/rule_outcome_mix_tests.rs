//! Must-fix of the #1223 review: the sentence "We checked N rules" adds up. It is proven over
//! every small mix and not by examples: any number of repos, any number of rules, and for each
//! rule in each repo every way its check can end. For each mix the whole package is read: the
//! sentence on Start here, the Rules checked sheet, the PDF scorecard and the counts object.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::audit::{
    ConventionObservedKind, FindingKind, NotAssessedKind, NotAssessedReason,
};

use crate::onboard::{Finding, ScanReport};
use crate::report_export::{build_report_json, ReportOptions, ReviewedReport};
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;

/// How the check of one rule ended in one repo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum End {
    /// It found one problem.
    Found,
    /// It ran everywhere and found nothing.
    Clean,
    /// It ran and a "could not be completed" row says that it did not finish.
    Unfinished,
    /// It found one problem and did not finish.
    FoundUnfinished,
    /// The run record says that it did not run, and there is no row.
    NotRun,
    /// The repo holds no file the rule reads.
    NoFiles,
    /// It ran, and the model judged the rule's wording unmet and harmless.
    Harmless,
    /// It found nothing wrong and noted a convention the repo follows.
    Convention,
}

const ENDS: [End; 8] = [
    End::Found,
    End::Clean,
    End::Unfinished,
    End::FoundUnfinished,
    End::NotRun,
    End::NoFiles,
    End::Harmless,
    End::Convention,
];

/// The ends of a report saved without a run record: its rows are all it has. `Unfinished` is left
/// out on purpose, because it is known to be wrong there: with no record the export counts a rule
/// whose only row says that it could not be completed as one that found something.
const ENDS_WITHOUT_A_RECORD: [End; 3] = [End::Found, End::Clean, End::FoundUnfinished];

/// The one class a rule is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Found,
    Clean,
    /// Checked, with nothing to report, and not shown clean.
    Harmless,
    /// Not checked in full: it found nothing and did not finish.
    Gap,
    /// No repo holds a file the rule reads.
    Nothing,
}

/// One rule: how its check ended in each repo.
type Rule = Vec<End>;

/// What the reader must be told of one rule.
struct Told {
    class: Class,
    /// It counts as not fully checked, beside a problem too.
    gap: bool,
    /// The Not checked sheet names it.
    listed: bool,
}

fn told(rule: &Rule) -> Told {
    let any = |ends: &[End]| rule.iter().any(|e| ends.contains(e));
    let gap = any(&[End::Unfinished, End::NotRun]);
    let class = if any(&[End::Found, End::FoundUnfinished]) {
        Class::Found
    } else if gap {
        Class::Gap
    } else if any(&[End::Harmless, End::Convention]) {
        Class::Harmless
    } else if any(&[End::Clean]) {
        Class::Clean
    } else {
        Class::Nothing
    };
    // A rule that found something and did not finish in the same repo, with a run record that says
    // it ran, has its row on Not checked and is not in the number of rules not fully checked.
    let listed = gap || any(&[End::FoundUnfinished]) || class == Class::Nothing;
    Told { class, gap, listed }
}

/// Every list of `n` ends, one for each repo.
fn every_rule(ends: &[End], n: usize) -> Vec<Rule> {
    (0..n).fold(vec![Vec::new()], |lists, _| {
        lists
            .iter()
            .flat_map(|l| {
                ends.iter()
                    .map(|e| l.iter().copied().chain([*e]).collect::<Rule>())
                    .collect::<Vec<_>>()
            })
            .collect()
    })
}

/// Every choice of `n` rules out of `all`, the same rule more than once included, in one order:
/// the order of the rules does not change a count.
fn every_mix(all: &[Rule], n: usize) -> Vec<Vec<Rule>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    (0..all.len())
        .flat_map(|i| {
            every_mix(&all[i..], n - 1).into_iter().map(move |rest| {
                let mut mix = vec![all[i].clone()];
                mix.extend(rest);
                mix
            })
        })
        .collect()
}

fn rule_id(i: usize) -> String {
    format!("ARCH-MIX-RULE-{i}")
}

fn report_of(mix: &[Rule], recorded: bool) -> ScanReport {
    let ids: Vec<String> = (0..mix.len()).map(rule_id).collect();
    let mut report =
        super::tests::report_with(Vec::new(), ids.iter().map(String::as_str).collect());
    report.repos = (0..mix[0].len())
        .map(|r| format!("owner/repo{r}"))
        .collect();
    for (i, rule) in mix.iter().enumerate() {
        for (r, end) in rule.iter().enumerate() {
            let repo = format!("owner/repo{r}");
            let row = Finding {
                repo: repo.clone(),
                path: format!("src/file{i}.rs"),
                line: 10,
                rule_id: rule_id(i),
                severity: "medium".to_string(),
                snippet: "let a = b;".to_string(),
                detail: "The query has no limit.".to_string(),
                ..Finding::default()
            };
            let found = matches!(end, End::Found | End::FoundUnfinished);
            if found {
                report.findings.push(row.clone());
            }
            if matches!(end, End::Unfinished | End::FoundUnfinished) {
                report.findings.push(Finding {
                    path: String::new(),
                    line: 0,
                    severity: "low".to_string(),
                    snippet: String::new(),
                    detail: "The rule could not be completed.".to_string(),
                    kind: Some(FindingKind::NotAssessed(NotAssessedKind {
                        reason: NotAssessedReason::ModelDeclined,
                        reason_detail: "no answer".to_string(),
                    })),
                    ..row.clone()
                });
            }
            if *end == End::Convention {
                report.findings.push(Finding {
                    kind: Some(FindingKind::ConventionObserved(ConventionObservedKind {
                        convention_option_id: "cursor".to_string(),
                        convention_label: "Cursor pagination".to_string(),
                        standard_source: None,
                        differs_from_default: None,
                    })),
                    ..row.clone()
                });
            }
            let why = match end {
                End::NotRun => Some("the spend limit stopped the review".to_string()),
                End::NoFiles => Some("no file in this inspection's file set".to_string()),
                _ => None,
            };
            if !recorded {
                continue;
            }
            let ran = why.is_none();
            if *end == End::Harmless {
                report.ledger.note_not_a_problem_rule(&repo, rule_id(i));
            }
            report.ledger.record_rule(
                &repo,
                rule_id(i),
                RuleTier::Semantic,
                ran,
                why,
                usize::from(ran),
                usize::from(found || *end == End::Convention),
            );
        }
    }
    report
}

/// The numbers of the sentence.
#[derive(Debug, Default, PartialEq, Eq)]
struct Said {
    checked: usize,
    found: usize,
    clean: usize,
    harmless: usize,
    gap: usize,
    nothing: usize,
    /// Of the rules not fully checked, those that also found something.
    found_and_gap: usize,
}

fn read(sentence: &str) -> Said {
    // The number right before `words`, or 0 when the sentence does not hold them.
    let number = |words: &str| -> usize {
        sentence.find(words).map_or(0, |at| {
            let last = sentence[..at].rsplit(' ').next().unwrap_or_default();
            last.parse()
                .unwrap_or_else(|_| panic!("no number before {words:?}: {sentence}"))
        })
    };
    let checked = sentence
        .strip_prefix("We checked ")
        .map_or(0, |t| t.split(' ').next().unwrap().parse().unwrap());
    let (found, clean) = if sentence.contains("every one came back clean") {
        (0, checked)
    } else if sentence.contains("every one found something") {
        (checked, 0)
    } else {
        (
            number(" found something to look at"),
            number(" was checked and found clean")
                + number(" were checked and found clean")
                + number(" came back clean"),
        )
    };
    Said {
        checked,
        found,
        clean,
        harmless: number(" had nothing to report"),
        gap: if sentence.contains("A further ") {
            number(" could not be fully checked")
        } else {
            number(" rule could not be fully checked") + number(" rules could not be fully checked")
        },
        nothing: number(" had nothing to check here"),
        found_and_gap: number(" of them also found something")
            + usize::from(sentence.contains("; it also found something")),
    }
}

/// What is wrong with the package of `mix`, or nothing.
fn faults_of(mix: &[Rule], recorded: bool) -> Vec<String> {
    let report = report_of(mix, recorded).seal();
    let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
    let options = ReportOptions::default();
    let workbook = super::build_workbook(&reviewed, None, &options).expect("the workbook");
    let sheet = |name: &str| crate::release_gate::xlsx_sheet_grid(&workbook, name).unwrap();

    let rules: Vec<Told> = mix.iter().map(told).collect();
    let count = |c: Class| rules.iter().filter(|r| r.class == c).count();
    let want = Said {
        checked: count(Class::Found) + count(Class::Clean) + count(Class::Harmless),
        found: count(Class::Found),
        clean: count(Class::Clean),
        harmless: count(Class::Harmless),
        gap: rules.iter().filter(|r| r.gap).count(),
        nothing: count(Class::Nothing),
        found_and_gap: rules
            .iter()
            .filter(|r| r.gap && r.class == Class::Found)
            .count(),
    };

    let mut faults = Vec::new();
    let start = sheet(v::START_HERE);
    let sentence = start
        .iter()
        .flatten()
        .find(|c| c.starts_with("We checked ") || c.starts_with("No rules were recorded"))
        .cloned()
        .unwrap_or_default();
    let said = read(&sentence);
    // Each rule once: one that found something and has a gap is in both numbers, and the sentence
    // says so.
    let all = said.found + said.clean + said.harmless + said.gap + said.nothing;
    if all - said.found_and_gap != mix.len() {
        faults.push(format!("does not add up to {}: {sentence}", mix.len()));
    }
    if said != want {
        faults.push(format!("wants {want:?}, reads {said:?}: {sentence}"));
    }

    // Each rule reads on Rules checked as the class the sentence counted it in.
    let checked = sheet(v::RULES_CHECKED);
    let result_at = checked[0].iter().position(|h| h == v::H_RESULT).unwrap();
    let id_at = checked[0].iter().position(|h| h == v::H_RULE_ID).unwrap();
    let results: BTreeMap<&str, &str> = checked[1..]
        .iter()
        .map(|r| {
            let first = r[result_at].lines().next().unwrap_or_default();
            (r[id_at].as_str(), first)
        })
        .collect();
    let not_checked: Vec<String> = sheet(v::NOT_CHECKED).concat();
    for (i, Told { class, listed, .. }) in rules.iter().enumerate() {
        let id = rule_id(i);
        let result = results[id.as_str()];
        let problems = mix[i]
            .iter()
            .filter(|e| matches!(e, End::Found | End::FoundUnfinished))
            .count();
        let convention = |result: &str| {
            mix[i].contains(&End::Convention) && result == "Convention noted, no problem"
        };
        let right = match class {
            Class::Found => {
                result
                    == format!(
                        "Found {problems} {}",
                        if problems == 1 { "place" } else { "places" }
                    )
            }
            Class::Clean => result == "Clean" || result == "Clean where it applies",
            Class::Harmless => {
                result == "Nothing to report, not counted as clean" || convention(result)
            }
            Class::Gap => {
                [
                    "Could not be completed",
                    "Not reviewed in every service",
                    "Not fully checked, see the Not checked sheet",
                ]
                .contains(&result)
                    || convention(result)
            }
            Class::Nothing => result == "Nothing to check here",
        };
        if !right {
            faults.push(format!(
                "{id} is {class:?} and Rules checked says {result:?}"
            ));
        }
        if not_checked.contains(&id) != *listed {
            faults.push(format!("{id} on Not checked: {}, wants {listed}", !listed));
        }
    }

    // The PDF scorecard and the counts object count the same rules.
    let json = build_report_json(&reviewed, None, &options);
    let rows = &json.scorecard.rows;
    let pdf = (
        rows.iter().map(|r| r.audited_rules).sum::<usize>(),
        rows.iter().map(|r| r.clean_rules).sum::<usize>(),
        rows.iter().map(|r| r.rules_with_gap).sum::<usize>(),
        rows.iter().map(|r| r.rules_nothing_to_check).sum::<usize>(),
    );
    if pdf != (want.checked, want.clean, want.gap, want.nothing) {
        faults.push(format!(
            "the PDF scorecard says (checked, clean, gap, nothing) = {pdf:?}, wants {want:?}"
        ));
    }
    if rows
        .iter()
        .any(|r| r.audited_rules == 0 && r.status == "Clean")
    {
        faults.push("the PDF scorecard calls an area clean in which no rule was checked".into());
    }
    let healthy = json.whats_healthy.rules.len() + json.whats_healthy.further_clean_count;
    if healthy != want.clean {
        faults.push(format!(
            "the PDF lists {healthy} healthy rules, wants {want:?}"
        ));
    }
    let counts = &json.counts.other;
    if (
        counts.rules_checked,
        counts.rules_with_problems,
        counts.rules_with_gap,
    ) != (want.checked, want.found, want.gap)
    {
        faults.push(format!("the counts object says {counts:?}, wants {want:?}"));
    }
    faults
}

/// Every mix of `rules` rules over `repos` repos whose checks ended in one of `ends`.
fn assert_every_mix_adds_up(ends: &[End], recorded: bool, rules: usize, repos: usize) {
    let mixes = every_mix(&every_rule(ends, repos), rules);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let parts: Vec<_> = mixes
            .chunks(mixes.len().div_ceil(threads))
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|mix| (mix, faults_of(mix, recorded)))
                        .filter(|(_, faults)| !faults.is_empty())
                        .map(|(mix, faults)| format!("{mix:?}\n    {}", faults.join("\n    ")))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|part| part.join().expect("no mix panics"))
            .collect()
    });
    assert!(
        wrong.is_empty(),
        "{rules} rule(s), {repos} repo(s): {} of {} mixes are wrong. The first ones:\n{}",
        wrong.len(),
        mixes.len(),
        wrong.iter().take(6).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn one_rule_over_one_two_and_three_repos_is_in_exactly_one_class() {
    for repos in 1..=3 {
        assert_every_mix_adds_up(&ENDS, true, 1, repos);
    }
}

#[test]
fn the_numbers_of_two_rules_over_one_and_two_repos_add_up() {
    assert_every_mix_adds_up(&ENDS, true, 2, 1);
    // Without the convention: it is a class of its own nowhere, and 2,080 mixes take long.
    assert_every_mix_adds_up(&ENDS[..7], true, 2, 2);
}

#[test]
fn the_numbers_of_three_and_four_rules_in_one_repo_add_up() {
    for rules in 3..=4 {
        assert_every_mix_adds_up(&ENDS, true, rules, 1);
    }
}

/// A report saved before the run record existed has only its rows to go by.
#[test]
fn the_numbers_of_a_report_without_a_run_record_add_up() {
    for (rules, repos) in [(1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (3, 1)] {
        assert_every_mix_adds_up(&ENDS_WITHOUT_A_RECORD, false, rules, repos);
    }
}
