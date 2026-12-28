//! Rescans of made-up code, each compared with a full inspection of the same code.

use std::collections::{BTreeMap, BTreeSet};

use camerata_rules::{RuleKind, RuleOption};

use super::*;
use crate::ai_audit::agent_finder::run::tests::whole_inspection::{inspected, Inspected, Listed};

/// The lines of a file that do it, each with its way. A line past the end of the file is a place that
/// nobody can check.
type Code = BTreeMap<String, Vec<(usize, &'static str)>>;

const NOT_IN_THE_FILE: usize = 99;
const WAYS: [&str; 4] = ["right", "other", "wrong", "wrong-2"];

/// `right` is the default, `other` another accepted way, the other two are always wrong.
fn corpus(kind: RuleKind, has_default: bool) -> RuleSet {
    let option = |id: &str, directive: &str| RuleOption {
        id: id.to_string(),
        label: format!("way {id}"),
        directive: directive.to_string(),
        why: "w".to_string(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates: id.starts_with("wrong"),
    };
    let mut rule = camerata_rules::bare_rule(RULE, "universal");
    rule.kind = Some(kind);
    rule.enforcement = camerata_rules::EnforcementKind::Prose;
    rule.default_option = has_default.then(|| "right".to_string());
    rule.options = vec![
        option("right", "Do it the right way."),
        option("other", "Do it the other way."),
        option("wrong", "It is medium when mail is lost."),
        option("wrong-2", "It is medium too."),
    ];
    let mut corpus = RuleSet::default();
    corpus.push(rule);
    corpus
}

fn in_full(corpus: &RuleSet, chosen: Option<&str>, code: &Code) -> Inspected {
    let files: Vec<(String, String)> = code
        .keys()
        .map(|path| {
            let lines = (1..=20).map(|n| format!("call_{n}(\"{path}\");\n"));
            (path.clone(), lines.collect())
        })
        .collect();
    let places: Vec<Listed> = code
        .iter()
        .flat_map(|(path, of)| {
            of.iter()
                .map(|(n, way)| (path.clone(), *n, way.to_string()))
        })
        .collect();
    inspected(REPO, corpus, RULE, chosen, &files, &places)
}

/// What an inspection left, and the rescan of the code that came after it.
struct Told {
    records: Vec<RuleConvention>,
    rows: Vec<Finding>,
    recommendations: Vec<RuleRecommendation>,
}

impl From<Inspected> for Told {
    fn from(i: Inspected) -> Self {
        Told {
            records: i.records,
            rows: i.rows,
            recommendations: i.recommendations,
        }
    }
}

impl Told {
    fn rescan(self, corpus: &RuleSet, chosen: Option<&str>, before: &Code, code: &Code) -> Told {
        let mut prior = ScanManifest::default();
        prior.conventions.insert(REPO.to_string(), self.records);
        prior
            .recommendations
            .insert(REPO.to_string(), self.recommendations);
        let names = |code: &Code| -> Vec<(String, String)> {
            code.keys().map(|p| (p.clone(), String::new())).collect()
        };
        let files = names(before).into_iter().collect();
        prior.files.insert(REPO.to_string(), files);
        let is_as_it_was = |path: &String| before.get(path) == code.get(path);
        let read_again: Code = code
            .iter()
            .filter(|(path, _)| !is_as_it_was(path))
            .map(|(path, of)| (path.clone(), of.clone()))
            .collect();
        let part = Partition {
            changed: names(&read_again),
            unchanged_count: code.len() - read_again.len(),
            ..Partition::default()
        };
        let there = names(code);
        let Some(ways) = EarlierWays::of(Some(&prior), REPO, &there, &part) else {
            return in_full(corpus, chosen, code).into();
        };
        let (mut about, of_files): (Vec<_>, Vec<_>) =
            self.rows.into_iter().partition(|f| f.path.is_empty());
        let mut kept: Vec<Finding> = of_files
            .into_iter()
            .filter(|f| code.contains_key(&f.path) && is_as_it_was(&f.path))
            .collect();
        let now = in_full(corpus, chosen, &read_again);
        let mut fresh = now.rows;
        let records = ways.join(
            Some(corpus),
            now.records,
            Rows {
                fresh: &mut fresh,
                kept: &mut kept,
                about_the_repo: &mut about,
            },
        );
        kept.append(&mut about);
        kept.append(&mut fresh);
        let recommendations = ways.recommendations(now.recommendations, &records, &kept);
        Told {
            records,
            rows: kept,
            recommendations,
        }
    }

    fn record(&self) -> Option<&RuleConvention> {
        self.records.first()
    }

    /// Whether every place is known, or was listed.
    fn is_exact(&self) -> bool {
        !self.record().is_some_and(|c| c.counted_earlier)
    }

    /// Each problem as a reader sees it. Any place of a way can stand for the whole app, so that row
    /// is known by its counts. A place that nobody could find is a question.
    fn problems(&self) -> BTreeSet<String> {
        let problems = self.rows.iter().filter(|f| !conventions::is_info_kind(f));
        problems
            .map(|f| {
                let kind = match &f.kind {
                    Some(FindingKind::Deviation(_)) => "departs",
                    Some(FindingKind::Defect) => "wrong",
                    _ => "other",
                };
                let counts = f.detail.split(". ").last().unwrap_or_default();
                let at = match words::says_it_was_judged(f) {
                    true => format!("the app {counts}"),
                    false => format!("{}:{} {}", f.path, f.line, f.detail),
                };
                let test = if f.in_test { " test" } else { "" };
                format!("{kind} {}{test} {} {at}", f.severity, f.needs_review)
            })
            .collect()
    }

    /// What the row about the way says, if there is one: no single way, or the way that is followed.
    fn way(&self) -> Option<String> {
        let mut ways = self.rows.iter().filter(|f| conventions::is_info_kind(f));
        let way = ways.next().map(|f| match &f.kind {
            Some(FindingKind::ConventionObserved(k)) => k.convention_option_id.clone(),
            _ => NO_SINGLE_WAY.to_string(),
        });
        assert!(ways.next().is_none(), "{:#?}", self.rows);
        way
    }

    /// What the sheet "Rules checked" says of the rule.
    fn on_the_sheet(&self) -> Option<(bool, String, Option<usize>, usize)> {
        let r = self.recommendations.first()?;
        let way = r.recommended_option_id.clone();
        Some((r.no_convention, way, r.assessed_sites, r.other_sites))
    }
}

/// The same numbers in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n
    }

    fn file(&mut self, ways: &[&'static str]) -> Vec<(usize, &'static str)> {
        let mut of = Vec::new();
        for line in 1..=self.roll(4) {
            let way = ways[self.roll(ways.len())];
            let can_be_checked = self.roll(12) > 0;
            of.push((
                if can_be_checked {
                    line
                } else {
                    NOT_IN_THE_FILE
                },
                way,
            ));
        }
        of.dedup_by_key(|(line, _)| *line);
        of
    }
}

/// What a rescan can show where a full inspection doesn't: a question about a place that nobody could
/// find, the rest of places that were not listed then, and a place under "no single way".
fn can_be_there(problem: &str) -> bool {
    [
        "could not be checked",
        " :0 ",
        "The code has no single way for this.",
    ]
    .iter()
    .any(|part| problem.contains(part))
}

/// Whatever the earlier inspection did not record: each place that is always wrong has one row of its
/// own, or one row for the whole app tells of all of them.
fn each_wrong_place_is_told_once(told: &Told) -> Result<(), String> {
    let Some(c) = told.record() else {
        return Ok(());
    };
    for o in c.options.iter().filter(|o| o.violates) {
        let for_the_app = told.rows.iter();
        let for_the_app = for_the_app.filter(|f| wrong_ways::is_row_for_the_app(f, &o.option_id));
        let for_the_app = for_the_app.count();
        if for_the_app > usize::from(o.count.unwrap_or(0) > 0) {
            return Err(format!("{for_the_app} rows for the app of {o:?}"));
        }
        for p in o.places.iter().filter(|p| p.checked) {
            let at = |f: &&Finding| {
                let way = conventions::place_capture(f).map(|(way, _)| way);
                (f.path.as_str(), f.line, way) == (&p.path, p.line, Some(&o.option_id))
            };
            let rows: Vec<&Finding> = told.rows.iter().filter(at).collect();
            if rows.len() + for_the_app != 1 {
                return Err(format!("{} rows at {p:?}", rows.len() + for_the_app));
            }
            let is_test = p.path.contains(".test.");
            if rows
                .iter()
                .any(|f| f.in_test != is_test || (f.severity == "low") != is_test)
            {
                return Err(format!("the severity of {rows:?}"));
            }
        }
    }
    Ok(())
}

/// Where a full inspection measures the places by the same way, and where all of the code uses one
/// accepted way: nothing that it says is missing, the row about the way is of the same kind, and what
/// a rescan says beside it is one of the accepted kinds.
fn is_what_a_full_inspection_says(told: &Told, full: &Told, code: &Code) -> Result<(), String> {
    let standard = |t: &Told| t.record().map(|c| c.standard.option_id.clone());
    let source = |t: &Told| t.record().map(|c| c.standard.source);
    let ways: BTreeSet<_> = code.values().flatten().map(|(_, way)| *way).collect();
    let is_one_accepted_way = ways.len() == 1 && ways.iter().all(|way| !way.starts_with("wrong"));
    let is_the_same_measure = standard(told) == standard(full) && source(told) == source(full);
    if !told.is_exact() || !(is_the_same_measure || is_one_accepted_way) {
        return Ok(());
    }
    // "No single way" can stay beside a problem, where a full inspection shows the problem alone.
    let is_beside_a_problem = told.way().as_deref() == Some(NO_SINGLE_WAY)
        && full.way().is_none()
        && !full.problems().is_empty();
    // A place that nobody could check does not show the way.
    let is_shown = code.values().flatten().any(|(n, _)| *n != NOT_IN_THE_FILE);
    if told.way() != full.way() && !is_beside_a_problem && is_shown {
        return Err(format!("way {:?} should be {:?}", told.way(), full.way()));
    }
    let (says, should) = (told.problems(), full.problems());
    let missing: Vec<_> = should.difference(&says).collect();
    let missing: Vec<_> = missing
        .into_iter()
        .filter(|p| !p.contains(" :0 "))
        .collect();
    if !missing.is_empty() {
        return Err(format!("missing: {missing:#?}"));
    }
    let lists_the_rest = should.iter().any(|p| p.contains(" :0 "));
    let more: Vec<_> = says
        .difference(&should)
        .filter(|p| !can_be_there(p) && !lists_the_rest)
        .collect();
    if !more.is_empty() {
        return Err(format!("more: {more:#?}"));
    }
    if told.on_the_sheet() != full.on_the_sheet() && says == should {
        return Err("the sheet".to_string());
    }
    Ok(())
}

const NO_SINGLE_WAY: &str = "no single way";
const STORIES: usize = 600;

/// 600 made-up repositories with up to four rescans each: files are changed, added and deleted, for
/// every kind of rule, with two ways that are always wrong.
#[test]
fn a_rescan_says_what_a_full_inspection_says() {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let mut compared = 0;
    for _ in 0..STORIES {
        let (kind, has_default) = [
            (RuleKind::Decision, true),
            (RuleKind::DecisionWithFloor, true),
            (RuleKind::DefaultWithExceptions, true),
            (RuleKind::DefaultWithExceptions, false),
        ][dice.roll(4)];
        let corpus = corpus(kind, has_default);
        let chosen = (dice.roll(6) == 0).then_some("other");
        let usual = WAYS[dice.roll(4)];
        let ways = [usual, usual, usual, WAYS[dice.roll(4)], WAYS[dice.roll(4)]];
        let name = |i: usize| match i % 4 {
            3 => format!("src/f{i}.test.ts"),
            _ => format!("src/f{i}.ts"),
        };
        let most = [5, 5, 14][dice.roll(3)];
        let files = 2 + dice.roll(most);
        let mut code: Code = (0..files).map(|i| (name(i), dice.file(&ways))).collect();
        let mut told: Told = in_full(&corpus, chosen, &code).into();
        let mut story = format!("{kind:?}, default: {has_default}, chosen: {chosen:?}\n{code:?}");
        for _ in 0..1 + dice.roll(4) {
            let before = code.clone();
            let usual = WAYS[dice.roll(4)];
            for _ in 0..1 + dice.roll(files) {
                let path = name(dice.roll(files + 2));
                match dice.roll(4) {
                    0 if code.len() > 1 => drop(code.remove(&path)),
                    1 => drop(code.insert(path, dice.file(&WAYS))),
                    _ => drop(code.insert(path, dice.file(&[usual]))),
                }
            }
            told = told.rescan(&corpus, chosen, &before, &code);
            let full: Told = in_full(&corpus, chosen, &code).into();
            story = format!("{story}\n{code:?}");
            compared += usize::from(told.is_exact());
            if kind != RuleKind::Decision && has_default {
                let standard = told.record().map(|c| c.standard.option_id.is_some());
                assert_ne!(standard, Some(false), "nobody has to choose a way: {story}");
            }
            let is_right = each_wrong_place_is_told_once(&told);
            if let Err(why) =
                is_right.and_then(|()| is_what_a_full_inspection_says(&told, &full, &code))
            {
                panic!(
                    "{why}\n{story}\nsays {:#?} {:?}\nin full {:#?} {:?}",
                    told.problems(),
                    told.on_the_sheet(),
                    full.problems(),
                    full.on_the_sheet()
                );
            }
        }
    }
    assert!(compared > STORIES, "{compared} rescans");
}
