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

/// The estimate block's visible text for a project on `finder`, after `change` edits the project
/// JSON the screen reads.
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

/// #891: the Agent finder's figure is the finder stage, the group review and the fix stage, and a
/// line gives each. The rule fit judge and the duplicate check are named as not in it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_agent_estimate_adds_the_group_review_and_the_fix_stage_to_the_finder_stage() {
    let text = estimate_with("agent", None).await;
    assert!(text.contains("Estimated cost"), "{text}");
    assert!(!text.contains("of the finder stage"), "{text}");
    let finder = dollars_after(&text, "Finder stage about");
    let group_review = dollars_after(&text, "group review about");
    let fix = dollars_after(&text, "fix stage about");
    assert!(
        (finder - 4.2).abs() < 1e-9,
        "the sizes route's figure: {text}"
    );
    assert!(group_review > 0.0 && fix > 0.0, "{text}");
    let total = dollars_after(&text, "Estimated cost");
    assert!(
        (total - (finder + group_review + fix)).abs() < 0.011,
        "the figure is the three stages added up: {text}"
    );
    assert!(
        text.contains(camerata_ui_core::scan::inspection_run::AGENT_ESTIMATE_EXTRA),
        "{text}"
    );
    assert!(!text.contains("Other stages are extra."), "{text}");
    assert!(!text.contains("not priced"), "{text}");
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

/// The fix stage follows the `fix_on_haiku` setting: with it off, the screen names the
/// calibration model the setting chose and prices the fix stage at it. The finder stage does not
/// move, and the total rises.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn with_the_haiku_fix_switch_off_the_screen_names_the_fix_model_and_prices_it() {
    for finder in ["agent", "engine"] {
        let on = estimate_with(finder, None).await;
        assert!(
            on.contains("Fix stage on Claude Haiku 5.5."),
            "{finder}: {on}"
        );
        let on_total = dollars_after(&on, "Estimated cost");

        let off = {
            let _env = camerata_test_env::EnvGuard::set("CAMERATA_EFFICIENCY", "fix_on_haiku=off");
            estimate_with(finder, None).await
        };
        assert!(
            off.contains("Fix stage on Claude Opus 5.5."),
            "{finder}: {off}"
        );
        assert!(
            !off.contains("Fix stage on Claude Haiku 5.5."),
            "{finder}: {off}"
        );
        let off_total = dollars_after(&off, "Estimated cost");
        assert!(
            off_total > on_total,
            "{finder}: {on_total} -> {off_total}\n{off}"
        );
        if finder == "agent" {
            let on_fix = dollars_after(&on, "fix stage about");
            let off_fix = dollars_after(&off, "fix stage about");
            assert!(
                off_fix > on_fix * 2.0,
                "{finder}: {on_fix} -> {off_fix}\n{off}"
            );
            assert_eq!(
                dollars_after(&off, "Finder stage about"),
                dollars_after(&on, "Finder stage about"),
                "{finder}: {off}"
            );
        }
    }
}

/// The project's Fix model setting wins over the switch and is named and priced.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_project_fix_model_setting_is_named_and_priced() {
    let default = estimate_with("agent", None).await;
    let opus = estimate_for_project(
        "agent",
        |project| project["step_models"]["fix"] = json!("claude-opus-5-5"),
        None,
    )
    .await;
    assert!(opus.contains("Fix stage on Claude Opus 5.5."), "{opus}");
    assert!(
        dollars_after(&opus, "fix stage about") > dollars_after(&default, "fix stage about") * 2.0,
        "{default}\n{opus}"
    );
}

/// Spend guard: a fix model with no list price reads "not priced", never $0.00.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_unpriced_fix_model_is_named_and_not_priced() {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_EFFICIENCY", "fix_on_haiku=off");
    let text = estimate_for_project(
        "agent",
        |project| project["step_models"]["calibration"] = json!("vendor/unpriced"),
        None,
    )
    .await;
    assert!(
        text.contains("Fix stage on Vendor/unpriced is not priced."),
        "{text}"
    );
    assert!(text.contains("fix stage not priced"), "{text}");
    assert!(!text.contains("fix stage about $0.00"), "{text}");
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
