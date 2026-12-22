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

const START_ON: &str = "!!document.querySelector('#run-inspection:not([disabled])')";
const START_HELD: &str = "!!document.querySelector('#run-inspection[disabled]')";

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, ready to inspect, with a 1.2 MB file in its clone and an exclusion
    /// pattern that matches no file.
    pub const WithHeldStart: Seed = Seed::variant("base").then(hold_the_start);
    /// The base project with a saved scan of `acme/portal` and `acme/api`: R-1 and R-3 are
    /// recommended, one for each, R-2 and R-4 are not.
    pub const WithTwoRepoRules: Seed = Seed::variant("base").then(save_two_repo_rules);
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
        "/api/onboard/draft",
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

/// Open the seeded project on its saved scan.
fn continue_the_saved_scan(stack: &Stack) {
    let before = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.wait_for_screen(&INSPECTION);
    stack.settle(before, INSPECTION.boot_reads);
}

#[test]
fn start_is_held_by_a_void_pattern_and_a_missing_source_until_each_is_settled() {
    let stack = Stack::open_app(Seed::WithHeldStart);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");

    // The pattern that matches nothing holds Start; the large file is listed beside it.
    stack.wait_text(".over-limit-row", VOID_PATTERN);
    stack.wait_text(".over-limit-row", "large.js");
    stack.wait_for("Start to be held by the pattern", START_HELD);

    // Removing the pattern releases Start with the large file still listed: it only warns.
    stack.click_in(".over-limit-row", VOID_PATTERN, "button");
    stack.wait_for("Start to be on again", START_ON);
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
    assert!(stack.js_bool(START_ON), "{}", stack.page_text());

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
    stack.wait_for("Start to be held by the missing source", START_HELD);

    // A clone of the repository is linked again: Start is on and the notice is gone.
    // (It holds the file excluded above, so that pattern still names something.)
    stack.link_repo("acme/portal", &[("large.js", "export const app = 1;\n")]);
    stack.reload();
    continue_the_saved_scan(&stack);
    stack.wait_for("Start to be on with the source back", START_ON);
    assert!(
        !stack.js_bool("T.has('.scan-block-hint', 'was deleted on')"),
        "{}",
        stack.page_text()
    );
    stack.assert_no_model_calls();
}

/// The ids of the rules ticked in the table on screen, sorted.
fn ticked(stack: &Stack) -> String {
    stack.js_string(
        "T.all('tr[data-chorale-row-selected=\"true\"]') \
           .map(r => (r.textContent.match(/R-[1-4]/) || ['?'])[0]).sort().join(' ')",
    )
}

/// Click the checkbox of the rule `id` and wait until the rules ticked are `now`.
fn tick(stack: &Stack, id: &str, now: &str) {
    stack.click_in(
        "tr[data-chorale-row-selected]",
        id,
        "input[type='checkbox']",
    );
    let start = Instant::now();
    while ticked(stack) != now {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "after a click on {id} the rules ticked are {:?}, not {now:?}",
            ticked(stack)
        );
        std::thread::sleep(Duration::from_millis(60));
    }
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
    stack.wait_for(
        "the closed rules group",
        "!T.has('tr[data-chorale-row-selected]', '') && T.has('[title=\"Expand all groups\"]', '')",
    );
    stack.click("[title='Expand all groups']", "");
    stack.wait_for(
        "the rules to be listed",
        "T.all('tr[data-chorale-row-selected]').length === 4",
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
    assert_eq!(ticked(&stack), "R-1");
    tick(&stack, "R-2", "R-1 R-2");
    show_rules_of(&stack, "acme/api");
    assert_eq!(ticked(&stack), "R-3");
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
    assert_eq!(ticked(&stack), "R-4");
    show_rules_of(&stack, "acme/portal");
    assert_eq!(ticked(&stack), "R-1 R-2");
    // Showing both tables wrote the same ticks back, not the recommended ones.
    wait_for_draft(&stack, "the same ticks after the reload", held);
    stack.assert_no_model_calls();
}
