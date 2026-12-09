//! #658: the four governed run kinds share ONE prepare step. Before #658 each run copied the same
//! setup (find the gateway binary, build the governed role, prepare the gated session, wire the
//! heartbeat). These tests read each run's own source and fail if a run does that setup itself
//! again instead of calling [`super::prepare`].

/// The run's code without its test module: the setup must be gone from the code that runs, a test
/// may still name the helpers.
fn run_code(source: &'static str) -> &'static str {
    match source.find("\n#[cfg(test)]\nmod tests") {
        Some(end) => &source[..end],
        None => source,
    }
}

/// Every governed run kind's source, by file name.
fn run_sources() -> [(&'static str, &'static str); 4] {
    [
        (
            "dev_implement_run.rs",
            run_code(include_str!("../dev_implement_run.rs")),
        ),
        (
            "pr_resolve_run.rs",
            run_code(include_str!("../pr_resolve_run.rs")),
        ),
        (
            "update_branch_run.rs",
            run_code(include_str!("../update_branch_run.rs")),
        ),
        (
            "investigation_run.rs",
            run_code(include_str!("../investigation_run.rs")),
        ),
    ]
}

#[test]
fn no_governed_run_copies_the_session_setup_any_more() {
    for (file, code) in run_sources() {
        for copied in [
            "locate_gateway_bin(",
            "prepare_session(",
            "governed_role(",
            "touch_activity(",
        ] {
            assert!(
                !code.contains(copied),
                "{file} still does its own setup: it calls `{copied}` instead of the shared \
                 prepare step in run_engine.rs"
            );
        }
    }
}

#[test]
fn every_governed_run_kind_calls_the_shared_prepare_step() {
    for (file, code) in run_sources() {
        assert!(
            code.contains("run_engine::prepare(&ctx"),
            "{file} does not call the shared prepare step with its run context"
        );
    }
}
