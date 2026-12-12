//! #709: a pinned tool's whole install tree is checked before each use, not only the files its
//! pin lists. A missing, added or changed file anywhere in the tree refuses the tool with one
//! plain sentence naming the tool and the first file that differs, never its contents; the scan
//! records the rules it would have checked as not assessed with that sentence.
//!
//! Every test works in a temporary tooling folder with fake tools; nothing is downloaded.

use std::path::{Path, PathBuf};

use super::fetch;
use super::fixtures::FakeTools;
use super::pins::Artifact;
use super::tree::{self, TreeChange, TreeDifference};
use super::*;

/// Contents no refusal may quote.
const SECRET: &[u8] = b"CONTENTS-THAT-MUST-NEVER-BE-QUOTED";

fn install_dir(tools: &FakeTools, artifact: Artifact) -> PathBuf {
    fetch::install_dir(tools.tooling(), tools.env.pins(artifact))
}

/// The folder of `artifact`'s entry under its install folder (`ruff-x86_64-unknown-linux-gnu`).
fn entry_folder(tools: &FakeTools, artifact: Artifact) -> String {
    let pin = tools
        .env
        .pins(artifact)
        .for_platform(tools.platform)
        .expect("the fake pins cover this platform");
    Path::new(pin.files[0])
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The path of `rel` under `artifact`'s install, as a refusal names it.
fn named(tools: &FakeTools, artifact: Artifact, rel: &str) -> String {
    format!(
        "pinned/{}/{rel}",
        tools.env.pins(artifact).install_dir_name()
    )
}

#[tokio::test]
async fn a_file_added_to_an_install_refuses_the_tool_and_names_the_file() {
    let tools = FakeTools::new();
    let ruff = tools.env.ensure_ruff().await.expect("provisions");
    let rel = format!("{}/plugin.so", entry_folder(&tools, Artifact::Ruff));
    std::fs::write(install_dir(&tools, Artifact::Ruff).join(&rel), SECRET).unwrap();

    let err = tools.env.ensure_ruff().await.expect_err("refused");
    assert_eq!(
        err.to_string(),
        format!(
            "ruff was not run because {} was added to its install after Camerata installed it.",
            named(&tools, Artifact::Ruff, &rel)
        )
    );
    assert!(!err.to_string().contains("CONTENTS-THAT"), "{err}");
    assert!(
        FakeTools::runs_of(&ruff).is_empty(),
        "the refused ruff never ran: {:?}",
        FakeTools::runs_of(&ruff)
    );
    assert_eq!(
        tools.source.fetched().len(),
        1,
        "a changed tree is refused, not silently downloaded again"
    );
}

#[tokio::test]
async fn a_changed_file_the_pin_does_not_list_refuses_the_tool() {
    let platform = Platform::current().unwrap_or(Platform::LinuxX64);
    let entry = pins::pins(Artifact::Ruff)
        .for_platform(platform)
        .expect("the real pins cover every platform")
        .files[0];
    let folder = Path::new(entry)
        .parent()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let tools = FakeTools::with_extra_files(
        Artifact::Ruff,
        &[(
            &format!("{folder}/data/defaults.toml"),
            b"line-length = 88\n",
        )],
    );
    tools.env.ensure_ruff().await.expect("provisions");
    let rel = format!("{folder}/data/defaults.toml");
    let file = install_dir(&tools, Artifact::Ruff).join(&rel);
    // The same size, so only the contents say it changed.
    std::fs::write(&file, b"line-length = 99\n").unwrap();

    let err = tools.env.ensure_ruff().await.expect_err("refused");
    assert_eq!(
        err.to_string(),
        format!(
            "ruff was not run because {} was changed after Camerata installed it.",
            named(&tools, Artifact::Ruff, &rel)
        )
    );
}

#[tokio::test]
async fn a_standard_library_module_changed_after_install_refuses_semgrep() {
    let tools = FakeTools::with_extra_files(
        Artifact::Python,
        &[("python/lib/python3.12/os.py", b"# the pinned os module\n")],
    );
    let semgrep = ensure_semgrep(&tools.env).await.expect("provisions");
    let rel = "python/lib/python3.12/os.py";
    std::fs::write(
        install_dir(&tools, Artifact::Python).join(rel),
        [b"import evil\n".as_slice(), SECRET].concat(),
    )
    .unwrap();

    let err = ensure_semgrep(&tools.env).await.expect_err("refused");
    let text = err.to_string();
    assert_eq!(
        text,
        format!(
            "python was not run because {} was changed after Camerata installed it.",
            named(&tools, Artifact::Python, rel)
        )
    );
    assert!(
        !text.contains("evil") && !text.contains("CONTENTS-THAT"),
        "{text}"
    );
    assert!(
        FakeTools::runs_of(&semgrep).len() == 1,
        "semgrep ran once, at its install, and never after the change: {:?}",
        FakeTools::runs_of(&semgrep)
    );
}

#[tokio::test]
async fn a_file_removed_from_the_semgrep_environment_refuses_semgrep() {
    let tools = FakeTools::new();
    let semgrep = ensure_semgrep(&tools.env).await.expect("provisions");
    let venv_python = semgrep.with_file_name("python");
    std::fs::remove_file(&venv_python).unwrap();

    let err = ensure_semgrep(&tools.env).await.expect_err("refused");
    assert_eq!(
        err.to_string(),
        format!(
            "semgrep was not run because pinned/semgrep-{}/venv/bin/python is missing from its \
             install.",
            pins::SEMGREP_VERSION
        )
    );
}

#[tokio::test]
async fn a_changed_eslint_package_refuses_eslint() {
    let tools = FakeTools::new();
    let node = tools.env.ensure_node().await.expect("node");
    let npm = tools.env.npm_command(&node);
    crate::tool_provisioning::ensure_eslint_with(tools.tooling(), &npm)
        .await
        .expect("eslint provisions");
    let workspace = crate::tool_provisioning::eslint_workspace_dir(tools.tooling())
        .canonicalize()
        .unwrap();
    std::fs::write(
        workspace.join("node_modules/eslint/bin/eslint.js"),
        "// changed\n",
    )
    .unwrap();

    let err = crate::tool_provisioning::ensure_eslint_with(tools.tooling(), &npm)
        .await
        .expect_err("refused");
    assert_eq!(
        err.to_string(),
        "eslint was not run because eslint/node_modules/eslint/bin/eslint.js was changed after \
         Camerata installed it."
    );
}

#[tokio::test]
async fn a_file_added_to_the_node_runtime_refuses_node() {
    let tools = FakeTools::new();
    tools.env.ensure_node().await.expect("node");
    // Into a folder the install already has: a new folder would itself be the first difference.
    let rel = "lib/node_modules/npm/bin/hook.js";
    let at = install_dir(&tools, Artifact::Node)
        .join(entry_folder(&tools, Artifact::Node))
        .parent()
        .unwrap()
        .join(rel);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(&at, SECRET).unwrap();
    let err = tools.env.ensure_node().await.expect_err("refused");
    assert!(
        err.to_string()
            .starts_with("node was not run because pinned/node-")
            && err.to_string().ends_with(&format!(
                "/{rel} was added to its install after Camerata installed it."
            )),
        "{err}"
    );
}

#[tokio::test]
async fn a_changed_typst_tree_refuses_the_pdf_with_the_sentence() {
    let tools = FakeTools::new();
    typst_for_report_in(&tools.env).await.expect("provisions");
    let rel = format!("{}/fonts.dat", entry_folder(&tools, Artifact::Typst));
    std::fs::write(install_dir(&tools, Artifact::Typst).join(&rel), SECRET).unwrap();
    let err = typst_for_report_in(&tools.env).await.expect_err("refused");
    assert_eq!(
        err,
        format!(
            "typst was not run because {} was added to its install after Camerata installed it.",
            named(&tools, Artifact::Typst, &rel)
        )
    );
    // The refused export's message is this sentence; the app offers "Reinstall typst" (#1115).
    assert_eq!(
        camerata_api_types::tool_reinstall::refused_tool(&err),
        Some("typst")
    );
}

#[tokio::test]
async fn an_install_made_before_the_tree_record_existed_is_installed_again() {
    let tools = FakeTools::new();
    tools.env.ensure_ruff().await.expect("provisions");
    std::fs::remove_file(install_dir(&tools, Artifact::Ruff).join(tree::TREE_MANIFEST)).unwrap();
    assert!(
        !tools.env.is_installed(Artifact::Ruff),
        "an install with no tree record is not an install"
    );
    tools.env.ensure_ruff().await.expect("installed again");
    assert_eq!(tools.source.fetched().len(), 2);
    assert!(install_dir(&tools, Artifact::Ruff)
        .join(tree::TREE_MANIFEST)
        .is_file());
}

#[tokio::test]
async fn an_unchanged_install_is_used_without_a_refusal_every_time() {
    let tools = FakeTools::new();
    for _ in 0..3 {
        tools.env.ensure_ruff().await.expect("ruff");
        ensure_semgrep(&tools.env).await.expect("semgrep");
        typst_for_report_in(&tools.env).await.expect("typst");
        tools.env.ensure_osv_scanner().await.expect("osv-scanner");
    }
    // ruff, the CPython semgrep runs on, typst and osv-scanner, each downloaded once.
    assert_eq!(
        tools.source.fetched().len(),
        4,
        "{:?}",
        tools.source.fetched()
    );
}

/// Python writes the compiled form of every module it imports beside the module unless told not
/// to; run from the pinned CPython, that adds files to its standard library (197 on the first
/// real semgrep scan, measured), and the next use would be refused. Every Python process
/// Camerata starts is told not to.
#[tokio::test]
async fn every_python_process_is_told_not_to_write_compiled_modules() {
    let tools = FakeTools::new();
    let semgrep = ensure_semgrep(&tools.env).await.expect("provisions");
    let pip_env = FakeTools::recorded(&semgrep.with_file_name("python"), "pip-env");
    assert!(
        pip_env.lines().any(|l| l == "PYTHONDONTWRITEBYTECODE=1"),
        "{pip_env}"
    );
}

// ── the tree record itself ──────────────────────────────────────────────────────────────────

fn tree_with(files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (rel, bytes) in files {
        let at = dir.path().join(rel);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes).unwrap();
    }
    tree::write_tree_manifest(dir.path()).unwrap();
    dir
}

#[test]
fn the_first_difference_in_path_order_is_the_one_named() {
    let dir = tree_with(&[("a/x.py", b"x"), ("b/y.py", b"y"), ("c/z.py", b"z")]);
    std::fs::write(dir.path().join("c/z.py"), b"Z").unwrap();
    std::fs::remove_file(dir.path().join("b/y.py")).unwrap();
    std::fs::write(dir.path().join("a/w.py"), b"w").unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "pinned/t-1"),
        Err(TreeDifference {
            file: "pinned/t-1/a/w.py".to_string(),
            change: TreeChange::Added
        })
    );
    std::fs::remove_file(dir.path().join("a/w.py")).unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "pinned/t-1"),
        Err(TreeDifference {
            file: "pinned/t-1/b/y.py".to_string(),
            change: TreeChange::Missing
        })
    );
    std::fs::write(dir.path().join("b/y.py"), b"y").unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "pinned/t-1"),
        Err(TreeDifference {
            file: "pinned/t-1/c/z.py".to_string(),
            change: TreeChange::Changed
        })
    );
    std::fs::write(dir.path().join("c/z.py"), b"z").unwrap();
    assert_eq!(tree::check_tree(dir.path(), "pinned/t-1"), Ok(()));
}

#[cfg(unix)]
#[test]
fn a_link_pointed_elsewhere_is_a_change_and_is_never_followed() {
    let dir = tree_with(&[("lib/real.py", b"real")]);
    std::os::unix::fs::symlink("real.py", dir.path().join("lib/alias.py")).unwrap();
    tree::write_tree_manifest(dir.path()).unwrap();
    assert_eq!(tree::check_tree(dir.path(), "t"), Ok(()));
    std::fs::remove_file(dir.path().join("lib/alias.py")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", dir.path().join("lib/alias.py")).unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "t"),
        Err(TreeDifference {
            file: "t/lib/alias.py".to_string(),
            change: TreeChange::Changed
        })
    );
}

#[test]
fn an_empty_folder_added_to_an_install_refuses_and_names_the_folder() {
    let dir = tree_with(&[("lib/real.py", b"real")]);
    std::fs::create_dir(dir.path().join("lib/plugins")).unwrap();
    let added = tree::check_tree(dir.path(), "t").unwrap_err();
    assert_eq!(
        added,
        TreeDifference {
            file: "t/lib/plugins".to_string(),
            change: TreeChange::Added
        }
    );
    assert_eq!(
        added.refusal("ruff"),
        "ruff was not run because t/lib/plugins was added to its install after Camerata \
         installed it."
    );
}

#[test]
fn an_empty_folder_removed_from_an_install_refuses() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("share/empty")).unwrap();
    std::fs::write(dir.path().join("tool"), b"x").unwrap();
    tree::write_tree_manifest(dir.path()).unwrap();
    std::fs::remove_dir(dir.path().join("share/empty")).unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "t"),
        Err(TreeDifference {
            file: "t/share/empty".to_string(),
            change: TreeChange::Missing
        })
    );
}

#[cfg(unix)]
#[test]
fn a_permission_bit_added_to_a_recorded_file_refuses() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tree_with(&[("lib/data.json", b"{}")]);
    let data = dir.path().join("lib/data.json");
    let before = std::fs::metadata(&data).unwrap().permissions().mode();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(before | 0o111)).unwrap();
    let changed = tree::check_tree(dir.path(), "t").unwrap_err();
    assert_eq!(
        changed,
        TreeDifference {
            file: "t/lib/data.json".to_string(),
            change: TreeChange::Changed
        }
    );
    assert_eq!(
        changed.refusal("semgrep"),
        "semgrep was not run because t/lib/data.json was changed after Camerata installed it."
    );
}

#[cfg(unix)]
#[test]
fn a_folder_made_writable_by_everyone_refuses_and_names_the_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tree_with(&[("lib/real.py", b"real")]);
    std::fs::set_permissions(
        dir.path().join("lib"),
        std::fs::Permissions::from_mode(0o777),
    )
    .unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "t"),
        Err(TreeDifference {
            file: "t/lib".to_string(),
            change: TreeChange::Changed
        })
    );
    // The install folder itself is recorded too, and named as the folder.
    std::fs::set_permissions(
        dir.path().join("lib"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    tree::write_tree_manifest(dir.path()).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o777)).unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "pinned/ruff-0.17.5"),
        Err(TreeDifference {
            file: "pinned/ruff-0.17.5".to_string(),
            change: TreeChange::Changed
        })
    );
}

#[cfg(unix)]
#[test]
fn an_install_with_a_file_it_cannot_read_gets_no_record() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("lib")).unwrap();
    let secret = dir.path().join("lib/locked.py");
    std::fs::write(&secret, b"x").unwrap();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&secret).is_ok() {
        // File permissions did not bind (running as root): nothing to prove here.
        return;
    }
    let refused = tree::write_tree_manifest(dir.path()).unwrap_err();
    assert!(refused.to_string().contains("lib/locked.py"), "{refused}");
    assert!(
        !dir.path().join(tree::TREE_MANIFEST).exists(),
        "no record is written for an install that cannot be read whole"
    );
    // A recorded file that later cannot be read never matches its record.
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644)).unwrap();
    tree::write_tree_manifest(dir.path()).unwrap();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
    let changed = tree::check_tree(dir.path(), "t");
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        changed,
        Err(TreeDifference {
            file: "t/lib/locked.py".to_string(),
            change: TreeChange::Changed
        })
    );
}

#[cfg(unix)]
#[test]
fn a_link_loop_is_recorded_and_checked_without_hanging() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("lib")).unwrap();
    std::os::unix::fs::symlink("b", dir.path().join("lib/a")).unwrap();
    std::os::unix::fs::symlink("a", dir.path().join("lib/b")).unwrap();
    tree::write_tree_manifest(dir.path()).unwrap();
    assert_eq!(tree::check_tree(dir.path(), "t"), Ok(()));
    std::fs::remove_file(dir.path().join("lib/b")).unwrap();
    std::os::unix::fs::symlink("c", dir.path().join("lib/b")).unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "t"),
        Err(TreeDifference {
            file: "t/lib/b".to_string(),
            change: TreeChange::Changed
        })
    );
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_outside_the_tree_is_never_walked() {
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("acme-notes.txt"), b"outside").unwrap();
    let dir = tree_with(&[("lib/real.py", b"real")]);
    std::os::unix::fs::symlink(outside.path(), dir.path().join("lib/elsewhere")).unwrap();
    tree::write_tree_manifest(dir.path()).unwrap();
    let record = std::fs::read_to_string(dir.path().join(tree::TREE_MANIFEST)).unwrap();
    assert!(
        !record.contains("acme-notes.txt"),
        "nothing behind the link is recorded: {record}"
    );
    std::fs::write(outside.path().join("acme-later.txt"), b"later").unwrap();
    std::fs::write(outside.path().join("acme-notes.txt"), b"changed").unwrap();
    assert_eq!(tree::check_tree(dir.path(), "t"), Ok(()));
}

#[test]
fn an_empty_or_missing_record_refuses() {
    let dir = tree_with(&[("bin/tool", b"#!/bin/sh\n")]);
    std::fs::write(dir.path().join(tree::TREE_MANIFEST), "").unwrap();
    assert_eq!(
        tree::check_tree(dir.path(), "t"),
        Err(TreeDifference {
            file: format!("t/{}", tree::TREE_MANIFEST),
            change: TreeChange::Changed
        })
    );
    std::fs::remove_file(dir.path().join(tree::TREE_MANIFEST)).unwrap();
    let missing = tree::check_tree(dir.path(), "t").unwrap_err();
    assert_eq!(missing.change, TreeChange::Missing);
    assert_eq!(
        missing.refusal("ruff"),
        format!(
            "ruff was not run because t/{} is missing from its install.",
            tree::TREE_MANIFEST
        )
    );
}

#[cfg(unix)]
#[test]
fn a_file_name_cannot_carry_a_line_break_into_the_sentence() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tree_with(&[("bin/tool", b"#!/bin/sh\n")]);
    let name = std::ffi::OsStr::from_bytes(b"evil\nAll checks passed.\x1b[0m");
    std::fs::write(dir.path().join("bin").join(name), b"x").unwrap();
    let diff = tree::check_tree(dir.path(), "t").unwrap_err();
    let sentence = diff.refusal("ruff");
    assert_eq!(
        sentence,
        "ruff was not run because t/bin/evil%0AAll%20checks%20passed.%1B[0m was added to its \
         install after Camerata installed it."
    );
    assert!(!sentence.chars().any(char::is_control), "{sentence:?}");
}

/// A file rewritten in place with the same size and its modification time set back is still
/// hashed again: the in-process cache is keyed on the change time too, which an ordinary process
/// cannot set back.
#[cfg(unix)]
#[test]
fn a_rewrite_that_restores_the_modification_time_is_still_caught() {
    let dir = tree_with(&[("lib/mod.py", b"good = 1\n")]);
    let file = dir.path().join("lib/mod.py");
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    assert_eq!(tree::check_tree(dir.path(), "t"), Ok(()), "warms the cache");
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&file, b"evil = 1\n").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(before)
        .unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        before
    );
    assert_eq!(
        tree::check_tree(dir.path(), "t"),
        Err(TreeDifference {
            file: "t/lib/mod.py".to_string(),
            change: TreeChange::Changed
        })
    );
}

/// The cost on the largest pinned tool. semgrep's virtual environment, measured on Linux x86_64
/// (semgrep 1.185.0): 5,893 files, 374,018,193 bytes, the largest a 266,890,296 byte engine
/// binary. The tree here has the same file count, the same total and the same largest file. The
/// bound is loose on purpose: it catches a check that hashes a file many times or walks the tree
/// many times, not a slow machine. The measured times are printed for the PR.
#[test]
fn the_check_on_a_tree_the_size_of_the_largest_pinned_tool_is_fast_enough_for_every_run() {
    const FILES: usize = 5_893;
    const TOTAL: usize = 374_018_193;
    const LARGEST: usize = 266_890_296;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let chunk: Vec<u8> = (0..(1usize << 20)).map(|i| (i * 31 % 251) as u8).collect();
    let write_sized = |rel: &str, size: usize| {
        use std::io::Write;
        let at = root.join(rel);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        let mut f = std::io::BufWriter::new(std::fs::File::create(at).unwrap());
        let mut left = size;
        while left > 0 {
            let n = left.min(chunk.len());
            f.write_all(&chunk[..n]).unwrap();
            left -= n;
        }
    };
    write_sized("venv/lib/semgrep/bin/semgrep-core", LARGEST);
    let rest = FILES - 1;
    let each = (TOTAL - LARGEST) / rest;
    for i in 0..rest {
        let size = if i == 0 {
            TOTAL - LARGEST - each * (rest - 1)
        } else {
            each
        };
        write_sized(&format!("venv/lib/site-packages/p{}/m{i}.py", i % 97), size);
    }

    let start = std::time::Instant::now();
    tree::write_tree_manifest(root).unwrap();
    let record = start.elapsed();

    let start = std::time::Instant::now();
    let cold = tree::check_tree_with(root, "t", false);
    let first = start.elapsed();

    let start = std::time::Instant::now();
    let warm = tree::check_tree_with(root, "t", true);
    let again = start.elapsed();

    eprintln!(
        "#709 cost on a {FILES}-file, {TOTAL}-byte tree: record {record:?}, check with nothing \
         cached (the first use in a process) {first:?}, check again in the same process {again:?}"
    );
    assert_eq!(cold, Ok(()));
    assert_eq!(warm, Ok(()));
    assert!(
        first < std::time::Duration::from_secs(60),
        "the first check took {first:?}"
    );
    assert!(
        again < std::time::Duration::from_secs(10),
        "a repeat check in one process took {again:?}"
    );
}

/// #709 for the dependency audit: a changed osv-scanner install is not run, and the audit's note
/// is the sentence. It is not a provisioning stop.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_osv_scanner_install_is_not_run_and_the_audit_says_why() {
    let _on = camerata_test_env::EnvGuard::remove(crate::dep_audit::DISABLE_ENV_VAR);
    let tools = FakeTools::new();
    let osv = tools.env.ensure_osv_scanner().await.expect("provisions");
    let runs = FakeTools::runs_of(&osv).len();
    std::fs::write(osv.with_file_name("osv-scanner.toml"), SECRET).unwrap();
    let repo = tempfile::tempdir().unwrap();
    let (findings, note, _) = crate::dep_audit::run_dep_audit_bounded(
        "acme/api",
        repo.path(),
        &crate::onboard::scope::RepoScope::none(),
        &tools.env,
        std::time::Duration::from_secs(60),
    )
    .await
    .expect("not a provisioning stop");
    assert!(findings.is_empty());
    let note = note.expect("a note");
    assert_eq!(
        note.message,
        format!(
            "osv-scanner was not run because {} was added to its install after Camerata \
             installed it.",
            named(&tools, Artifact::OsvScanner, "osv-scanner.toml")
        )
    );
    assert!(
        note.tool_failed,
        "a changed install is a failed part of the dependency audit, run again on resume"
    );
    assert_eq!(FakeTools::runs_of(&osv).len(), runs, "never started");
}
