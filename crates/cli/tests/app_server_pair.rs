//! The app and its server of the proof pair, compared by code alone (#1776). The lists are the
//! ones an agent would write, written by hand and kept in `lists/`: they are test data for the
//! comparison and no evidence that a model writes them so. No model is called.
//!
//! What is checked here is what comparing gives before the reviewer looks at it. Which case of
//! the key a finding then counts for is the proof tool's part.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::Path;

use camerata::arch_proof::judge::judge_run;
use camerata::arch_proof::key::load_keys;
use camerata::arch_proof::rows::{rows_from_report, RunInput};
use camerata::arch_proof::{apps_root, fixtures_root, keys_root, DEFAULT_SLACK};
use camerata_api_types::app_server::{Comparison, Saved, What};
use camerata_server::app_server::{entries, pair};
use serde_json::{json, Value};

fn files_of(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_of(root, &path, out);
        } else if let Ok(text) = std::fs::read_to_string(&path) {
            let name = path.strip_prefix(root).unwrap().to_string_lossy();
            out.push((name.replace('\\', "/"), text));
        }
    }
}

/// The saved lists of `name`, each checked against the code it names, then compared. `change`
/// may alter what the agents wrote.
fn compared(name: &str, change: impl Fn(&str, &mut Vec<Value>)) -> Comparison {
    let path = fixtures_root().join("lists").join(format!("{name}.json"));
    let written: BTreeMap<String, Vec<Value>> =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let repos = written
        .into_iter()
        .map(|(app, mut list)| {
            change(&app, &mut list);
            let root = apps_root().join(&app);
            let mut files = Vec::new();
            files_of(&root, &root, &mut files);
            let code = entries::Code::new(&files, files.iter().map(|(p, _)| p.as_str()));
            let outputs = BTreeMap::from([(
                "_camerata/out/app-server-1.json".to_string(),
                serde_json::to_string(&list).unwrap(),
            )]);
            let lists = entries::read(&outputs, &code);
            assert_eq!(lists.to_repair, [], "{app}: every entry fits its code");
            assert_eq!(lists.entries.len(), list.len(), "{app}");
            let joined = entries::join([("part 1 of 1".to_string(), Some(lists))]);
            (app, Saved::Read(joined))
        })
        .collect();
    pair::compare(&repos)
}

fn found(out: &Comparison) -> Vec<(What, String, Vec<&str>)> {
    out.differences
        .iter()
        .map(|d| {
            let names = d.names.iter().map(String::as_str).collect();
            (d.what, format!("{} {}", d.place.path, d.address), names)
        })
        .collect()
}

#[test]
fn the_six_faults_of_the_pair_are_the_six_differences() {
    let out = compared("acme-arch-web", |_, _| {});
    let at = |what, at: &str, names: &[&'static str]| (what, at.to_string(), names.to_vec());
    assert_eq!(
        found(&out),
        [
            at(
                What::MissingAddress,
                "src/api/tickets.ts /api/tickets/{}/close",
                &[]
            ),
            at(
                What::MissingAddress,
                "src/pages/Dashboard.tsx /api/dashboard",
                &[]
            ),
            at(
                What::WrongMethod,
                "src/api/customers.ts /api/customers/{}",
                &["GET", "PUT"]
            ),
            at(
                What::NotSent,
                "src/api/tickets.ts /api/tickets",
                &["priority"]
            ),
            at(What::NotSent, "src/pages/Signup.tsx /api/users", &["name"]),
            at(
                What::NotGiven,
                "src/api/invoices.ts /api/invoices/{}",
                &["invoice.due_date"]
            ),
        ]
    );
    for d in &out.differences {
        assert_eq!(d.server, "acme-arch-api");
        assert!(d.worked_out_from.is_some(), "the address is a setting");
    }
    // The report page calls an address the server hands it: named, and never guessed at.
    assert_eq!((out.calls, out.compared, out.outside), (25, 24, 0));
    assert_eq!(out.not_compared.len(), 1);
    assert_eq!(out.not_compared[0].place.path, "src/pages/Reports.tsx");
    assert_eq!(
        out.not_compared[0].reason,
        pair::reasons::ADDRESS_AT_RUN_TIME
    );
}

#[test]
fn the_right_twin_of_the_pair_gives_no_difference() {
    let out = compared("acme-arch-web-right", |_, _| {});
    assert_eq!(found(&out), []);
    assert_eq!((out.calls, out.compared), (24, 23));
    assert_eq!(out.not_compared.len(), 1);
}

/// An agent that forgets where a router is put, or says that it cannot tell a prefix, takes the
/// whole list of the server with it: nothing is reported as missing, and every such call says why.
#[test]
fn a_server_whose_list_has_a_hole_reports_no_missing_address() {
    let out = compared("acme-arch-web", |app, list| {
        if app == "acme-arch-api" {
            list.retain(|e| e["file"] != "src/routes/admin.js");
        }
    });
    let kinds: Vec<What> = out.differences.iter().map(|d| d.what).collect();
    assert_eq!(kinds, [What::NotSent, What::NotSent, What::NotGiven]);
    // The two calls to the team, the two missing addresses, the wrong method and the report page.
    assert_eq!(out.not_compared.len(), 6, "{:?}", out.not_compared);
    assert_eq!(out.calls, out.compared + out.not_compared.len());
}

/// The proof tool reads the list of a saved run: the report page the key marks as not followed is
/// answered, on the right line, without a row for the client.
#[test]
fn the_proof_tool_finds_the_report_page_among_the_calls_not_compared() {
    let mut run = RunInput::default();
    for name in ["acme-arch-web", "acme-arch-web-right"] {
        let api = name.replace("-web", "-api");
        let report = json!({
            "repos": [name, api], "findings": [],
            "app_server": { "repos": {}, "comparison": compared(name, |_, _| {}) },
        });
        let part = rows_from_report(&report.to_string(), "run-1").unwrap();
        run.repos.extend(part.repos);
        run.not_compared.extend(part.not_compared);
    }
    let keys = load_keys(&keys_root(), &apps_root()).unwrap();
    let result = judge_run("run-1", &run, &keys, DEFAULT_SLACK);
    let rule = result
        .rules
        .iter()
        .find(|r| r.rule == "ARCH-APP-SERVER-AGREE-1")
        .unwrap();
    assert_eq!(rule.said, ["report-address-comes-from-the-server"]);
    assert!(rule.silent.is_empty(), "{:?}", rule.silent);
}
