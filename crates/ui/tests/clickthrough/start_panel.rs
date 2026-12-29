//! #1591: the Start panel below the rules table, clicked through on the whole app. Start is held by
//! a pattern that matches no file and by a source deleted from this machine, is released when each
//! is settled, and a file over the read limit stays a warning that never holds it. The ticks of a
//! project of two repositories come back per repository after a reload.

use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::full_app::INSPECTION;
use super::support::{get_json, js_str, post_json, ready_to_inspect, Seed, SeededProject, Stack};

/// The made-up pattern that names a folder the clone does not have.
const VOID_PATTERN: &str = "portal/no-such-folder/**";

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, ready to inspect, with a 1.2 MB file in its clone and an exclusion
    /// pattern that matches no file.
    pub const WithHeldStart: Seed = Seed::variant("base").then(hold_the_start);
    /// The base project with a saved scan of `acme/portal` and `acme/api`: R-1 and R-3 are
    /// recommended, one for each, R-2 and R-4 are not.
    pub const WithTwoRepoRules: Seed = Seed::variant("base").then(save_two_repo_rules);
    /// The base project, ready to inspect, with a saved scan of `acme/portal`: R-1 is recommended,
    /// R-2 is not.
    pub const WithOneRepoRules: Seed = Seed::variant("base").then(save_one_repo_rules);
}

fn hold_the_start(project: &SeededProject) {
    ready_to_inspect(project);
    std::fs::write(
        project.clone.join("large.js"),
        "const row = 1;\n".repeat(84_000),
    )
    .expect("a made-up large file");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .args(args)
            .current_dir(project.clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-q",
        "-m",
        "a file over the read limit",
    ]);
    let saved = project.post(
        &format!("/api/projects/{}/scan-exclusions", project.project),
        &json!({ "patterns": [VOID_PATTERN], "based_on": [] }),
    );
    assert_eq!(saved["ok"], true, "{saved}");
}

fn save_two_repo_rules(project: &SeededProject) {
    let rule = |id: &str, title: &str, repo: &str, recommended: bool| {
        json!({
            "id": id, "title": title, "kind": "semantic", "enforcement": "structured",
            "scope": "repo-local", "domain": "style", "repos": [repo],
            "is_auto_recommended": recommended, "recommended": recommended,
            "verification": "grounded",
        })
    };
    project.post("/api/projects/active", &json!({ "id": project.project }));
    project.post(
        &project.draft_path(),
        &json!({
            "scan": {
                "repos": ["acme/portal", "acme/api"],
                "files_scanned": 4,
                "findings": [],
                "gated": false,
                "proposed_rules": [
                    rule("R-1", "Portal rule, recommended", "acme/portal", true),
                    rule("R-2", "Portal rule, optional", "acme/portal", false),
                    rule("R-3", "Api rule, recommended", "acme/api", true),
                    rule("R-4", "Api rule, optional", "acme/api", false),
                ],
            }
        }),
    );
}

fn save_one_repo_rules(project: &SeededProject) {
    ready_to_inspect(project);
    project.post("/api/projects/active", &json!({ "id": project.project }));
    let rule = |id: &str, title: &str, recommended: bool| {
        json!({
            "id": id, "title": title, "kind": "semantic", "enforcement": "structured",
            "scope": "repo-local", "domain": "style", "repos": ["acme/portal"],
            "is_auto_recommended": recommended, "recommended": recommended,
            "verification": "grounded",
        })
    };
    project.post(
        &project.draft_path(),
        &json!({
            "scan": {
                "repos": ["acme/portal"], "files_scanned": 4, "findings": [], "gated": false,
                "proposed_rules": [
                    rule("R-1", "Portal rule, recommended", true),
                    rule("R-2", "Portal rule, optional", false),
                ],
            }
        }),
    );
}

/// Open the seeded project on its saved scan.
fn continue_the_saved_scan(stack: &Stack) {
    let before = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.open_screen_meanwhile(&INSPECTION);
    stack.settle(before, INSPECTION.boot_reads);
}

#[test]
fn start_is_held_by_a_void_pattern_and_a_missing_source_until_each_is_settled() {
    let stack = Stack::open_app(Seed::WithHeldStart);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();

    // The pattern that matches nothing holds Start; the large file is listed beside it.
    stack.wait_text(".over-limit-row", VOID_PATTERN);
    stack.wait_text(".over-limit-row", "large.js");
    stack.wait_for_inspect("Start to be held by the pattern", false);

    // Removing the pattern releases Start with the large file still listed: it only warns.
    stack.click_in(".over-limit-row", VOID_PATTERN, "button");
    stack.wait_for_inspect("Start to be on again", true);
    assert!(
        stack.js_bool("T.has('.over-limit-row', 'large.js')"),
        "the large file is still listed:\n{}",
        stack.page_text()
    );
    stack.click_in(".over-limit-row", "large.js", "button");
    stack.wait_for(
        "the excluded file to leave the list",
        "!T.has('.over-limit-row', 'large.js')",
    );
    assert!(stack.inspect_is_on(), "{}", stack.page_text());

    // The source is deleted from this machine: Start is held and the notice says why.
    wait_for_draft(&stack, "the scan", |d| {
        d["scan"]["repos"] == json!(["acme/portal"])
    });
    let (status, body) = post_json(
        &format!("{}/repos/acme%2Fportal/source/delete", stack.api),
        &json!({ "confirm": "acme/portal", "include_uncommitted": true }),
    );
    assert_eq!(status, 200, "{body}");
    stack.reload();
    continue_the_saved_scan(&stack);
    stack.wait_text(".scan-block-hint", "Source for acme/portal was deleted on");
    stack.wait_for_inspect("Start to be held by the missing source", false);

    // A clone of the repository is linked again: Start is on and the notice is gone.
    // (It holds the file excluded above, so that pattern still names something.)
    stack.link_repo("acme/portal", &[("large.js", "export const app = 1;\n")]);
    stack.reload();
    continue_the_saved_scan(&stack);
    stack.wait_for_inspect("Start to be on with the source back", true);
    assert!(
        !stack.js_bool("T.has('.scan-block-hint', 'was deleted on')"),
        "{}",
        stack.page_text()
    );
    stack.assert_no_model_calls();
}

/// Wait until the ids of the rules ticked in the table on screen, sorted, are `now`.
fn wait_ticked(stack: &Stack, now: &str) {
    stack.wait_reads(
        "the rules ticked",
        "T.all('tr[data-chorale-row-selected=\"true\"]') \
           .map(r => (r.textContent.match(/R-[1-4]/) || ['?'])[0]).sort().join(' ')",
        now,
    );
}

/// Click the checkbox of the rule `id` and wait until the rules ticked are `now`.
fn tick(stack: &Stack, id: &str, now: &str) {
    stack.click_in(
        "tr[data-chorale-row-selected]",
        id,
        "input[type='checkbox']",
    );
    wait_ticked(stack, now);
}

/// Show `repo`'s rules and open the table's one group.
fn show_rules_of(stack: &Stack, repo: &str) {
    stack.js(&format!(
        "(() => {{ const s = document.querySelector('.repo-select-input'); s.value = {}; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()",
        js_str(repo)
    ));
    open_the_group(stack);
}

/// The table opens with its groups closed: open them so every rule has a row.
fn open_the_group(stack: &Stack) {
    open_the_group_of(stack, 4);
}

/// [`open_the_group`], for a table of `rules` rules.
fn open_the_group_of(stack: &Stack, rules: usize) {
    stack.wait_for(
        "the closed rules group",
        "!T.has('tr[data-chorale-row-selected]', '') && T.has('[title=\"Expand all groups\"]', '')",
    );
    stack.click("[title='Expand all groups']", "");
    stack.wait_for(
        "the rules to be listed",
        &format!("T.all('tr[data-chorale-row-selected]').length === {rules}"),
    );
}

/// Wait until the draft the server holds satisfies `ready`.
fn wait_for_draft(stack: &Stack, what: &str, ready: impl Fn(&Value) -> bool) {
    let start = Instant::now();
    loop {
        let draft = get_json(&format!("{}/api/onboard/draft", stack.server));
        if ready(&draft) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the draft never held {what}: {draft}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_ticks_of_each_repository_come_back_after_a_reload() {
    let stack = Stack::open_app(Seed::WithTwoRepoRules);
    continue_the_saved_scan(&stack);

    // Each repository opens on its own recommended rule. Tick one more in the first; swap the
    // second's.
    open_the_group(&stack);
    wait_ticked(&stack, "R-1");
    tick(&stack, "R-2", "R-1 R-2");
    show_rules_of(&stack, "acme/api");
    wait_ticked(&stack, "R-3");
    tick(&stack, "R-3", "");
    tick(&stack, "R-4", "R-4");
    let sorted = |v: &Value| {
        let mut ids: Vec<String> = serde_json::from_value(v.clone()).unwrap_or_default();
        ids.sort();
        ids
    };
    let held = |d: &Value| {
        sorted(&d["repo_selection"]["acme/portal"]) == ["R-1", "R-2"]
            && sorted(&d["repo_selection"]["acme/api"]) == ["R-4"]
    };
    wait_for_draft(&stack, "each repository's ticks", held);

    stack.reload();
    continue_the_saved_scan(&stack);
    // The repository in view was saved too: acme/api, with its swapped tick.
    open_the_group(&stack);
    wait_ticked(&stack, "R-4");
    show_rules_of(&stack, "acme/portal");
    wait_ticked(&stack, "R-1 R-2");
    // Showing both tables wrote the same ticks back, not the recommended ones.
    wait_for_draft(&stack, "the same ticks after the reload", held);
    stack.assert_no_model_calls();
}

/// While the saved decisions are still being read, the operator unticks R-1, ticks R-2 and starts
/// at once, with the keyboard: the inspection asked for is of R-2 alone. The ticks are still there
/// when the read ends.
#[test]
fn start_during_the_read_of_the_decisions_inspects_the_rules_ticked_on_screen() {
    const PLAN: &str = "/api/onboard/plan";
    const START: &str = "/api/onboard/audit/start";
    let stack = Stack::open_app(Seed::WithOneRepoRules);
    let screen = &stack.app_server().screen;
    let held = screen.decisions_gate.hold();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.open_screen_meanwhile(&INSPECTION);
    open_the_group_of(&stack, 2);
    // The recommended rule.
    wait_ticked(&stack, "R-1");
    tick(&stack, "R-1", "");
    tick(&stack, "R-2", "R-2");
    stack.press_inspect_with_the_keyboard();
    stack.wait_for_start_on();
    stack.press_start_with_the_keyboard();
    let since = Instant::now();
    while screen.rules_sent_to(START).is_empty() {
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "the start was never asked for:\n{}",
            stack.page_text()
        );
        std::thread::sleep(Duration::from_millis(60));
    }
    assert_eq!(screen.rules_sent_to(PLAN), [["R-2"]], "the pre-flight");
    assert_eq!(screen.rules_sent_to(START), [["R-2"]], "the inspection");
    let draft = || get_json(&format!("{}/api/onboard/draft", stack.server));
    assert!(
        draft()["repo_selection"]
            .as_object()
            .is_none_or(serde_json::Map::is_empty),
        "the draft waits for the read: {}",
        draft()
    );

    drop(held);
    wait_for_draft(&stack, "the tick of R-2 alone", |d| {
        d["repo_selection"]
            .as_object()
            .is_some_and(|m| m.values().eq([&json!(["R-2"])]))
    });
}

/// A pre-flight is for the rules it was made with. A rule unticked after it was started all the same:
/// the panel said nothing and the run cost money for it. Now the panel says that a choice changed,
/// and only a pre-flight with the ticks of now can be started.
#[test]
fn a_rule_unticked_after_the_preflight_is_never_started() {
    const PLAN: &str = "/api/onboard/plan";
    const START: &str = "/api/onboard/audit/start";
    let stack = Stack::open_app(Seed::WithOneRepoRules);
    let screen = &stack.app_server().screen;
    continue_the_saved_scan(&stack);
    open_the_group_of(&stack, 2);
    tick(&stack, "R-2", "R-1 R-2");
    stack.press_inspect();
    stack.wait_for_start_on();

    tick(&stack, "R-2", "R-1");
    stack.wait_text(
        "#preflight-changed",
        "The choices for this run changed. Work out the pre-flight again before you start.",
    );
    assert!(!stack.start_is_on());
    stack.click("#preflight-again", "Work out the pre-flight again");
    stack.wait_for_start_on();
    assert_eq!(
        screen.rules_sent_to(PLAN),
        [vec!["R-1", "R-2"], vec!["R-1"]]
    );
    assert!(screen.rules_sent_to(START).is_empty(), "nothing started");
    stack.assert_no_model_calls();
}
