//! The spawn reap guard (#82): every production `tokio::process::Command` in the workspace is
//! killed when the future waiting on it is dropped.
//!
//! `tokio::process::Command` leaves its child running when the future is dropped (a timeout, a
//! cancelled request, a closed window) unless `kill_on_drop(true)` is set. That default once
//! left 52 `osv-scanner` processes running on a developer machine. The June fix set the flag at
//! every spawn site; this test keeps it set. It reads the source of every crate and fails when a
//! production function builds a tokio command without setting the flag and is not on the
//! reviewed list ([`reviewed::REVIEWED`]) with a helper or owner that reaps the child.
//!
//! It fails closed: a `Command` it cannot place as tokio's or std's, a construction outside a
//! function, a re-export of `tokio::process` or a reviewed entry whose evidence is gone all
//! fail too. Test code (`tests/` targets, `#[cfg(test)]` items and modules) is out of scope.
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

/// Every `.rs` file under `dir`, skipping build output, hidden folders and the embedded
/// scaffold template tree (data, not workspace code).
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

    // Test-only: a file under a crate's `tests/` or `benches/`, then every file a test-only
    // file or a `#[cfg(test)] mod x;` declaration loads, to a fixed point.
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
        .filter(|f| {
            let rel = f
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            rel.contains("/tests/") || rel.contains("/benches/")
        })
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
fn every_production_tokio_spawn_is_reaped_when_its_future_is_dropped() {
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
fn a_planted_spawn_without_the_flag_fails() {
    let src = "async fn audit() {\n    let _ = tokio::process::Command::new(\"osv-scanner\")\n        .output()\n        .await;\n}\n";
    let problems = run(&[("crates/x/src/lib.rs", src)], &[]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("crates/x/src/lib.rs:2: `audit`"),
        "{problems:?}"
    );
}

#[test]
fn a_flagged_spawn_passes_and_one_flag_does_not_cover_two_commands() {
    let flagged = "use tokio::process::Command;\nfn probe() -> Command {\n    let mut c = Command::new(\"x\");\n    c.kill_on_drop( true );\n    c\n}\n";
    assert!(run(&[("a.rs", flagged)], &[]).is_empty());
    let two = "use tokio::process::Command;\nasync fn both() {\n    let a = Command::new(\"x\").kill_on_drop(true).spawn();\n    let b = Command::new(\"y\").spawn();\n}\n";
    assert_eq!(run(&[("a.rs", two)], &[]).len(), 1);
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
    let helper_ok =
        "async fn runner(mut c: tokio::process::Command) { c.kill_on_drop(true); c.spawn(); }\n";
    let helper_lost = "async fn runner(mut c: tokio::process::Command) { c.spawn(); }\n";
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
    let problems = check(&files(helper_lost), &entry);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("no longer sets kill_on_drop(true)")),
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
