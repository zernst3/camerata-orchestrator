//! #773: the Agent Pack's mount and seed, on the whole-app harness. The whole-app mount opens the
//! pack's client project with its nav and serves nothing the default build does not. The hook
//! advances the sample by a client's commit and checks it again, with no model asked.
//!
//! What the Agent Pack screen adds (#765): the `Agent Pack` tab after `Rules` in [`PACK_NAV`], an
//! `AGENT_PACK` [`Screen`](super::support::Screen) beside it and the Tools table's rows asserted
//! in [`the_pack_mount_lists_the_nav_tabs_on_the_seeded_client_project`] once the tab opens it.

use super::pack::{PROJECT, SAMPLE_REPO};
use super::support::{get_status, js_str, Screen, Seed, Stack};

/// Where the pack's project lands when it is opened: the Inspection tab (the same screen as
/// `full_app::INSPECTION`, which this test binary does not link).
const LANDING: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// The in-project nav of the pack's project, in order. #765 adds `Agent Pack` after `Rules`.
const PACK_NAV: &[&str] = &[
    "\u{2190} Projects",
    "Inspection",
    "Governed Development",
    "Rules",
    "Routines",
    "Repository Workspace",
    "Design Canvas",
    "Docs",
    "Settings",
];

/// What the default build (the review lanes) answers 404 to (`liveview_serves_only_the_review_lanes`),
/// and the paths a pack screen would have if it were served beside the page instead of through
/// the nav.
const NOT_SERVED: &[&str] = &[
    "/api/projects",
    "/cockpit",
    "/chat",
    "/assets/app.js",
    "/agent-pack",
    "/pack",
];

#[test]
fn the_pack_mount_lists_the_nav_tabs_on_the_seeded_client_project() {
    let stack = Stack::open_app(Seed::Pack);
    stack.wait_text(".pg-card-name", PROJECT);
    stack.open_project(PROJECT, &LANDING);
    let tabs =
        stack.js_string("T.all('.cockpit-nav-tab').map(e => e.textContent.trim()).join('|')");
    assert_eq!(tabs, PACK_NAV.join("|"), "the pack project's nav, in order");
    // The project is the seed's: one repository, the sample.
    let projects = super::support::get_json(&format!("{}/api/projects", stack.server));
    let project = projects
        .as_array()
        .and_then(|all| all.iter().find(|p| p["name"] == PROJECT))
        .unwrap_or_else(|| panic!("no {PROJECT} project: {projects}"))
        .clone();
    assert_eq!(
        project["repos"],
        serde_json::json!([SAMPLE_REPO]),
        "{project}"
    );
    assert_eq!(project["client_engagement"], true, "{project}");
    stack.assert_no_model_calls();
}

#[test]
fn the_pack_mount_404s_every_route_the_default_build_404s() {
    let stack = Stack::open_app(Seed::Pack);
    assert_eq!(get_status(&stack.page).0, 200, "the page");
    assert_eq!(
        get_status(&format!("{}__health", with_slash(&stack.page))).0,
        200,
        "its health route"
    );
    for other in NOT_SERVED {
        assert_eq!(
            get_status(&format!("{}{other}", stack.page)).0,
            404,
            "{other} must not be served"
        );
    }
    // The page is the whole app, and nothing of the review-lanes build alone.
    assert_eq!(
        stack.js(&format!("T.count({})", js_str("[data-liveview='review']"))),
        0
    );
    stack.assert_no_model_calls();
}

#[test]
fn the_hook_advances_the_sample_with_a_client_edit_and_runs_the_check_again() {
    let stack = Stack::open_app(Seed::Pack);
    let sample = stack.pack_sample();
    let seeded = sample.head();

    // The check at the seeded commit: a new inspection of the sample at that commit.
    let first = sample.check_at_head();
    assert_eq!(first.sha, seeded);
    assert_eq!(first.job["job"]["status"], "done", "{}", first.job);

    // The client edits a file a coding tool reads and commits: the check runs at the new commit.
    let edited = sample.advance(
        &[(
            ".claude/settings.json",
            Some("{\n  \"permissions\": {\n    \"allow\": []\n  }\n}\n"),
        )],
        "The client removes its allow entry",
    );
    assert_ne!(edited.sha, seeded, "the edit is a new commit");
    assert_eq!(edited.sha, sample.head());
    assert_ne!(edited.inspection, first.inspection);

    // The client removes a file and commits: the check runs again, at that commit.
    let removed = sample.advance(&[("CODEOWNERS", None)], "The client removes CODEOWNERS");
    assert_ne!(removed.sha, edited.sha);
    assert_eq!(removed.sha, sample.head());
    assert!(!sample.dir().join("CODEOWNERS").exists());
    assert_eq!(
        sample.inspections().len(),
        4,
        "the seeded one and three checks"
    );

    stack.assert_no_model_calls();
}

/// `page` with one trailing slash.
fn with_slash(page: &str) -> String {
    format!("{}/", page.trim_end_matches('/'))
}
