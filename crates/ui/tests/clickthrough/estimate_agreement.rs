//! The four estimate changes on one made-up project, read from the screen: the Inspection
//! estimate, the pre-flight's figure and the command line text under it, the saved inspection
//! offer and the resume plan all show the same number. The project names its own rule fit and
//! duplicate check models and the server's `fix_on_haiku` setting is off, so a screen that
//! leaves a stage out or prices it at another model reads a different number. No model is
//! called.

use camerata_api_types::project::{DEFAULT_MODEL, STAGE1_DEFAULT_MODEL};
use camerata_server::run_store::{ModelsRecord, NewRun, RunOrigin, RunStore};
use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{post_json, ready_to_inspect, Seed, SeededProject, Stack};

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, ready to inspect, with its own rule fit and duplicate check models and
    /// a saved inspection that stored nothing.
    pub const EstimateAgreement: Seed = Seed::variant("base").then(estimate_agreement_seed);
}

/// The rule the saved draft proposes, and the one the planted inspection runs.
const RULE_ID: &str = "R-1";
const RULE_TITLE: &str = "No raw SQL";

fn estimate_agreement_seed(project: &SeededProject) {
    ready_to_inspect(project);
    let id = project.project;
    project.post("/api/projects/active", &json!({ "id": id }));
    for step in ["rule_fit", "duplicate_check"] {
        let saved = project.post(
            &format!("/api/projects/{id}/step-models"),
            &json!({ "step": step, "model": "claude-opus-5-5" }),
        );
        assert_eq!(saved["ok"], true, "{saved}");
    }
    plant_unfinished_inspection(project);
}

/// A saved draft with the one proposed rule, the report the Inspection screen continues from. It
/// is saved after the saved inspection offer is read: the screen offers one only while no report
/// is on it. The file and character counts are not read by the Agent finder's figure, which reads
/// the repository sizes.
fn save_the_draft(stack: &Stack) {
    let (status, text) = post_json(
        &format!(
            "{}/api/onboard/draft?project_id={}",
            stack.server, stack.project
        ),
        &json!({
            "scan": {
                "repos": ["acme/portal"],
                "files_scanned": 4,
                "code_chars": 4000,
                "findings": [],
                "gated": false,
                "proposed_rules": [{
                    "id": RULE_ID, "title": RULE_TITLE, "kind": "semantic",
                    "scope": "repo-local", "repos": ["acme/portal"],
                    "is_auto_recommended": true, "recommended": true,
                    "verification": "grounded"
                }]
            }
        }),
    );
    assert_eq!(status, 200, "the draft is saved: {text}");
}

/// The first dollar figure after `label` in `text` ("about $0.42" -> "0.42").
fn figure(text: &str, label: &str) -> String {
    let at = text
        .find(label)
        .unwrap_or_else(|| panic!("no {label:?} in {text:?}"))
        + label.len();
    let digits: String = text[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let digits = digits.trim_end_matches('.').to_string();
    assert!(!digits.is_empty(), "no figure after {label:?} in {text:?}");
    digits
}

/// Save an inspection of the project that stored nothing, with the pre-flight plan and estimate
/// the app's own Start computes for it, on the project's Scan and Calibration models.
fn plant_unfinished_inspection(project: &SeededProject) {
    let mut controls = camerata_server::cost_cap::RunControls {
        finder: camerata_server::ai_audit::agent_finder::FinderChoice::Agent,
        ..camerata_server::cost_cap::RunControls::from_env()
    };
    controls.review.rule_fit_model = "claude-opus-5-5".to_string();
    controls.review.dup_check_model = "claude-opus-5-5".to_string();
    let sources = vec![("acme/portal".to_string(), project.clone.to_path_buf())];
    let selected = vec![camerata_server::onboard::SelectedRule {
        id: RULE_ID.to_string(),
        directive: RULE_TITLE.to_string(),
        repos: Vec::new(),
    }];
    let preflight = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(camerata_server::preflight::new_run_preflight(
            &controls,
            &sources,
            &selected,
            None,
            &camerata_server::preflight::NewRunCalls {
                backend: camerata_server::llm::ProjectBackend::Api,
                batch: true,
                model: Some(DEFAULT_MODEL),
                calibration_model: Some(STAGE1_DEFAULT_MODEL),
                incremental: false,
                stage_efforts: Default::default(),
            },
        ))
        .expect("the pre-flight");
    let pin = camerata_server::run_store::engine_pin::EnginePin::for_run(None, &controls);
    let store = RunStore::create(NewRun {
        project_key: "estimate-agreement".to_string(),
        repos: sources,
        models: ModelsRecord::from_picks(
            Some(DEFAULT_MODEL),
            Some(STAGE1_DEFAULT_MODEL),
            &controls,
            "api",
            "batch",
        ),
        ai_scan_key: camerata_server::scan_cache::AiScanKey::new(DEFAULT_MODEL, None, &[]),
        args: json!({
            "repos": ["acme/portal"],
            "rules": [{ "id": RULE_ID, "directive": RULE_TITLE }],
            "mode": "batch",
            "incremental": false,
            "run_ai_review": true,
            "run_deterministic": false,
        }),
        estimate_usd: preflight.estimate_usd,
        include_alternatives: false,
        origin: RunOrigin::Cockpit,
        restarted_from: None,
        project_id: Some(project.project.to_string()),
        pin,
        rules: None,
    })
    .expect("the run folder");
    controls.checkpoint.plan = preflight.plan;
    store.arm_checkpoint(&mut controls);
    drop(store);
}

#[test]
#[serial_test::serial(process_env)]
fn every_screen_shows_the_preflight_number_for_one_project() {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_EFFICIENCY", "fix_on_haiku=off");
    let stack = Stack::open_app(Seed::EstimateAgreement);

    // The saved inspection offer and its resume plan: nothing is stored, so what remains is
    // the whole inspection.
    stack.open_project("Acme Portal", &INSPECTION);
    stack.wait_for(
        "the saved inspection offer",
        "!!document.querySelector('.scan-run-what-remains')",
    );
    let page = stack.page_text();
    let offer = figure(&page, "finishing it should cost about $");
    stack.click(".scan-run-what-remains", "Run what remains");
    stack.wait_text(
        ".scan-resume-plan-text",
        "estimated cost of the remaining work:",
    );
    let plan = stack.text(".scan-resume-plan-text");
    let remaining = figure(&plan, "estimated cost of the remaining work: about $");

    // The Inspection screen's estimate, over the saved draft.
    save_the_draft(&stack);
    stack.reload();
    let before = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.open_screen_meanwhile(&INSPECTION);
    stack.settle(before, INSPECTION.boot_reads);
    stack.wait_text(".audit-cost-stages", "group review about $");
    // The fix model comes from a read of its own and changes the figure: wait for it first.
    stack.wait_text("#inspection-estimate", "Fix stage on Claude Opus 5.5.");
    let screen = figure(
        &stack.text("#inspection-estimate .audit-cost-val"),
        "about $",
    );
    let stages = stack.text(".audit-cost-stages");
    assert!(
        stages.contains("rule fit judge about ") && stages.contains("duplicate check about "),
        "the screen's figure holds the rule fit judge and the duplicate check: {stages}"
    );
    assert_eq!(screen, offer, "{stages}\n{page}");
    assert_eq!(screen, remaining, "{stages}\n{plan}");

    // The pre-flight of the same inspection: its figure and the command line's text.
    stack.press_inspect_button();
    stack.wait_for(
        "the pre-flight to be worked out",
        "!!document.querySelector('#inspection-preflight') \
         && !document.querySelector('.preflight-loading')",
    );
    stack.wait_text(".preflight-figures", "Projected cost: about $");
    let projected = figure(&stack.text(".preflight-figures"), "Projected cost: about $");
    let printed = stack.js_string(
        "(() => { const p = document.querySelector('.preflight-text pre'); \
         return p ? p.textContent : ''; })()",
    );
    let command_line = figure(&printed, "Estimated cost: about $");
    assert_eq!(screen, projected, "{stages}\n{printed}");
    assert_eq!(screen, command_line, "{stages}\n{printed}");
}

/// The fix model changed in the Inspection settings on the same screen: the estimate line and the
/// sum follow without a reload, to the model the run would call.
#[test]
#[serial_test::serial(process_env)]
fn changing_the_fix_model_reprices_the_estimate_on_the_same_screen() {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_EFFICIENCY", "fix_on_haiku=off");
    let stack = Stack::open_app(Seed::EstimateAgreement);
    stack.open_project("Acme Portal", &INSPECTION);
    save_the_draft(&stack);
    stack.reload();
    let before_reload = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.open_screen_meanwhile(&INSPECTION);
    stack.settle(before_reload, INSPECTION.boot_reads);
    stack.wait_text("#inspection-estimate", "Fix stage on Claude Opus 5.5.");
    let before: f64 = figure(
        &stack.text("#inspection-estimate .audit-cost-val"),
        "about $",
    )
    .parse()
    .expect("a figure");

    stack.open_settings();
    stack.wait_for(
        "the Fix model row",
        "!!document.querySelector('#is-model-fix option[value=\"claude-haiku-5-5\"]')",
    );
    stack.js(
        "(() => { const s = document.querySelector('#is-model-fix'); \
         s.value = 'claude-haiku-5-5'; \
         s.dispatchEvent(new Event('change', { bubbles: true })); return s.value; })()",
    );
    stack.wait_text("#inspection-estimate", "Fix stage on Claude Haiku 5.5.");
    let after: f64 = figure(
        &stack.text("#inspection-estimate .audit-cost-val"),
        "about $",
    )
    .parse()
    .expect("a figure");
    assert!(
        after < before,
        "the fixes are priced on the cheaper model: {after} was {before}"
    );
}
