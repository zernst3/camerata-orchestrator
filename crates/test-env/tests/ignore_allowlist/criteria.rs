//! One group of cases per acceptance criterion of #361, on made-up source files in a temporary
//! folder.

use crate::fixture::{all, assert_passes, assert_refuses, Fixture, ONE_IGNORE};

// ---- Criterion 1: an ignored test with no row fails and names the test. ----

#[test]
fn an_ignored_test_with_no_row_is_refused_by_name_and_file() {
    let fx = Fixture::new("unlisted");
    fx.file("crates/a/src/lib.rs", ONE_IGNORE);
    let outcome = fx.check("# no rows\n");
    assert_refuses(
        &outcome,
        &[
            "crates/a/src/lib.rs",
            "totals_add_up",
            "line 5",
            "never ignored",
            "bug: returns the wrong total",
        ],
    );
    assert_eq!(outcome.ignored, 1);
}

#[test]
fn an_ignored_test_with_a_permitted_row_passes() {
    let fx = Fixture::new("listed");
    fx.file("crates/a/src/lib.rs", ONE_IGNORE);
    let outcome = fx.check("crates/a/src/lib.rs::totals_add_up  # perf: a timing harness\n");
    assert_passes(&outcome);
    assert_eq!((outcome.ignored, outcome.listed), (1, 1));
}

#[test]
fn an_ignore_with_no_fn_after_it_is_refused() {
    let fx = Fixture::new("nofn");
    fx.file(
        "crates/a/src/lib.rs",
        "#[test]\n#[ignore]\nconst X: u8 = 1;\n",
    );
    assert_refuses(
        &fx.check(""),
        &["crates/a/src/lib.rs", "line 2", "no fn follows"],
    );
}

// ---- Criterion 2: a row whose test is gone or no longer ignored fails. ----

#[test]
fn a_row_for_a_test_that_no_longer_exists_is_refused() {
    let fx = Fixture::new("gone");
    fx.file("crates/a/src/lib.rs", "#[test]\nfn still_here() {}\n");
    assert_refuses(
        &fx.check("crates/a/src/lib.rs::long_gone  # perf: a removed harness\n"),
        &[
            "allow.txt line 1",
            "long_gone",
            "crates/a/src/lib.rs",
            "remove the row",
        ],
    );
}

#[test]
fn a_row_for_a_test_that_is_no_longer_ignored_is_refused() {
    let fx = Fixture::new("unignored");
    fx.file("crates/a/src/lib.rs", "#[test]\nfn now_runs() {}\n");
    assert_refuses(
        &fx.check("crates/a/src/lib.rs::now_runs  # perf: was a harness\n"),
        &[
            "allow.txt line 1",
            "now_runs",
            "no longer",
            "remove the row",
        ],
    );
}

#[test]
fn a_row_listed_twice_is_refused() {
    let fx = Fixture::new("twice");
    fx.file("crates/a/src/lib.rs", ONE_IGNORE);
    let list = "crates/a/src/lib.rs::totals_add_up  # perf: one\n\
                crates/a/src/lib.rs::totals_add_up  # perf: two\n";
    assert_refuses(
        &fx.check(list),
        &["allow.txt line 2", "totals_add_up", "line 1"],
    );
}

// ---- Criterion 3: every row has a permitted reason; any other is refused. ----

#[test]
fn every_permitted_reason_passes() {
    for reason in [
        "perf",
        "live network",
        "keychain",
        "real tokens",
        "outside data",
        "baseline re-approval",
        "external tool",
    ] {
        let fx = Fixture::new("permitted");
        fx.file("crates/a/src/lib.rs", ONE_IGNORE);
        let outcome = fx.check(&format!(
            "crates/a/src/lib.rs::totals_add_up  # {reason}: a harness\n"
        ));
        assert!(outcome.refusals.is_empty(), "{reason}: {}", all(&outcome));
    }
}

#[test]
fn a_row_with_a_reason_that_is_not_permitted_is_refused() {
    let fx = Fixture::new("badreason");
    fx.file("crates/a/src/lib.rs", ONE_IGNORE);
    assert_refuses(
        &fx.check("crates/a/src/lib.rs::totals_add_up  # flaky: fails now and then\n"),
        &[
            "allow.txt line 1",
            "totals_add_up",
            "\"flaky\"",
            "not a permitted reason",
        ],
    );
    assert_refuses(
        &fx.check("crates/a/src/lib.rs::totals_add_up  # bug: known wrong answer\n"),
        &["\"bug\"", "not a permitted reason"],
    );
}

#[test]
fn a_row_with_no_reason_or_no_text_is_refused() {
    let fx = Fixture::new("noreason");
    fx.file("crates/a/src/lib.rs", ONE_IGNORE);
    assert_refuses(
        &fx.check("crates/a/src/lib.rs::totals_add_up\n"),
        &["allow.txt line 1", "totals_add_up", "no reason"],
    );
    assert_refuses(
        &fx.check("crates/a/src/lib.rs::totals_add_up  # perf:\n"),
        &["allow.txt line 1", "says nothing after"],
    );
}

#[test]
fn a_line_that_is_neither_a_row_nor_a_step_is_refused() {
    let fx = Fixture::new("malformed");
    fx.file("crates/a/src/lib.rs", ONE_IGNORE);
    let list = "crates/a/src/lib.rs::totals_add_up  # perf: a harness\njust some words\n";
    assert_refuses(&fx.check(list), &["allow.txt line 2", "just some words"]);
}

// ---- Criterion 4: a wall time row names a gate step, and the step exists and runs it. ----

const SLOW: &str = "#[test]\n#[ignore = \"slow\"]\nfn a_slow_correct_test() {}\n";
const SLOW_ROW: &str =
    "crates/a/tests/slow.rs::a_slow_correct_test  # wall time (gate step big-run): minutes\n";
const SLOW_STEP: &str = "gate step big-run: cargo test -p pkg-a --locked --test slow -- \
                         --ignored --exact a_slow_correct_test\n";

#[test]
fn a_wall_time_row_whose_gate_step_runs_it_passes() {
    let fx = Fixture::new("walltime");
    fx.file("crates/a/tests/slow.rs", SLOW);
    assert_passes(&fx.check(&format!("{SLOW_ROW}{SLOW_STEP}")));
}

#[test]
fn a_wall_time_row_with_no_gate_step_is_refused() {
    let fx = Fixture::new("nostep");
    fx.file("crates/a/tests/slow.rs", SLOW);
    assert_refuses(
        &fx.check("crates/a/tests/slow.rs::a_slow_correct_test  # wall time: minutes\n"),
        &[
            "allow.txt line 1",
            "a_slow_correct_test",
            "names no gate step",
        ],
    );
}

#[test]
fn a_wall_time_row_naming_an_undefined_gate_step_is_refused() {
    let fx = Fixture::new("undefined");
    fx.file("crates/a/tests/slow.rs", SLOW);
    assert_refuses(
        &fx.check(SLOW_ROW),
        &[
            "allow.txt line 1",
            "a_slow_correct_test",
            "big-run",
            "not defined",
        ],
    );
}

#[test]
fn a_gate_step_that_does_not_run_the_test_is_refused() {
    let fx = Fixture::new("wrongstep");
    fx.file("crates/a/tests/slow.rs", SLOW);
    for step in [
        // Another package: the filter would match nothing there and the step would pass.
        "gate step big-run: cargo test -p pkg-b --test slow -- --ignored --exact a_slow_correct_test\n",
        // Not --ignored: the ignored test is skipped.
        "gate step big-run: cargo test -p pkg-a --test slow -- --exact a_slow_correct_test\n",
        // Another test target.
        "gate step big-run: cargo test -p pkg-a --test fast -- --ignored --exact a_slow_correct_test\n",
        // Another test: a prefix of the name is not the name.
        "gate step big-run: cargo test -p pkg-a --test slow -- --ignored --exact a_slow_correct\n",
    ] {
        assert_refuses(
            &fx.check(&format!("{SLOW_ROW}{step}")),
            &["allow.txt line 1", "a_slow_correct_test", "big-run", "does not run it"],
        );
    }
}

#[test]
fn a_gate_step_for_a_library_test_needs_lib() {
    let fx = Fixture::new("libstep");
    fx.file(
        "crates/a/src/scale.rs",
        "#[test]\n#[ignore]\nfn thirty_thousand_rows() {}\n",
    );
    let row = "crates/a/src/scale.rs::thirty_thousand_rows  # wall time (gate step rows): slow\n";
    assert_passes(&fx.check(&format!(
        "{row}gate step rows: cargo test -p pkg-a --lib -- --ignored --exact scale::thirty_thousand_rows\n"
    )));
    assert_refuses(
        &fx.check(&format!(
            "{row}gate step rows: cargo test -p pkg-a -- --ignored --exact scale::thirty_thousand_rows\n"
        )),
        &["does not run it", "--lib"],
    );
}

#[test]
fn a_gate_step_that_runs_no_listed_test_is_refused() {
    let fx = Fixture::new("unusedstep");
    fx.file("crates/a/tests/slow.rs", SLOW);
    let list = format!(
        "{SLOW_ROW}{SLOW_STEP}gate step orphan: cargo test -p pkg-a -- --ignored --exact x\n"
    );
    assert_refuses(
        &fx.check(&list),
        &["allow.txt line 3", "orphan", "no wall time row"],
    );
}

// ---- Criterion 5: no vendor or client name in a reason. ----

#[test]
fn a_reason_naming_a_vendor_or_client_is_refused() {
    let fx = Fixture::new("names");
    fx.file("crates/a/src/lib.rs", ONE_IGNORE);
    for (reason, word) in [
        (
            "live network: calls the live OpenRouter endpoints API",
            "OpenRouter",
        ),
        ("real tokens: spends tokens at openai", "openai"),
        ("outside data: reads the Acme export", "Acme"),
        ("outside data: reads the IBM export", "IBM"),
    ] {
        assert_refuses(
            &fx.check(&format!("crates/a/src/lib.rs::totals_add_up  # {reason}\n")),
            &[
                "allow.txt line 1",
                "totals_add_up",
                &format!("\"{word}\""),
                "vendor or client",
            ],
        );
    }
}

#[test]
fn acronyms_numbers_and_variable_names_in_a_reason_pass() {
    let fx = Fixture::new("acronyms");
    fx.file("crates/a/src/lib.rs", ONE_IGNORE);
    assert_passes(&fx.check(
        "crates/a/src/lib.rs::totals_add_up  # outside data: a 200K-line PDF and the OS \
         API, named by CAMERATA_STORED_RUNS\n",
    ));
}

// ---- Round 1: a gate step must select its test, not only mention it. ----

const LIB_IN_MOD: &str =
    "#[cfg(test)]\nmod tests {\n    #[test]\n    #[ignore]\n    fn slow_lib() {}\n}\n";
const LIB_ROW: &str = "crates/a/src/scale.rs::slow_lib  # wall time (gate step s): slow\n";

#[test]
fn a_gate_step_must_name_the_full_test_path_with_exact() {
    let fx = Fixture::new("fullpath");
    fx.file("crates/a/src/scale.rs", LIB_IN_MOD);
    assert_passes(&fx.check(&format!(
        "{LIB_ROW}gate step s: cargo test -p pkg-a --lib -- --ignored --exact scale::tests::slow_lib\n"
    )));
    for step in [
        // The bare name matches nothing under --exact: cargo passes with 0 tests run.
        "gate step s: cargo test -p pkg-a --lib -- --ignored --exact slow_lib\n",
        // A wrong module path matches nothing either.
        "gate step s: cargo test -p pkg-a --lib -- --ignored --exact wrong::slow_lib\n",
        // Without --exact the filter is a substring and can run other tests too.
        "gate step s: cargo test -p pkg-a --lib -- --ignored scale::tests::slow_lib\n",
    ] {
        assert_refuses(
            &fx.check(&format!("{LIB_ROW}{step}")),
            &[
                "slow_lib",
                "does not run it",
                "--exact scale::tests::slow_lib",
            ],
        );
    }
}

#[test]
fn a_gate_step_with_a_shell_operator_is_refused() {
    let fx = Fixture::new("shellop");
    fx.file("crates/a/tests/slow.rs", SLOW);
    for tail in [" || true", " | tail", "; true", " > out.txt", " && echo ok"] {
        let step = format!(
            "gate step big-run: cargo test -p pkg-a --test slow -- --ignored --exact a_slow_correct_test{tail}\n"
        );
        assert_refuses(
            &fx.check(&format!("{SLOW_ROW}{step}")),
            &["allow.txt line 2", "big-run", "one cargo test command"],
        );
    }
}

#[test]
fn a_module_loaded_through_a_path_attribute_gets_its_declared_path() {
    let fx = Fixture::new("pathattr");
    fx.file(
        "crates/a/src/export.rs",
        "#[cfg(test)]\n#[path = \"export_scale_tests.rs\"]\nmod scale;\n",
    );
    fx.file(
        "crates/a/src/export_scale_tests.rs",
        "#[test]\n#[ignore]\nfn big() {}\n",
    );
    let row = "crates/a/src/export_scale_tests.rs::big  # wall time (gate step s): slow\n";
    assert_passes(&fx.check(&format!(
        "{row}gate step s: cargo test -p pkg-a --lib -- --ignored --exact export::scale::big\n"
    )));
}

#[test]
fn two_ignored_tests_with_one_name_in_one_file_are_refused() {
    let fx = Fixture::new("samename");
    fx.file(
        "crates/a/src/lib.rs",
        "mod a {\n    #[test]\n    #[ignore]\n    fn t() {}\n}\nmod b {\n    #[test]\n    #[ignore]\n    fn t() {}\n}\n",
    );
    assert_refuses(
        &fx.check("crates/a/src/lib.rs::t  # perf: a harness\n"),
        &["crates/a/src/lib.rs", "a::t", "b::t", "rename one"],
    );
}

// ---- Round 2. ----

#[test]
fn a_gate_step_that_lists_or_skips_instead_of_running_is_refused() {
    let fx = Fixture::new("norun");
    fx.file("crates/a/tests/slow.rs", SLOW);
    for step in [
        "gate step big-run: cargo test --no-run -p pkg-a --test slow -- --ignored --exact a_slow_correct_test\n",
        "gate step big-run: cargo test -p pkg-a --test slow -- --ignored --list --exact a_slow_correct_test\n",
        "gate step big-run: cargo test -p pkg-a --test slow -- --ignored --exact a_slow_correct_test --skip a_slow_correct_test\n",
    ] {
        assert_refuses(
            &fx.check(&format!("{SLOW_ROW}{step}")),
            &["allow.txt line 2", "big-run", "runs no test"],
        );
    }
}

#[test]
fn a_child_module_of_a_path_loaded_file_gets_its_real_path() {
    let fx = Fixture::new("pathchild");
    fx.file(
        "crates/a/src/x.rs",
        "#[cfg(test)]\n#[path = \"x/foo_tests.rs\"]\nmod tests;\n",
    );
    // A file loaded through #[path] looks for its child modules beside it, as mod.rs does
    // (checked with rustc).
    fx.file("crates/a/src/x/foo_tests.rs", "mod sub;\n");
    fx.file(
        "crates/a/src/x/sub.rs",
        "#[test]\n#[ignore]\nfn in_sub() {}\n",
    );
    let row = "crates/a/src/x/sub.rs::in_sub  # wall time (gate step s): slow\n";
    assert_passes(&fx.check(&format!(
        "{row}gate step s: cargo test -p pkg-a --lib -- --ignored --exact x::tests::sub::in_sub\n"
    )));
}
