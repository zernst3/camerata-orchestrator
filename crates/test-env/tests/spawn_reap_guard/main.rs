//! The spawn reap guard (#82, #867): every production `tokio::process::Command` in the workspace
//! is started so that stopping it stops its whole process tree.
//!
//! `tokio::process::Command` leaves its child running when the future is dropped (a timeout, a
//! cancelled request, a closed window) unless `kill_on_drop(true)` is set. That default once
//! left 52 `osv-scanner` processes running on a developer machine. The flag kills only the direct
//! child, though: a command under `sh -c`, rustc under cargo, the children of npm, pip and the
//! `claude` command line lived on (#867). So every start now goes through
//! `camerata-process-tree` (`spawn_tree`, `output_tree`, `status_tree`), which puts the child in
//! a process group of its own and signals the whole group when it is stopped. This test reads
//! the source of every crate and fails when a production function builds a tokio command and
//! does not start it through the tree (or starts one with a plain `.spawn()`, `.output()` or
//! `.status()`), unless it is on the reviewed list ([`reviewed::REVIEWED`]) with a helper or
//! callers that do.
//!
//! It fails closed: a `Command` it cannot place as tokio's or std's, a construction outside a
//! function, a re-export or public alias of `tokio::process` (at any visibility) or a reviewed
//! entry whose evidence is gone all fail too. Test code (a crate's own `tests/` and `benches/`
//! folders, `#[cfg(test)]` items and modules, a file whose first lines hold `#![cfg(test)]`) is
//! out of scope.
//! The decision record is `docs/decisions/2026-06-24_runtime_resource_hygiene.md`.
#![allow(clippy::unwrap_used)]

mod check;
mod lex;
mod regions;
mod reviewed;
mod sites;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use check::{check, Source};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Whether `dir` is a crate's own folder (it holds a `Cargo.toml`).
fn is_crate_root(dir: &Path) -> bool {
    dir.join("Cargo.toml").is_file()
}

/// Whether `file` sits under a folder named one of `names` directly in a crate's own folder
/// (`crates/x/tests/..`), not merely under any folder of that name (`crates/x/src/tests/..` is
/// a module of the library, compiled into it unless a `#[cfg(test)]` declaration says not).
/// Only folders inside `root` count: a checkout that itself sits in some `tests` folder is not
/// test code.
fn under_crate_level(root: &Path, file: &Path, names: &[&str]) -> bool {
    file.ancestors().skip(1).any(|dir| {
        dir.starts_with(root)
            && dir != root
            && dir
                .file_name()
                .is_some_and(|n| names.iter().any(|name| n == *name))
            && dir.parent().is_some_and(is_crate_root)
    })
}

/// Every `.rs` file under `dir`, skipping build output, hidden folders and a crate's own
/// `templates` folder (the embedded scaffold template tree: data, not workspace code). A
/// `templates` folder anywhere else is read.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            let crate_templates = name == "templates" && is_crate_root(dir);
            if name == "target" || crate_templates || name.starts_with('.') {
                continue;
            }
            rust_files(&path, out);
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// The folder a file's `mod x;` declarations resolve in: its own folder for a crate root or a
/// `mod.rs`, else a folder named after it.
fn module_dir(file: &Path) -> PathBuf {
    let parent = file.parent().unwrap_or(Path::new("")).to_path_buf();
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let in_bin = parent.file_name().is_some_and(|n| n == "bin");
    if matches!(name.as_ref(), "lib.rs" | "main.rs" | "mod.rs" | "build.rs") || in_bin {
        parent
    } else {
        parent.join(file.file_stem().unwrap_or_default())
    }
}

/// The file a `mod name;` (with its `#[path]`, if any) in `file` loads.
fn resolve_mod(file: &Path, name: &str, path_attr: Option<&str>) -> Vec<PathBuf> {
    match path_attr {
        Some(p) => vec![file.parent().unwrap_or(Path::new("")).join(p)],
        None => {
            let dir = module_dir(file);
            vec![
                dir.join(format!("{name}.rs")),
                dir.join(name).join("mod.rs"),
            ]
        }
    }
}

/// Every plain `mod name;` declaration in masked code (attributes are not read here: a child
/// with a `#[path]` inside a test module is simply left as production, the safe direction).
fn child_mods(masked: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, _) in masked.match_indices("mod ") {
        if at > 0 && lex::is_ident_byte(masked.as_bytes()[at - 1]) {
            continue;
        }
        let rest = masked[at + 4..].trim_start();
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() && rest[name.len()..].trim_start().starts_with(';') {
            out.push(name);
        }
    }
    out
}

/// The workspace's files, each marked test-only when the crate compiles it only for tests.
fn workspace_sources(root: &Path) -> Vec<(String, String, bool)> {
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("tools"), &mut files);
    files.sort();
    let texts: Vec<String> = files
        .iter()
        .map(|f| fs::read_to_string(f).unwrap_or_else(|e| panic!("read {}: {e}", f.display())))
        .collect();

    // Test-only: a file under a crate's own `tests/` or `benches/` folder, then every file a
    // test-only file or a `#[cfg(test)] mod x;` declaration loads, to a fixed point.
    let read: Vec<(String, regions::Regions)> = texts
        .iter()
        .map(|text| {
            let masked = lex::mask(text);
            let regs = regions::regions(text, &masked);
            (masked, regs)
        })
        .collect();
    let mut test_only: BTreeSet<PathBuf> = files
        .iter()
        .filter(|f| under_crate_level(root, f, &["tests", "benches"]))
        .cloned()
        .collect();
    loop {
        let before = test_only.len();
        for (file, (masked, regs)) in files.iter().zip(&read) {
            for decl in &regs.test_mod_decls {
                test_only.extend(resolve_mod(file, &decl.name, decl.path_attr.as_deref()));
            }
            if test_only.contains(file) || regs.whole_file_test {
                for name in child_mods(masked) {
                    test_only.extend(resolve_mod(file, &name, None));
                }
            }
        }
        if test_only.len() == before {
            break;
        }
    }

    // `#[path = "../x.rs"]` resolves through `..`: compare canonical paths.
    let test_only: BTreeSet<PathBuf> = test_only
        .iter()
        .filter_map(|t| t.canonicalize().ok())
        .collect();
    files
        .iter()
        .zip(texts)
        .map(|(f, text)| {
            let rel = f
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let canon = f.canonicalize().unwrap_or_else(|_| f.clone());
            (rel, text, test_only.contains(&canon))
        })
        .collect()
}

#[test]
fn every_production_tokio_spawn_stops_its_whole_process_tree() {
    let root = workspace_root();
    let sources = workspace_sources(&root);
    assert!(
        sources.len() > 500,
        "the walk found only {} files under {}: the guard would pass on nothing",
        sources.len(),
        root.display()
    );
    let files: Vec<Source<'_>> = sources
        .iter()
        .map(|(path, text, test_only)| Source {
            path,
            text,
            test_only: *test_only,
        })
        .collect();
    let problems = check(&files, reviewed::REVIEWED);
    assert!(
        problems.is_empty(),
        "{} spawn reap problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

// ── the guard catches what it should: planted cases ────────────────────────────────────────

fn run(files: &[(&str, &str)], test_only: &[&str]) -> Vec<String> {
    let sources: Vec<Source<'_>> = files
        .iter()
        .map(|(path, text)| Source {
            path,
            text,
            test_only: test_only.contains(path),
        })
        .collect();
    check(&sources, &[])
}

#[test]
fn a_planted_plain_start_fails() {
    let src = "async fn audit() {\n    let _ = tokio::process::Command::new(\"osv-scanner\")\n        .output()\n        .await;\n}\n";
    let problems = run(&[("crates/x/src/lib.rs", src)], &[]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("crates/x/src/lib.rs:2: `audit`"),
        "{problems:?}"
    );
}

#[test]
fn a_tree_start_passes_and_one_start_does_not_cover_two_commands() {
    let started = "use tokio::process::Command;\nfn probe() -> std::io::Result<TreeChild> {\n    let mut c = Command::new(\"x\");\n    c.spawn_tree ( )\n}\n";
    assert!(run(&[("a.rs", started)], &[]).is_empty());
    let awaited = "async fn go() { let _ = tokio::process::Command::new(\"x\").output_tree().await; }\nasync fn st() { let _ = tokio::process::Command::new(\"y\").status_tree().await; }\n";
    assert!(run(&[("a.rs", awaited)], &[]).is_empty());
    let two = "use tokio::process::Command;\nasync fn both() {\n    let a = Command::new(\"x\").spawn_tree();\n    let b = Command::new(\"y\");\n}\n";
    assert_eq!(run(&[("a.rs", two)], &[]).len(), 1);
}

/// The rule of #82 alone (the flag set, then tokio's own start) no longer passes (#867): the
/// flag kills only the direct child, so what it started would run on.
#[test]
fn the_kill_on_drop_flag_with_a_plain_start_fails() {
    for (start, src) in [
        (".output()", "async fn audit() {\n    let _ = tokio::process::Command::new(\"sh\").kill_on_drop(true).output().await;\n}\n"),
        (".spawn()", "use tokio::process::Command;\nfn go() {\n    let mut c = Command::new(\"cargo\");\n    c.kill_on_drop(true);\n    let _ = c.spawn();\n}\n"),
        (".status()", "async fn go() {\n    let _ = tokio::process::Command::new(\"npm\").kill_on_drop(true).status().await;\n}\n"),
    ] {
        let problems = run(&[("a.rs", src)], &[]);
        assert_eq!(problems.len(), 1, "{src:?}: {problems:?}");
        assert!(
            problems[0].contains(&format!("calls `{start}`, which kills only the direct child")),
            "{problems:?}"
        );
    }
    // A tree start next to a plain one still fails: the plain one escapes the tree.
    let mixed = "use tokio::process::Command;\nasync fn go() {\n    let a = Command::new(\"x\").output_tree().await;\n    let b = Command::new(\"y\").output().await;\n    let c = Command::new(\"z\").spawn_tree();\n}\n";
    assert_eq!(run(&[("a.rs", mixed)], &[]).len(), 1);
}

#[test]
fn test_code_is_out_of_scope_but_code_after_a_test_module_is_not() {
    let src = concat!(
        "#[cfg(test)]\nmod tests {\n",
        "    fn t() { let s = \"}\"; tokio::process::Command::new(\"x\").spawn(); }\n}\n",
        "fn after() { tokio::process::Command::new(\"y\").spawn(); }\n",
    );
    let problems = run(&[("a.rs", src)], &[]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("`after`"), "{problems:?}");
    let in_test_file = "fn helper() { tokio::process::Command::new(\"x\").spawn(); }\n";
    assert!(run(
        &[("crates/x/src/a_tests.rs", in_test_file)],
        &["crates/x/src/a_tests.rs"]
    )
    .is_empty());
}

#[test]
fn what_the_guard_cannot_place_fails_closed() {
    let ambiguous = "use std::process::Command;\nuse tokio::process::Child;\nfn f() { Command::new(\"x\"); }\nfn g() { use tokio::process::Command; }\n";
    let problems = run(&[("a.rs", ambiguous)], &[]);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("cannot tell which Command")),
        "{problems:?}"
    );
    let outside = "static C: std::sync::LazyLock<tokio::process::Command> = std::sync::LazyLock::new(|| tokio::process::Command::new(\"x\"));\n";
    let problems = run(&[("a.rs", outside)], &[]);
    assert!(
        problems.iter().any(|p| p.contains("outside any function")),
        "{problems:?}"
    );
    let reexport = "pub use tokio::process::Command as Launch;\n";
    let problems = run(&[("a.rs", reexport)], &[]);
    assert!(
        problems.iter().any(|p| p.contains("re-exports")),
        "{problems:?}"
    );
}

#[test]
fn a_reviewed_entry_is_rechecked_and_a_stale_one_fails() {
    use reviewed::{Reviewed, Verdict};
    let builder = "fn build() -> tokio::process::Command { tokio::process::Command::new(\"x\") }\nasync fn go() { runner(build()).await; }\n";
    let helper_ok = "async fn runner(mut c: tokio::process::Command) { c.spawn_tree(); }\n";
    let helper_plain =
        "async fn runner(mut c: tokio::process::Command) { c.kill_on_drop(true); c.spawn(); }\n";
    let helper_lost = "async fn runner(mut c: tokio::process::Command) { drop(c); }\n";
    let entry = [Reviewed {
        file: "b.rs",
        func: "build",
        verdict: Verdict::Helper {
            file: "h.rs",
            func: "runner",
        },
        why: "planted",
    }];
    let files = |helper: &'static str| {
        vec![
            Source {
                path: "b.rs",
                text: builder,
                test_only: false,
            },
            Source {
                path: "h.rs",
                text: helper,
                test_only: false,
            },
        ]
    };
    assert!(check(&files(helper_ok), &entry).is_empty());
    let problems = check(&files(helper_plain), &entry);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("calls `.spawn()`, which kills only the direct child")),
        "{problems:?}"
    );
    let problems = check(&files(helper_lost), &entry);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("no longer starts through the process tree")),
        "{problems:?}"
    );
    let stale = check(
        &[Source {
            path: "b.rs",
            text: "fn build() {}\n",
            test_only: false,
        }],
        &entry,
    );
    assert!(stale.iter().any(|p| p.contains("is stale")), "{stale:?}");
}

#[test]
fn a_builder_holds_only_while_every_production_caller_starts_through_the_tree() {
    use reviewed::{Reviewed, Verdict};
    let entry = [Reviewed {
        file: "b.rs",
        func: "git",
        verdict: Verdict::Builder,
        why: "planted",
    }];
    let builder = "fn git() -> tokio::process::Command { tokio::process::Command::new(\"git\") }\n";
    let check_with = |callers: &'static str, test_only: bool| {
        check(
            &[
                Source {
                    path: "b.rs",
                    text: builder,
                    test_only: false,
                },
                Source {
                    path: "c.rs",
                    text: callers,
                    test_only,
                },
            ],
            &entry,
        )
    };
    let good = "async fn a() { git().output_tree().await; }\nasync fn b() { let mut c = git(); c.arg(\"x\"); c.status_tree().await; }\n";
    assert!(check_with(good, false).is_empty());
    let plain =
        "async fn a() { git().output_tree().await; }\nasync fn b() { git().output().await; }\n";
    let problems = check_with(plain, false);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("`b` in c.rs calls `.output()`")),
        "{problems:?}"
    );
    let unstarted = "fn a() -> tokio::process::Command { let mut c = git(); c.arg(\"x\"); c }\n";
    let problems = check_with(unstarted, false);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("calls `git` but starts nothing through the process tree")),
        "{problems:?}"
    );
    // A test caller is out of scope: with no production caller nothing shows how it starts.
    let problems = check_with(plain, true);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("no production function calls `git`")),
        "{problems:?}"
    );
    // A longer name that ends in the builder's is not a call of it.
    let problems = check_with("async fn a() { legit().output().await; }\n", false);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("no production function calls `git`")),
        "{problems:?}"
    );
}

#[test]
fn a_cfg_test_module_file_is_found_by_its_declaration() {
    let root = workspace_root();
    let sources = workspace_sources(&root);
    let marked = |path: &str| {
        sources
            .iter()
            .find(|(p, _, _)| p == path)
            .map(|(_, _, t)| *t)
    };
    // Declared `#[cfg(test)] mod tests;` from `tool_provisioning.rs`.
    assert_eq!(
        marked("crates/server/src/tool_provisioning/tests.rs"),
        Some(true)
    );
    // A production file next to it.
    assert_eq!(
        marked("crates/server/src/tool_provisioning.rs"),
        Some(false)
    );
}

#[test]
fn a_reexport_with_a_restricted_visibility_or_a_public_alias_fails() {
    for src in [
        "pub(super) use tokio::process::Command;\n",
        "pub(in crate::run) use tokio::process::Command as Launch;\n",
        "pub(self) use tokio::{process::Command};\n",
        "pub type Launch = tokio::process::Command;\n",
        "pub(crate) type Launch = tokio :: process :: Command ;\n",
        "use tokio::process::Command;\npub type Launch = Command;\n",
        "use tokio::process;\npub(super) type Launch = process::Command;\n",
        "use tokio::process::Command;\npub use Command as Launch;\n",
    ] {
        let problems = run(&[("a.rs", src)], &[]);
        assert!(
            problems.iter().any(|p| p.contains("re-exports")),
            "{src:?}: {problems:?}"
        );
    }
    // A private alias is followed inside its own file, and std's Command is not tokio's.
    for src in [
        "type Launch = tokio::process::Command;\n",
        "pub type Launch = std::process::Command;\n",
        "use std::process::Command;\npub type Launch = Command;\n",
        "pub fn republish() {}\npub(crate) fn typed() {}\n",
    ] {
        assert!(run(&[("a.rs", src)], &[]).is_empty(), "{src:?}");
    }
}

#[test]
fn a_constructor_passed_as_a_function_is_a_construction() {
    let src = "fn all(names: &[&str]) -> Vec<tokio::process::Command> {\n    names.iter().map(tokio::process::Command::new).collect()\n}\n";
    let problems = run(&[("a.rs", src)], &[]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("a.rs:2: `all`"), "{problems:?}");
    let imported = "use tokio::process::Command;\nfn all(p: Vec<String>) -> Vec<Command> {\n    p.into_iter().map(Command::from).collect()\n}\n";
    assert_eq!(run(&[("a.rs", imported)], &[]).len(), 1);
    let started = "use tokio::process::Command;\nfn all(p: &[&str]) -> Vec<std::io::Result<TreeChild>> {\n    p.iter().map(Command::new).map(|mut c| c.spawn_tree()).collect()\n}\n";
    assert!(run(&[("a.rs", started)], &[]).is_empty());
}

#[test]
fn only_an_inner_cfg_test_at_the_top_makes_a_file_test_only() {
    let unflagged = "fn prod() { tokio::process::Command::new(\"x\").spawn(); }\n";
    let top = format!("//! Tests only.\n#![allow(dead_code)]\n#![cfg(test)]\n{unflagged}");
    assert!(run(&[("a.rs", &top)], &[]).is_empty());
    // Later in the file it belongs to an inline module, not to the file.
    let later = format!("{unflagged}mod inner {{\n    #![cfg(test)]\n}}\n");
    assert_eq!(run(&[("a.rs", &later)], &[]).len(), 1);
    let after_item = format!("use std::fs;\n#![cfg(test)]\n{unflagged}");
    assert_eq!(run(&[("a.rs", &after_item)], &[]).len(), 1);
}

/// A scratch workspace on disk, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "camerata-spawn-guard-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_crate_level_tests_benches_and_templates_folders_are_out_of_scope() {
    let ws = Scratch::new("scope");
    let spawn = "pub fn go() { tokio::process::Command::new(\"x\").spawn(); }\n";
    ws.write("crates/x/Cargo.toml", "[package]\nname = \"x\"\n");
    ws.write("crates/x/src/lib.rs", "pub mod tests;\npub mod benches;\n");
    // Production modules that happen to be named `tests` and `benches`, and a folder named
    // `templates` inside `src/`.
    ws.write("crates/x/src/tests/mod.rs", spawn);
    ws.write("crates/x/src/benches.rs", "mod inner;\n");
    ws.write("crates/x/src/benches/inner.rs", spawn);
    ws.write("crates/x/src/templates/gen.rs", spawn);
    // The crate's own test and bench targets, its fixtures and its template tree.
    ws.write("crates/x/tests/it.rs", spawn);
    ws.write("crates/x/tests/fixtures/app/src/main.rs", spawn);
    ws.write("crates/x/benches/b.rs", spawn);
    ws.write("crates/x/templates/scaffold/main.rs", spawn);

    let sources = workspace_sources(&ws.0);
    let test_only = |path: &str| {
        sources
            .iter()
            .find(|(p, _, _)| p == path)
            .map(|(_, _, t)| *t)
    };
    assert_eq!(test_only("crates/x/src/tests/mod.rs"), Some(false));
    assert_eq!(test_only("crates/x/src/benches/inner.rs"), Some(false));
    assert_eq!(test_only("crates/x/src/templates/gen.rs"), Some(false));
    assert_eq!(test_only("crates/x/tests/it.rs"), Some(true));
    assert_eq!(
        test_only("crates/x/tests/fixtures/app/src/main.rs"),
        Some(true)
    );
    assert_eq!(test_only("crates/x/benches/b.rs"), Some(true));
    assert_eq!(
        test_only("crates/x/templates/scaffold/main.rs"),
        None,
        "the crate's template tree is data, not read"
    );

    // A checkout inside some crate's `tests` folder is still production code.
    let outer = Scratch::new("outer");
    outer.write("Cargo.toml", "[package]\nname = \"outer\"\n");
    outer.write("tests/ws/crates/x/Cargo.toml", "[package]\nname = \"x\"\n");
    outer.write("tests/ws/crates/x/src/lib.rs", spawn);
    let sources = workspace_sources(&outer.0.join("tests/ws"));
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].0, "crates/x/src/lib.rs");
    assert!(!sources[0].2, "a checkout's own place is not test code");
}
