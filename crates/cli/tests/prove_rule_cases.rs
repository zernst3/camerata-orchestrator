//! The free check of the cases of `camerata prove-rule` (no model): every key fits its files, no
//! case gives its fault away, and every rule the AI reads has a case or stands on the list of the
//! ones without, which may only shrink.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use camerata::arch_proof::key::{Expect, Lines, ResolvedCase, Severity};
use camerata::arch_proof::DEFAULT_SLACK;
use camerata::prove_rule::case::{self, Case, FAULT, RIGHT};
use camerata::prove_rule::choose;
use camerata_rules::RuleSet;
use camerata_server::feature_flags::LanguageParking;

/// Rules without a case. This number may only go down. It went up once, from 3 to 9: six rules with a
/// case got a text that reports nothing, so their planted faults could no longer be found.
const WITHOUT_A_CASE_AT_MOST: usize = 9;

/// Files that hold code: the manifests beside them are not counted.
const CODE: [&str; 7] = ["py", "ts", "tsx", "js", "jsx", "sql", "tf"];

/// Components hold code in small pieces, so a case may have more of them than of the files of
/// [`CODE`].
const COMPONENTS: [&str; 3] = ["vue", "svelte", "astro"];

/// Workflows and settings in YAML are code too.
const YAML: [&str; 2] = ["yml", "yaml"];

/// How many lines of one file the correct side may take away or change, unless the key says why it
/// changes more (`changed_on_purpose`).
const CHANGED_LINES_AT_MOST: usize = 8;

fn cases() -> Vec<Case> {
    let root = case::cases_root();
    case::rules_with_a_case(&root)
        .unwrap()
        .iter()
        .flat_map(|rule| case::load(&root, rule).unwrap_or_else(|e| panic!("{rule}: {e}")))
        .collect()
}

fn texts(case: &Case, side: &str) -> BTreeMap<String, String> {
    case::files_under(&case.folder.join(side))
        .unwrap()
        .into_iter()
        .map(|(name, bytes)| (name, String::from_utf8(bytes).unwrap()))
        .collect()
}

fn is_one_of(name: &str, kinds: &[&str]) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|x| kinds.iter().any(|c| x == *c))
}

/// What is wrong with the size of one side of a case, given its files and how many lines each has.
fn size_problem(files: &[(&str, usize)]) -> Option<String> {
    // An empty `__init__.py` only marks a folder as a package.
    let lines_of = |kinds: &[&str]| -> Vec<usize> {
        let held = files.iter().filter(|(_, lines)| *lines > 0);
        held.filter(|(name, _)| is_one_of(name, kinds))
            .map(|(_, lines)| *lines)
            .collect()
    };
    let (whole, components, yaml) = (lines_of(&CODE), lines_of(&COMPONENTS), lines_of(&YAML));
    let app = [whole.as_slice(), &components].concat();
    let all = [app.as_slice(), &yaml].concat();
    if whole.len() > 4 || all.is_empty() || all.len() > 7 {
        return Some(format!(
            "one to four files, with components and workflows up to seven, not {} and {}",
            whole.len(),
            all.len() - whole.len()
        ));
    }
    // A workflow beside one file of code doesn't make that file long enough.
    let alone = match (app.as_slice(), yaml.as_slice()) {
        ([one], _) | ([], [one]) => *one,
        _ => return None,
    };
    (!(150..=300).contains(&alone)).then(|| format!("one file of 150 to 300 lines, not {alone}"))
}

/// The files that differ between the two sides of a case, and what of that its key does not say.
/// `places` are the files the key names on the side with the fault, `twins` those on the correct
/// side. A file that stands on one side only is moved, missing or left over: the key has to name it
/// on the side that has it.
fn side_problems(
    (fault, right): (&BTreeMap<String, String>, &BTreeMap<String, String>),
    (places, twins): (&BTreeSet<&str>, &BTreeSet<&str>),
    changed_on_purpose: bool,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut differs = false;
    let mut most = 0;
    for (here, there, named, side) in [(fault, right, places, FAULT), (right, fault, twins, RIGHT)]
    {
        for file in here.keys().filter(|file| !there.contains_key(*file)) {
            differs = true;
            if !named.contains(file.as_str()) {
                problems.push(format!(
                    "{file} stands only in {side}, and the key names no place in it there"
                ));
            }
        }
    }
    for (file, before) in fault {
        let Some(after) = right.get(file).filter(|after| *after != before) else {
            continue;
        };
        differs = true;
        if !places.contains(file.as_str()) && !twins.contains(file.as_str()) {
            problems.push(format!("{file} differs, and the key does not name it"));
        }
        let (gone, added) = changed_lines(before, after);
        if gone + added == 0 {
            problems.push(format!("only spaces differ in {file}"));
        }
        most = most.max(gone);
        if gone > CHANGED_LINES_AT_MOST && !changed_on_purpose {
            problems.push(format!(
                "{gone} lines of {file} changed, and the key does not say why (changed_on_purpose)"
            ));
        }
    }
    if !differs {
        problems.push("nothing is fixed".to_string());
    }
    if changed_on_purpose && most <= CHANGED_LINES_AT_MOST {
        problems.push(format!(
            "the key explains more changed lines than there are: {most} at most"
        ));
    }
    problems
}

/// The library as this version uses it: every language that can be parked is. The operator's
/// environment is not asked, so the check says the same on every machine.
async fn library() -> RuleSet {
    camerata_rules::load_corpus(Path::new(camerata_rules::DEFAULT_CORPUS_PATH))
        .await
        .unwrap()
        .parked_by(LanguageParking::all_but::<&str>(&[]))
}

fn without_a_case() -> Vec<String> {
    include_str!("fixtures/prove-rule/without-case.txt")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

/// The lines that a comparison of `a` with `b` shows as taken away and as added. A moved line is
/// one of each, so an order that decides the fault counts too. Spaces inside a line do not: a
/// formatter lines up `=` signs again when one name gets longer.
fn changed_lines(a: &str, b: &str) -> (usize, usize) {
    let lines = |text: &str| -> Vec<String> {
        let one = |l: &str| {
            let words = l.trim_start();
            let words_apart: Vec<&str> = words.split_whitespace().collect();
            format!("{}{}", &l[..l.len() - words.len()], words_apart.join(" "))
        };
        text.lines().map(one).collect()
    };
    let (a, b) = (lines(a), lines(b));
    let mut row = vec![0usize; b.len() + 1];
    for x in &a {
        let mut before = 0;
        for (n, y) in b.iter().enumerate() {
            let here = row[n + 1];
            row[n + 1] = if x == y { before + 1 } else { here.max(row[n]) };
            before = here;
        }
    }
    let alike = row[b.len()];
    (a.len() - alike, b.len() - alike)
}

#[test]
fn changed_lines_are_counted_in_both_directions() {
    assert_eq!(changed_lines("a\nb\nc", "a\nb\nc"), (0, 0));
    assert_eq!(changed_lines("a\nb", "a\nx\nb\nb"), (0, 2));
    assert_eq!(changed_lines("a\nb\nb", "a\nb"), (1, 0));
    assert_eq!(changed_lines("a\nb\nc", "b\na\nc"), (1, 1));
    assert_eq!(changed_lines("", "a"), (0, 1));
    assert_eq!(changed_lines("to   = 1", "to = 1"), (0, 0));
    assert_eq!(changed_lines("  a", "    a"), (1, 1));
}

#[test]
fn an_ordinary_call_gives_nothing_away() {
    let found = arch_proof_kit::giveaways_in;
    assert!(found("with transaction.atomic():").is_empty());
    assert!(found("const first = await Promise.race([load(), late]);").is_empty());
    assert_eq!(found("// Promise.race drops the slower one"), ["1: race"]);
    assert_eq!(found("await Promise.race([a, race])"), ["1: race"]);
    assert_eq!(found("  # no transaction.atomic here"), ["1: atomic"]);
    assert_eq!(
        found("# not atomic\n    @atomic"),
        ["1: atomic", "2: atomic"]
    );
}

#[test]
fn every_key_fits_its_files() {
    let cases = cases();
    assert!(!cases.is_empty());
    let mut found = Vec::new();
    for case in &cases {
        // `case::load` found every place; here: the two sides differ only where the key says.
        let planted = |of: fn(&ResolvedCase) -> &Vec<Lines>| -> BTreeSet<&str> {
            let faults = case.resolved.cases.iter();
            let faults = faults.filter(|c| c.expect == Expect::Finding);
            faults.flat_map(of).map(|l| l.file.as_str()).collect()
        };
        let on_purpose = case
            .key
            .cases
            .iter()
            .any(|c| c.changed_on_purpose.is_some());
        let problems = side_problems(
            (&texts(case, FAULT), &texts(case, RIGHT)),
            (&planted(|c| &c.places), &planted(|c| &c.twin)),
            on_purpose,
        );
        found.extend(problems.iter().map(|p| format!("{}: {p}", case.label())));
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// The two sides of an invented case: each file with its text.
fn side(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(name, text)| ((*name).to_string(), (*text).to_string()))
        .collect()
}

#[test]
fn a_moved_or_missing_file_is_noticed_and_allowed_where_the_key_names_it() {
    let fault = side(&[("app/a.ts", "a"), ("app/a.test.ts", "t")]);
    let right = side(&[("app/a.ts", "a"), ("app/tests/a.test.ts", "t")]);
    let named = |file: &'static str| BTreeSet::from([file]);
    let moved = |places: &BTreeSet<&str>, twins: &BTreeSet<&str>| {
        side_problems((&fault, &right), (places, twins), false)
    };
    assert!(moved(&named("app/a.test.ts"), &named("app/tests/a.test.ts")).is_empty());
    // Named on the wrong side, or on one side only.
    assert_eq!(
        moved(&named("app/a.test.ts"), &named("app/a.ts")),
        ["app/tests/a.test.ts stands only in right, and the key names no place in it there"]
    );
    assert_eq!(
        moved(&named("app/tests/a.test.ts"), &named("app/a.test.ts")).len(),
        2
    );
    // Missing on the side with the fault: the fault is that the file isn't there.
    let without = side(&[("app/a.ts", "a")]);
    let missing = |twins: &BTreeSet<&str>| {
        side_problems((&without, &right), (&named("app/a.ts"), twins), false)
    };
    assert!(missing(&named("app/tests/a.test.ts")).is_empty());
    assert_eq!(missing(&named("app/a.ts")).len(), 1);
}

#[test]
fn many_changed_lines_need_a_reason_in_the_key() {
    let long = |word: &str| -> String { (0..9).map(|n| format!("{word} {n}\n")).collect() };
    let (fault, right) = (
        side(&[("app/a.ts", &long("old"))]),
        side(&[("app/a.ts", &long("new"))]),
    );
    let named = BTreeSet::from(["app/a.ts"]);
    let said = |right: &BTreeMap<String, String>, on_purpose| {
        side_problems((&fault, right), (&named, &named), on_purpose)
    };
    assert_eq!(said(&right, false).len(), 1);
    assert!(said(&right, true).is_empty());
    // The reason goes when the lines do, and it excuses nothing else.
    let small = side(&[("app/a.ts", &long("old").replace("old 3", "new"))]);
    assert!(said(&small, false).is_empty());
    assert_eq!(said(&small, true).len(), 1);
    let unnamed = BTreeSet::from(["app/b.ts"]);
    let other_file = side_problems((&fault, &right), (&unnamed, &unnamed), true);
    assert_eq!(other_file.len(), 1, "{other_file:?}");
    assert!(!said(&fault, false).is_empty(), "nothing is fixed");
}

#[test]
fn components_and_workflows_count_as_code() {
    let problem = |files: &[(&str, usize)]| size_problem(files).is_some();
    for kind in [COMPONENTS.as_slice(), &YAML].concat() {
        let (page, part) = (format!("app/page.{kind}"), format!("app/part.{kind}"));
        assert!(!problem(&[(&page, 200)]), "{kind}");
        assert!(problem(&[(&page, 40)]), "{kind}");
        assert!(!problem(&[(&page, 40), (&part, 20)]), "{kind}");
        // A short file beside a component is an ordinary app, one beside a workflow is not.
        let short = [(page.as_str(), 40), ("app/main.ts", 5)];
        assert_eq!(problem(&short), YAML.contains(&kind), "{kind}");
        assert!(!problem(&[(&page, 40), ("app/main.ts", 200)]), "{kind}");
        let seven = [(page.as_str(), 40); 7];
        assert!(!problem(&seven), "{kind}");
        assert!(problem(&[(page.as_str(), 40); 8]), "{kind}");
    }
    let code = [("app/a.ts", 20); 5];
    assert!(!problem(&code[..4]) && problem(&code));
    // A manifest is no code, and neither is an empty file.
    assert!(problem(&[
        ("app/package.json", 200),
        ("app/__init__.py", 0)
    ]));
}

#[test]
fn a_case_has_the_size_of_ordinary_code() {
    let mut found = Vec::new();
    for case in cases() {
        for side in [FAULT, RIGHT] {
            let texts = texts(&case, side);
            let files: Vec<(&str, usize)> = texts
                .iter()
                .map(|(name, text)| (name.as_str(), text.lines().count()))
                .collect();
            let problem = size_problem(&files);
            found.extend(problem.map(|p| format!("{}/{side}: {p}", case.label())));
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn the_look_alike_is_clear_of_the_planted_place() {
    let near = |a: &Lines, b: &Lines| {
        a.file == b.file
            && a.first <= b.last + 2 * DEFAULT_SLACK
            && b.first <= a.last + 2 * DEFAULT_SLACK
    };
    for case in cases() {
        let of = |expect: Expect| -> Vec<&Lines> {
            case.resolved
                .cases
                .iter()
                .filter(|c| c.expect == expect)
                .flat_map(|c| &c.places)
                .collect()
        };
        for planted in of(Expect::Finding) {
            for alike in of(Expect::NoFinding) {
                assert!(
                    !near(planted, alike),
                    "{}: {planted:?} and {alike:?}",
                    case.rule
                );
            }
        }
    }
}

#[test]
fn no_case_gives_its_fault_away() {
    let mut found = Vec::new();
    for case in cases() {
        let raw: toml::Value =
            toml::from_str(&std::fs::read_to_string(case.folder.join(case::KEY_FILE)).unwrap())
                .unwrap();
        let mut key_texts = vec![case.rule.clone()];
        key_texts.extend(Some(case.name.clone()).filter(|name| !name.is_empty()));
        let reasons = case.key.cases.iter();
        key_texts.extend(reasons.filter_map(|c| c.changed_on_purpose.clone()));
        for c in raw["case"].as_array().unwrap() {
            key_texts.push(c["id"].as_str().unwrap().to_string());
            key_texts.push(c["note"].as_str().unwrap().to_string());
        }
        for side in [FAULT, RIGHT] {
            for (name, text) in texts(&case, side) {
                // The file's own name counts as text of the case.
                let all = format!("{name}\n{text}");
                for word in arch_proof_kit::giveaways_in(&all) {
                    found.push(format!("{}/{side}/{name}: {word}", case.rule));
                }
                for t in key_texts.iter().filter(|t| all.contains(t.as_str())) {
                    found.push(format!("{}/{side}/{name}: key text `{t}`", case.rule));
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// A lowest severity above the rule's own highest could never be reached, and a paid run would show
/// that as a fault of the model.
#[tokio::test]
async fn every_expected_severity_can_be_reached() {
    let library = library().await;
    let mut stated = 0;
    for case in cases() {
        let Some(lowest) = case.accepted().lowest else {
            continue;
        };
        stated += 1;
        let rule = library.get_by_id(&case.rule).expect("the rule");
        let highest = rule.max_severity.as_deref().and_then(Severity::parse);
        assert!(
            highest.is_none_or(|most| lowest <= most),
            "{}: at least {} expected, and the rule is at most {:?}",
            case.label(),
            lowest.word(),
            rule.max_severity
        );
    }
    assert!(stated > 0);
}

/// Rules whose text gives both cases of a pair the same severity: the pair shows that a second
/// condition, such as a login that anybody can get, doesn't make the fault milder.
const PAIRS_OF_ONE_SEVERITY: [&str; 1] = ["ARCH-MESSAGE-RECIPIENT-FIXED-1"];

/// Two cases of one rule in the same app are the same fault, once harmless and once serious: they
/// accept other severities, and only the lines that make the difference differ. Two cases in apps
/// of their own are two faults, and nothing ties them together.
#[test]
fn a_pair_of_cases_is_the_same_code_with_another_severity() {
    let cases = cases();
    let app = |case: &Case| -> BTreeSet<String> {
        texts(case, FAULT)
            .keys()
            .filter_map(|file| file.split('/').next().map(str::to_string))
            .collect()
    };
    let mut pairs = 0;
    for (n, a) in cases.iter().enumerate() {
        for b in cases[n + 1..]
            .iter()
            .filter(|b| b.rule == a.rule && app(a) == app(b))
        {
            pairs += 1;
            assert_eq!(
                a.accepted() == b.accepted(),
                PAIRS_OF_ONE_SEVERITY.contains(&a.rule.as_str()),
                "{}",
                a.rule
            );
            assert_eq!(texts(a, RIGHT), texts(b, RIGHT), "{}: fixed alike", a.rule);
            let (one, two) = (texts(a, FAULT), texts(b, FAULT));
            assert!(one.keys().eq(two.keys()), "{}: the same files", a.rule);
            let differ: usize = one
                .iter()
                .map(|(file, text)| {
                    let (gone, added) = changed_lines(text, &two[file]);
                    gone.max(added)
                })
                .sum();
            assert!((1..=10).contains(&differ), "{}: {differ} lines", a.rule);
        }
    }
    assert!(pairs > 0);
}

/// The selection a paid run would make, for free: a case whose code would not select its rule is
/// found here and not by the operator. One of four parts, so that the parts run side by side: every
/// side of every case is a scan of its own.
async fn a_quarter_of_the_cases_select_their_rule(quarter: usize) {
    for case in cases().into_iter().skip(quarter).step_by(4) {
        for side in [FAULT, RIGHT] {
            let sources: Vec<_> = std::fs::read_dir(case.folder.join(side))
                .unwrap()
                .flatten()
                .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
                .collect();
            let scan = camerata_server::onboard::scan_repos(
                &sources,
                Vec::new(),
                &camerata_server::onboard::scope::ScanScope::none(),
            )
            .await;
            let selected = camerata::inspect_cmd::curated_rule_selection(&scan.proposed_rules);
            assert!(
                choose::narrowed(&selected, &case.rule).is_some(),
                "{}/{side}",
                case.rule
            );
        }
    }
}

#[tokio::test]
async fn an_inspection_of_the_case_selects_its_rule_first_quarter() {
    a_quarter_of_the_cases_select_their_rule(0).await;
}

#[tokio::test]
async fn an_inspection_of_the_case_selects_its_rule_second_quarter() {
    a_quarter_of_the_cases_select_their_rule(1).await;
}

#[tokio::test]
async fn an_inspection_of_the_case_selects_its_rule_third_quarter() {
    a_quarter_of_the_cases_select_their_rule(2).await;
}

#[tokio::test]
async fn an_inspection_of_the_case_selects_its_rule_last_quarter() {
    a_quarter_of_the_cases_select_their_rule(3).await;
}

/// The rules the AI reads that have neither a case nor a line on the list.
fn uncovered(
    read: &BTreeSet<String>,
    with: &BTreeSet<String>,
    listed: &BTreeSet<String>,
) -> Vec<String> {
    read.iter()
        .filter(|id| !with.contains(*id) && !listed.contains(*id))
        .cloned()
        .collect()
}

#[tokio::test]
async fn a_rule_the_ai_reads_has_a_case_or_stands_on_the_shrinking_list() {
    let library = library().await;
    let read: BTreeSet<String> = library
        .iter()
        .filter(|r| choose::read_by_the_ai(&library, r))
        .map(|r| r.id_str().to_string())
        .collect();
    let with: BTreeSet<String> = cases().into_iter().map(|c| c.rule).collect();
    let list = without_a_case();
    let listed: BTreeSet<String> = list.iter().cloned().collect();
    assert_eq!(list.len(), listed.len(), "no rule stands twice on the list");
    assert!(
        list.len() <= WITHOUT_A_CASE_AT_MOST,
        "the list may only shrink: {} of at most {WITHOUT_A_CASE_AT_MOST}",
        list.len()
    );
    let missing = uncovered(&read, &with, &listed);
    assert!(
        missing.is_empty(),
        "a rule the AI reads needs a case under fixtures/prove-rule/cases: {missing:?}"
    );
    let done: Vec<_> = listed.intersection(&with).collect();
    assert!(
        done.is_empty(),
        "these have a case, take them off: {done:?}"
    );
    let gone: Vec<_> = listed.difference(&read).collect();
    assert!(gone.is_empty(), "no longer read by the AI: {gone:?}");
    let stray: Vec<_> = with.difference(&read).collect();
    assert!(
        stray.is_empty(),
        "a case of a rule the AI does not read: {stray:?}"
    );

    // One rule more than the cases and the list cover is found.
    let mut more = read.clone();
    more.insert("ACME-NEW-RULE-1".to_string());
    assert_eq!(uncovered(&more, &with, &listed), ["ACME-NEW-RULE-1"]);
}

#[tokio::test]
async fn parked_and_automatic_rules_are_refused_with_their_reason() {
    let library = library().await;
    let said = |id: &str| choose::refusal(&library, id).unwrap_or_default();
    for id in choose::ANSWERED_BY_A_CHECK {
        assert!(library.get_by_id(id).is_some(), "{id} is in the library");
        assert!(said(id).contains("free tests cover it"), "{}", said(id));
    }
    let mut parked = 0;
    let mut off = 0;
    for rule in library.iter().filter(|r| r.is_inspectable()) {
        if library.parked_language(rule).is_some() {
            assert!(said(rule.id_str()).contains("parked in this version"));
            parked += 1;
        } else if rule.is_opt_in_only() {
            assert!(said(rule.id_str()).contains("is off by default"));
            off += 1;
        }
    }
    assert!(parked > 0 && off > 0, "{parked} and {off}");
    // Switched on, the language's rules can be proven like any other.
    let on = library.clone().parked_by(LanguageParking::none());
    let rust = on
        .iter()
        .find(|r| choose::read_by_the_ai(&on, r) && !choose::read_by_the_ai(&library, r))
        .expect("a parked rule");
    assert!(choose::refusal(&on, rust.id_str()).is_none());
    assert!(said("ACME-NOT-A-RULE-1").contains("is not a rule of the library"));
}

#[tokio::test]
async fn a_control_run_keeps_the_rule_and_replaces_its_text() {
    let library = library().await;
    let rule = "SEC-NO-OPEN-REDIRECT-1";
    let changed = choose::with_unrelated_text(&library, rule);
    assert_eq!(changed.iter().count(), library.iter().count());
    let (before, after) = (
        library.get_by_id(rule).unwrap(),
        changed.get_by_id(rule).unwrap(),
    );
    assert_ne!(before.content_hash(), after.content_hash());
    assert_eq!(changed.parking(), library.parking());
    let left = toml::to_string(after)
        .unwrap_or_else(|_| format!("{after:?}"))
        .to_ascii_lowercase();
    assert!(!left.contains("redirect to"), "{left}");
    let other = "PYTHON-NO-BLOCKING-IO-ASYNC-1";
    assert_eq!(
        library.get_by_id(other).unwrap().content_hash(),
        changed.get_by_id(other).unwrap().content_hash()
    );
}
