#![allow(clippy::unwrap_used)]
//! A test never moves, reads or writes the real per-user state folders of the machine it runs
//! on (issue 342). A spawned binary (`target/debug/camerata`, not `target/debug/deps/...`) is not
//! a cargo test binary, so the test-binary guard in `state_dir` does not see it. Two guards:
//! 1. Mechanical, and the only one under plain `cargo test`: every spawn of a built binary in a
//!    workspace test (`Command::new`, the shared helper `camerata_test_env::offline_command` or
//!    `assert_cmd`'s `cargo_bin`) sets `CAMERATA_STATE_DIR` (a temp folder) on that same command.
//!    The scan checks each spawn site on its own, not each file.
//! 2. Behavioral, under nextest: a binary started by the test harness inherits `NEXTEST_RUN_ID`
//!    and, with no override, never runs the move when either default folder is outside the temp
//!    folder. Cargo sets `CARGO_TARGET_TMPDIR` only while it compiles an integration test, not in
//!    the environment of the test process, so plain `cargo test` gives a spawned binary no
//!    variable to see.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STATE: &str = "CAMERATA_STATE_DIR";

/// A line that spawns something other than a Camerata binary says so with this comment. It is
/// ignored on a spawn whose program is a built binary (see [`refers_to_a_built_binary`]).
const NOT_OURS: &str = "not a Camerata binary";

/// A spawn of a Camerata binary that leaves the state folder unset ON PURPOSE says so with this
/// comment, and is accepted only with an `env_remove` of the state variable on the same command.
const UNSET_ON_PURPOSE: &str = "deliberately unsets the state folder";

/// #985: the app data folder variable, held to every spawn as the state folder variable is.
const DATA: &str = "CAMERATA_DATA_DIR";

/// The data folder's counterpart of [`UNSET_ON_PURPOSE`].
const DATA_UNSET_ON_PURPOSE: &str = "deliberately unsets the data folder";

/// A folder variable the scan requires on every spawn of a built binary: its name, the name of
/// the Rust constant that holds it, and the comment that marks a spawn leaving it unset on
/// purpose.
struct Folder {
    var: &'static str,
    constant: &'static str,
    unset_marker: &'static str,
}

const STATE_FOLDER: Folder = Folder {
    var: STATE,
    constant: "STATE_DIR_ENV",
    unset_marker: UNSET_ON_PURPOSE,
};

const DATA_FOLDER: Folder = Folder {
    var: DATA,
    constant: "DATA_DIR_ENV",
    unset_marker: DATA_UNSET_ON_PURPOSE,
};

/// `assert_cmd`'s spawn of a built binary, split so this file's own source does not hold it.
const CARGO_BIN: &str = concat!("Command::", "cargo_bin(");

/// The shared helper `camerata_test_env::offline_command`, which makes a `Command::new` of its
/// program: a spawn site like `Command::new` itself (#719). Split as [`CARGO_BIN`] is.
const OFFLINE_HELPER: &str = concat!("offline_", "command(");

/// An import of the helper under another name would hide its calls from the scan, so the import
/// itself is reported (#719). Split as [`CARGO_BIN`] is.
const OFFLINE_ALIAS: &str = concat!("offline_", "command as");

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every `tests/*.rs` under `crates/`.
fn workspace_test_sources() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in fs::read_dir(&crates).unwrap() {
        let tests = entry.unwrap().path().join("tests");
        if tests.is_dir() {
            rust_files(&tests, &mut files);
        }
    }
    files.sort();
    files
}

/// True when `text` refers to a built binary of the workspace: by cargo's variable for its path,
/// by `assert_cmd`'s `cargo_bin`, or by a helper that builds a path into the target folder.
fn refers_to_a_built_binary(text: &str) -> bool {
    ["CARGO_BIN_EXE_", CARGO_BIN, "target_debug("]
        .iter()
        .any(|needle| text.contains(needle))
}

/// True when `line` starts a function (the end of the code a spawn site above it can reach).
fn starts_a_function(line: &str) -> bool {
    let mut rest = line.trim_start();
    for prefix in ["pub(crate) ", "pub(super) ", "pub ", "async ", "unsafe "] {
        rest = rest.strip_prefix(prefix).unwrap_or(rest);
    }
    rest.starts_with("fn ")
}

/// [`unguarded_spawns_of`] for the state folder.
fn unguarded_spawns(text: &str) -> Vec<usize> {
    unguarded_spawns_of(text, &STATE_FOLDER)
}

/// The 1 based line numbers of the spawns in `text` that may start a built binary without
/// `folder`'s variable (`CAMERATA_STATE_DIR` or `CAMERATA_DATA_DIR`) on the same command. A spawn site is a `Command::new(...)` or an
/// [`OFFLINE_HELPER`] call (its program may sit on the next line) whose program is not a string literal and whose line (or the line
/// above) does not carry [`NOT_OURS`], or a [`CARGO_BIN`] call. Its command reaches from its line
/// to the next spawn site or the next function, and the variable must be set in that span (by
/// name or by its constant, `STATE_DIR_ENV` or `DATA_DIR_ENV`).
fn unguarded_spawns_of(text: &str, folder: &Folder) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let code = |line: &str| !line.trim_start().starts_with("//");
    let spawn = |i: usize| -> bool {
        let line = lines[i];
        if !code(line) {
            return false;
        }
        if line.contains(CARGO_BIN) {
            return true;
        }
        // `Command::new(` or the shared offline helper, which wraps it (#719); never the
        // helper's own definition.
        let Some((at, opener)) = ["Command::new(", OFFLINE_HELPER]
            .iter()
            .filter_map(|opener| line.find(opener).map(|at| (at, *opener)))
            .filter(|(at, _)| !line[..*at].trim_end().ends_with("fn"))
            .min()
        else {
            return false;
        };
        // A line break after the opening parenthesis puts the program on the next line.
        let mut program = line[at + opener.len()..].trim_start();
        if program.is_empty() {
            program = lines.get(i + 1).map_or("", |next| next.trim_start());
        }
        let literal = program.starts_with('"') || program.starts_with("\\\"");
        let near = |marker: &str| line.contains(marker) || (i > 0 && lines[i - 1].contains(marker));
        // The not-ours marker never hides a built binary; the deliberate-unset marker is checked
        // against the span below.
        let marked = near(NOT_OURS) && !refers_to_a_built_binary(line);
        !literal && !marked
    };
    let sites: Vec<usize> = (0..lines.len()).filter(|&i| spawn(i)).collect();
    // The helper imported under another name: its calls would not read as spawns.
    let mut out: Vec<usize> = (0..lines.len())
        .filter(|&i| code(lines[i]) && lines[i].contains(OFFLINE_ALIAS))
        .map(|i| i + 1)
        .collect();
    for &site in &sites {
        let end = (site + 1..lines.len())
            .find(|&j| sites.contains(&j) || starts_a_function(lines[j]))
            .unwrap_or(lines.len());
        // The span's code with the spaces taken out, so `.env(` and its name may sit on
        // different lines. Only `.env(` sets the variable; `.env_remove(` counts only together
        // with [`UNSET_ON_PURPOSE`].
        let flat: String = lines[site..end]
            .iter()
            .filter(|l| code(l))
            .flat_map(|l| l.chars().filter(|c| !c.is_whitespace()))
            .collect();
        let span = flat.match_indices(".env(").any(|(at, m)| {
            let arg = flat[at + m.len()..].split(',').next().unwrap_or("");
            arg.contains(folder.var) || arg.contains(folder.constant)
        });
        let removed = flat.match_indices(".env_remove(").any(|(at, m)| {
            let arg = flat[at + m.len()..].split(')').next().unwrap_or("");
            arg.contains(folder.var)
        });
        let deliberate = (lines[site].contains(folder.unset_marker)
            || (site > 0 && lines[site - 1].contains(folder.unset_marker)))
            && removed;
        if !span && !deliberate {
            out.push(site + 1);
        }
    }
    out.sort_unstable();
    out
}

#[test]
fn every_spawn_of_a_built_binary_sets_a_state_folder() {
    let mut spawning = 0;
    let mut offenders = Vec::new();
    for path in workspace_test_sources() {
        let text = fs::read_to_string(&path).unwrap();
        if !refers_to_a_built_binary(&text) {
            continue;
        }
        spawning += 1;
        for line in unguarded_spawns(&text) {
            offenders.push(format!("{}:{line}", path.display()));
        }
    }
    assert!(
        spawning >= 3,
        "the scan saw {spawning} spawning test file(s)"
    );
    assert!(
        offenders.is_empty(),
        "these spawns may start a built binary without `{STATE}` on the same command, so it \
         would resolve (and move) the real state folders of the machine running the tests. Set \
         it, mark a spawn of another program with `// {NOT_OURS}`, or one that unsets it on purpose \
         with `// {UNSET_ON_PURPOSE}` and an `env_remove`:\n{}",
        offenders.join("\n")
    );
}

/// #985: the same scan for the app data folder. A built binary a test started with no
/// `CAMERATA_DATA_DIR` refuses the real app data folder at run time; this catches the spawn in
/// the source first, under any runner, as the state folder scan does.
#[test]
fn every_spawn_of_a_built_binary_sets_a_data_folder() {
    let mut spawning = 0;
    let mut offenders = Vec::new();
    for path in workspace_test_sources() {
        let text = fs::read_to_string(&path).unwrap();
        if !refers_to_a_built_binary(&text) {
            continue;
        }
        spawning += 1;
        for line in unguarded_spawns_of(&text, &DATA_FOLDER) {
            offenders.push(format!("{}:{line}", path.display()));
        }
    }
    assert!(
        spawning >= 3,
        "the scan saw {spawning} spawning test file(s)"
    );
    assert!(
        offenders.is_empty(),
        "these spawns may start a built binary without `{DATA}` on the same command, so it \
         would read or write the real app data folder of the machine running the tests. Set \
         it, mark a spawn of another program with `// {NOT_OURS}`, or one that unsets it on \
         purpose with `// {DATA_UNSET_ON_PURPOSE}` and an `env_remove`:\n{}",
        offenders.join("\n")
    );
}

/// The data folder scan reads its own variable, constant and marker: the state folder's do not
/// satisfy it, and its own do.
#[test]
fn the_data_folder_scan_reads_its_own_variable_and_marker() {
    let new = "Command::new";
    let env = format!("env!(\"CARGO_BIN_EXE_{}\")", "camerata");
    let state_only = format!(
        "fn one() {{\n    let a = {new}({env})\n        .env(\"{STATE}\", dir)\n        \
         .output();\n}}\n"
    );
    assert_eq!(unguarded_spawns_of(&state_only, &DATA_FOLDER), vec![2]);
    assert_eq!(unguarded_spawns(&state_only), Vec::<usize>::new());
    let data = format!(
        "fn two() {{\n    let a = {new}({env})\n        .env(\"{DATA}\", dir)\n        \
         .output();\n}}\n"
    );
    assert_eq!(
        unguarded_spawns_of(&data, &DATA_FOLDER),
        Vec::<usize>::new()
    );
    let by_constant = format!(
        "fn three() {{\n    let a = {new}({env})\n        .env(app_dirs::DATA_DIR_ENV, dir)\n        \
         .output();\n}}\n"
    );
    assert_eq!(
        unguarded_spawns_of(&by_constant, &DATA_FOLDER),
        Vec::<usize>::new()
    );
    // The state folder's marker does not excuse a missing data folder; the data folder's does,
    // only with the removal.
    let wrong_marker = format!(
        "fn four() {{\n    // {UNSET_ON_PURPOSE}\n    let a = {new}({env})\n        \
         .env_remove(\"{DATA}\")\n        .output();\n}}\n"
    );
    assert_eq!(unguarded_spawns_of(&wrong_marker, &DATA_FOLDER), vec![3]);
    let marked = format!(
        "fn five() {{\n    // {DATA_UNSET_ON_PURPOSE}\n    let a = {new}({env})\n        \
         .env_remove(\"{DATA}\")\n        .output();\n}}\n"
    );
    assert_eq!(
        unguarded_spawns_of(&marked, &DATA_FOLDER),
        Vec::<usize>::new()
    );
    let marked_bare = format!(
        "fn six() {{\n    // {DATA_UNSET_ON_PURPOSE}\n    let a = {new}({env}).output();\n}}\n"
    );
    assert_eq!(unguarded_spawns_of(&marked_bare, &DATA_FOLDER), vec![3]);
}

/// The scan is per spawn site: a second spawn in a file (and a function) that already sets the
/// variable once is caught, as is `cargo_bin`. The samples are built at run time so this file's
/// own source holds no spawn the scan would read.
#[test]
fn the_scan_catches_a_second_spawn_in_a_file_that_already_has_one() {
    let new = "Command::new";
    let env = format!("env!(\"CARGO_BIN_EXE_{}\")", "camerata");
    let guarded = format!(
        "fn one() {{\n    let a = {new}({env})\n        .env(\"{STATE}\", dir)\n        \
         .output();\n"
    );
    let second = format!("    let b = {new}({env})\n        .output();\n}}\n");
    assert_eq!(unguarded_spawns(&guarded), Vec::<usize>::new());
    assert_eq!(unguarded_spawns(&format!("{guarded}{second}")), vec![5]);
    // A spawn through a variable or a helper counts too.
    let by_name = format!("fn two() {{\n    let c = {new}(bin).output();\n}}\n");
    assert_eq!(unguarded_spawns(&by_name), vec![2]);
    let cargo_bin = format!(
        "fn three() {{\n    let d = Command::{}(\"x\");\n}}\n",
        "cargo_bin"
    );
    assert_eq!(unguarded_spawns(&cargo_bin), vec![2]);
    // A literal program, or one marked as another program, is not a built binary.
    let other =
        format!("fn four() {{\n    {new}(\"git\");\n    // {NOT_OURS}\n    {new}(chrome);\n}}\n");
    assert_eq!(unguarded_spawns(&other), Vec::<usize>::new());
}

/// Cargo's compile time variable is not in a test process's environment, so a binary a plain
/// `cargo test` spawns inherits no harness variable: the scan above is what guards it there.
#[test]
fn cargo_sets_its_temp_folder_variable_only_at_compile_time() {
    let at_run_time = std::env::var_os("CARGO_TARGET_TMPDIR");
    // Only a runner that passes its harness variables on (nextest) can have it at run time.
    assert!(
        at_run_time.is_none() || std::env::var_os("NEXTEST_RUN_ID").is_some(),
        "CARGO_TARGET_TMPDIR is set at run time without a runner that passes it on: \
         {at_run_time:?}"
    );
}

/// Removing the variable is not setting it: a spawn whose only mention is `env_remove` is caught.
#[test]
fn the_scan_does_not_accept_env_remove_as_setting_the_state_folder() {
    let new = "Command::new";
    let env = format!("env!(\"CARGO_BIN_EXE_{}\")", "camerata");
    let removed = format!(
        "fn one() {{\n    let a = {new}({env})\n        .env_remove(\"{STATE}\")\n        \
         .output();\n}}\n"
    );
    assert_eq!(unguarded_spawns(&removed), vec![2]);
}

/// Round 5: the "not a Camerata binary" marker is only for a program that is not one. On a spawn
/// of a built binary it is ignored, so it cannot hide a real spawn. The deliberate-unset marker is
/// accepted only together with an `env_remove` of the state variable on that same command.
#[test]
fn the_markers_cannot_hide_a_real_spawn_of_a_built_binary() {
    let new = "Command::new";
    let env = format!("env!(\"CARGO_BIN_EXE_{}\")", "camerata");
    let unset = UNSET_ON_PURPOSE;
    // The old marker on a built binary: refused (line 3 is the spawn).
    let old = format!("fn one() {{\n    // {NOT_OURS}\n    let a = {new}({env}).output();\n}}\n");
    assert_eq!(unguarded_spawns(&old), vec![3]);
    let same_line = format!("fn one() {{\n    let a = {new}({env}).output(); // {NOT_OURS}\n}}\n");
    assert_eq!(unguarded_spawns(&same_line), vec![2]);
    // The new marker without the removal: refused.
    let bare = format!("fn two() {{\n    // {unset}\n    let a = {new}({env}).output();\n}}\n");
    assert_eq!(unguarded_spawns(&bare), vec![3]);
    // The new marker with the removal on the same command: accepted.
    let ok = format!(
        "fn three() {{\n    // {unset}\n    let a = {new}({env})\n        \
         .env_remove(\"{STATE}\")\n        .output();\n}}\n"
    );
    assert_eq!(unguarded_spawns(&ok), Vec::<usize>::new());
    // The removal of another variable does not count.
    let other = format!(
        "fn four() {{\n    // {unset}\n    let a = {new}({env})\n        \
         .env_remove(\"HOME\")\n        .output();\n}}\n"
    );
    assert_eq!(unguarded_spawns(&other), vec![3]);
    // A program that is not a built binary still takes the old marker.
    let chrome = format!("fn five() {{\n    // {NOT_OURS}\n    {new}(chrome);\n}}\n");
    assert_eq!(unguarded_spawns(&chrome), Vec::<usize>::new());
}

/// #719: a spawn through the shared offline helper (`camerata_test_env::offline_command`) is a
/// spawn like any other. Of a built binary with no state folder it is reported; one that sets
/// the folder on the same command, or unsets it on purpose with the comment and an `env_remove`,
/// is not. The samples are built at run time so this file's own source holds no spawn the scan
/// would read.
#[test]
fn the_scan_sees_a_spawn_through_the_offline_helper() {
    let helper = concat!("camerata_test_env::offline_", "command");
    let env = format!("env!(\"CARGO_BIN_EXE_{}\")", "camerata");
    // No state folder: reported (line 2 is the spawn).
    let bare = format!(
        "fn one() {{\n    let mut cmd = {helper}({env});\n    cmd.arg(\"x\");\n    \
         cmd.output();\n}}\n"
    );
    assert_eq!(unguarded_spawns(&bare), vec![2]);
    // The folder set on the same command, a statement later: not reported.
    let set = format!(
        "fn two() {{\n    let mut cmd = {helper}({env});\n    cmd.arg(\"x\")\n        \
         .env(\"{STATE}\", dir);\n    cmd.output();\n}}\n"
    );
    assert_eq!(unguarded_spawns(&set), Vec::<usize>::new());
    // Unset on purpose, with the comment and the removal: not reported.
    let unset = format!(
        "fn three() {{\n    // {UNSET_ON_PURPOSE}\n    let mut cmd = {helper}({env});\n    \
         cmd.env_remove(\"{STATE}\");\n}}\n"
    );
    assert_eq!(unguarded_spawns(&unset), Vec::<usize>::new());
    // A second spawn through the helper after a guarded one is its own site.
    let second = format!("{set}fn four() {{\n    let c = {helper}(bin).output();\n}}\n");
    assert_eq!(unguarded_spawns(&second), vec![8]);
    // The not-ours marker does not hide a built binary behind the helper either.
    let marked = format!("fn five() {{\n    // {NOT_OURS}\n    let c = {helper}({env});\n}}\n");
    assert_eq!(unguarded_spawns(&marked), vec![3]);
    // A line break after the opening parenthesis: the built binary on the next line is reported,
    // a literal program there is not, and a guarded one is not.
    let broken = format!("fn six() {{\n    let c = {helper}(\n        {env},\n    );\n}}\n");
    assert_eq!(unguarded_spawns(&broken), vec![2]);
    let broken_literal =
        format!("fn seven() {{\n    let c = {helper}(\n        \"git\",\n    );\n}}\n");
    assert_eq!(unguarded_spawns(&broken_literal), Vec::<usize>::new());
    let broken_set = format!(
        "fn eight() {{\n    let c = {helper}(\n        {env},\n    )\n    .env(\"{STATE}\", dir);\n}}\n"
    );
    assert_eq!(unguarded_spawns(&broken_set), Vec::<usize>::new());
    // The helper imported under another name hides its calls from the scan, so the import is
    // reported (a comment that mentions it is not).
    let alias_use = format!(
        "use camerata_test_env::{}",
        concat!("offline_", "command as quiet;\n")
    );
    assert_eq!(unguarded_spawns(&alias_use), vec![1]);
    let alias_group = format!(
        "use camerata_test_env::{{{}}};\n",
        concat!("offline_", "command as quiet, other")
    );
    assert_eq!(unguarded_spawns(&alias_group), vec![1]);
    let alias_comment = format!("// {}\n", concat!("offline_", "command as quiet"));
    assert_eq!(unguarded_spawns(&alias_comment), Vec::<usize>::new());
}

/// The old and new default folders for a home at `home`, as the resolver computes them.
fn defaults(home: &Path) -> (PathBuf, PathBuf) {
    let old = camerata_api_types::state_dir::cache_dir_for(
        camerata_api_types::state_dir::Platform::current(),
        None,
        Some(home.as_os_str()),
        None,
    );
    let new = camerata_api_types::state_dir::default_dir_for(
        camerata_api_types::state_dir::Platform::current(),
        None,
        Some(home.as_os_str()),
        None,
    );
    (old, new)
}

/// The variable `camerata_test_env::offline_command` sets on every binary a test starts through
/// it (#632), and the exit code of a binary that refused the real folders. Spelled out here so
/// a rename on one side alone fails [`the_marker_and_the_refusal_are_the_ones_the_resolver_uses`].
const TEST_SPAWN: &str = "CAMERATA_TEST_SPAWN";
const REFUSED_EXIT: i32 = 86;

/// A home with a saved run in its old default folder and its temp folder beside it, so the home
/// is "outside temp" for a child as a real home is for a real test run. It keeps the two default
/// folders the resolver computes for it.
struct FakeHome {
    root: tempfile::TempDir,
    home: PathBuf,
    tmp: PathBuf,
    old: PathBuf,
    new: PathBuf,
    run: PathBuf,
}

impl FakeHome {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let (home, tmp) = (root.path().join("home"), root.path().join("tmp"));
        fs::create_dir_all(&tmp).unwrap();
        let (old, new) = defaults(&home);
        let run = old.join("runs/r-1/run.json");
        fs::create_dir_all(run.parent().unwrap()).unwrap();
        fs::write(&run, r#"{"run_id":"r-1"}"#).unwrap();
        Self {
            root,
            home,
            tmp,
            old,
            new,
            run,
        }
    }

    /// The real folders were neither read for a move nor written: the run is where it was and
    /// nothing reached the new folder.
    fn untouched(&self, what: &str, stderr: &str) {
        assert!(
            self.run.is_file(),
            "{what}: the run left the old folder {}:\n{stderr}",
            self.old.display()
        );
        assert!(
            !self.new.join("runs").exists(),
            "{what}: a run arrived in the new folder:\n{stderr}"
        );
        assert!(
            !stderr.contains("[camerata] Moved") && !stderr.contains("were not moved"),
            "{what}: the move ran: {stderr}"
        );
    }

    /// The binary refused at once, with the exit code and a sentence that names the variable to
    /// set and both real folders: the test that started it fails, it does not quietly pass on a
    /// temp folder (#632).
    fn refused(&self, what: &str, output: &std::process::Output) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(REFUSED_EXIT),
            "{what}: the binary did not refuse the real folders:\n{stderr}"
        );
        assert!(
            stderr.contains(
                "Refused: a test started this Camerata binary without CAMERATA_STATE_DIR"
            ) && stderr.contains(&*self.new.to_string_lossy())
                && stderr.contains(&*self.old.to_string_lossy()),
            "{what}: the refusal names the variable and both real folders:\n{stderr}"
        );
        assert!(
            !stderr.contains("no-such-run"),
            "{what}: the command ran past the refusal:\n{stderr}"
        );
        self.untouched(what, &stderr);
    }
}

#[test]
fn a_binary_started_by_the_test_harness_never_moves_a_home_folder_outside_temp() {
    let fx = FakeHome::new();
    for harness_var in ["NEXTEST_RUN_ID", "CARGO_TARGET_TMPDIR"] {
        let other = if harness_var == "NEXTEST_RUN_ID" {
            "CARGO_TARGET_TMPDIR"
        } else {
            "NEXTEST_RUN_ID"
        };
        // `diagnose bundle` resolves the runs folder first, then refuses the unknown run. This
        // spawn leaves the state variable unset ON PURPOSE: it tests the harness guard, and its
        // home is a temp folder, so no real folder can be reached.
        // deliberately unsets the state folder
        let output = Command::new(env!("CARGO_BIN_EXE_camerata"))
            .current_dir(fx.root.path())
            .args(["diagnose", "bundle", "--run", "no-such-run", "--out"])
            .arg(fx.root.path().join("out"))
            .env("CAMERATA_NO_KEYCHAIN", "1")
            // No test downloads (#587).
            .env("CAMERATA_OFFLINE", "1")
            .env_remove("CAMERATA_STATE_DIR")
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CACHE_HOME")
            .env_remove(other)
            .env_remove(TEST_SPAWN)
            // The app data folder is not what these tests are about: a temp one of its own (#985).
            .env("CAMERATA_DATA_DIR", fx.root.path().join("data"))
            .env("HOME", &fx.home)
            .env("TMPDIR", &fx.tmp)
            .env(harness_var, "1")
            .output()
            .unwrap();
        fx.refused(&format!("with {harness_var} set"), &output);
    }
}

/// #632: under plain `cargo test` a spawned binary inherits no harness variable, so the shared
/// spawn helper marks it. A binary started through `offline_command` with no state folder
/// refuses the real folders and exits with the refusal code, whatever runner runs the test.
#[test]
fn a_binary_started_through_the_offline_helper_without_a_state_folder_refuses() {
    let fx = FakeHome::new();
    // deliberately unsets the state folder
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.current_dir(fx.root.path())
        .args(["diagnose", "bundle", "--run", "no-such-run", "--out"])
        .arg(fx.root.path().join("out"))
        .env_remove("CAMERATA_STATE_DIR")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        // No harness variable: only the helper's mark says a test started it.
        .env_remove("NEXTEST_RUN_ID")
        .env_remove("CARGO_TARGET_TMPDIR")
        // The app data folder is not what these tests are about: a temp one of its own (#985).
        .env("CAMERATA_DATA_DIR", fx.root.path().join("data"))
        .env("HOME", &fx.home)
        .env("TMPDIR", &fx.tmp);
    let output = cmd.output().unwrap();
    fx.refused("started through the offline helper", &output);
}

/// The guard never gets in the way of a test that does it right: the same command through the
/// helper, with the harness variable and the mark, runs on the temp state folder it was given.
#[test]
fn a_binary_started_by_a_test_with_a_state_folder_runs_on_it() {
    let fx = FakeHome::new();
    let state = fx.root.path().join("state");
    let output = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .current_dir(fx.root.path())
        .args(["diagnose", "bundle", "--run", "no-such-run", "--out"])
        .arg(fx.root.path().join("out"))
        .env("CAMERATA_STATE_DIR", &state)
        .env("NEXTEST_RUN_ID", "1")
        // The app data folder is not what these tests are about: a temp one of its own (#985).
        .env("CAMERATA_DATA_DIR", fx.root.path().join("data"))
        .env("HOME", &fx.home)
        .env("TMPDIR", &fx.tmp)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(output.status.code(), Some(REFUSED_EXIT), "{stderr}");
    assert!(
        stderr.contains("no-such-run") && !stderr.contains("Refused: a test started"),
        "the command ran on its own state folder and refused only the unknown run:\n{stderr}"
    );
    fx.untouched("with a state folder", &stderr);
}

#[test]
fn the_marker_and_the_refusal_are_the_ones_the_resolver_uses() {
    assert_eq!(TEST_SPAWN, camerata_api_types::state_dir::TEST_SPAWN_ENV);
    assert_eq!(TEST_SPAWN, camerata_test_env::TEST_SPAWN_ENV);
    assert_eq!(
        REFUSED_EXIT,
        camerata_api_types::state_dir::TEST_SPAWN_REFUSAL_EXIT
    );
}

/// #632: one folder serving as both default folders (the same `XDG_DATA_HOME` and
/// `XDG_CACHE_HOME`, outside temp) is guarded too. Before, the resolver returned that folder
/// before it asked the guard. macOS ignores the XDG variables, so there the two defaults differ
/// and the binary refuses on the usual path.
#[test]
fn a_binary_a_test_started_refuses_one_real_folder_serving_as_both_defaults() {
    let fx = FakeHome::new();
    let same = fx.home.join("xdg");
    // deliberately unsets the state folder
    let output = Command::new(env!("CARGO_BIN_EXE_camerata"))
        .current_dir(fx.root.path())
        .args(["diagnose", "bundle", "--run", "no-such-run", "--out"])
        .arg(fx.root.path().join("out"))
        .env("CAMERATA_NO_KEYCHAIN", "1")
        // No test downloads (#587).
        .env("CAMERATA_OFFLINE", "1")
        .env_remove("CAMERATA_STATE_DIR")
        .env_remove("CARGO_TARGET_TMPDIR")
        .env_remove(TEST_SPAWN)
        .env("XDG_DATA_HOME", &same)
        .env("XDG_CACHE_HOME", &same)
        // The app data folder is not what these tests are about: a temp one of its own (#985).
        .env("CAMERATA_DATA_DIR", fx.root.path().join("data"))
        .env("HOME", &fx.home)
        .env("TMPDIR", &fx.tmp)
        .env("NEXTEST_RUN_ID", "1")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(REFUSED_EXIT),
        "one folder as both defaults: the binary did not refuse it:\n{stderr}"
    );
    assert!(
        stderr.contains("Refused: a test started this Camerata binary without CAMERATA_STATE_DIR"),
        "{stderr}"
    );
    assert!(
        !same.exists(),
        "one folder as both defaults: the binary created {}:\n{stderr}",
        same.display()
    );
}
