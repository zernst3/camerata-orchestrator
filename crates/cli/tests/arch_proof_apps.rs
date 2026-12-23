//! The proof apps of the architecture rules (#1663), checked in code with no model: the keys
//! read and point at real lines, the twins hold none of the planted code, nothing in an app gives
//! a case away or holds a key's text, every architecture rule has a planted case and a twin (or
//! is on the frozen list of rules still to prove), and the saved finder answers land where the
//! keys say.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use camerata::arch_proof::judge::{judge_run, verdicts, RunResult, Verdict};
use camerata::arch_proof::key::{
    clashes, load_keys, rules_of, Area, Expect, Lines, ResolvedKey, Shape,
};
use camerata::arch_proof::report;
use camerata::arch_proof::rows::{Row, RunInput};
use camerata::arch_proof::{apps_root, fixtures_root, keys_root, DEFAULT_SLACK};
use camerata_server::ai_audit::agent_finder::pieces::{plan_pieces, units_for, TARGET_BYTES};
use camerata_server::ai_audit::agent_finder::Piece;

/// The architecture rules of the stories that do not start with `ARCH-` (#1669). When one of
/// them is in the library it must be proven like the others.
const ARCH_UI_RULES: [&str; 4] = [
    "UI-STALE-RESPONSE-1",
    "UI-DOUBLE-SUBMIT-1",
    "UI-ERROR-BOUNDARY-1",
    "UI-OPTIMISTIC-UNDO-1",
];

/// How many rules the frozen list held when it was written. It may only go down: raising it
/// means a rule entered the library with no proof.
const UNPROVEN_AT_MOST: usize = 43;

/// The gaps `shapes-to-plant.txt` holds: shapes a rule lacks plus cases an area lacks. It may
/// only go down. It went from 143 to 149 once, when two rules left `unproven.txt` with their first
/// planted case (#1776): a rule there lacks all six shapes and is not counted here.
const SHAPE_GAPS_AT_MOST: usize = 149;

/// Planted cases each of payments, sign in and the app against its server needs (#1663).
const AREA_CASES: usize = 12;

/// Words that would tell a reader where a case is, as whole words in any letter case.
const GIVEAWAYS: [&str; 26] = [
    "todo",
    "fixme",
    "hack",
    "xxx",
    "bug",
    "buggy",
    "race",
    "racy",
    "unbounded",
    "atomic",
    "non-atomic",
    "planted",
    "trap",
    "twin",
    "unsafe",
    "vulnerable",
    "insecure",
    "leak",
    "leaks",
    "fault",
    "faulty",
    "waterfall",
    "naive",
    "oops",
    "deliberately",
    "intentionally",
];

fn keys() -> Vec<ResolvedKey> {
    load_keys(&keys_root(), &apps_root()).expect("every key reads and every place resolves")
}

fn read(app: &str, file: &str) -> Option<String> {
    std::fs::read_to_string(apps_root().join(app).join(file)).ok()
}

fn app_files(app: &str) -> Vec<(String, String)> {
    arch_proof_kit::app_files(&apps_root())[app]
        .iter()
        .map(|rel| (rel.clone(), read(app, rel).unwrap()))
        .collect()
}

/// The text of the first line of a resolved place in `app`.
fn marker_of(_key: &ResolvedKey, _case: &str, lines: &Lines, app: &str) -> String {
    let text = read(app, &lines.file).unwrap();
    text.lines().nth(lines.first - 1).unwrap().to_string()
}

#[test]
fn every_key_reads_and_no_two_keys_clash() {
    let keys = keys();
    assert!(!keys.is_empty(), "the proof has at least one key");
    assert!(clashes(&keys).is_empty(), "{:?}", clashes(&keys));
    for key in &keys {
        for repo in key.apps().into_iter().chain(key.twins()) {
            assert!(apps_root().join(repo).is_dir(), "{repo}");
        }
    }
}

/// The repository that mirrors `repo` on the other side of `key`: the twin of an app or of a
/// server, or the app or server of a twin.
fn counterpart<'a>(key: &'a ResolvedKey, repo: &str) -> &'a str {
    let (apps, twins) = (key.apps(), key.twins());
    if let Some(i) = apps.iter().position(|a| *a == repo) {
        return twins[i];
    }
    let i = twins
        .iter()
        .position(|t| *t == repo)
        .unwrap_or_else(|| panic!("{repo} is not a repository of the key of {}", key.app));
    apps[i]
}

#[test]
fn every_app_has_a_key_and_its_twin() {
    let keys = keys();
    let named: BTreeSet<&str> = keys
        .iter()
        .flat_map(|k| k.apps().into_iter().chain(k.twins()))
        .collect();
    for app in arch_proof_kit::app_files(&apps_root()).keys() {
        assert!(named.contains(app.as_str()), "{app} is in no key");
    }
}

/// Whether `line` (trimmed) is a line of `app`'s `file`.
fn has_line(app: &str, file: &str, line: &str) -> bool {
    read(app, file).is_some_and(|t| t.lines().any(|l| l.trim() == line.trim()))
}

#[test]
fn every_planted_case_differs_from_its_twin() {
    // A case across files names both ends, and one end may rightly be the same in the twin (the
    // server route a page calls wrongly); a fix may keep the planted line and move it (an email
    // sent after the answer). And a case of something missing differs only by the file the twin
    // adds. So: a file of its places reads differently in the twin, or a twin place is in a file
    // the app does not have.
    for key in keys() {
        for case in key.cases.iter().filter(|c| c.expect == Expect::Finding) {
            let file_changed = case
                .places
                .iter()
                .any(|p| read(counterpart(&key, &p.app), &p.file) != read(&p.app, &p.file));
            let file_added = case
                .twin
                .iter()
                .any(|t| read(counterpart(&key, &t.app), &t.file).is_none());
            assert!(
                file_changed || file_added,
                "{}: the twin is the same as the app",
                case.id
            );
        }
    }
}

#[test]
fn the_app_does_not_hold_any_fix_of_its_twin() {
    for key in keys() {
        for case in key.cases.iter().filter(|c| c.expect == Expect::Finding) {
            for place in &case.twin {
                let fixed = marker_of(&key, &case.id, place, &place.app);
                assert!(
                    !has_line(counterpart(&key, &place.app), &place.file, &fixed),
                    "{}: the app's {} already has the fix `{}`",
                    case.id,
                    place.file,
                    fixed.trim()
                );
            }
        }
    }
}

#[test]
fn no_app_file_gives_a_case_away() {
    let mut found = Vec::new();
    for app in arch_proof_kit::app_files(&apps_root()).keys() {
        for (rel, text) in app_files(app) {
            for (n, line) in text.lines().enumerate() {
                let words: Vec<String> = line
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                    .map(str::to_ascii_lowercase)
                    .collect();
                for word in GIVEAWAYS {
                    if words.iter().any(|w| w == word) {
                        found.push(format!("{app}/{rel}:{}: {word}", n + 1));
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "words that give a case away: {found:#?}");
}

/// Every piece of a key's own text: its case ids, its notes and the ids of its rules.
fn key_texts(keys: &[ResolvedKey]) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    for path in std::fs::read_dir(keys_root()).unwrap().flatten() {
        let raw: toml::Value =
            toml::from_str(&std::fs::read_to_string(path.path()).unwrap()).unwrap();
        for case in raw["case"].as_array().unwrap() {
            texts.push(case["id"].as_str().unwrap().to_string());
            texts.push(case["note"].as_str().unwrap().to_string());
        }
    }
    texts.extend(rules_of(keys).into_keys());
    texts
}

#[test]
fn no_app_holds_any_text_of_a_key() {
    let keys = keys();
    let texts = key_texts(&keys);
    assert!(texts.len() > 50, "the key texts were read: {}", texts.len());
    for app in arch_proof_kit::app_files(&apps_root()).keys() {
        for (rel, text) in app_files(app) {
            for t in &texts {
                assert!(
                    !text.contains(t.as_str()),
                    "{app}/{rel} holds key text `{t}`"
                );
            }
        }
    }
    // The keys sit beside the apps, never inside one.
    assert!(!keys_root().starts_with(apps_root()));
    assert!(!fixtures_root().join("apps").join("keys").exists());
}

#[test]
fn the_proof_has_enough_traps_and_cases_across_files() {
    let keys = keys();
    let traps = keys
        .iter()
        .flat_map(|k| &k.cases)
        .filter(|c| c.expect == Expect::NoFinding)
        .count();
    let across = keys
        .iter()
        .flat_map(|k| &k.cases)
        .filter(|c| c.expect == Expect::Finding)
        .filter(|c| {
            c.places
                .iter()
                .map(|p| &p.file)
                .collect::<BTreeSet<_>>()
                .len()
                >= 2
        })
        .count();
    assert!(traps >= 10, "{traps} traps, #1663 asks for at least 10");
    assert!(
        across >= 3,
        "{across} cases across two files, #1663 asks for at least 3"
    );
}

#[test]
fn every_rule_of_a_key_has_a_planted_case_with_a_twin() {
    for key in keys() {
        for rule in &key.rules {
            let planted: Vec<_> = key
                .cases
                .iter()
                .filter(|c| c.rule == rule.id && c.expect == Expect::Finding)
                .collect();
            assert!(
                !planted.is_empty(),
                "{}: {} has no planted case",
                key.app,
                rule.id
            );
            assert!(planted.iter().all(|c| !c.twin.is_empty()), "{}", rule.id);
        }
    }
}

#[test]
fn a_trap_is_further_than_the_slack_from_every_planted_case_of_its_rule() {
    for key in keys() {
        // A trap, and a place not followed: a row on either is wrong.
        for trap in key.cases.iter().filter(|c| c.expect != Expect::Finding) {
            for case in key
                .cases
                .iter()
                .filter(|c| c.expect == Expect::Finding && c.rule == trap.rule)
            {
                for t in &trap.places {
                    for p in case
                        .places
                        .iter()
                        .filter(|p| p.app == t.app && p.file == t.file)
                    {
                        let apart = t.first > p.last + 2 * DEFAULT_SLACK
                            || p.first > t.last + 2 * DEFAULT_SLACK;
                        assert!(apart, "the trap {} is too close to {}", trap.id, case.id);
                    }
                }
            }
        }
    }
}

fn unproven() -> Vec<String> {
    std::fs::read_to_string(fixtures_root().join("unproven.txt"))
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn every_architecture_rule_of_the_library_is_proven_or_on_the_frozen_list() {
    let corpus = camerata_rules::load_corpus(Path::new(camerata_rules::DEFAULT_CORPUS_PATH))
        .await
        .unwrap();
    let architecture: BTreeSet<String> = corpus
        .iter()
        .map(|r| r.id.0.clone())
        .filter(|id| id.starts_with("ARCH-") || ARCH_UI_RULES.contains(&id.as_str()))
        .collect();
    let proven: BTreeSet<String> = rules_of(&keys()).into_keys().collect();
    let listed = unproven();
    let listed_set: BTreeSet<String> = listed.iter().cloned().collect();
    assert_eq!(
        listed.len(),
        listed_set.len(),
        "a rule is on the list twice"
    );
    assert!(
        listed.len() <= UNPROVEN_AT_MOST,
        "the list of unproven rules grew to {}: a new rule needs a planted case and a twin",
        listed.len()
    );
    let missing: Vec<_> = architecture
        .iter()
        .filter(|id| !proven.contains(*id) && !listed_set.contains(*id))
        .collect();
    assert!(
        missing.is_empty(),
        "architecture rules with no planted case or no twin: {missing:?}"
    );
    let done: Vec<_> = listed_set.intersection(&proven).collect();
    assert!(
        done.is_empty(),
        "proven now, take them off the list: {done:?}"
    );
    let gone: Vec<_> = listed_set.difference(&architecture).collect();
    assert!(gone.is_empty(), "no longer in the library: {gone:?}");
}

#[test]
fn the_frozen_list_fails_when_a_rule_has_no_proof() {
    // The check above, over a library that has one rule more than the keys and the list cover.
    let proven: BTreeSet<String> = rules_of(&keys()).into_keys().collect();
    let listed: BTreeSet<String> = unproven().into_iter().collect();
    let architecture: BTreeSet<String> = proven
        .iter()
        .chain(&listed)
        .cloned()
        .chain(["ARCH-NEW-WITHOUT-PROOF-1".to_string()])
        .collect();
    let missing: Vec<_> = architecture
        .iter()
        .filter(|id| !proven.contains(*id) && !listed.contains(*id))
        .collect();
    assert_eq!(missing, ["ARCH-NEW-WITHOUT-PROOF-1"]);
}

fn answers() -> Vec<arch_proof_kit::Answer> {
    arch_proof_kit::load_answers(&fixtures_root().join("answers"))
}

#[test]
fn every_saved_answer_quotes_one_line_of_its_app() {
    for answer in answers() {
        let text = read(&answer.app, &answer.path)
            .unwrap_or_else(|| panic!("{}/{} is not a file", answer.app, answer.path));
        let lines = arch_proof_kit::lines_quoting(&text, &answer.code);
        assert_eq!(
            lines.len(),
            1,
            "{}/{}: `{}` is on {lines:?}",
            answer.app,
            answer.path,
            answer.code
        );
    }
}

/// The line of each answer, by (app, path).
fn answer_lines() -> Vec<(arch_proof_kit::Answer, usize)> {
    answers()
        .into_iter()
        .map(|a| {
            let text = read(&a.app, &a.path).unwrap();
            let line = arch_proof_kit::lines_quoting(&text, &a.code)[0];
            (a, line)
        })
        .collect()
}

fn on(lines: &Lines, app: &str, path: &str, line: usize) -> bool {
    lines.app == app
        && lines.file == path
        && line + DEFAULT_SLACK >= lines.first
        && line <= lines.last + DEFAULT_SLACK
}

#[test]
fn the_saved_answers_find_every_planted_case_and_nothing_else() {
    let keys = keys();
    let answered = answer_lines();
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for (answer, line) in &answered {
        let key = keys
            .iter()
            .find(|k| k.apps().contains(&answer.app.as_str()))
            .unwrap_or_else(|| panic!("{} has no key", answer.app));
        let hit = key.cases.iter().find(|c| {
            c.expect == Expect::Finding
                && c.rule == answer.label
                && c.places
                    .iter()
                    .any(|p| on(p, &answer.app, &answer.path, *line))
        });
        let case = hit.unwrap_or_else(|| {
            panic!(
                "{} at {}:{line} lands on no planted case of its rule",
                answer.label, answer.path
            )
        });
        let range = key
            .rules
            .iter()
            .find(|r| r.id == case.rule)
            .unwrap()
            .severity;
        assert!(
            range.holds(&answer.severity),
            "{}: {} is outside {}",
            case.id,
            answer.severity,
            range.words()
        );
        *found.entry(case.id.clone()).or_default() += 1;
    }
    for key in &keys {
        for case in key.cases.iter().filter(|c| c.expect == Expect::Finding) {
            assert!(
                found.contains_key(&case.id),
                "no saved answer finds {}",
                case.id
            );
        }
    }
}

#[test]
fn the_saved_answers_hold_no_text_of_a_key() {
    let texts = key_texts(&keys());
    let rule_ids: BTreeSet<String> = rules_of(&keys()).into_keys().collect();
    for answer in answers() {
        let words = [
            &answer.title,
            &answer.what,
            &answer.why,
            &answer.business,
            &answer.fix,
        ];
        for t in texts.iter().filter(|t| !rule_ids.contains(*t)) {
            for w in words {
                assert!(!w.contains(t.as_str()), "an answer holds key text `{t}`");
            }
        }
    }
}

/// The gaps of the stricter proof, as `shapes-to-plant.txt` writes them, and their sum.
fn shape_gaps(keys: &[ResolvedKey]) -> (Vec<String>, usize) {
    let mut lines = Vec::new();
    let mut total = 0;
    for rule in rules_of(keys).into_keys() {
        let have: BTreeSet<Shape> = keys
            .iter()
            .flat_map(|k| &k.cases)
            .filter(|c| c.rule == rule && c.expect == Expect::Finding)
            .filter_map(|c| c.shape)
            .collect();
        let missing: Vec<&str> = Shape::ALL
            .into_iter()
            .filter(|s| !have.contains(s))
            .map(Shape::word)
            .collect();
        if !missing.is_empty() {
            total += missing.len();
            lines.push(format!("{rule}: {}", missing.join(", ")));
        }
    }
    for area in Area::ALL {
        let planted = keys
            .iter()
            .flat_map(|k| &k.cases)
            .filter(|c| c.expect == Expect::Finding && c.area == Some(area))
            .count();
        if planted < AREA_CASES {
            total += AREA_CASES - planted;
            lines.push(format!(
                "area {}: {} more",
                area.word(),
                AREA_CASES - planted
            ));
        }
    }
    (lines, total)
}

#[test]
fn every_rule_is_planted_in_all_six_shapes_or_its_gap_is_on_the_frozen_list() {
    let (gaps, total) = shape_gaps(&keys());
    let listed: Vec<String> = std::fs::read_to_string(fixtures_root().join("shapes-to-plant.txt"))
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    assert_eq!(
        gaps, listed,
        "shapes-to-plant.txt must name exactly the gaps the keys leave: a closed gap comes off it"
    );
    assert!(
        total <= SHAPE_GAPS_AT_MOST,
        "the gaps grew to {total}: a new rule or case comes with its six shapes"
    );
}

#[test]
fn the_shape_list_fails_when_a_rule_lacks_a_shape_it_does_not_name() {
    // The check above, over the keys with one more rule planted in one shape only.
    let mut keys = keys();
    let mut extra = keys[0].cases[0].clone();
    extra.id = "one-shape-only".into();
    extra.rule = "ARCH-NEW-ONE-SHAPE-1".into();
    extra.shape = Some(Shape::Plain);
    extra.area = None;
    let mut rule = keys[0].rules[0].clone();
    rule.id = "ARCH-NEW-ONE-SHAPE-1".into();
    keys[0].rules.push(rule);
    keys[0].cases.push(extra);
    let (gaps, total) = shape_gaps(&keys);
    assert!(gaps.contains(&"ARCH-NEW-ONE-SHAPE-1: behind a helper, split over files, across parts, other names, long file".to_string()));
    assert_eq!(total, shape_gaps(&self::keys()).1 + 5);
}

/// Apps that an inspection reads in one part, so their `across parts` cases cross no border
/// between two parts. Every other app must be cut, and its cases must lie on both sides.
const READ_IN_ONE_PART: [&str; 1] = ["acme-arch-shop"];

/// The lines a file has at least when a case is planted in it as `long file`.
const LONG_FILE_LINES: usize = 110;

/// Cases of the shop with the shape `split over files` whose places name one file only, or two
/// of which one names the other. It may only shrink.
const LOOSELY_SPLIT: [&str; 4] = [
    "cancelled-orders-are-never-recognised",
    "carrier-added-to-the-written-file",
    "rating-read-by-each-badge",
    "supplier-list-skips-the-lowest-price",
];

/// The planted cases of `shape` with their app.
fn planted_as(shape: Shape) -> Vec<(String, camerata::arch_proof::key::ResolvedCase)> {
    let mut out = Vec::new();
    for key in keys() {
        for case in key.cases {
            if case.expect == Expect::Finding && case.shape == Some(shape) {
                out.push((key.app.clone(), case));
            }
        }
    }
    out
}

#[test]
fn a_case_across_parts_lies_on_both_sides_of_a_border_an_inspection_cuts() {
    for (app, case) in planted_as(Shape::AcrossParts) {
        // An app and its server in a repository of its own are never read in one part.
        let mut borders: BTreeMap<&str, Vec<Piece>> = BTreeMap::new();
        for place in &case.places {
            borders.entry(place.app.as_str()).or_insert_with(|| {
                let files = app_files(&place.app);
                plan_pieces(&units_for(&place.app, &files), &files, TARGET_BYTES, None)
            });
        }
        let parts: usize = borders.values().map(Vec::len).sum();
        if READ_IN_ONE_PART.contains(&app.as_str()) {
            assert_eq!(parts, 1, "{app} is cut now: take it off the list");
            continue;
        }
        let touched: BTreeSet<(&str, usize)> = case
            .places
            .iter()
            .filter_map(|p| {
                borders[p.app.as_str()]
                    .iter()
                    .position(|piece| piece.files.contains(&p.file))
                    .map(|part| (p.app.as_str(), part))
            })
            .collect();
        assert!(
            touched.len() >= 2,
            "{} of {app} lies in one of its {parts} parts",
            case.id
        );
    }
}

#[test]
fn a_case_in_a_long_file_is_in_a_long_file() {
    for (app, case) in planted_as(Shape::LongFile) {
        let longest = case
            .places
            .iter()
            .map(|p| read(&p.app, &p.file).unwrap().lines().count())
            .max()
            .unwrap();
        assert!(
            longest >= LONG_FILE_LINES,
            "{} of {app}: its longest file has {longest} lines",
            case.id
        );
    }
}

/// Whether a line of `file` in `app` names `other`: its file name, or an import whose path (or
/// Python module) ends in it.
fn names(app: &str, file: &str, other: &str) -> bool {
    let other = Path::new(other);
    let name = other.file_name().unwrap().to_string_lossy();
    let stem = other.file_stem().unwrap().to_string_lossy();
    let ends_in_it = |module: &str| {
        let last = module
            .rsplit(['/', '.'])
            .find(|part| !["js", "jsx", "ts", "tsx", "mjs", ""].contains(part));
        last == Some(stem.as_ref())
    };
    read(app, file).unwrap().lines().any(|line| {
        let line = line.trim();
        let imported = if file.ends_with(".py") {
            ["import ", "from "].iter().any(|w| line.starts_with(w))
                && line.split([' ', ',']).any(ends_in_it)
        } else {
            ["import", "from \"", "require("]
                .iter()
                .any(|w| line.contains(w))
                && line.split('"').nth(1).is_some_and(ends_in_it)
        };
        imported || line.contains(name.as_ref())
    })
}

#[test]
fn a_case_split_over_files_has_two_files_that_do_not_name_each_other() {
    let mut loose = BTreeSet::new();
    for (_, case) in planted_as(Shape::SplitOverFiles) {
        let files = &case.places;
        let apart = files.iter().any(|a| {
            files.iter().any(|b| {
                a.app != b.app
                    || (a.file != b.file
                        && !names(&a.app, &a.file, &b.file)
                        && !names(&a.app, &b.file, &a.file))
            })
        });
        if !apart {
            loose.insert(case.id.clone());
        }
    }
    let listed: BTreeSet<String> = LOOSELY_SPLIT.iter().map(|id| id.to_string()).collect();
    assert_eq!(loose, listed);
}

/// A made-up run of `app` and its twin that reports every planted case of its key once, except
/// `missing`, judged against the keys of every app.
fn run_that_finds_all_but(name: &str, app: &str, missing: &[&str]) -> RunResult {
    let keys = keys();
    let key = keys.iter().find(|k| k.app == app).unwrap();
    let rows = key
        .cases
        .iter()
        .filter(|c| c.expect == Expect::Finding && !missing.contains(&c.id.as_str()))
        .map(|c| Row {
            repo: format!("acme/{}", c.places[0].app),
            path: c.places[0].file.clone(),
            line: c.places[0].first,
            rules: vec![c.rule.clone()],
            severity: "medium".into(),
            kind: "defect".into(),
            reason: String::new(),
            also: vec![],
            cited: vec![],
        })
        .collect();
    let input = RunInput {
        rows,
        repos: key
            .apps()
            .into_iter()
            .chain(key.twins())
            .map(|repo| format!("acme/{repo}"))
            .collect(),
        ..Default::default()
    };
    judge_run(name, &input, &keys, DEFAULT_SLACK)
}

#[test]
fn three_perfect_runs_of_the_shop_pass_beside_the_keys_of_the_other_apps() {
    let keys = keys();
    let runs: Vec<RunResult> = (1..=3)
        .map(|n| run_that_finds_all_but(&format!("run-{n}"), "acme-arch-shop", &[]))
        .collect();
    let judged = verdicts(&runs, &keys, &BTreeMap::new(), 3);
    let out = report::text(&runs, &judged, 3);
    for key in &keys {
        for case in key.cases.iter().filter(|c| c.expect == Expect::Finding) {
            if key.app == "acme-arch-shop" {
                let line = format!("  {} found in 3 of 3 runs", case.id);
                assert!(out.contains(&line), "{line}\n{out}");
            } else {
                assert!(!out.contains(&case.id), "{} is told of\n{out}", case.id);
            }
        }
    }
    for rule in rules_of(&keys).into_keys() {
        let verdict = &judged.iter().find(|v| v.rule == rule).unwrap().verdict;
        let of_the_shop = keys
            .iter()
            .any(|k| k.app == "acme-arch-shop" && k.rules.iter().any(|r| r.id == rule));
        assert_eq!(
            *verdict == Verdict::Passes,
            of_the_shop,
            "{rule}: {verdict:?}"
        );
    }
    for app in ["acme-arch-club", "acme-arch-jobs", "acme-arch-web"] {
        assert!(
            out.contains(&format!("{app}: not inspected in these runs")),
            "{out}"
        );
    }
    assert!(!out.contains("below the bar"), "{out}");
}

#[test]
fn a_run_of_the_club_that_misses_a_case_still_counts_it_as_missed() {
    // Two apps in one compare: the runs of the shop neither hide the miss nor add to it.
    let missed = "club-void-invoice";
    let mut runs: Vec<RunResult> = (1..=3)
        .map(|n| run_that_finds_all_but(&format!("shop-{n}"), "acme-arch-shop", &[]))
        .collect();
    runs.push(run_that_finds_all_but("club-1", "acme-arch-club", &[]));
    runs.push(run_that_finds_all_but(
        "club-2",
        "acme-arch-club",
        &[missed],
    ));
    runs.push(run_that_finds_all_but("club-3", "acme-arch-club", &[]));
    let judged = verdicts(&runs, &keys(), &BTreeMap::new(), 3);
    let out = report::text(&runs, &judged, 3);
    assert!(
        out.contains(&format!("missed: {missed} in club-2 at acme-arch-club")),
        "{out}"
    );
    assert!(
        out.contains(&format!("  {missed} found in 2 of 3 runs")),
        "{out}"
    );
    let below: Vec<&str> = judged
        .iter()
        .filter(|v| matches!(v.verdict, Verdict::Below(_)))
        .map(|v| v.rule.as_str())
        .collect();
    assert_eq!(below, ["ARCH-SERVER-AUTHZ-1"], "{out}");
    assert!(!report::all_pass(&judged));
}

#[test]
fn the_proof_plants_a_place_the_check_cannot_follow() {
    // #1663, stricter point 6: a miss may not be silent. The compare names a place not followed
    // where a run said nothing (tests in src/arch_proof/tests_pair.rs); here the apps hold one.
    let keys = keys();
    let not_followed: Vec<&str> = keys
        .iter()
        .flat_map(|k| &k.cases)
        .filter(|c| c.expect == Expect::NotFollowed)
        .map(|c| c.id.as_str())
        .collect();
    assert!(
        !not_followed.is_empty(),
        "no key plants a place not followed"
    );
}
