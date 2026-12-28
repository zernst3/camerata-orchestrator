//! `camerata-test-env` — the one sanctioned way for a test to mutate process-global
//! environment variables.
//!
//! # The problem this closes
//!
//! `cargo test` runs the tests of one test binary on parallel threads of ONE process, and
//! the process environment is shared, mutable, global state. A test that calls
//! `std::env::set_var` / `remove_var` therefore races with:
//!
//! 1. any other test that mutates the same variable, and
//! 2. any other test whose code under test READS that variable (it can observe the first
//!    test's mutation mid-flight).
//!
//! Before this crate the workspace guarded that with a patchwork: several different
//! `serial_test` keys (`bff_env`, `corpus_env`, `camerata_live_build`, ...) that each
//! protected one variable but not each other's readers, bespoke `Mutex`es, and many tests
//! with no guard at all. A panicking test also skipped its trailing `remove_var`, leaking
//! state into whichever test ran next.
//!
//! # The mechanism (both halves are required)
//!
//! 1. [`EnvGuard`] sets (or removes) a variable and RESTORES the previous value on `Drop`,
//!    so an unwinding assertion failure cannot leak state.
//! 2. One shared `serial_test` key, `process_env`, serializes every test that mutates the
//!    environment AND every test whose code under test reads a mutated variable:
//!
//! ```ignore
//! #[test]
//! #[serial_test::serial(process_env)]
//! fn reads_the_api_key() {
//!     let _key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
//!     // ... exercise code that reads ANTHROPIC_API_KEY ...
//! }   // prior value restored here, even on panic
//! ```
//!
//! The key is global to a test binary (a process), which is exactly the scope of the race.
//! Never invent a second key for a variable: two keys do not exclude each other, so two
//! tests under different keys can still race on the same variable.
//!
//! # Enforcement
//!
//! * `clippy.toml` disallows `std::env::set_var` / `remove_var` workspace-wide, so a raw
//!   call fails `cargo clippy -D warnings`. This crate is the one place that allows them.
//! * `tests/env_discipline.rs` fails if a test uses [`EnvGuard`] without the
//!   `process_env` key, or if any `serial_test` key other than `process_env` exists.
//!
//! What no tool can check is the READER half: whether a test that merely exercises code
//! reading a mutated variable carries the key. That remains a review obligation; grep the
//! production code for `env::var("<NAME>")` and map callers to tests.
//!
//! # Variables nearly every test reads
//!
//! The key cannot protect `TMPDIR` or `PATH`: every test that makes a temporary folder reads the
//! first, every test that runs `git` by name reads the second, and most of them carry no key. A
//! test that moves the temporary folder, or takes programs off `PATH`, does it in a process of its
//! own, with [`own_process`] (and the key, as every [`EnvGuard`] user).
//!
//! The proxy variables are read by every HTTP client and by git, so the key cannot protect them
//! either. A test that lets nothing out of the machine sets them with [`net::no_way_out`], which
//! leaves this machine's own addresses alone.
//!
//! # A test that starts a run or a Camerata binary (#632, #1134)
//!
//! A run, a ledger, a cache file and a saved session live in the state folder, which on a default
//! install is the folder of the app the operator uses. A test never resolves it:
//!
//! * In process, point `CAMERATA_STATE_DIR` at a folder of your own with an [`EnvGuard`] (under the
//!   `process_env` key). Without it a cargo test binary is redirected to a shared temp folder, and
//!   an override inside a real state folder panics.
//! * For a binary a test starts, make the command with [`offline_command`] and set
//!   `CAMERATA_STATE_DIR` on that same command. A source scan fails a spawn without it, and the
//!   binary refuses a real folder and exits 86.
//! * `CAMERATA_DATA_DIR` follows the same rule: an override inside the real app data folder
//!   panics (in process) or exits 86 (a binary a test started), however the path is spelled
//!   (`..`, a relative path, a link or letter case on macOS).
//! * To test the guard itself, never use a real folder. Build a stand-in: a made-up `HOME` in a
//!   temp folder, with `TMPDIR` pointed at a sibling folder, so the home counts as outside the temp
//!   folder as a real home does. Do it in a process of its own ([`own_process`]). See `run_store/tests/real_state_guard.rs` in `camerata-server` and
//!   `crates/cli/tests/spawned_binary_refuses_a_real_state_override.rs`.

use std::ffi::{OsStr, OsString};

pub mod net;

/// The shared `serial_test` key every env-mutating or env-reading test must carry.
///
/// `#[serial_test::serial(...)]` needs a literal, so tests spell `process_env` out; this
/// constant exists so the discipline test and docs name the key in one place.
pub const SERIAL_KEY: &str = "process_env";

/// Sets or removes one environment variable for the lifetime of the guard, then restores
/// whatever was there before (including "unset").
///
/// Hold it in a binding that lives for as long as the override must (`let _env = ...`, never
/// `let _ = ...`, which would drop it immediately). Multiple guards on the same key nest
/// correctly: they restore in reverse order of creation.
///
/// Constructing a guard does NOT serialize anything by itself; the test must also carry
/// `#[serial_test::serial(process_env)]`.
#[must_use = "the variable is restored as soon as the guard is dropped; bind it with `let _env = ...`"]
pub struct EnvGuard {
    key: OsString,
    previous: Option<OsString>,
}

// The ONLY place in the workspace allowed to touch the raw process-env mutators; see
// `clippy.toml`. `unsafe_code` is forbidden workspace-wide and the crates are edition 2021,
// where these are safe fns.
#[allow(clippy::disallowed_methods)]
impl EnvGuard {
    /// Set `key` to `value`, remembering the prior value.
    pub fn set(key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        let key = key.as_ref().to_os_string();
        let previous = std::env::var_os(&key);
        std::env::set_var(&key, value);
        Self { key, previous }
    }

    /// Remove `key`, remembering the prior value.
    pub fn remove(key: impl AsRef<OsStr>) -> Self {
        let key = key.as_ref().to_os_string();
        let previous = std::env::var_os(&key);
        std::env::remove_var(&key);
        Self { key, previous }
    }
}

#[allow(clippy::disallowed_methods)]
impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => std::env::set_var(&self.key, value),
            None => std::env::remove_var(&self.key),
        }
    }
}

/// Marks the process [`own_process`] started, with the name of the one test it runs.
const OWN_PROCESS_ENV: &str = "CAMERATA_TEST_OWN_PROCESS";

/// Runs `test` again in a process of its own, for a test that changes what the other tests of its
/// program read all the time (`TMPDIR`, `PATH`). Pass the test itself and return on `true`:
///
/// ```ignore
/// #[test]
/// #[serial_test::serial(process_env)]
/// fn a_moved_temp_folder() {
///     if camerata_test_env::own_process(a_moved_temp_folder) {
///         return;
///     }
///     // ... only the process of its own gets here ...
/// }
/// ```
///
/// `true` in the test program, once the other process has run this one test and it passed; `false`
/// in that process. Panics, with the other process's output, when the test failed there or was not
/// found.
pub fn own_process<F: Fn()>(test: F) -> bool {
    let path = std::any::type_name_of_val(&test);
    // The test program names a test by its path without the crate.
    let name = path.split_once("::").map_or(path, |(_, name)| name);
    if std::env::var_os(OWN_PROCESS_ENV).is_some_and(|running| running == name) {
        return false;
    }
    let program = std::env::current_exe().expect("this test program's path");
    let out = std::process::Command::new(program)
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env(OWN_PROCESS_ENV, name)
        .output()
        .expect("this test program starts again");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("test result: ok. 1 passed"),
        "{name} did not pass in a process of its own\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    true
}

/// A grandchild planted under a command, to see that stopping the command stops it too (#867).
#[cfg(unix)]
pub mod planted;

/// Whether the `typst` binary is installed and runs.
fn typst_installed() -> bool {
    std::process::Command::new("typst")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// The decision behind [`typst_on_path`], with its two inputs passed in so it can be tested
/// without touching the process environment or the machine's `PATH`.
///
/// * `present`: typst runs.
/// * `ci`: the `CI` environment variable is set (GitHub Actions and most CI systems set it).
///
/// Present: the test runs (`true`). Missing under CI: PANIC, because a test that proves the
/// compiled PDF and silently returns when typst is absent turns a broken CI image into a green
/// build. Missing anywhere else: print a banner on stderr and return `false` so the caller
/// skips; the skip is visible, never quiet.
pub fn typst_gate(present: bool, ci: bool, test: &str) -> bool {
    if present {
        return true;
    }
    assert!(
        !ci,
        "{test}: typst is not on PATH, and this test cannot run without it. Install typst in \
         the CI image (scripts/ci-install-typst.sh); a silent skip would hide a broken PDF."
    );
    eprintln!("\n*** SKIPPED {test}: typst is not on PATH, so no PDF can be compiled here ***\n");
    false
}

/// THE shared probe every typst-dependent test asks before it compiles a PDF. `true`: typst
/// is installed, go ahead. `false`: not installed and not under CI, so the test should return
/// early (a visible banner was printed). Under CI (the `CI` variable is set) a missing typst
/// panics instead, naming the running test, so no test can quietly skip there.
pub fn typst_on_path() -> bool {
    let thread = std::thread::current();
    typst_on_path_for(thread.name().unwrap_or("a test that needs typst"))
}

/// [`typst_on_path`] with the test's name given explicitly, for a helper that already knows it.
pub fn typst_on_path_for(test: &str) -> bool {
    typst_gate(typst_installed(), std::env::var_os("CI").is_some(), test)
}

/// The decision behind [`require_typst`], with whether typst runs passed in so it can be tested
/// without touching the machine's `PATH`: a missing typst fails the test with a sentence naming
/// typst, under CI or not.
pub fn typst_required_gate(present: bool, test: &str) {
    assert!(
        present,
        "{test}: typst is not on PATH, and this test cannot run without it. It never skips: \
         install typst (scripts/ci-install-typst.sh installs the pinned version) and run it again."
    );
}

/// For a typst-dependent test that must never skip, on any machine (a release gate check such
/// as the compiled-PDF key check, #832): a missing typst FAILS the test, naming typst, rather
/// than returning early as [`typst_on_path`] lets a local run do.
pub fn require_typst(test: &str) {
    typst_required_gate(typst_installed(), test);
}

/// The same gate for `python3`, which the fake `claude` of the end-to-end tests is written in:
/// present, the test runs; missing under CI, PANIC (a quiet skip would hide a broken resume
/// path); missing elsewhere, a visible banner and `false`.
pub fn python3_gate(present: bool, ci: bool, test: &str) -> bool {
    if present {
        return true;
    }
    assert!(
        !ci,
        "{test}: python3 is not on PATH, and this test cannot run without it (its fake claude \
         is a python script). Install python3 in the CI image; a silent skip would hide a \
         broken resume."
    );
    eprintln!("\n*** SKIPPED {test}: python3 is not on PATH, so the fake claude cannot run ***\n");
    false
}

/// True when `python3 --version` runs.
pub fn python3_installed() -> bool {
    std::process::Command::new("python3")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// [`python3_gate`] over the real machine and the `CI` variable, for the test named `test`.
pub fn python3_on_path_for(test: &str) -> bool {
    python3_gate(python3_installed(), std::env::var_os("CI").is_some(), test)
}

/// The same gate for the real Semgrep of the pinned version, which shows what no fake can: which
/// files it reads and what it leaves out. Present, the test runs; missing under CI, PANIC; missing
/// elsewhere, `false` and a banner. The banner goes past the test runner's capture, which hides what
/// a passing test prints. `found` says what was looked for, and where.
pub fn semgrep_gate(present: bool, ci: bool, test: &str, found: &str) -> bool {
    if present {
        return true;
    }
    assert!(
        !ci,
        "{test}: no real Semgrep to run ({found}), and this test cannot run without it. Install \
         it in the CI image (scripts/ci-install-semgrep.sh); a silent skip would hide a report \
         that calls unread files clean."
    );
    use std::io::Write;
    let banner = format!(
        "\n*** SKIPPED {test}: no real Semgrep to run ({found}). What Semgrep reads and leaves out \
         is NOT tested here. scripts/ci-install-semgrep.sh installs it. ***\n\n"
    );
    let _ = std::io::stderr().lock().write_all(banner.as_bytes());
    false
}

/// The variable that makes a Camerata binary download nothing (`pinned_tools::OFFLINE_ENV` in
/// the server; a test holds the two names equal).
pub const OFFLINE_ENV: &str = "CAMERATA_OFFLINE";

/// The variable that keeps a Camerata binary away from the OS keychain
/// (`credentials::NO_KEYCHAIN_ENV` in `camerata-llm`; this crate depends on nothing of Camerata's).
pub const NO_KEYCHAIN_ENV: &str = "CAMERATA_NO_KEYCHAIN";

/// The variable that marks a Camerata binary as started by a test
/// (`camerata_api_types::state_dir::TEST_SPAWN_ENV`; a test holds the two names equal). With it
/// and no `CAMERATA_STATE_DIR`, the binary refuses this machine's real state folders and exits,
/// so the test fails instead of touching them (#632).
pub const TEST_SPAWN_ENV: &str = "CAMERATA_TEST_SPAWN";

/// A command for a Camerata binary that runs offline: a tool it is missing is a refusal, never a
/// download (#587). It also never reads the OS keychain, so a fresh build cannot block on a macOS
/// Keychain prompt. It is marked as started by a test ([`TEST_SPAWN_ENV`]), so a binary
/// given no `CAMERATA_STATE_DIR` refuses the real state folders under any runner (#632). The one
/// shared helper for a test that starts a Camerata binary and builds the command over several
/// statements; a single builder chain may instead set the switch itself.
pub fn offline_command(program: impl AsRef<OsStr>) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    cmd.env(OFFLINE_ENV, "1");
    cmd.env(NO_KEYCHAIN_ENV, "1");
    cmd.env(TEST_SPAWN_ENV, "1");
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- the typst gate: a missing typst fails under CI, skips visibly elsewhere ----

    #[test]
    fn typst_present_runs_the_test_under_ci_and_locally() {
        assert!(typst_gate(true, true, "t"));
        assert!(typst_gate(true, false, "t"));
    }

    #[test]
    fn typst_missing_locally_skips_and_says_so() {
        assert!(!typst_gate(false, false, "t"));
    }

    // ---- the python3 gate: the same rule, so the fake-claude tests never skip quietly in CI ----

    #[test]
    fn python3_present_runs_the_test_under_ci_and_locally() {
        assert!(python3_gate(true, true, "t"));
        assert!(python3_gate(true, false, "t"));
    }

    #[test]
    fn python3_missing_locally_skips_and_says_so() {
        assert!(!python3_gate(false, false, "t"));
    }

    #[test]
    #[should_panic(expected = "python3 is not on PATH")]
    fn python3_missing_under_ci_fails_the_test() {
        python3_gate(false, true, "t");
    }

    #[test]
    fn semgrep_runs_where_it_is_and_skips_only_outside_ci() {
        assert!(semgrep_gate(true, true, "t", ""));
        assert!(semgrep_gate(true, false, "t", ""));
        assert!(!semgrep_gate(false, false, "t", "a test of this gate"));
    }

    #[test]
    #[should_panic(expected = "the_test: no real Semgrep to run (none on PATH)")]
    fn semgrep_missing_under_ci_fails_the_test() {
        semgrep_gate(false, true, "the_test", "none on PATH");
    }

    #[test]
    #[should_panic(expected = "typst is not on PATH")]
    fn typst_missing_under_ci_fails_the_test_instead_of_skipping() {
        typst_gate(false, true, "the_test_that_needs_it");
    }

    #[test]
    fn typst_required_and_present_runs_the_test() {
        typst_required_gate(true, "t");
    }

    #[test]
    #[should_panic(expected = "the_release_gate_test: typst is not on PATH")]
    fn typst_required_and_missing_fails_the_test_even_outside_ci() {
        typst_required_gate(false, "the_release_gate_test");
    }

    // Each test uses a variable name private to it, so these tests cannot race with each
    // other or with anything else in this binary.

    #[test]
    fn set_overrides_then_restores_unset() {
        const K: &str = "CAMERATA_TEST_ENV_SELF_SET_UNSET";
        assert!(std::env::var_os(K).is_none());
        {
            let _env = EnvGuard::set(K, "v");
            assert_eq!(std::env::var(K).as_deref(), Ok("v"));
        }
        assert!(std::env::var_os(K).is_none(), "unset before => unset after");
    }

    #[test]
    fn set_restores_the_prior_value() {
        const K: &str = "CAMERATA_TEST_ENV_SELF_SET_PRIOR";
        let _outer = EnvGuard::set(K, "outer");
        {
            let _inner = EnvGuard::set(K, "inner");
            assert_eq!(std::env::var(K).as_deref(), Ok("inner"));
        }
        assert_eq!(std::env::var(K).as_deref(), Ok("outer"));
    }

    #[test]
    fn remove_unsets_then_restores_the_prior_value() {
        const K: &str = "CAMERATA_TEST_ENV_SELF_REMOVE";
        let _outer = EnvGuard::set(K, "kept");
        {
            let _gone = EnvGuard::remove(K);
            assert!(std::env::var_os(K).is_none());
        }
        assert_eq!(std::env::var(K).as_deref(), Ok("kept"));
    }

    #[test]
    fn remove_of_an_unset_var_leaves_it_unset() {
        const K: &str = "CAMERATA_TEST_ENV_SELF_REMOVE_UNSET";
        drop(EnvGuard::remove(K));
        assert!(std::env::var_os(K).is_none());
    }

    #[test]
    fn guards_nest_and_restore_in_reverse_order() {
        const K: &str = "CAMERATA_TEST_ENV_SELF_NEST";
        {
            let _a = EnvGuard::set(K, "a");
            let _b = EnvGuard::set(K, "b");
            let _c = EnvGuard::remove(K);
            assert!(std::env::var_os(K).is_none());
        }
        assert!(std::env::var_os(K).is_none());
    }

    #[test]
    fn a_panicking_test_still_restores_the_variable() {
        const K: &str = "CAMERATA_TEST_ENV_SELF_PANIC";
        let result = std::panic::catch_unwind(|| {
            let _env = EnvGuard::set(K, "leaked?");
            panic!("simulated assertion failure");
        });
        assert!(result.is_err());
        assert!(
            std::env::var_os(K).is_none(),
            "the unwinding guard must restore the variable"
        );
    }

    // ---- a process of its own: what it changes stays there, and its failure is a failure ----

    #[test]
    fn a_change_made_in_a_process_of_its_own_stays_there() {
        const K: &str = "CAMERATA_TEST_ENV_SELF_OWN_PROCESS";
        let elsewhere = std::env::temp_dir().join(format!("own-process-{}", std::process::id()));
        if own_process(a_change_made_in_a_process_of_its_own_stays_there) {
            assert!(std::env::var_os(K).is_none());
            assert_ne!(std::env::temp_dir(), elsewhere);
            return;
        }
        let _key = EnvGuard::set(K, "changed");
        let _temp = EnvGuard::set("TMPDIR", &elsewhere);
        assert_eq!(std::env::var(K).as_deref(), Ok("changed"));
    }

    #[test]
    fn a_failure_in_the_process_of_its_own_fails_the_test() {
        let caught = std::panic::catch_unwind(|| {
            if !own_process(a_failure_in_the_process_of_its_own_fails_the_test) {
                std::process::exit(3);
            }
        })
        .expect_err("the other process failed, so this one must");
        let text = caught.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(
            text.contains("did not pass in a process of its own"),
            "{text}"
        );
    }

    #[test]
    #[should_panic(expected = "0 passed")]
    fn a_name_the_test_program_does_not_know_fails_the_test() {
        fn not_a_test() {}
        own_process(not_a_test);
    }

    // ---- the spawn helper: offline, no keychain and marked as started by a test (#632) ----

    #[test]
    fn the_spawn_helper_marks_the_command_as_started_by_a_test() {
        let cmd = offline_command("camerata");
        let envs: Vec<(String, Option<String>)> = cmd
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|v| v.to_string_lossy().into_owned()),
                )
            })
            .collect();
        for name in [OFFLINE_ENV, NO_KEYCHAIN_ENV, TEST_SPAWN_ENV] {
            assert!(
                envs.contains(&(name.to_string(), Some("1".to_string()))),
                "{name} is set on the command: {envs:?}"
            );
        }
    }
}
