//! Count the two ends of one app, reading local text only. No model, commands or writes.
//!
//! `cargo run -p camerata-checks --example ends_count -- <folder> [<folder> ...]`
//! Add `--only messages,settings,schedules,ai-tools,stored-data,app-database` to select checks or
//! `--json` to print one object.
//!
//! The server's file inventory and output redaction are private. This walks the working tree
//! without Git, project exclusions or submodule information. It uses one set of limits for
//! UTF-8 files, including generated and unfamiliar files, without the server's separate
//! reference and extra file budgets. Output is private and has no 60-line cutoff.

use std::process::ExitCode;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use camerata_checks::ends_stop::Stop;
use serde::Serialize;

#[path = "ends_count/counts.rs"]
mod counts;
#[path = "ends_count/database.rs"]
mod database;
pub mod shared;

use counts::Counts;
use shared::{Folder, Selection};

const USAGE: &str = "usage: ends_count <folder> [<folder> ...] [--json] \
    [--only messages,settings,schedules,ai-tools,stored-data,app-database]";
const LIMITS: &str = "Local UTF-8 files only. No Git ignore rules, submodule checks or project \
    exclusions. File filters approximate inspection. Generated and extra files share the same \
    limits of 20,000 files per folder, 1 MiB per file and 99,984 bytes per line. \
    No server redaction or 60-line cutoff. Keep output private.";
const MAX_TIME: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    Messages,
    Settings,
    Schedules,
    Tools,
    Stored,
    Database,
}

const ALL: [Check; 6] = [
    Check::Messages,
    Check::Settings,
    Check::Schedules,
    Check::Tools,
    Check::Stored,
    Check::Database,
];

impl Check {
    fn name(self) -> &'static str {
        match self {
            Self::Messages => "messages",
            Self::Settings => "settings",
            Self::Schedules => "schedules",
            Self::Tools => "ai-tools",
            Self::Stored => "stored-data",
            Self::Database => "app-database",
        }
    }

    fn pick(name: &str) -> Result<Self, String> {
        match name.trim() {
            "tools" | "ai_tools" | "AI tools" => Ok(Self::Tools),
            "stored" | "stored_data" | "stored data" => Ok(Self::Stored),
            "database" | "app_database" => Ok(Self::Database),
            word => ALL
                .into_iter()
                .find(|check| check.name() == word)
                .ok_or_else(|| format!("unknown comparison '{word}'")),
        }
    }
}

struct Options {
    folders: Vec<String>,
    checks: Vec<Check>,
    json: bool,
}

fn options(arguments: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut args = arguments.into_iter();
    let mut folders = Vec::new();
    let mut checks = Vec::new();
    let mut json = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--only" => {
                let list = args.next().ok_or("--only needs comparison names")?;
                for name in list.split(',') {
                    let check = Check::pick(name)?;
                    if !checks.contains(&check) {
                        checks.push(check);
                    }
                }
            }
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ => folders.push(arg),
        }
    }
    if folders.is_empty() {
        return Err("give at least one folder".into());
    }
    if checks.is_empty() {
        checks.extend(ALL);
    }
    Ok(Options {
        folders,
        checks,
        json,
    })
}

#[derive(Serialize)]
struct Report {
    limits: &'static str,
    folders: Vec<String>,
    errors: Vec<String>,
    comparisons: Vec<Run>,
}

#[derive(Serialize)]
struct Run {
    comparison: &'static str,
    folder: Option<String>,
    elapsed_ms: u128,
    #[serde(flatten)]
    result: ResultOfRun,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ResultOfRun {
    Counted(Box<Counts>),
    Skipped { reason: &'static str },
}

fn skipped(reason: &'static str) -> ResultOfRun {
    ResultOfRun::Skipped { reason }
}

// A scoped thread would keep the caller waiting after the deadline. Give the comparison
// the same stop sign as the inspection so its long loops can leave on their own.
fn within(limit: Duration, work: impl FnOnce() -> Counts + Send + 'static) -> ResultOfRun {
    let stop = Stop::default();
    let sign = stop.clone();
    let (send, receive) = mpsc::channel();
    let started = std::thread::Builder::new().spawn(move || {
        let _ = send.send(sign.over(work));
    });
    if started.is_err() {
        return skipped("no thread could be started, not compared");
    }
    match receive.recv_timeout(limit) {
        Ok(counts) => ResultOfRun::Counted(Box::new(counts)),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            stop.give();
            skipped("took too long, not compared")
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => skipped("comparison failed, not compared"),
    }
}

fn run(options: &Options) -> Report {
    let mut errors = Vec::new();
    let mut folders = Vec::new();
    for name in &options.folders {
        match shared::read(name, Selection::Inspection) {
            Ok(folder) => folders.push(folder),
            Err(error) => errors.push(format!("cannot read {name}: {error}")),
        }
    }

    Report {
        limits: LIMITS,
        folders: options.folders.clone(),
        comparisons: compare(&options.checks, folders, errors.is_empty()),
        errors,
    }
}

fn compare(checks: &[Check], folders: Vec<Folder>, all_read: bool) -> Vec<Run> {
    let folders = Arc::new(folders);
    let mut runs = Vec::new();
    for &check in checks {
        if check == Check::Messages {
            // A receiver could be in any of the folders, even one we could not read.
            let started = Instant::now();
            let result = if all_read {
                let app = Arc::clone(&folders);
                within(MAX_TIME, move || counts::messages(&app))
            } else {
                skipped("a folder was not read, not compared")
            };
            runs.push(Run {
                comparison: check.name(),
                folder: None,
                elapsed_ms: started.elapsed().as_millis(),
                result,
            });
            continue;
        }
        for (index, folder) in folders.iter().enumerate() {
            let app = Arc::clone(&folders);
            let started = Instant::now();
            let result = within(MAX_TIME, move || counts::in_folder(check, &app[index]));
            runs.push(Run {
                comparison: check.name(),
                folder: Some(folder.name.clone()),
                elapsed_ms: started.elapsed().as_millis(),
                result,
            });
        }
    }
    runs
}

fn one_line(text: &str) -> String {
    text.replace(char::is_control, " ")
}

fn print_report(report: &Report) {
    println!("{}", report.limits);
    for error in &report.errors {
        println!("{}", one_line(error));
    }
    for run in &report.comparisons {
        let scope = match &run.folder {
            Some(name) => one_line(name),
            None => one_line(&report.folders.join(", ")),
        };
        print!("{} in {scope} ({} ms)", run.comparison, run.elapsed_ms);
        match &run.result {
            ResultOfRun::Counted(counts) => {
                println!();
                counts.print();
            }
            ResultOfRun::Skipped { reason } => println!(": {reason}"),
        }
    }
}

fn main() -> ExitCode {
    let options = match options(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let report = run(&options);
    if options.json {
        match serde_json::to_string(&report) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("cannot write JSON: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        print_report(&report);
    }
    if report.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
#[path = "ends_count/tests.rs"]
mod tests;
