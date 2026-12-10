//! The deterministic stages are boxed the same way on the command line, in the app's scan job
//! (#738) and in the app's synchronous inspection route, `onboard_audit` (#991).
//!
//! All three paths run the preview pass, the runtime audit, the dependency audit and its KEV / EPSS
//! enrichment after the AI audit, inside one long async function. A stage future awaited by value
//! makes that function's own future as large as the stage's, and in a debug build every poll frame
//! that holds the function's future by value keeps a slot of that size. Boxed, each stage costs
//! the function a pointer. When one path boxed a stage and the other did not, the two paths spent
//! their stack differently, so an input deep enough for one could overflow the other. This test
//! holds every call site of the four stages, on both paths, to `Box::pin(`. The stack itself is
//! pinned by the 2 MiB tests: `saved_report::the_reload_and_render_fit_the_default_thread_stack`
//! (command line) and `app_job_stack_tests` (the app's job and its synchronous route).

/// The four stages, by the name each path calls. The app (its job and its synchronous route)
/// bounds its dependency audit with a timeout (`run_dep_audit_bounded`); the command line calls
/// the unbounded one.
const CLI_STAGES: [&str; 4] = [
    "merge_scan_preview(",
    "run_runtime_audit(",
    "run_dep_audit_listed(",
    "enrich_dependency_findings(",
];
const APP_STAGES: [&str; 4] = [
    "merge_scan_preview(",
    "run_runtime_audit(",
    "run_dep_audit_bounded(",
    "enrich_dependency_findings(",
];

/// The text of the function `signature` opens in `lib`, up to the end of its body.
fn function<'a>(lib: &'a str, signature: &str) -> &'a str {
    let start = lib
        .find(signature)
        .unwrap_or_else(|| panic!("lib.rs defines `{signature}`"));
    let len = lib[start..]
        .find("\n}\n")
        .unwrap_or_else(|| panic!("the body of `{signature}` ends"));
    &lib[start..start + len]
}

/// The text of the app's scan job: `start_audit_job` up to the end of its body.
fn start_audit_job(lib: &str) -> &str {
    function(lib, "pub(crate) async fn start_audit_job(")
}

/// The text of the app's synchronous inspection route: the body `onboard_audit` runs inside the
/// inspection's stage efforts.
fn onboard_audit_in_run(lib: &str) -> &str {
    function(lib, "async fn onboard_audit_in_run(")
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

#[test]
fn the_app_synchronous_route_boxes_every_deterministic_stage() {
    assert_every_stage_boxed(
        "server/src/lib.rs (onboard_audit_in_run)",
        onboard_audit_in_run(include_str!("../src/lib.rs")),
        &APP_STAGES,
    );
}

/// The check reads a by-value call as unboxed and a boxed one as boxed, so a pass above is not
/// a check that sees nothing.
#[test]
fn the_check_tells_a_boxed_call_from_one_awaited_by_value() {
    let by_value = "    crate::vuln_intel::enrich_dependency_findings(&mut report, 0, &runs)\n";
    let boxed = "    Box::pin(crate::vuln_intel::enrich_dependency_findings(\n";
    let comment = "    // enrich_dependency_findings(, in a comment\n";
    let definition = "pub async fn enrich_dependency_findings(\n";
    assert_eq!(
        call_sites(by_value, "enrich_dependency_findings("),
        vec![(by_value.trim().to_string(), false)]
    );
    assert_eq!(
        call_sites(boxed, "enrich_dependency_findings("),
        vec![(boxed.trim().to_string(), true)]
    );
    assert!(call_sites(comment, "enrich_dependency_findings(").is_empty());
    assert!(call_sites(definition, "enrich_dependency_findings(").is_empty());
}
