//! A test that starts git starts it quiet (#1208). Git may run work in the background after a
//! command returns (since git 2.47 a commit's automatic maintenance runs detached and takes
//! `.git/objects/maintenance.lock` for a moment), and a test that copies or reads `.git` right
//! after can then see a file vanish: `a_repository_link_moved_to_another_folder_is_refused`
//! failed at random in CI with `NotFound` for that reason. Every `git` a test starts through a
//! literal spawn passes the shared settings (`camerata_server::test_git::DETERMINISTIC_GIT`: no auto
//! `gc`, no maintenance, no fsmonitor) in the lines right after the spawn.
//!
//! # What the scan sees
//!
//! A spawn written as the literal `Command::new("git")` (std or tokio) or
//! `camerata_test_env::offline_command("git")`, in test code:
//! - a file under `tests/` or `test_support/`, or named `*_test.rs`, `*_tests.rs`, `tests_*.rs`,
//!   `test_*.rs`, `test.rs`, `tests.rs` or `test_support.rs`;
//! - a file declared by `#[cfg(test)] mod name;` (with or without `#[path]`), and the modules such
//!   a file declares in turn;
//! - from the first `#[cfg(test)]` item (an inline module of any name and indent, or a function or
//!   `use`) or the first `#[test]` or `#[tokio::test]` function of any other file, to its end.
//!
//! # What it lets through, by name
//!
//! - a version probe (`--version`), which makes no repository;
//! - product code (before the first test item of a file), which is not a fixture;
//! - [`EXEMPT_FILES`], each with its reason;
//! - a spawn marked `quiet-git-exempt(<name>)` in the three lines before it or the two after,
//!   where `<name>` is in [`EXEMPT_MARKS`] and the file is the one listed for it. A marked spawn
//!   that carries `DETERMINISTIC_GIT` or `core.fsmonitor` in the lines after it is NOT let through
//!   (the exemption exists to run plain git). The other direction is stricter: an UNMARKED spawn
//!   passes only with the `DETERMINISTIC_GIT` constant, so a bare `-c core.fsmonitor=false` or a
//!   `git config core.fsmonitor <hook>` is loud. Each listed file carries exactly one marker, and no
//!   other file carries any: a second marker fails until the list is changed on purpose.
//!
//! # What it cannot see (and so is not checked)
//!
//! - a spawn through a variable, an alias or a function (`Command::new(program)`,
//!   `use Command as Cmd`, a helper in another crate that names git itself): route test git through
//!   `camerata_server::test_git::git` or a literal spawn instead;
//! - git started through a shell (`sh -c "git commit"`) or a script file;
//! - git that the product code under test starts (greenfield, seed and the workspace commands run
//!   `git commit` themselves): a test of those reads the folder right after, see the follow up issue;
//! - the position of the settings: they must be in the lines after the spawn, the scan does not
//!   check that they come before the subcommand.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Files whose git calls are not fixtures, with the reason.
const EXEMPT_FILES: [(&str, &str); 1] = [(
    "crates/server/tests/git_env_isolation.rs",
    "tests how the product isolates git from the caller's GIT_* variables; its one git call is a plain read",
)];

/// Named exemptions a spawn may carry, with the only files that may carry each.
const EXEMPT_MARKS: [(&str, &[&str]); 2] = [
    (
        "fsmonitor-control",
        &[
            "crates/server/src/tests/runs_feedback.rs",
            "crates/server/src/onboard.rs",
            "crates/server/src/dev_implement_run.rs",
            // The probe that decides whether a git runs fsmonitor commands at all.
            "crates/server/src/test_git.rs",
        ],
    ),
    // The control of the network steps: a git without the app's settings starts the programs that
    // the app's own step must not start.
    ("plain-step", &["crates/server/src/tests/network_steps.rs"]),
];

/// The spawns the scan looks for, written in pieces so that this file's own sample code is not
/// read as a spawn by the offline lint of `camerata/tests/no_test_downloads.rs`.
const SPAWN: &str = concat!("Command::", "new(\"git\")");
const OFFLINE_SPAWN: &str = concat!("offline_command", "(\"git\")");

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if name == "target" || name == "templates" || name.starts_with('.') {
                continue;
            }
            rust_files(&path, out);
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// A file that is test code from its first line, by its place or its name.
fn is_test_file(relative: &str) -> bool {
    let name = relative.rsplit('/').next().unwrap_or_default();
    relative.contains("/tests/")
        || relative.contains("/test_support/")
        || name.ends_with("_test.rs")
        || name.ends_with("_tests.rs")
        || name.starts_with("tests_")
        || name.starts_with("test_")
        || name == "test.rs"
        || name == "tests.rs"
        || name == "test_support.rs"
}

fn is_cfg_test(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("#[cfg(test)]")
        || line.starts_with("#[cfg(all(test")
        || line.starts_with("#[cfg(any(test")
}

/// `mod name;` (out of line) in `line`: its name.
fn out_of_line_mod(line: &str) -> Option<&str> {
    let mut rest = line.trim();
    if let Some(after) = rest.strip_prefix("pub") {
        rest = after.trim_start();
        if rest.starts_with('(') {
            rest = rest.split_once(')')?.1.trim_start();
        }
    }
    let name = rest.strip_prefix("mod ")?.trim().strip_suffix(';')?;
    (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')).then_some(name)
}

/// The value of `#[path = "x"]` in `line`.
fn path_attribute(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix("#[path")?;
    rest.split('"').nth(1)
}

/// The files the module declarations of `file` name: those under `#[cfg(test)]`, or all of them
/// when `all` is set (the file is test code itself).
fn declared_files(file: &Path, text: &str, all: bool) -> Vec<PathBuf> {
    let lines: Vec<&str> = text.lines().collect();
    let dir = file.parent().unwrap();
    let stem = file.file_stem().unwrap().to_string_lossy();
    let base = if matches!(&*stem, "lib" | "main" | "mod") {
        dir.to_path_buf()
    } else {
        dir.join(&*stem)
    };
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(name) = out_of_line_mod(line) else {
            continue;
        };
        // The attributes right above the declaration.
        let mut attrs = Vec::new();
        let mut j = i;
        while j > 0 && lines[j - 1].trim_start().starts_with("#[") {
            j -= 1;
            attrs.push(lines[j]);
        }
        if !all && !attrs.iter().any(|a| is_cfg_test(a)) {
            continue;
        }
        let candidates = match attrs.iter().find_map(|a| path_attribute(a)) {
            Some(path) => vec![dir.join(path)],
            None => vec![
                base.join(format!("{name}.rs")),
                base.join(name).join("mod.rs"),
            ],
        };
        found.extend(candidates.into_iter().filter(|c| c.is_file()));
    }
    found
}

/// Every file that is test code from its first line: by name, by place and by declaration.
fn test_files(root: &Path, files: &[PathBuf]) -> BTreeSet<PathBuf> {
    let mut set: BTreeSet<PathBuf> = files
        .iter()
        .filter(|f| is_test_file(&relative(root, f)))
        .cloned()
        .collect();
    for file in files {
        let text = fs::read_to_string(file).unwrap();
        set.extend(declared_files(file, &text, false));
    }
    // The modules a test file declares are test files too.
    let mut queue: Vec<PathBuf> = set.iter().cloned().collect();
    while let Some(file) = queue.pop() {
        let text = fs::read_to_string(&file).unwrap();
        for child in declared_files(&file, &text, true) {
            if set.insert(child.clone()) {
                queue.push(child);
            }
        }
    }
    set
}

fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// Where test code starts in a file that is not test code from its first line: the first
/// `#[cfg(test)]` item that is not an out of line `mod`, or the first test function.
fn first_test_item(lines: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_start();
        if line.starts_with("#[test]") || line.starts_with("#[tokio::test") {
            return Some(i);
        }
        if is_cfg_test(line) {
            // The item the attribute is on: past the other attributes and comments.
            let mut j = i + 1;
            while j < lines.len() {
                let next = lines[j].trim_start();
                if next.starts_with("#[") || next.starts_with("//") || next.is_empty() {
                    j += 1;
                } else {
                    break;
                }
            }
            if lines.get(j).is_some_and(|l| out_of_line_mod(l).is_none()) {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Lines (1-based) of git spawns in test code that are not let through, each with why: no
/// settings, no probe and no exemption, or an exemption on a spawn that carries the settings.
fn loud_git_calls(
    relative: &str,
    whole_file_is_test: bool,
    text: &str,
) -> Vec<(usize, &'static str)> {
    let lines: Vec<&str> = text.lines().collect();
    let from = if whole_file_is_test {
        0
    } else {
        match first_test_item(&lines) {
            Some(start) => start,
            None => return Vec::new(),
        }
    };
    let mut loud = Vec::new();
    for (i, line) in lines.iter().enumerate().skip(from) {
        if !(line.contains(SPAWN) || line.contains(OFFLINE_SPAWN)) {
            continue;
        }
        let after = lines[i..lines.len().min(i + 4)].join("\n");
        let around = lines[i.saturating_sub(3)..lines.len().min(i + 3)].join("\n");
        let exempt = EXEMPT_MARKS.iter().any(|(name, files)| {
            around.contains(&format!("quiet-git-exempt({name})")) && files.contains(&relative)
        });
        // Two questions, two predicates. Only the constant lets an unmarked spawn through; a
        // marked (plain git) spawn is refused when it carries the constant or any fsmonitor setting.
        let has_constant = after.contains("DETERMINISTIC_GIT");
        let carries_settings = has_constant || after.contains("core.fsmonitor");
        if exempt && carries_settings {
            loud.push((
                i + 1,
                "marked exempt but carries the settings: an exempt spawn is plain git",
            ));
        } else if !exempt && !has_constant && !after.contains("\"--version\"") {
            loud.push((i + 1, "no deterministic settings"));
        }
    }
    loud
}

/// How many `quiet-git-exempt(` markers `text` carries.
fn markers_in(text: &str) -> usize {
    text.matches("quiet-git-exempt(").count()
}

#[test]
fn every_git_a_test_starts_passes_the_deterministic_settings() {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("tools"), &mut files);
    files.sort();
    let whole = test_files(&root, &files);
    let mut loud = Vec::new();
    for file in &files {
        let relative = relative(&root, file);
        // This file names the patterns as data.
        if relative.ends_with("test-env/tests/quiet_git_fixtures.rs")
            || EXEMPT_FILES.iter().any(|(path, _)| *path == relative)
        {
            continue;
        }
        let text = fs::read_to_string(file).unwrap();
        for (line, why) in loud_git_calls(&relative, whole.contains(file), &text) {
            loud.push(format!("{relative}:{line}: {why}"));
        }
    }
    assert!(
        loud.is_empty(),
        "a test starts git without the deterministic settings (add \
         `.args(camerata_server::test_git::DETERMINISTIC_GIT)` right after the git spawn, \
         inside the server crate `crate::test_git::DETERMINISTIC_GIT`):\n{}",
        loud.join("\n")
    );
}

/// The exemptions are pinned: every listed file carries exactly one marker of its name, and no
/// other file carries one (this file names them as data and is left out).
#[test]
fn each_listed_file_carries_exactly_one_marker_and_no_other_file_any() {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("tools"), &mut files);
    let listed: Vec<&str> = EXEMPT_MARKS
        .iter()
        .flat_map(|(_, f)| f.iter().copied())
        .collect();
    let mut wrong = Vec::new();
    for file in files {
        let relative = relative(&root, &file);
        if relative.ends_with("test-env/tests/quiet_git_fixtures.rs") {
            continue;
        }
        let count = markers_in(&fs::read_to_string(&file).unwrap());
        let want = usize::from(listed.contains(&relative.as_str()));
        if count != want {
            wrong.push(format!("{relative}: {count} marker(s), expected {want}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "the quiet-git exemptions are pinned (one marker per listed file, none elsewhere); change \
         EXEMPT_MARKS and docs/TECHNICAL.md on purpose:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_scan_sees_a_loud_call_and_lets_the_quiet_ones_through() {
    let lib = "crates/x/src/lib.rs";
    let loud = format!(
        "mod tests {{\n    fn a() {{\n        {SPAWN}\n            .arg(\"init\");\n    }}\n}}\n"
    );
    // Without a `#[cfg(test)]` the module is not known as test code: the item starts it.
    let loud = format!("#[cfg(test)]\n{loud}");
    assert_eq!(lines_of(lib, false, &loud), vec![4]);
    let quiet = loud.replace(".arg(\"init\")", ".args(DETERMINISTIC_GIT)\n.arg(\"init\")");
    assert!(lines_of(lib, false, &quiet).is_empty());
    let probe = format!("fn a() {{\n    {SPAWN}\n        .arg(\"--version\");\n}}\n");
    assert!(lines_of("crates/x/tests/a.rs", true, &probe).is_empty());
    // Product code, before the first test item, is not a fixture.
    let product =
        format!("fn run() {{\n    {SPAWN}.arg(\"fetch\");\n}}\n#[cfg(test)]\nmod checks {{\n}}\n");
    assert!(lines_of(lib, false, &product).is_empty());
    // A test file is test code from its first line.
    assert_eq!(lines_of("crates/x/src/a_tests.rs", true, &product), vec![2]);
    // An indented test module of any name, and a bare test function.
    let indented = format!(
        "fn p() {{}}\n    #[cfg(test)]\n    mod extra_checks {{\n        fn a() {{ {SPAWN}.arg(\"x\"); }}\n    }}\n"
    );
    assert_eq!(lines_of(lib, false, &indented), vec![4]);
    let bare = format!("fn p() {{}}\n#[test]\nfn t() {{ {OFFLINE_SPAWN}.arg(\"x\"); }}\n");
    assert_eq!(lines_of(lib, false, &bare), vec![3]);
    // An out of line test module does not start test code in the declaring file.
    let declared = format!("#[cfg(test)]\nmod extra;\nfn run() {{ {SPAWN}.arg(\"x\"); }}\n");
    assert!(lines_of(lib, false, &declared).is_empty());
}

fn lines_of(relative: &str, whole: bool, text: &str) -> Vec<usize> {
    loud_git_calls(relative, whole, text)
        .into_iter()
        .map(|(line, _)| line)
        .collect()
}

#[test]
fn an_exemption_needs_its_name_and_its_file_and_runs_plain_git() {
    let marked = format!(
        "#[test]\nfn t() {{\n    // quiet-git-exempt(fsmonitor-control): plain on purpose\n    {SPAWN}.arg(\"status\");\n}}\n"
    );
    let allowed = "crates/server/src/onboard.rs";
    assert!(lines_of(allowed, false, &marked).is_empty());
    assert_eq!(lines_of("crates/x/src/other.rs", false, &marked), vec![4]);
    let unknown = marked.replace("fsmonitor-control", "something-else");
    assert_eq!(lines_of(allowed, false, &unknown), vec![4]);
    // A marked spawn that carries the settings is not plain git: refused, naming why.
    for setting in [
        ".args(crate::test_git::DETERMINISTIC_GIT)",
        ".args([\"-c\", \"core.fsmonitor=false\"])",
    ] {
        let settled = marked.replace(".arg(\"status\")", &format!("{setting}.arg(\"status\")"));
        let found = loud_git_calls(allowed, false, &settled);
        assert_eq!(found.len(), 1, "{setting}");
        assert!(found[0].1.contains("marked exempt"), "{found:?}");
    }
}

#[test]
fn a_second_marker_in_a_file_is_counted() {
    let one = "// quiet-git-exempt(fsmonitor-control): a\n";
    assert_eq!(markers_in(one), 1);
    assert_eq!(markers_in(&format!("{one}{one}")), 2);
}

/// Round 5: only the constant lets an UNMARKED spawn through. A bare `core.fsmonitor` setting is
/// not the deterministic settings (it leaves maintenance and gc on), and `git config
/// core.fsmonitor <hook>` is not a setting at all.
#[test]
fn an_unmarked_spawn_with_only_a_fsmonitor_setting_is_loud() {
    let lib = "crates/x/src/lib.rs";
    for only in [
        ".args([\"-c\", \"core.fsmonitor=false\"])",
        ".args([\"config\", \"core.fsmonitor\", \"hook.sh\"])",
    ] {
        let text = format!("#[test]\nfn t() {{\n    {SPAWN}{only}.output();\n}}\n");
        assert_eq!(lines_of(lib, false, &text), vec![3], "{only}");
    }
}
