//! The deterministic stages are boxed the same way on the command line and in the app's scan job
//! (#738), and both run them before the first model call.
//!
//! Both paths run the preview pass, the runtime audit, the dependency audit and the lookup of
//! known exploited vulnerabilities through one phase (`tool_phase::run_tools`), inside one long
//! async function. A stage future awaited by value makes that function's own future as large as the
//! stage's, and in a debug build every poll frame that holds the function's future by value keeps a
//! slot of that size. Boxed, each stage costs the function a pointer. When one path boxed a stage
//! and the other did not, the two paths spent their stack differently, so an input deep enough for
//! one could overflow the other. This test holds every call site, in the phase and on both paths, to
//! `Box::pin(`. The stack itself is pinned by the two 2 MiB tests:
//! `saved_report::the_reload_and_render_fit_the_default_thread_stack` (command line) and
//! `app_job_stack_tests` (app).

/// The stages inside the phase, by the name it calls.
const PHASE_STAGES: [&str; 5] = [
    "collect_scan_preview(",
    "collect_runtime_audit(",
    "run_dep_audit_bounded(",
    "run_dep_audit_listed(",
    "fetch_dependency_feeds(",
];
/// What each path calls. The app gives the tools up when the person stops the inspection; on the
/// command line the whole run is dropped then.
const CLI_STAGES: [&str; 1] = ["tool_phase::run_tools("];
const APP_STAGES: [&str; 1] = ["run_tools_until_stopped("];
/// The AI review, which is every path's first model call.
const REVIEW: &str = "audit_repos_with_llm_controlled(";

/// The text of the app's scan job: `start_audit_job` up to the end of its body.
fn start_audit_job(lib: &str) -> &str {
    let start = lib
        .find("pub(crate) async fn start_audit_job(")
        .expect("lib.rs defines start_audit_job");
    let len = lib[start..]
        .find("\n}\n")
        .expect("start_audit_job's body ends");
    &lib[start..start + len]
}

/// Every call of `stage` in `source` outside comments, each with whether it is the argument of
/// a `Box::pin(` (its path, such as `crate::vuln_intel::`, between the two).
fn call_sites(source: &str, stage: &str) -> Vec<(String, bool)> {
    let mut sites = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        let mut from = 0;
        while let Some(i) = line[from..].find(stage) {
            let at = from + i;
            from = at + stage.len();
            let before =
                line[..at].trim_end_matches(|c: char| c.is_alphanumeric() || c == '_' || c == ':');
            // `fn stage(` is a definition, `.stage(` a method of something else: neither is a call
            // of the stage.
            if before.ends_with("fn ") || before.ends_with('.') {
                continue;
            }
            sites.push((trimmed.to_string(), before.ends_with("Box::pin(")));
        }
    }
    sites
}

fn assert_every_stage_boxed(path: &str, source: &str, stages: &[&str]) {
    let mut unboxed = Vec::new();
    for stage in stages {
        let sites = call_sites(source, stage);
        assert_eq!(
            sites.len(),
            1,
            "{path}: expected one call of `{stage}`, found {}: {sites:?}",
            sites.len()
        );
        unboxed.extend(
            sites
                .into_iter()
                .filter(|(_, boxed)| !boxed)
                .map(|(line, _)| line),
        );
    }
    assert!(
        unboxed.is_empty(),
        "{path}: every deterministic stage is awaited through `Box::pin(`, as on the other path; \
         these are awaited by value: {unboxed:#?}"
    );
}

/// The tools stand before the review, their results join after it, and no path starts a stage of
/// its own beside the phase.
fn assert_tools_come_first(path: &str, source: &str, tools: &str, join: &str) {
    let at = |what: &str| {
        let calls: Vec<usize> = source.match_indices(what).map(|(at, _)| at).collect();
        assert_eq!(calls.len(), 1, "{path}: expected one `{what}`");
        calls[0]
    };
    assert!(at(tools) < at(REVIEW), "{path}: the tools run first");
    assert!(at(REVIEW) < at(join), "{path}: they join afterwards");
    for stage in PHASE_STAGES {
        let own = call_sites(source, stage);
        assert!(own.is_empty(), "{path}: only the phase runs `{stage}`");
    }
}

#[test]
fn both_paths_run_the_tools_before_the_ai_review_and_join_them_after_it() {
    let lib = include_str!("../src/lib.rs");
    assert_tools_come_first(
        "server/src/lib.rs (start_audit_job)",
        start_audit_job(lib),
        APP_STAGES[0],
        "phase.join(",
    );
    // The command line's run, without the comments that name the review.
    let cli: String = include_str!("../../cli/src/inspect_cmd.rs")
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_tools_come_first(
        "cli/src/inspect_cmd.rs",
        &cli,
        "tool_phase::run_tools(",
        "tools_found.join(",
    );
}

#[test]
fn the_phase_boxes_every_stage() {
    assert_every_stage_boxed(
        "server/src/tool_phase.rs",
        include_str!("../src/tool_phase.rs"),
        &PHASE_STAGES,
    );
}

#[test]
fn the_command_line_boxes_every_deterministic_stage() {
    assert_every_stage_boxed(
        "cli/src/inspect_cmd.rs",
        include_str!("../../cli/src/inspect_cmd.rs"),
        &CLI_STAGES,
    );
}

#[test]
fn the_app_scan_job_boxes_every_deterministic_stage() {
    assert_every_stage_boxed(
        "server/src/lib.rs (start_audit_job)",
        start_audit_job(include_str!("../src/lib.rs")),
        &APP_STAGES,
    );
}

/// The check reads a by-value call as unboxed and a boxed one as boxed, so a pass above is not
/// a check that sees nothing.
#[test]
fn the_check_tells_a_boxed_call_from_one_awaited_by_value() {
    let by_value = "    crate::vuln_intel::fetch_dependency_feeds(&rows, &runs)\n";
    let boxed = "    Box::pin(crate::vuln_intel::fetch_dependency_feeds(\n";
    let comment = "    // fetch_dependency_feeds(, in a comment\n";
    let definition = "pub async fn fetch_dependency_feeds(\n";
    assert_eq!(
        call_sites(by_value, "fetch_dependency_feeds("),
        vec![(by_value.trim().to_string(), false)]
    );
    assert_eq!(
        call_sites(boxed, "fetch_dependency_feeds("),
        vec![(boxed.trim().to_string(), true)]
    );
    assert!(call_sites(comment, "fetch_dependency_feeds(").is_empty());
    assert!(call_sites(definition, "fetch_dependency_feeds(").is_empty());
}
