//! #788 round 2: the edge behaviors the docs claim, pinned against a gitoxide upgrade. A folder
//! the rule cannot be checked on is refused (fail closed); a symlink is judged by the folder it
//! points at; a folder whose `.git` is a file (a submodule or a linked worktree) is its own root.

use super::*;

/// A folder at `dir` whose `.git` is a file pointing at `gitdir`.
fn git_file_at(dir: &Path, gitdir: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(".git"), format!("gitdir: {gitdir}\n")).unwrap();
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_folder_the_rule_cannot_read_is_refused_and_nothing_is_saved() {
    let fx = known_repository();
    let before = saved(&fx);
    // A `.git` file whose target is not there: git cannot tell which repository this is.
    let broken = fx.root.path().join("acme-broken");
    git_file_at(
        &broken,
        &fx.root.path().join("missing/.git").to_string_lossy(),
    );

    let (_, found) = post(
        &fx.state,
        "/api/git/detect-repo",
        json!({ "path": broken.to_string_lossy() }),
    )
    .await;
    assert_eq!(found["ok"], false, "{found}");
    assert_eq!(found["code"], UNCHECKED, "{found}");
    let message = found["message"].as_str().unwrap_or_default();
    assert!(
        message.starts_with("This folder can't be used: could not tell which repository")
            && message.ends_with('.')
            && !message.ends_with(".."),
        "the refusal says why in one sentence: {message}"
    );

    let (_, set) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": broken.to_string_lossy(), "confirm": true }),
    )
    .await;
    assert_eq!(set["ok"], false, "{set}");
    assert_eq!(set["code"], UNCHECKED, "{set}");
    assert_eq!(
        saved(&fx),
        before,
        "a folder that could not be checked was saved"
    );
}

#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_symlink_to_a_subfolder_is_refused_naming_the_real_root() {
    let fx = known_repository();
    let link = fx.root.path().join("api-shortcut");
    std::os::unix::fs::symlink(fx.clone.join("src/api"), &link).unwrap();
    let (_, body) = post(
        &fx.state,
        "/api/git/detect-repo",
        json!({ "path": link.to_string_lossy() }),
    )
    .await;
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["code"], INSIDE_REPOSITORY, "{body}");
    assert_eq!(body["repo"], "acme/widgets", "{body}");
    assert_eq!(
        body["root"],
        fx.clone.to_string_lossy().as_ref(),
        "the root named is the real folder, not the link's: {body}"
    );
}

#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_symlink_to_a_repositorys_own_folder_is_accepted() {
    let fx = known_repository();
    let link = fx.root.path().join("widgets-shortcut");
    std::os::unix::fs::symlink(&fx.clone, &link).unwrap();
    let (_, body) = post(
        &fx.state,
        "/api/git/detect-repo",
        json!({ "path": link.to_string_lossy() }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(body["repo"], "acme/widgets", "{body}");

    // Saving the link for the same repository is the same folder: no confirm.
    let (_, set) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": link.to_string_lossy() }),
    )
    .await;
    assert_eq!(set["ok"], true, "{set}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_folder_whose_git_is_a_file_is_its_own_root() {
    let fx = known_repository();
    // The shape `git submodule add` leaves: the submodule's git folder lives in the outer
    // repository's `.git/modules`, and the submodule's own folder has a `.git` file pointing there.
    let module = fx.clone.join("vendor/acme-gauges");
    let store = fx.clone.join(".git/modules/acme-gauges");
    let scratch = fx.root.path().join("scratch-gauges");
    repo_at(&scratch, "https://github.com/acme/gauges.git");
    std::fs::create_dir_all(store.parent().unwrap()).unwrap();
    std::fs::rename(scratch.join(".git"), &store).unwrap();
    let mut config = std::fs::OpenOptions::new()
        .append(true)
        .open(store.join("config"))
        .unwrap();
    writeln!(config, "[core]\n\tworktree = ../../../vendor/acme-gauges").unwrap();
    git_file_at(&module, "../../.git/modules/acme-gauges");

    let (_, body) = post(
        &fx.state,
        "/api/git/detect-repo",
        json!({ "path": module.to_string_lossy() }),
    )
    .await;
    assert_eq!(body["ok"], true, "a submodule is its own root: {body}");
    assert_eq!(body["repo"], "acme/gauges", "{body}");
    assert_eq!(enclosing_root_blocking(&module), Ok(None));
}
