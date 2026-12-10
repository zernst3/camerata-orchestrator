#![allow(clippy::unwrap_used)]
//! `camerata repo-health` (#834): the app's repo health on the command line. Each project's repos
//! are resolved the way the app resolves them, from the app's own store; a saved local folder that
//! is inside its repository, not its root (a folder saved before #788), shows as needing
//! attention, naming the root and how to fix it, and the command exits non zero. Every folder is a
//! temporary one.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Folders {
    _root: tempfile::TempDir,
    data: PathBuf,
    state: PathBuf,
    home: PathBuf,
    /// The clone of `acme/widgets`, with a `src/api` folder inside.
    clone: PathBuf,
}

/// A git repository at `dir` (no commits needed) whose origin is `origin`.
fn repo_at(dir: &Path, origin: &str) {
    std::fs::create_dir_all(dir).unwrap();
    for args in [vec!["init", "-q"], vec!["remote", "add", "origin", origin]] {
        let out = Command::new("git")
            .args(&args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }
}

/// The app's store with project "Acme Portal" holding `acme/widgets`, whose saved local folder is
/// `saved(clone)`.
fn folders(saved: impl Fn(&Path) -> PathBuf) -> (Folders, String) {
    let root = tempfile::tempdir().unwrap();
    let clone = root.path().join("acme-widgets");
    repo_at(&clone, "https://github.com/acme/widgets.git");
    std::fs::create_dir_all(clone.join("src/api")).unwrap();
    let clone = std::fs::canonicalize(&clone).unwrap();
    let f = Folders {
        data: root.path().join("data"),
        state: root.path().join("state"),
        home: root.path().join("home"),
        clone,
        _root: root,
    };
    for d in [&f.data, &f.state, &f.home] {
        std::fs::create_dir_all(d).unwrap();
    }
    // The app's own stores in its data folder, as the app keeps them.
    let store = f.data.join("camerata");
    std::fs::create_dir_all(&store).unwrap();
    let projects = camerata_server::project::ProjectStore::load_or_new(store.join("projects.json"));
    let project = projects
        .create("Acme Portal", vec!["acme/widgets".to_string()])
        .unwrap();
    // Written straight into the settings, the way a build before #788 could save it: the app's
    // routes refuse a subfolder now.
    let settings =
        camerata_server::settings::SettingsStore::load_or_new(store.join("settings.json"));
    settings.set_repo_path(
        "acme/widgets",
        Some(saved(&f.clone).to_string_lossy().into_owned()),
    );
    (f, project.id)
}

fn camerata(f: &Folders, args: &[&str]) -> Output {
    camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .current_dir(&f.state)
        .env("CAMERATA_STATE_DIR", &f.state)
        .env("CAMERATA_DATA_DIR", &f.data)
        .env("HOME", &f.home)
        .args(args)
        .output()
        .expect("the binary runs")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn a_saved_subfolder_needs_attention_naming_the_root_and_the_fix() {
    let (f, project) = folders(|clone| clone.join("src/api"));
    let sub = f.clone.join("src/api");

    let out = camerata(&f, &["repo-health"]);

    let said = text(&out);
    assert_eq!(
        out.status.code(),
        Some(1),
        "needs attention exits 1: {said}"
    );
    assert!(said.contains(&format!("Acme Portal ({project})")), "{said}");
    assert!(
        said.contains(&format!(
            "acme/widgets: needs attention. The saved folder {} is inside the repository at {}, \
             not its root. To fix it, open Acme Portal in the app, click Resolve\u{2026} for \
             acme/widgets under Rules, repo health, and pick {}.",
            sub.display(),
            f.clone.display(),
            f.clone.display()
        )),
        "{said}"
    );
    assert!(
        said.contains("An inspection refuses this repository until it is resolved."),
        "{said}"
    );
}

#[test]
fn the_json_names_the_root() {
    let (f, project) = folders(|clone| clone.join("src/api"));

    let out = camerata(&f, &["repo-health", "--project", &project, "--json"]);

    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let v: serde_json::Value = serde_json::from_str(&said).expect("JSON on stdout");
    let row = &v[0]["repos"][0];
    assert_eq!(v[0]["id"], project.as_str(), "{v}");
    assert_eq!(row["repo"], "acme/widgets", "{v}");
    assert_eq!(row["resolved"], false, "{v}");
    assert_eq!(row["code"], "not_repo_root", "{v}");
    assert_eq!(row["root"], f.clone.to_string_lossy().as_ref(), "{v}");
}

#[test]
fn the_saved_root_is_healthy_and_exits_zero() {
    let (f, _) = folders(Path::to_path_buf);

    let out = camerata(&f, &["repo-health"]);

    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(
        said.contains(&format!("acme/widgets: {}", f.clone.display())),
        "{said}"
    );
    assert!(!said.contains("needs attention"), "{said}");
}

#[test]
fn an_unknown_project_is_refused() {
    let (f, _) = folders(Path::to_path_buf);

    let out = camerata(&f, &["repo-health", "--project", "proj-404"]);

    let said = text(&out);
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(
        said.contains("camerata repo-health: there is no project proj-404 in the app."),
        "{said}"
    );
}
