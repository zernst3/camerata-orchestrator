//! Pairs of rules that contradicted each other, and the texts that settle them (#1707).
//!
//! Each folder of `tests/fixtures/rule_pairs` is one conflict: a key (`case.toml`) and small
//! made-up apps. This test holds the key against the rule library: the words that keep the correct
//! code silent are there, the words that keep the unsafe neighbor reported are there too, and the
//! wrong statement is gone. It also holds the key against the apps, so a place cannot get lost.
//! No model runs here.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use camerata_rules::{corpus_path, load_corpus_lenient, Rule, RuleSet};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    entry: String,
    says: Vec<Says>,
    app: Vec<App>,
}

/// Words one text of a rule must hold, or must not hold any more.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Says {
    rule: String,
    /// `finder`, `qualifies`, `fix`, `fix:<option id>` or `option:<option id>`.
    #[serde(rename = "in")]
    place: String,
    #[serde(default)]
    silent: Vec<String>,
    #[serde(default)]
    reported: Vec<String>,
    #[serde(default)]
    gone: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct App {
    folder: String,
    #[serde(default)]
    silent_for: Vec<String>,
    #[serde(default)]
    all_rules: bool,
    #[serde(default)]
    report: Vec<Report>,
}

/// A place that has to be reported: `at` stands exactly once in `file`. With `places` it is one
/// finding for so many places in that file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    rule: String,
    file: String,
    at: String,
    #[serde(default = "one")]
    places: usize,
    /// How serious the finding is, where a ruling names it.
    severity: Option<String>,
}

fn one() -> usize {
    1
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rule_pairs")
}

fn folders(of: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(of)
        .unwrap_or_else(|e| panic!("{}: {e}", of.display()))
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out
}

fn files(of: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(of).unwrap_or_else(|e| panic!("{}: {e}", of.display())) {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.push(path);
        }
    }
    out
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn cases() -> Vec<(PathBuf, Case)> {
    folders(&root())
        .into_iter()
        .map(|dir| {
            let key = dir.join("case.toml");
            let text = std::fs::read_to_string(&key).unwrap_or_else(|e| panic!("{key:?}: {e}"));
            let case = toml::from_str(&text).unwrap_or_else(|e| panic!("{key:?}: {e}"));
            (dir, case)
        })
        .collect()
}

async fn corpus() -> RuleSet {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
    corpus
}

/// The text of `rule` that `place` names, or `None` when the rule has no such text.
fn text_of(rule: &Rule, place: &str) -> Option<String> {
    let option = |id: &str| rule.options.iter().find(|o| o.id == id);
    if let Some(id) = place.strip_prefix("option:") {
        return option(id).map(|o| format!("{}\n{}", o.label, o.directive));
    }
    if let Some(id) = place.strip_prefix("fix:") {
        return option(id)?.remediation.clone();
    }
    match place {
        // What the finder is sent: the title and the default option's directive. A choice with no
        // default is sent with all its accepted ways.
        "finder" => Some(match rule.resolved_option(None) {
            Some(o) => format!("{}\n{}", rule.title, o.directive),
            None => rule
                .options
                .iter()
                .filter(|o| !o.violates)
                .fold(rule.title.clone(), |text, o| {
                    format!("{text}\n{}", o.directive)
                }),
        }),
        "fix" => rule.resolved_option(None)?.remediation.clone(),
        "qualifies" => rule.qualifies().map(str::to_string),
        _ => None,
    }
}

#[tokio::test]
async fn each_rule_says_what_settles_its_conflict() {
    let corpus = corpus().await;
    let mut wrong = Vec::new();
    for (_, case) in cases() {
        let entry = &case.entry;
        for says in &case.says {
            let (rule, place) = (&says.rule, &says.place);
            let Some(text) = corpus.get_by_id(rule).and_then(|r| text_of(r, place)) else {
                wrong.push(format!("{entry}: {rule} has no text `{place}`"));
                continue;
            };
            for (what, words) in [
                ("correct code is not named", &says.silent),
                ("the unsafe neighbor is not named", &says.reported),
            ] {
                for w in words.iter().filter(|w| !text.contains(w.as_str())) {
                    wrong.push(format!("{entry}: {rule}, {place}: {what}: missing `{w}`"));
                }
            }
            for w in says.gone.iter().filter(|w| text.contains(w.as_str())) {
                wrong.push(format!("{entry}: {rule}, {place}: is back: `{w}`"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn each_key_fits_its_apps() {
    let corpus = corpus().await;
    let mut wrong = Vec::new();
    for (dir, case) in cases() {
        let entry = &case.entry;
        if *entry != name(&dir) {
            wrong.push(format!("{entry}: the folder is {}", name(&dir)));
        }
        let in_key: BTreeSet<String> = case.app.iter().map(|a| a.folder.clone()).collect();
        let on_disk: BTreeSet<String> = folders(&dir).iter().map(|p| name(p)).collect();
        if in_key != on_disk {
            wrong.push(format!("{entry}: key {in_key:?}, folders {on_disk:?}"));
        }
        if !case
            .app
            .iter()
            .any(|a| a.all_rules || !a.silent_for.is_empty())
        {
            wrong.push(format!("{entry}: no app has to stay silent"));
        }
        if !case.app.iter().any(|a| !a.report.is_empty()) {
            wrong.push(format!("{entry}: no app has to be reported"));
        }
        for app in &case.app {
            let at = dir.join(&app.folder);
            let reported = app.report.iter().map(|r| &r.rule);
            for rule in app.silent_for.iter().chain(reported) {
                if corpus.get_by_id(rule).is_none() {
                    wrong.push(format!("{entry}: no rule {rule}"));
                }
            }
            if app.all_rules && !app.report.is_empty() {
                wrong.push(format!("{entry}/{}: silent and reported", app.folder));
            }
            for r in &app.report {
                let text = std::fs::read_to_string(at.join(&r.file)).unwrap_or_default();
                let found = text.matches(r.at.as_str()).count();
                if found != r.places {
                    wrong.push(format!(
                        "{entry}/{}/{}: `{}` stands there {found} times",
                        app.folder, r.file, r.at
                    ));
                }
            }
            // Nothing in an app gives the answer away.
            for file in files(&at) {
                let text = std::fs::read_to_string(&file).expect("a text file");
                for rule in case.says.iter().map(|s| &s.rule) {
                    if text.contains(rule.as_str()) {
                        wrong.push(format!("{}: names {rule}", file.display()));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// One row for each app: its neutral name, its folder, the rules that stay silent and the places
/// that have to be reported. The name says nothing about the answer, unlike the folder.
fn table_of_runs() -> String {
    let mut rows = Vec::new();
    for (dir, case) in cases() {
        let entry = name(&dir);
        let mut apps: Vec<&App> = case.app.iter().collect();
        apps.sort_by(|a, b| a.folder.cmp(&b.folder));
        for (i, app) in apps.into_iter().enumerate() {
            let silent = if app.all_rules {
                "every rule".to_string()
            } else {
                app.silent_for.join("<br>")
            };
            let reported: Vec<String> = app
                .report
                .iter()
                .map(|r| {
                    let text = std::fs::read_to_string(dir.join(&app.folder).join(&r.file))
                        .unwrap_or_default();
                    let line = text
                        .find(r.at.as_str())
                        .map_or(0, |at| text[..at].matches('\n').count() + 1);
                    let severity = r.severity.as_deref().unwrap_or_default();
                    let severity = [severity, " "].concat();
                    let places = match r.places {
                        1 => String::new(),
                        n => format!(", one finding for {n} places"),
                    };
                    let place = format!("{} at `{}:{line}`{places}", r.rule, r.file);
                    format!("{}{place}", severity.trim_start())
                })
                .collect();
            rows.push((
                entry.clone(),
                format!(
                    "| {}-{} | {entry}/{} | {} | {} |",
                    entry.to_ascii_lowercase(),
                    i + 1,
                    app.folder,
                    silent,
                    reported.join("<br>")
                ),
            ));
        }
    }
    // A2 before A10
    rows.sort_by_key(|(entry, _)| (entry[..1].to_string(), entry[1..].parse::<u32>().ok()));
    let rows: Vec<String> = rows.into_iter().map(|(_, row)| row).collect();
    format!("{}\n", rows.join("\n"))
}

/// `RUNS.md` lists every app with its expected result, so that one run can take them all. After a
/// change of a key: `UPDATE_RUNS=1 cargo test -p camerata-rules --test rule_pairs_agree`.
#[test]
fn the_table_of_runs_matches_the_keys() {
    let path = root().join("RUNS.md");
    let text = std::fs::read_to_string(&path).expect("RUNS.md");
    let start = "|---|---|---|---|\n";
    let (head, table) = text.split_once(start).expect("the head of the table");
    let now = table_of_runs();
    if std::env::var_os("UPDATE_RUNS").is_some() {
        std::fs::write(&path, format!("{head}{start}{now}")).expect("RUNS.md is written");
        return;
    }
    assert!(table == now, "RUNS.md is out of date, see the comment here");
}
