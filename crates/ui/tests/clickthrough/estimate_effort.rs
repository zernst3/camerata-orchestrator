//! #866 and #891 on the whole app: the Inspection estimate is the finder stage, the group review
//! and the fix stage, each at the effort set for it. The seed is the base project with a saved
//! inspection draft whose scan proposed one rule. The test reads the estimate, opens Settings,
//! This project, Limits, raises the group review's effort, saves, goes back to Inspection and sees
//! the group review's share rise while the finder stage's stays. No model is called.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{js_str, Screen, Seed, SeededProject, Stack};

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project with a saved scan of `acme/portal` that proposed one rule.
    pub const WithProposedRule: Seed = Seed::variant("base").then(save_scan_with_a_rule);
}

fn save_scan_with_a_rule(project: &SeededProject) {
    project.post("/api/projects/active", &json!({ "id": project.project }));
    project.post(
        &project.draft_path(),
        &json!({
            "scan": {
                "repos": ["acme/portal"],
                "files_scanned": 4,
                "code_chars": 4000,
                "findings": [],
                "gated": false,
                "proposed_rules": [{
                    "id": "R-1", "title": "No raw SQL", "kind": "semantic",
                    "scope": "repo-local", "repos": ["acme/portal"],
                    "is_auto_recommended": true, "recommended": true,
                    "verification": "grounded"
                }]
            }
        }),
    );
}

/// Settings, with the Limits section's rows drawn.
const LIMITS_ON_SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".limits-section", "Agents at once"),
    boot_reads: &["/api/credentials", "/limits"],
};

const STAGES: &str = ".audit-cost-stages";
const GROUP_REVIEW_EFFORT: &str = "[data-control='limits-stage-group_review']";

/// The figure after `label` on the estimate's stages line ("group review about $0.42" -> 0.42).
fn figure(line: &str, label: &str) -> f64 {
    let at = line
        .find(label)
        .unwrap_or_else(|| panic!("no {label:?} in {line:?}"))
        + label.len();
    let rest = line[at..].trim_start().trim_start_matches("about $");
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits
        .trim_end_matches('.')
        .parse()
        .unwrap_or_else(|_| panic!("no figure after {label:?} in {line:?}"))
}

#[test]
#[serial_test::serial(process_env)]
fn a_raised_stage_effort_raises_that_stage_in_the_inspection_estimate() {
    // The server's fix_on_haiku setting is off: the fix stage moves off Haiku to the
    // calibration model, and the estimate names that model and prices the fix stage at it. The
    // guard stays alive for the whole test: the server reads the setting when the screen asks
    // for the models.
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_EFFICIENCY", "fix_on_haiku=off");
    let stack = Stack::open_app(Seed::WithProposedRule);

    // Opening the project brings the saved scan back with its estimate.
    let before = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.open_screen_meanwhile(&INSPECTION);
    stack.settle(before, INSPECTION.boot_reads);
    stack.wait_text(STAGES, "group review about $");
    // The fix model comes from a read of its own and changes the figure: wait for it first.
    stack.wait_text("#inspection-estimate", "Fix stage on Claude Opus 5.5.");
    let base = stack.text(STAGES);
    assert!(
        base.contains("Finder stage about $") && base.contains("fix stage about $"),
        "the figure is every stage the plan prices: {base}"
    );
    let estimate_text = stack.text("#inspection-estimate");
    assert!(
        estimate_text.contains("Fix stage on Claude Opus 5.5."),
        "the fix stage follows the fix_on_haiku setting: {estimate_text}"
    );
    assert!(
        !estimate_text.contains("Fix stage on Claude Haiku 5.5."),
        "{estimate_text}"
    );
    assert!(
        base.contains("rule fit judge about $") && base.contains("duplicate check about $"),
        "the rule fit judge and the duplicate check are in the figure: {base}"
    );

    // Settings, This project, Limits: the group review at high (its default is medium).
    stack.open_screen(&LIMITS_ON_SETTINGS);
    stack.click(".limits-view-btn", "Effort");
    stack.js(&format!(
        "(() => {{ const s = document.querySelector({}); s.value = 'high'; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()",
        js_str(GROUP_REVIEW_EFFORT)
    ));
    stack.click("[data-control='limits-save']", "Save limits");
    stack.wait_toast("Limits saved. They apply from the next run start.");

    // Back on Inspection: the group review's share rose; the finder stage's did not move.
    stack.open_screen(&INSPECTION);
    stack.wait_for(
        "the estimate to price the raised group review",
        &format!(
            "(() => {{ const e = document.querySelector({}); return !!e && e.textContent !== {}; }})()",
            js_str(STAGES),
            js_str(&base)
        ),
    );
    let raised = stack.text(STAGES);
    assert!(
        figure(&raised, "group review") > figure(&base, "group review"),
        "{base} -> {raised}"
    );
    assert_eq!(
        figure(&raised, "Finder stage"),
        figure(&base, "Finder stage"),
        "{base} -> {raised}"
    );
    assert_eq!(
        figure(&raised, "fix stage"),
        figure(&base, "fix stage"),
        "{base} -> {raised}"
    );
    stack.assert_no_model_calls();
}
