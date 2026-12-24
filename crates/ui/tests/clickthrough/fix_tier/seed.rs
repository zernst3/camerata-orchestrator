//! The Fix tier click-through's seed (#789): `acme-shop-planted`, sealed, on a client engagement.
//!
//! [`Seed::ShopPlanted`] is the base seed plus a second project made through the server's own
//! routes, the starting point of section 2 of the Fix tier flow on #247:
//!
//! - the made-up client project [`PROJECT`] (client [`shop_planted::CLIENT`]), set explicitly
//!   as a client engagement on the API backend (never left to a default);
//! - its two repositories, [`shop_planted::WEB`] and [`shop_planted::API`], each linked to a real
//!   git clone under the test's data folder holding the sample's files at one commit with a fixed
//!   made-up identity and date, so two seeds give the same commits;
//! - one inspection of both, run through the server's own start route with the deterministic
//!   checks only (no model can be asked), finished and sealed: it finds each planted problem
//!   those checks can find ([`shop_planted::Fix::found_by`]), the release gate holds the
//!   planted critical one and each row the gate holds is confirmed as real and to be fixed now,
//!   so the gate then holds nothing;
//! - those results saved as the project's onboarding draft, so its Inspection tab opens on them
//!   as it does after an inspection the app ran.
//!
//! The seed fails closed: an inspection that does not finish, a planted problem it does not
//! find, a release gate that does not hold the planted critical problem or one that still holds
//! a row after the decisions, fails the setup with what the server said, so the walk never
//! starts from a starting point it did not have.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::shop_planted::{self, PROJECT, REPOSITORIES};
use super::support::{get_json, post_json, Seed, SeededProject};

/// How long the token-free inspection of the sample may take: the deterministic checks of a
/// dozen small files. The harness's patience with a page or a server.
const INSPECT_PATIENCE: Duration = Duration::from_secs(30);

#[allow(non_upper_case_globals)]
impl Seed {
    /// `acme-shop-planted`: the base seed with the Fix tier's client project beside it.
    pub const ShopPlanted: Seed = Seed::variant("base").then(plant_the_shop);
}

/// The seeded shop project, as the server lists it.
pub fn shop_project(server: &str) -> Value {
    let projects = get_json(&format!("{server}/api/projects"));
    projects
        .as_array()
        .and_then(|all| all.iter().find(|p| p["name"] == PROJECT))
        .cloned()
        .unwrap_or_else(|| panic!("no {PROJECT} project: {projects}"))
}

fn plant_the_shop(seeded: &SeededProject) {
    let server = seeded.server;
    let made = post(
        server,
        "/api/projects",
        &json!({ "name": PROJECT, "repos": REPOSITORIES }),
    );
    let id = made["project"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("the project was not made: {made}"))
        .to_string();
    let api = format!("/api/projects/{id}");
    post(
        server,
        &format!("{api}/client-name"),
        &json!({ "client_name": shop_planted::CLIENT }),
    );
    post(
        server,
        &format!("{api}/backend"),
        &json!({ "backend": "api" }),
    );
    let engaged = post(
        server,
        &format!("{api}/client-engagement"),
        &json!({ "client_engagement": true }),
    );
    assert_eq!(engaged["project"]["client_engagement"], true, "{engaged}");

    for repository in REPOSITORIES {
        let dir = clone_of(seeded.data, repository);
        let enc = repository.replace('/', "%2F");
        post(
            server,
            &format!("{api}/repos/{enc}/link"),
            &json!({ "path": dir }),
        );
    }

    inspect(server, &id);
}

/// POST `body` to `path` on the server, which must answer 200. Its JSON body.
fn post(server: &str, path: &str, body: &Value) -> Value {
    let (status, text) = post_json(&format!("{server}{path}"), body);
    assert_eq!(status, 200, "the shop seed's POST {path} failed: {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// A real git clone of `repository` holding the sample's files at one commit.
fn clone_of(data: &Path, repository: &str) -> PathBuf {
    let dir = data.join("shop").join(repository.replace('/', "-"));
    std::fs::create_dir_all(&dir).expect("a clone folder");
    git(&dir, &["init", "-q", "-b", "main"]);
    git(
        &dir,
        &[
            "remote",
            "add",
            "origin",
            &format!("https://github.com/{repository}.git"),
        ],
    );
    for file in shop_planted::files_of(repository) {
        let full = dir.join(file.path);
        std::fs::create_dir_all(full.parent().expect("a parent")).expect("a folder");
        std::fs::write(&full, file.text).expect("a file");
    }
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "The sealed commit"]);
    dir
}

/// `git <args>` in `dir` with no user or system configuration and the sample's made-up identity
/// and date.
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Acme developer")
        .env("GIT_AUTHOR_EMAIL", "developer@example.com")
        .env("GIT_COMMITTER_NAME", "Acme developer")
        .env("GIT_COMMITTER_EMAIL", "developer@example.com")
        .env("GIT_AUTHOR_DATE", "2026-12-01T10:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-12-01T10:00:00Z")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Inspect both repositories through the server's own start route, as the app starts one: the
/// project made active, then `POST /api/onboard/audit/start` with the deterministic checks only.
/// Waits for the job to finish, decides each row the release gate holds, checks it then holds
/// nothing and saves the results as the project's onboarding draft.
fn inspect(server: &str, id: &str) {
    post(server, "/api/projects/active", &json!({ "id": id }));
    let started = post(
        server,
        "/api/onboard/audit/start",
        &json!({
            "repos": REPOSITORIES,
            "rules": [],
            "run_ai_review": false,
            "run_deterministic": true,
            "incremental": false,
            // A client engagement needs a spend limit above zero to start; the deterministic
            // checks spend nothing against it.
            "max_cost_usd": 1.0,
        }),
    );
    let job_id = started["job_id"]
        .as_str()
        .unwrap_or_else(|| panic!("the inspection did not start: {started}"))
        .to_string();
    let start = Instant::now();
    let report = loop {
        let job = get_json(&format!("{server}/api/onboard/audit/job/{job_id}"));
        let status = job["job"]["status"].as_str().unwrap_or_default();
        if status == "done" {
            break job["job"]["report"].clone();
        }
        assert!(
            status != "failed" && status != "cancelled",
            "the shop's inspection ended {status}: {job}"
        );
        assert!(
            start.elapsed() < INSPECT_PATIENCE,
            "the shop's inspection did not finish in {INSPECT_PATIENCE:?}: {job}"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    // Each planted problem the deterministic checks can find is found, in its Fix's repository
    // and file, by its rule: the starting point the walk's package rests on.
    let findings = report["findings"].as_array().cloned().unwrap_or_default();
    for fix in shop_planted::PACKAGE {
        let Some(rule) = fix.found_by else { continue };
        let found = findings.iter().any(|f| {
            f["repo"] == fix.repository
                && f["rule_id"] == rule
                && fix.finding_files.iter().any(|path| f["path"] == *path)
        });
        assert!(
            found,
            "the sealed inspection did not find {}'s planted problem ({}): {}",
            fix.id,
            fix.finding_files.join(", "),
            json!(findings)
        );
    }
    // The reviewer's work: the release gate holds the planted critical problem for a decision.
    // Each held row is confirmed as real, to be fixed now, as a reviewer does in the review
    // lanes. Then the gate must hold nothing.
    let gate_of = || get_json(&format!("{server}/api/projects/{id}/review/export-gate"));
    let held = gate_of()["held"].as_array().cloned().unwrap_or_default();
    for fix in shop_planted::PACKAGE {
        if fix.found_by.is_some() && fix.severity == shop_planted::Severity::Critical {
            assert!(
                held.iter()
                    .any(|row| fix.finding_files.iter().any(|p| row["path"] == *p)),
                "the release gate does not hold {}'s planted critical problem ({}): {}",
                fix.id,
                fix.finding_files.join(", "),
                json!(held)
            );
        }
    }
    for held in held {
        let key = held["key"]
            .as_str()
            .unwrap_or_else(|| panic!("a held row with no key: {held}"));
        post(
            server,
            &format!("/api/projects/{id}/decisions"),
            &json!({
                "scope": "site",
                "key": key,
                "state": "tech_debt_now",
                "reason": "Planted in the sample: the client's Fix package fixes it.",
                "decided_by": "Owner",
            }),
        );
    }
    let gate = gate_of();
    for kind in ["held", "merged_without_decision"] {
        assert!(
            gate[kind].as_array().is_none_or(Vec::is_empty),
            "the shop's inspection is not sealed: the release gate holds {kind} rows: {gate}"
        );
    }
    // The results screen opens on the project's onboarding draft, which the app saves after an
    // inspection it ran: save the same draft (the repositories' scan and the finished report),
    // so the Inspection tab opens on these results.
    let scan = post(
        server,
        "/api/onboard/scan",
        &json!({ "repos": REPOSITORIES }),
    );
    assert!(
        report.is_object(),
        "the finished inspection carries no report to open"
    );
    post(
        server,
        &format!("/api/onboard/draft?project_id={id}"),
        &json!({ "scan": scan, "audit": report }),
    );
}
