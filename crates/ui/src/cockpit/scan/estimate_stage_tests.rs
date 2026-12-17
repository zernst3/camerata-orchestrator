//! The estimate on the real Inspection screen reads each stage's effort from the project's own
//! limits, the settings the run uses (#866), and with the Agent finder adds the stages after the
//! finder to the figure (#891). Mounted over the screen's own stub server.

use serde_json::{json, Value};

use super::*;

/// The estimate block's visible text, the screen mounted for a project on `finder` whose saved
/// limits are `limits` (none: a project saved before limits existed).
async fn estimate_with(finder: &str, limits: Option<Value>) -> String {
    estimate_for_project(finder, |_| {}, limits).await
}

/// The estimate block's visible text for a project on `finder`, after `change` edits the
/// project JSON the screen reads.
async fn estimate_for_project(
    finder: &str,
    change: impl FnOnce(&mut Value),
    limits: Option<Value>,
) -> String {
    let (server, shared) = stub_server(finder, Sizes::Back).await;
    {
        let mut project = shared.0.lock().unwrap();
        if let Some(limits) = limits {
            project["limits"] = limits;
        }
        change(&mut project);
    }
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    visible_text(&block(&screen.html(), "inspection-estimate"))
}

/// The dollar figure after `after` in `text` ("about $4.20" -> 4.2).
fn dollars_after(text: &str, after: &str) -> f64 {
    let at = text
        .find(after)
        .unwrap_or_else(|| panic!("no {after:?} in {text}"))
        + after.len();
    let rest = &text[at..];
    let from = rest
        .find('$')
        .unwrap_or_else(|| panic!("no figure after {after:?}: {text}"))
        + 1;
    let figure: String = rest[from..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    figure
        .trim_end_matches('.')
        .parse()
        .unwrap_or_else(|_| panic!("{figure:?} after {after:?}: {text}"))
}

fn efforts(stage: &str, effort: &str) -> Value {
    json!({ "stage_effort": { stage: effort } })
}

/// #891: the Agent finder's figure is the finder stage and every stage after it: the group
/// review, the rule fit judge, the duplicate check and the fix stage, priced from the problems
/// the run estimate assumes. A line gives each, and none is called extra.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_agent_estimate_adds_the_later_stages_to_the_finder_stage() {
    let text = estimate_with("agent", None).await;
    assert!(text.contains("Estimated cost"), "{text}");
    assert!(!text.contains("of the finder stage"), "{text}");
    let finder = dollars_after(&text, "Finder stage about");
    let group_review = dollars_after(&text, "group review about");
    let fix = dollars_after(&text, "fix stage about");
    let rule_fit = dollars_after(&text, "rule fit judge about");
    let duplicate_check = dollars_after(&text, "duplicate check about");
    assert!(
        (finder - 4.2).abs() < 1e-9,
        "the sizes route's figure: {text}"
    );
    assert!(
        group_review > 0.0 && fix > 0.0 && rule_fit > 0.0 && duplicate_check > 0.0,
        "{text}"
    );
    let total = dollars_after(&text, "Estimated cost");
    assert!(
        (total - (finder + group_review + fix + rule_fit + duplicate_check)).abs() < 0.011,
        "the figure is every stage added up: {text}"
    );
    assert!(
        !text.contains(
            "The rule fit judge and the duplicate check are extra and are not in the figure."
        ),
        "{text}"
    );
    assert!(!text.contains("Other stages are extra."), "{text}");
    assert!(!text.contains("not priced"), "{text}");
}

/// The Engine finder's figure follows the project's Fix model setting too.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_engine_figure_follows_the_project_fix_model_setting() {
    let default = estimate_with("engine", None).await;
    let opus = estimate_for_project(
        "engine",
        |project| project["step_models"]["fix"] = json!("claude-opus-5-5"),
        None,
    )
    .await;
    assert!(
        dollars_after(&opus, "Estimated cost") > dollars_after(&default, "Estimated cost"),
        "{default}\n{opus}"
    );
}

/// #866: a stage set above its default raises the Engine finder's figure on the screen.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_raised_stage_effort_raises_the_engine_estimate_on_the_screen() {
    let base = estimate_with("engine", None).await;
    let raised = estimate_with("engine", Some(efforts("calibration", "max"))).await;
    let (base_usd, raised_usd) = (
        dollars_after(&base, "Estimated cost"),
        dollars_after(&raised, "Estimated cost"),
    );
    assert!(
        raised_usd > base_usd,
        "Calibration at max: {raised_usd} is not above {base_usd}\n{base}\n{raised}"
    );
    // A stage set at its default prices as a project with no saved limits.
    let same = estimate_with("engine", Some(efforts("calibration", "medium"))).await;
    assert_eq!(dollars_after(&same, "Estimated cost"), base_usd, "{same}");
}

/// #866: with the Agent finder, a raised group review effort raises the group review's share
/// only: the finder stage and the fix stage keep theirs.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_raised_group_review_effort_raises_that_stage_only() {
    let base = estimate_with("agent", None).await;
    let raised = estimate_with("agent", Some(efforts("group_review", "high"))).await;
    for (stage, moves) in [
        ("Finder stage about", false),
        ("group review about", true),
        ("fix stage about", false),
        ("rule fit judge about", false),
        ("duplicate check about", false),
    ] {
        let (b, r) = (dollars_after(&base, stage), dollars_after(&raised, stage));
        if moves {
            assert!(r > b, "{stage}: {r} is not above {b}\n{raised}");
        } else {
            assert_eq!(r, b, "{stage}\n{base}\n{raised}");
        }
    }
    assert!(
        dollars_after(&raised, "Estimated cost") > dollars_after(&base, "Estimated cost"),
        "{raised}"
    );
}

/// Fail closed: a saved effort that cannot be read stops the run from starting, so the screen
/// shows no figure, only the sentence naming the setting.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_saved_effort_that_cannot_be_read_shows_no_estimate() {
    for finder in ["engine", "agent"] {
        let text = estimate_with(finder, Some(efforts("calibration", "turbo"))).await;
        assert!(text.contains("Estimate not available"), "{finder}: {text}");
        assert!(text.contains("Calibration"), "the setting is named: {text}");
        assert!(!text.contains("about $"), "{finder}: no figure: {text}");
    }
}

/// The fix stage's model on the screen follows the project's Fix model setting: setting it to
/// another model prices the fix stage at that model, and an unpriced pick is named as not priced
/// rather than priced as the default Haiku model.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_fix_stage_follows_the_project_fix_model_setting() {
    let default = estimate_with("agent", None).await;
    let opus = estimate_for_project(
        "agent",
        |project| project["step_models"]["fix"] = json!("claude-opus-5-5"),
        None,
    )
    .await;
    let default_fix = dollars_after(&default, "fix stage about");
    let opus_fix = dollars_after(&opus, "fix stage about");
    assert!(
        opus_fix > default_fix * 2.0,
        "Opus costs 5/1 of Haiku on input and output: {default_fix} -> {opus_fix}\n{opus}"
    );
    assert_eq!(
        dollars_after(&opus, "Finder stage about"),
        dollars_after(&default, "Finder stage about"),
        "{opus}"
    );
    assert!(
        dollars_after(&opus, "Estimated cost") > dollars_after(&default, "Estimated cost"),
        "{opus}"
    );
    let unpriced = estimate_for_project(
        "agent",
        |project| project["step_models"]["fix"] = json!("vendor/unpriced"),
        None,
    )
    .await;
    assert!(unpriced.contains("fix stage not priced"), "{unpriced}");
    assert!(
        unpriced.contains("The fix stage is not in the figure"),
        "{unpriced}"
    );
}
