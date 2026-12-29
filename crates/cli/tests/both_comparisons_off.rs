//! An inspection with every comparison of two ends switched off gives what it gave before they were
//! there (#1776, #1808): `fixtures/both-comparisons-off.txt` was written by the code without the
//! comparison of an app with its database, from the two projects that hold the faults of both
//! comparisons. It holds the saved report and what the reviewer is told, byte for byte. The
//! comparison of an app with its server was already in that code, switched off, so for it the record
//! shows only that nothing of it comes in, not that the inspection is the same as before it was
//! written.
//!
//! `fixtures/comparisons-off-stored.txt` holds what the same runs store: the record with its
//! estimate, and the key of every stored answer. It was written by the code without the comparisons
//! of messages, settings, schedules, AI tools and stored data, and without the step that traces open
//! questions.
//!
//! Times, random values and what the rule library alone decides are taken out first ([`steady`]), so
//! a new rule does not change the file. When another change does, write it again with
//! `CAMERATA_RECORD=1`, and read in the diff that nothing of a comparison came in.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::path::{Path, PathBuf};
use std::time::Duration;

use arch_proof_kit::{play_compared, Compared, Played};
use camerata::arch_proof::apps_root;
use regex::Regex;
use serde_json::Value;

const SWITCHES: [&str; 9] = [
    "CAMERATA_FEATURE_COMPARE_APP_AND_SERVER",
    "CAMERATA_FEATURE_COMPARE_APP_AND_DATABASE",
    "CAMERATA_FEATURE_COMPARE_MESSAGES",
    "CAMERATA_FEATURE_COMPARE_SETTINGS",
    "CAMERATA_FEATURE_COMPARE_SCHEDULES",
    "CAMERATA_FEATURE_COMPARE_AI_TOOLS",
    "CAMERATA_FEATURE_COUNT_STORED_DATA",
    "CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS",
    "CAMERATA_FEATURE_TEXT_PER_PLACE",
];
/// The rules of the comparisons; the five of #1808 have none. What the report says of every other rule is the library's.
const RULES: [&str; 2] = ["ARCH-APP-SERVER-AGREE-1", "ARCH-APP-DATABASE-AGREE-1"];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// The text without what differs from run to run.
fn steady_text(text: &str) -> String {
    let all = [
        (r"\d{8}T\d{6}Z-[0-9a-f]{6}", "<run>"),
        (
            r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(\.\d+)?(Z|\+00:00)?",
            "<time>",
        ),
        (r"started on \d{4}-\d\d-\d\d", "started on <day>"),
        (
            r"\b[0-9a-f]{64}\b|\b[0-9a-f]{40}\b|\b[0-9a-f]{32}\b|\b[0-9a-f]{16}\b",
            "<hash>",
        ),
        (r"claude-[a-z]+-[0-9][0-9a-z-]*", "<model>"),
        (r"/[^\s\x22]*/\.tmp[A-Za-z0-9]+", "<folder>"),
    ];
    all.iter().fold(text.to_string(), |text, (find, with)| {
        Regex::new(find)
            .unwrap()
            .replace_all(&text, *with)
            .into_owned()
    })
}

/// The report without what differs from run to run and what the rule library alone decides.
fn steady(report: &mut Value) {
    let of_a_comparison = |id: &Value| RULES.iter().any(|rule| id == rule);
    report["proposed_rules"]
        .as_array_mut()
        .unwrap()
        .retain(|r| of_a_comparison(&r["id"]));
    let ids = &mut report["provenance"]["audited_rule_ids"];
    ids.as_array_mut().unwrap().retain(|id| of_a_comparison(id));
    let ledger = &mut report["ledger"];
    ledger["rules"]
        .as_array_mut()
        .unwrap()
        .retain(|r| of_a_comparison(&r["rule_id"]));
    let scopes = ledger["rule_scopes"].as_object_mut().unwrap();
    scopes.retain(|id, _| RULES.contains(&id.as_str()));
    ledger["group_review"]["rules_in_play"] = Value::Null;
    // Which rules a piece answered "clean" for: every one of the library that was asked.
    for repo in ledger["finder_coverage"].as_array_mut().unwrap() {
        for piece in repo["pieces"].as_array_mut().unwrap() {
            if let Some(clean) = piece["clean_rules"].as_array_mut() {
                clean.retain(|id| of_a_comparison(id));
            }
        }
    }
    // The build that ran it.
    report["provenance"]["scanned_with"] = Value::Null;
    without_times(report);
}

fn without_times(value: &mut Value) {
    match value {
        Value::Object(all) => {
            for (key, value) in all {
                match key.ends_with("_ms") {
                    true => *value = Value::Null,
                    false => without_times(value),
                }
            }
        }
        Value::Array(all) => all.iter_mut().for_each(without_times),
        _ => {}
    }
}

/// What the reviewers are told first, each text once, and the first line of each other request.
fn told(played: &Played) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for body in played.seen.bodies.lock().unwrap().iter() {
        let body = serde_json::to_value(body).unwrap();
        let body: Value = match &body {
            Value::String(text) => serde_json::from_str(text).unwrap(),
            _ => body,
        };
        for part in [&body["system"], &body["messages"][0]["content"]] {
            all.push(match part {
                Value::String(text) => text.clone(),
                Value::Array(parts) => {
                    let texts = parts.iter().filter_map(|p| p["text"].as_str());
                    texts.collect::<Vec<_>>().join("\n")
                }
                _ => String::new(),
            });
        }
    }
    let first = |text: &String| text.lines().next().unwrap_or_default().to_string();
    all.extend(played.batch_prompts.iter().map(first));
    all.sort();
    all.dedup();
    all
}

/// Every file below `folder`, by its path from there.
fn files_below(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_path_buf()];
    while let Some(at) = open.pop() {
        for entry in std::fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                let name = path.strip_prefix(folder).unwrap();
                found.push(name.to_str().unwrap().to_string());
            }
        }
    }
    found.sort();
    found
}

/// What the run stores beside its report: the names of its files, its record and its estimate
/// without what names the build, and the key of every stored answer. The rules it was made with are
/// the library's.
fn stored(run: &Path) -> String {
    let mut names = files_below(run);
    names.retain(|name| !name.starts_with("rules/"));
    let mut keys = Vec::new();
    for name in names.iter().filter(|name| name.ends_with(".jsonl")) {
        for line in std::fs::read_to_string(run.join(name)).unwrap().lines() {
            let line: Value = serde_json::from_str(line).unwrap();
            keys.push(format!("{name}: {}", line["key"]));
        }
    }
    keys.sort();
    let read = |name: &str| {
        let text = std::fs::read_to_string(run.join(name)).unwrap();
        let mut value: Value = serde_json::from_str(&text).unwrap();
        for of_the_build in ["engine_version", "pin", "nonce_seed"] {
            if value.get(of_the_build).is_some() {
                value[of_the_build] = Value::Null;
            }
        }
        // It ends in a hash of the folder, which is a new one in every run.
        if let Some((name, _)) = value["project_key"]
            .as_str()
            .and_then(|k| k.rsplit_once('-'))
        {
            value["project_key"] = format!("{name}-<folder>").into();
        }
        without_times(&mut value);
        serde_json::to_string_pretty(&value).unwrap()
    };
    let (record, estimate) = (read("run.json"), read("preflight_plan.json"));
    let (names, keys) = (names.join("\n"), keys.join("\n"));
    format!("{names}\n--- keys\n{keys}\n--- record\n{record}\n--- estimate\n{estimate}\n")
}

/// What a project gives, and what its run stores.
async fn inspected(root: &Path, repos: &[&str]) -> [String; 2] {
    let state = tempfile::tempdir().unwrap();
    let _guards = rehearsal::zero_token_env(state.path());
    let _off = SWITCHES.map(|switch| camerata_test_env::EnvGuard::set(switch, "false"));
    let played = play_compared(root, repos, Vec::new(), Compared::default()).await;
    let report = std::fs::read_to_string(played.run.join("report.json")).unwrap();
    let mut report: Value = serde_json::from_str(&report).unwrap();
    steady(&mut report);
    let report = serde_json::to_string_pretty(&report).unwrap();
    let told = told(&played).join("\n---\n");
    let title = repos.join(" and ");
    [
        steady_text(&format!("=== {title}\n{report}\n--- told\n{told}\n")),
        steady_text(&format!("=== {title}\n{}", stored(&played.run))),
    ]
}

/// `found` is what the file says, byte for byte.
fn is_as_before(name: &str, found: &str) {
    let path = fixtures().join(name);
    if std::env::var_os("CAMERATA_RECORD").is_some() {
        std::fs::write(&path, found).unwrap();
    }
    let known = std::fs::read_to_string(&path).unwrap();
    let differs = found.lines().zip(known.lines()).find(|(a, b)| a != b);
    assert!(
        found == known,
        "{name}: the first line that differs: {differs:#?}"
    );
}

#[test]
#[serial_test::serial(process_env)]
fn all_switches_off_give_the_same_output_as_before() {
    rehearsal::on_a_big_stack(async move {
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
        let one = inspected(&fixtures().join("app-database"), &["acme-parcels"]).await;
        let two = inspected(&apps_root(), &["acme-arch-web", "acme-arch-api"]).await;
        let [[given, stored], [more, stored_more]] = [one, two];
        is_as_before("both-comparisons-off.txt", &(given + &more));
        is_as_before("comparisons-off-stored.txt", &(stored + &stored_more));
    });
}
