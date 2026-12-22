//! `camerata arch-proof`: build the proof apps into git repositories, and compare finished
//! inspections of them against their keys.
//!
//! Exit codes of `compare`: `0` every rule of the keys passes the bar, `1` a rule is below the
//! bar or has not enough runs, `2` the compare could not run (a key or a run could not be read).
//! `build` exits `0` when every app was built and `2` otherwise.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use serde_json::Value;

use super::build::build_apps;
use super::judge::{judge_run, verdicts, Bar, CorpusRanges, RunResult, MINOR_SHARE, SEALED_SHARE};
use super::key::{clashes, load_keys, rules_of, ResolvedKey, Severity, SeverityRange};
use super::proof::check_runs;
use super::rows::run_from_path;
use super::{apps_root, keys_root, report, ProofError, DEFAULT_BAR, DEFAULT_SLACK};

/// Exit code: every rule passes the bar.
pub const EXIT_PASS: i32 = 0;
/// Exit code: a rule is below the bar or has not enough runs.
pub const EXIT_BELOW: i32 = 1;
/// Exit code: the command could not run.
pub const EXIT_CANNOT_RUN: i32 = 2;

/// The made-up owner every proof repository is named under.
pub const OWNER: &str = "acme";

#[derive(Debug, Clone, Subcommand)]
pub enum ArchProofCommand {
    /// Copy each proof app into a git repository of its own under DIR, and print the
    /// `camerata inspect` command for each app and its twin. No model, no network.
    Build {
        /// An empty folder, or one without any app's folder in it.
        #[arg(long, value_name = "DIR")]
        into: PathBuf,
        /// The apps to build. Default: the apps under the tests' fixtures.
        #[arg(long, value_name = "DIR")]
        apps: Option<PathBuf>,
        /// The keys that pair each app with its twin. Default: the keys under the tests' fixtures.
        #[arg(long, value_name = "DIR")]
        keys: Option<PathBuf>,
    },
    /// Compare finished inspections of the proof apps with their keys, rule by rule: found,
    /// missed, wrongly reported and whether the severity is in the rule's range. Exit 0 when
    /// every rule passes the bar, 1 when one does not, 2 when the compare cannot run.
    Compare {
        /// Each run: the state folder it was saved under (`CAMERATA_STATE_DIR`, one run in
        /// it), its run folder or `report.json`, the client package (`.zip`) it wrote, or that
        /// package's `json/all-findings.json`.
        #[arg(required = true, value_name = "RUN")]
        runs: Vec<PathBuf>,
        /// The keys. Default: the keys under the tests' fixtures.
        #[arg(long, value_name = "DIR")]
        keys: Option<PathBuf>,
        /// The apps the keys point into. Default: the apps under the tests' fixtures.
        #[arg(long, value_name = "DIR")]
        apps: Option<PathBuf>,
        /// How many runs must each find every planted case, with nothing wrongly reported.
        #[arg(long, default_value_t = DEFAULT_BAR)]
        bar: usize,
        /// Of 100 tries (a case in a run), how many must find the high and critical cases of a
        /// sealed key.
        #[arg(long, default_value_t = SEALED_SHARE, value_parser = clap::value_parser!(u8).range(0..=100))]
        sealed_share: u8,
        /// Of 100 tries, how many must find the medium and low cases.
        #[arg(long, default_value_t = MINOR_SHARE, value_parser = clap::value_parser!(u8).range(0..=100))]
        minor_share: u8,
        /// How many lines before or after a planted place still count as on it.
        #[arg(long, default_value_t = DEFAULT_SLACK)]
        slack: usize,
        /// Also write the result as JSON to this file, for the private notes.
        #[arg(long, value_name = "FILE")]
        json: Option<PathBuf>,
    },
}

/// The severity range the corpus gives each rule of `ids` that it has with a floor or a
/// ceiling. A rule with only one of them is open at the other end; a rule with neither, or with
/// a word that is not a severity, gets none, and the story's range is used.
pub fn corpus_ranges<'a>(
    corpus: &camerata_rules::RuleSet,
    ids: impl IntoIterator<Item = &'a String>,
) -> CorpusRanges {
    let mut out = CorpusRanges::new();
    for id in ids {
        let Some(rule) = corpus.get_by_id(id) else {
            continue;
        };
        let min = rule.min_severity.as_deref();
        let max = rule.max_severity.as_deref();
        if min.is_none() && max.is_none() {
            continue;
        }
        let read = |w: Option<&str>, open: Severity| match w {
            None => Some(open),
            Some(w) => Severity::parse(w),
        };
        if let (Some(min), Some(max)) = (read(min, Severity::Low), read(max, Severity::Critical)) {
            if min <= max {
                out.insert(id.clone(), SeverityRange { min, max });
            }
        }
    }
    out
}

/// What a compare found.
#[derive(Debug, Clone)]
pub struct Compared {
    pub text: String,
    pub json: Value,
    pub all_pass: bool,
}

fn keys_or_fail(keys: &Path, apps: &Path) -> Result<Vec<ResolvedKey>, ProofError> {
    let loaded = load_keys(keys, apps)?;
    if loaded.is_empty() {
        return Err(ProofError::Key {
            source: keys.display().to_string(),
            problem: "holds no key".to_string(),
        });
    }
    let clash = clashes(&loaded);
    if !clash.is_empty() {
        return Err(ProofError::Key {
            source: keys.display().to_string(),
            problem: format!(
                "two keys disagree on, or share, {}",
                clash.into_iter().collect::<Vec<_>>().join(", ")
            ),
        });
    }
    Ok(loaded)
}

/// Compare `runs` with the keys under `keys`, reading the severity ranges from `corpus`. The runs
/// are checked first ([`super::proof::check_runs`]): no run twice, each finished and made with
/// this rule library, and each of the same version of every app.
pub fn compare(
    runs: &[PathBuf],
    keys: &Path,
    apps: &Path,
    corpus: &camerata_rules::RuleSet,
    bar: impl Into<Bar>,
    slack: usize,
) -> Result<Compared, ProofError> {
    compare_with(runs, keys, apps, corpus, bar.into(), slack, None)
}

/// [`compare`], and each run must have read the version of each app this checkout builds
/// (`built`: the commit of each app, from [`super::build::built_commits`]). The command line
/// compares so.
pub fn compare_built(
    runs: &[PathBuf],
    keys: &Path,
    apps: &Path,
    corpus: &camerata_rules::RuleSet,
    bar: impl Into<Bar>,
    slack: usize,
    built: &BTreeMap<String, String>,
) -> Result<Compared, ProofError> {
    compare_with(runs, keys, apps, corpus, bar.into(), slack, Some(built))
}

fn compare_with(
    runs: &[PathBuf],
    keys: &Path,
    apps: &Path,
    corpus: &camerata_rules::RuleSet,
    bar: Bar,
    slack: usize,
    built: Option<&BTreeMap<String, String>>,
) -> Result<Compared, ProofError> {
    let all = keys_or_fail(keys, apps)?;
    let mut inputs = Vec::new();
    for (n, path) in runs.iter().enumerate() {
        let input = run_from_path(path)?;
        inputs.push((format!("run-{} ({})", n + 1, path.display()), input));
    }
    let not_proven = check_runs(&inputs, &camerata_rules::corpus_version(corpus), built)?;
    let judge_all = |keys: &[ResolvedKey]| -> Vec<RunResult> {
        inputs
            .iter()
            .map(|(name, input)| judge_run(name, input, keys, slack))
            .collect()
    };
    let mut results = judge_all(&all);
    // The runs are judged on the keys they inspected (a run of the shop says nothing of the web
    // app): a key no run inspected is named and left out. When no run inspected any key, every
    // key stays, so every rule reads "not enough runs" and the compare fails.
    let (inspected, not_inspected): (Vec<ResolvedKey>, Vec<ResolvedKey>) = all
        .into_iter()
        .partition(|k| results.iter().any(|r| !r.apps_not_in_run.contains(&k.app)));
    let (loaded, skipped) = if inspected.is_empty() {
        (not_inspected, Vec::new())
    } else {
        if !not_inspected.is_empty() {
            results = judge_all(&inspected);
        }
        let skipped: Vec<String> = not_inspected.into_iter().map(|k| k.app).collect();
        (inspected, skipped)
    };
    let ranges = corpus_ranges(corpus, rules_of(&loaded).keys());
    let judged = verdicts(&results, &loaded, &ranges, bar);
    let mut text = report::text(&results, &judged, bar.runs);
    for app in &skipped {
        let _ = writeln!(text, "not judged: no run inspected {app} and its twin");
    }
    for line in &not_proven {
        let _ = writeln!(text, "{line}");
    }
    let mut json = report::json(&results, &judged, &bar);
    json["not_proven"] = Value::from(not_proven);
    Ok(Compared {
        text,
        json,
        all_pass: report::all_pass(&judged),
    })
}

/// Write the compare's notes to `path` whole or not at all: into a side file next to it, then
/// renamed over it, so a compare stopped half way never leaves half a notes file. A refused write
/// removes the side file and names the path.
pub fn write_notes(path: &Path, notes: &Value) -> Result<(), ProofError> {
    let fail = |problem: String| ProofError::Notes {
        path: path.display().to_string(),
        problem,
    };
    let body = serde_json::to_string_pretty(notes).map_err(|e| fail(e.to_string()))?;
    let name = path
        .file_name()
        .ok_or_else(|| fail("the path names no file".to_string()))?;
    let side = path.with_file_name(format!(".{}.writing", name.to_string_lossy()));
    let written = std::fs::write(&side, body).and_then(|()| std::fs::rename(&side, path));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&side);
        fail(e.to_string())
    })
}

/// The `camerata inspect` command for one run of one key: its app and its twin as one client
/// project, with the run's own data and state folders under `run` (`run/data`, `run/state`,
/// new and empty) and its package at `run/inspection.zip`. A planted case rated high has no
/// reviewer decision on the command line, so the release gate usually holds the run and writes
/// no package; the saved run in `run/state` is what the compare reads either way.
pub fn inspect_command(key: &ResolvedKey, built: &Path, run: &str) -> String {
    project_command(&[&key.app, &key.twin], built, run)
}

/// One client inspection of `repos` as one project, with its data and state folders and its
/// package under `folder`.
fn project_command(repos: &[&str], built: &Path, folder: &str) -> String {
    let repos: Vec<String> = repos
        .iter()
        .map(|r| format!("--repo {} --repo-name {OWNER}/{r}", built.join(r).display()))
        .collect();
    format!(
        "CAMERATA_DATA_DIR={folder}/data CAMERATA_STATE_DIR={folder}/state camerata inspect \
         {} --client \"Acme Proof\" --export {folder}/inspection.zip",
        repos.join(" ")
    )
}

/// The inspections of one run of `key`. A key of one app: [`inspect_command`]. A key of an app
/// and its server: two projects, as a client has them, the app with its server under `run/app`
/// and the twins under `run/twin`; one project of all four would leave the app two servers to
/// choose from.
pub fn inspect_commands(key: &ResolvedKey, built: &Path, run: &str) -> Vec<String> {
    match &key.with {
        None => vec![inspect_command(key, built, run)],
        Some(pair) => vec![
            project_command(&[&key.app, &pair.app], built, &format!("{run}/app")),
            project_command(&[&key.twin, &pair.twin], built, &format!("{run}/twin")),
        ],
    }
}

/// The compare line for runs of `key` started with [`inspect_commands`]: the state folder of
/// each run, or the two of a run of an app and its server joined by `+` into one run.
pub fn compare_command_of(key: &ResolvedKey, runs: &[&str], notes: &str) -> String {
    match &key.with {
        None => compare_command(runs, notes),
        Some(_) => {
            let states: Vec<String> = runs
                .iter()
                .map(|r| format!("{r}/app/state+{r}/twin/state"))
                .collect();
            format!(
                "camerata arch-proof compare {} --json {notes}",
                states.join(" ")
            )
        }
    }
}

/// The `camerata arch-proof compare` command for runs started with [`inspect_command`]: each
/// run's state folder, and the JSON result for the private notes.
pub fn compare_command(runs: &[&str], notes: &str) -> String {
    let states: Vec<String> = runs.iter().map(|r| format!("{r}/state")).collect();
    format!(
        "camerata arch-proof compare {} --json {notes}",
        states.join(" ")
    )
}

/// Run `camerata arch-proof`; returns the exit code.
pub async fn run(command: ArchProofCommand) -> i32 {
    match command {
        ArchProofCommand::Build { into, apps, keys } => {
            let apps = apps.unwrap_or_else(apps_root);
            let keys = keys.unwrap_or_else(keys_root);
            let loaded = match keys_or_fail(&keys, &apps) {
                Ok(k) => k,
                Err(e) => {
                    eprintln!("camerata arch-proof build: {e}");
                    return EXIT_CANNOT_RUN;
                }
            };
            match build_apps(&apps, &into).await {
                Ok(built) => {
                    for (name, dir) in &built {
                        println!("built {name} at {}", dir.display());
                    }
                    for key in &loaded {
                        let runs: Vec<String> = (1..=DEFAULT_BAR)
                            .map(|n| format!("<runs>/{}-{n}", key.app))
                            .collect();
                        println!();
                        match &key.with {
                            None => println!(
                                "{} and {}: {DEFAULT_BAR} runs, each in its own new empty folder (make it first):",
                                key.app, key.twin
                            ),
                            Some(pair) => println!(
                                "{} with {}, and their twins: {DEFAULT_BAR} runs of two inspections, each inspection in its own new empty folder (make them first):",
                                key.app, pair.app
                            ),
                        }
                        for run in &runs {
                            for line in inspect_commands(key, &into, run) {
                                println!("{line}");
                            }
                        }
                        let names: Vec<&str> = runs.iter().map(String::as_str).collect();
                        let notes = format!("<private notes>/{}.json", key.app);
                        println!("{}", compare_command_of(key, &names, &notes));
                    }
                    EXIT_PASS
                }
                Err(e) => {
                    eprintln!("camerata arch-proof build: {e}");
                    EXIT_CANNOT_RUN
                }
            }
        }
        ArchProofCommand::Compare {
            runs,
            keys,
            apps,
            bar,
            sealed_share,
            minor_share,
            slack,
            json,
        } => {
            let bar = Bar {
                runs: bar,
                sealed_share,
                minor_share,
            };
            let corpus = match camerata_rules::load_corpus(&camerata_rules::corpus_path()).await {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("camerata arch-proof compare: the rule library: {e}");
                    return EXIT_CANNOT_RUN;
                }
            };
            let keys = keys.unwrap_or_else(keys_root);
            let apps = apps.unwrap_or_else(apps_root);
            // Each run must have read the apps as this checkout builds them.
            let built = match super::build::built_commits(&apps).await {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("camerata arch-proof compare: {e}");
                    return EXIT_CANNOT_RUN;
                }
            };
            match compare_built(&runs, &keys, &apps, &corpus, bar, slack, &built) {
                Ok(done) => {
                    print!("{}", done.text);
                    if let Some(path) = json {
                        if let Err(e) = write_notes(&path, &done.json) {
                            eprintln!("camerata arch-proof compare: {e}");
                            return EXIT_CANNOT_RUN;
                        }
                    }
                    if done.all_pass {
                        EXIT_PASS
                    } else {
                        EXIT_BELOW
                    }
                }
                Err(e) => {
                    eprintln!("camerata arch-proof compare: {e}");
                    EXIT_CANNOT_RUN
                }
            }
        }
    }
}
