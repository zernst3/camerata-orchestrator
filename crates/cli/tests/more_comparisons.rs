//! Whole inspections with the comparisons of messages, settings, schedules, AI tools and stored data
//! (#1808) switched on, and no model. They speak to the operator only: the saved report and every
//! prompt are byte for byte those of a run with all of them off. What each says is tested where it
//! can be read, in `crates/server/src/more_ends/tests.rs`.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::time::Duration;

use arch_proof_kit::{play_compared, Compared};
use camerata::arch_proof::apps_root;
use camerata_test_env::EnvGuard;
use serde_json::{json, Value};

const SWITCHES: [&str; 5] = [
    "CAMERATA_FEATURE_COMPARE_MESSAGES",
    "CAMERATA_FEATURE_COMPARE_SETTINGS",
    "CAMERATA_FEATURE_COMPARE_SCHEDULES",
    "CAMERATA_FEATURE_COMPARE_AI_TOOLS",
    "CAMERATA_FEATURE_COUNT_STORED_DATA",
];

/// Times, and the ids and random values of one run.
fn clear(value: &mut Value) {
    match value {
        Value::Object(all) => {
            all.retain(|key, _| {
                !key.ends_with("_ms") && !key.ends_with("_at") && !key.contains("run_id")
            });
            if let Some(key) = all
                .get_mut("key_values")
                .and_then(|v| v.pointer_mut("/set/key"))
            {
                *key = Value::Null;
            }
            all.values_mut().for_each(clear);
        }
        Value::Array(all) => all.iter_mut().for_each(clear),
        _ => {}
    }
}

/// The saved report, the prompts and the record of a run.
async fn inspected(switch: &str) -> (String, Vec<String>, Value) {
    let state = tempfile::tempdir().unwrap();
    let _guards = rehearsal::zero_token_env(state.path());
    let _switches = SWITCHES.map(|name| EnvGuard::set(name, switch));
    let repos = ["acme-arch-web", "acme-arch-api"];
    let played = play_compared(&apps_root(), &repos, Vec::new(), Compared::default()).await;
    let read = |name: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(played.run.join(name)).unwrap()).unwrap()
    };
    let mut report = read("report.json");
    clear(&mut report);
    let nonces = regex::Regex::new(r"[0-9a-f]{16,}|/[^\s\x22]*/\.tmp[A-Za-z0-9]+").unwrap();
    let mut prompts: Vec<String> = played.batch_prompts.clone();
    for body in played.seen.bodies.lock().unwrap().iter() {
        prompts.push(serde_json::to_string(body).unwrap());
    }
    for prompt in &mut prompts {
        *prompt = nonces.replace_all(prompt, "<random>").into_owned();
    }
    prompts.sort();
    let report = serde_json::to_string_pretty(&report).unwrap();
    (report, prompts, read("run.json"))
}

#[test]
#[serial_test::serial(process_env)]
fn switched_on_they_change_neither_the_report_nor_a_prompt() {
    rehearsal::on_a_big_stack(async move {
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
        let (report, prompts, record) = inspected("false").await;
        let (report_on, prompts_on, record_on) = inspected("true").await;
        let differs = report.lines().zip(report_on.lines());
        let differs = differs.clone().find(|(off, on)| off != on);
        assert!(report == report_on, "the report changes: {differs:#?}");
        assert_eq!(prompts.len(), prompts_on.len());
        assert!(!prompts.is_empty() && prompts == prompts_on);
        assert!(record["models"].get("more_ends").is_none());
        assert_eq!(
            record_on["models"]["more_ends"],
            json!({
                "messages": true, "settings": true, "schedules": true, "ai_tools": true,
                "stored_data": true,
            })
        );
        assert_eq!(record["estimate_usd"], record_on["estimate_usd"]);
        assert_eq!(record["ai_scan_key"], record_on["ai_scan_key"]);
    });
}
