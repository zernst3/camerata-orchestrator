//! A rule that somebody adds takes the whole path with no change to the engine (#1789).
//!
//! The library here is the bundled one and one more text file. The app picks the new rule for a
//! repository that fits it, the stand-in reviewer reports it, Review shows the finding in the area
//! of the rule, a person decides it, and the client package has it in that area.

use serde_json::{json, Value};

use crate::cockpit_resume_tests::use_engine_finder;
use crate::version_one_path_tests::{call, get, inspect, post, rig_with_every_part_off};

/// Neither the id nor the text says which area the rule belongs to: its folder does.
const RULE: &str = "MADE-UP-ANSWER-NAMES-ITS-SOURCE-1";
const REPO: &str = "acme/one";

/// The one file that is added.
const FILE: &str = r#"
id = "MADE-UP-ANSWER-NAMES-ITS-SOURCE-1"
version = 1
title = "An answer names the text it comes from"
domain = "ai-app"
layer = "universal"
enforcement = "structured"
kind = "defect"
inspectable = true
security = false
default = true

[decision]
question = "Can a reader see where an answer comes from?"
default = "answers-name-their-source"
why = "A reader can check an answer only when it says what it is based on."

[[option]]
id = "answers-name-their-source"
label = "Every answer names its source"
directive = "Every answer that the app shows names the text it was made from."
why = "A reader can check it."
remediation = "At `<path>`, pass the source on with the answer and show it below the text."
effort = "low"
"#;

fn copy(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("the library") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("a copy");
        }
    }
}

/// Names the library, for a whole process.
const LIBRARY: &str = "CAMERATA_CORPUS_PATH";
/// Set in the process that runs the path.
const CHILD: &str = "CAMERATA_TEST_NEW_RULE_PATH_CHILD";

/// Run the test again in a process of its own, whose library has the new rule: the other tests of
/// this process read the bundled one.
fn run_in_a_child() {
    let folder = tempfile::tempdir().expect("a folder");
    let library = folder.path().join("library");
    copy(
        std::path::Path::new(camerata_rules::DEFAULT_CORPUS_PATH),
        &library,
    );
    std::fs::write(library.join("ai-app/made-up-rule.toml"), FILE).expect("the new rule");
    let test = "a_rule_added_as_one_text_file_goes_from_the_choice_to_the_client_package";
    let child = std::process::Command::new(std::env::current_exe().expect("this test binary"))
        .args(["--exact", "--nocapture"])
        .arg(format!("new_rule_path_tests::{test}"))
        .env(LIBRARY, &library)
        .env(CHILD, "1")
        .output()
        .expect("a process of its own");
    let said = String::from_utf8_lossy(&child.stdout);
    let complained = String::from_utf8_lossy(&child.stderr);
    assert!(
        child.status.success() && said.contains("1 passed"),
        "{said}\n{complained}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_rule_added_as_one_text_file_goes_from_the_choice_to_the_client_package() {
    if !camerata_test_env::python3_on_path_for("a_rule_added_as_one_text_file") {
        return;
    }
    if std::env::var_os(CHILD).is_none() {
        run_in_a_child();
        return;
    }
    let (rig, state) = rig_with_every_part_off();
    let bundled = camerata_rules::rule_names::library();
    assert!(!bundled.has_rule(RULE), "the engine doesn't know the rule");

    // The repository has an AI feature. The stand-in reviewer reports the new rule in it.
    let repo = rig.root.path().join("repo");
    let package = json!({"name": "shop", "dependencies": {"openai": "^5.0.0"}});
    crate::test_git::write_file(&repo, "package.json", &package.to_string());
    crate::test_git::commit_all(&repo, "an AI feature");
    let fake = rig.root.path().join("bin/claude");
    let script = std::fs::read_to_string(&fake).expect("the stand-in");
    std::fs::write(&fake, script.replace("unchecked-input", RULE)).expect("the stand-in");
    let project = state.projects.list()[0].id.clone();
    use_engine_finder(&state, &project);
    let base = format!("/api/projects/{project}");
    let named = json!({"client_name": "Example Client"});
    post(&state, &format!("{base}/client-name"), named).await;

    // Picked for the app.
    let scan = post(&state, "/api/onboard/scan", json!({"repos": [REPO]})).await;
    let proposed = scan["proposed_rules"].as_array().expect("proposed rules");
    let rule = proposed
        .iter()
        .find(|r| r["id"] == RULE)
        .expect("the new rule");
    assert_eq!(rule["recommended"], json!(true), "{rule}");
    assert_eq!(rule["repos"], json!([REPO]), "{rule}");

    // Reported by the reviewer.
    let request = json!({
        "repos": [REPO],
        "rules": [{"id": RULE, "directive": rule["options"][0]["directive"], "repos": [REPO]}],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": true,
        "run_deterministic": true,
    });
    let job = inspect(&state, &request).await;
    let findings = job["report"]["findings"].as_array().expect("findings");
    let reported = findings.iter().filter(|f| f["rule_id"] == RULE).count();
    assert!(reported > 0, "the reviewer's finding is lost: {findings:?}");

    // Shown under AI, below its own name.
    let tree = get(&state, &format!("{base}/review/tree")).await;
    let nodes = tree["nodes"].as_array().expect("nodes");
    let node = nodes.iter().find(|n| n["id"] == format!("rule:{RULE}"));
    let node = node.expect("the rule has its own place");
    assert_eq!(node["parent"], "cat:ai", "{node}");
    let area = nodes
        .iter()
        .find(|n| n["id"] == "cat:ai")
        .expect("the area");
    assert_eq!(area["label"], "AI");
    assert_eq!(area["counts"]["open"], json!(reported), "{area}");

    // Decided.
    let page = get(&state, &format!("{base}/review/sites?node=cat%3Aai")).await;
    let rows = page["rows"].as_array().expect("rows");
    for row in rows {
        let decision = json!({
            "scope": "site", "key": row["site_key"], "state": "confirmed",
            "reason": "The answer names nothing.", "decided_by": "Reviewer",
        });
        post(&state, &format!("{base}/decisions"), decision).await;
    }
    let tree = get(&state, &format!("{base}/review/tree")).await;
    let nodes = tree["nodes"].as_array().expect("nodes");
    let area = nodes
        .iter()
        .find(|n| n["id"] == "cat:ai")
        .expect("the area");
    assert_eq!(area["counts"]["open"], 0, "{area}");

    // In the client package, under AI.
    let (row, sheet) = in_the_package(&state, &project).await;
    assert_eq!(row["category"], "AI", "{row}");
    assert_eq!(row["disposition_kind"], "Confirmed", "{row}");
    assert!(sheet
        .iter()
        .any(|cells| { cells.iter().any(|c| c == RULE) && cells.iter().any(|c| c == "AI") }));
}

/// The new rule's finding in the package's data file, and the rows of its workbook's list of
/// problems. The finished ZIP when the machine has the program that makes its PDF, else the same two
/// files from the same report and decisions.
async fn in_the_package(state: &crate::AppState, project: &str) -> (Value, Vec<Vec<String>>) {
    let files: Vec<(String, Vec<u8>)> =
        if camerata_test_env::typst_on_path_for("the client package of the new rule") {
            let uri = format!("/api/projects/{project}/product-export");
            let zip = call(state, "POST", &uri, json!({})).await;
            let entries = crate::release_gate::read_zip_entries(&zip).expect("a zip");
            entries.into_iter().collect()
        } else {
            let latest = state.inspections.latest(project).expect("the inspection");
            let decided = state.decisions.active(project);
            let decided = crate::decisions::wire_dispositions(&decided);
            let sealed = latest.report.seal();
            let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &decided);
            let corpus = camerata_rules::load_corpus(&camerata_rules::corpus_path()).await;
            let corpus = corpus.expect("the library");
            let options = crate::report_export::ReportOptions::default();
            let json = crate::xlsx_export::build_json_exports(&reviewed, Some(&corpus), &options);
            let mut files = json.expect("the data files");
            let xlsx = crate::xlsx_export::build_workbook(&reviewed, Some(&corpus), &options);
            files.push(("problems.xlsx".to_string(), xlsx.expect("the workbook")));
            files
        };
    let named = |part: &str| {
        let found = files.iter().find(|(name, _)| name.contains(part));
        &found.unwrap_or_else(|| panic!("no {part}")).1
    };
    let rows: Vec<Value> = serde_json::from_slice(named("all-findings.json")).expect("rows");
    let row = rows.into_iter().find(|r| r["rule_id"] == RULE);
    let sheet = crate::release_gate::xlsx_sheet_grid(named(".xlsx"), "All problems");
    (
        row.expect("the finding is in the package"),
        sheet.expect("the sheet"),
    )
}
