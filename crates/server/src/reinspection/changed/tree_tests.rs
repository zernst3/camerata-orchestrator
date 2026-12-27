//! #421: whether a folder is the code of its commit. Each case changes something in the folder that
//! was never committed. Made-up repositories; no model.

use super::super::tests::{code, limits, Repo};
use super::super::{choose, NotChosen, Purpose, RepoChoice};
use crate::test_git::git;

/// Five source files and two lockfiles. The later commit changed `src/a.rs` and the lockfiles.
fn repo() -> Repo {
    let mut repo = Repo::new("acme/app");
    repo.put("Cargo.lock", "version = 3\n");
    repo.put("yarn.lock", "# yarn lockfile v1\n");
    repo.earlier = repo.commit();
    repo.put("Cargo.lock", "version = 4\n");
    repo.put("yarn.lock", "# yarn lockfile v1\n\n");
    repo.put("src/a.rs", "fn other() {}\n");
    repo.commit();
    repo
}

async fn chosen(repo: &Repo) -> Result<RepoChoice, NotChosen> {
    let choice = choose(&[repo.compared()], &Purpose::ChangedCode, &limits()).await;
    choice.map(|mut chosen| chosen.remove(0).choice)
}

/// The folder is refused, and `path` is the first file named.
async fn refused_for(repo: &Repo, path: &str, what: &str) {
    let why = match chosen(repo).await {
        Err(why) => why.to_string(),
        Ok(choice) => panic!("{what}: accepted, {:?} {:?}", choice.files, choice.left_out),
    };
    let start = "acme/app: The folder has changes that are not in the commit: ";
    let named = why
        .strip_prefix(start)
        .unwrap_or_else(|| panic!("{what}: {why}"));
    let first = named.split([',', ' ']).next().unwrap_or_default();
    assert_eq!(first.trim_end_matches('.'), path, "{what}: {why}");
}

/// The folder is accepted: one file to read, and the lockfiles are named as not read.
async fn accepted(repo: &Repo, what: &str) {
    let choice = chosen(repo).await.unwrap_or_else(|e| panic!("{what}: {e}"));
    let read: Vec<_> = choice.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(read, ["src/a.rs"], "{what}");
    assert_eq!(choice.not_chosen, 4, "{what}");
    let left: Vec<_> = choice.left_out.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(left, ["Cargo.lock", "yarn.lock"], "{what}");
    for left in &choice.left_out {
        assert_ne!(left.why, "The commit does not hold this file.", "{what}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_replaced_by_a_link_is_refused() {
    use std::os::unix::fs::symlink;
    for (path, to) in [
        ("src/b.rs", "a.rs"),
        ("src/b.rs", "nowhere.rs"),
        ("src/a.rs", "b.rs"),
    ] {
        let repo = repo();
        let at = repo.dir.path().join(path);
        std::fs::remove_file(&at).unwrap();
        symlink(to, &at).unwrap();
        refused_for(&repo, path, &format!("{path} is a link to {to}")).await;
    }
}

#[tokio::test]
async fn a_file_replaced_by_an_empty_folder_is_refused() {
    for path in ["src/a.rs", "src/b.rs"] {
        let repo = repo();
        let at = repo.dir.path().join(path);
        std::fs::remove_file(&at).unwrap();
        std::fs::create_dir(&at).unwrap();
        refused_for(&repo, path, "an empty folder").await;
    }
}

#[tokio::test]
async fn a_file_that_grew_past_the_size_limit_is_refused() {
    let repo = repo();
    repo.put("src/a.rs", &"let a = 1;\n".repeat(120_000));
    refused_for(&repo, "src/a.rs", "over the limit").await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_source_folder_replaced_by_a_link_is_refused() {
    let repo = repo();
    let root = repo.dir.path();
    let elsewhere = tempfile::tempdir().unwrap();
    let moved = elsewhere.path().join("src");
    std::fs::create_dir(&moved).unwrap();
    for name in ["a", "b", "c", "d", "e"] {
        let file = format!("{name}.rs");
        std::fs::copy(root.join("src").join(&file), moved.join(&file)).unwrap();
    }
    std::fs::remove_dir_all(root.join("src")).unwrap();
    std::os::unix::fs::symlink(&moved, root.join("src")).unwrap();
    refused_for(&repo, "src/a.rs", "the folder is a link").await;
}

#[tokio::test]
async fn a_lockfile_taken_out_of_the_index_is_still_in_the_commit() {
    let repo = repo();
    git(repo.dir.path(), &["rm", "-q", "--cached", "Cargo.lock"]);
    accepted(&repo, "Cargo.lock is not in the index").await;
}

#[tokio::test]
async fn a_source_file_taken_out_of_the_index_and_ignored_is_refused() {
    let repo = repo();
    git(repo.dir.path(), &["rm", "-q", "--cached", "src/a.rs"]);
    repo.put(".git/info/exclude", "src/a.rs\n");
    refused_for(&repo, "src/a.rs", "not in the index, ignored").await;
}

/// People write such an `.ignore` so that a search tool finds generated files.
#[tokio::test]
async fn a_file_only_git_ignores_is_not_the_code_of_the_commit() {
    let mut repo = repo();
    repo.put(".gitignore", "gen/\n");
    repo.put(".ignore", "!gen/\n");
    repo.commit();
    repo.earlier = repo.compared().commits.to;
    repo.put("gen/x.rs", &code("x", 3));
    refused_for(&repo, "gen/x.rs", "read by the walk alone").await;
}

#[tokio::test]
async fn a_file_the_repositorys_own_exclude_file_names_is_not_the_code_of_the_commit() {
    let repo = repo();
    let elsewhere = tempfile::tempdir().unwrap();
    let excludes = elsewhere.path().join("excludes");
    std::fs::write(&excludes, "src/new.rs\n").unwrap();
    let excludes = excludes.to_str().unwrap();
    git(repo.dir.path(), &["config", "core.excludesFile", excludes]);
    repo.put("src/new.rs", &code("new", 3));
    refused_for(&repo, "src/new.rs", "read by the walk alone").await;
}

/// Nothing an inspection reads differs, whatever happened to a lockfile.
#[tokio::test]
async fn a_lockfile_that_differs_is_no_reason_to_refuse() {
    let repo = repo();
    accepted(&repo, "nothing differs").await;
    repo.put("Cargo.lock", "version = 5\n");
    repo.put("web/package-lock.json", "{}\n");
    accepted(&repo, "one edited and one new").await;
    std::fs::remove_file(repo.dir.path().join("Cargo.lock")).unwrap();
    accepted(&repo, "one deleted").await;
}

/// The files of a submodule are code of another commit, so a changed one is always refused.
#[tokio::test]
async fn a_submodule_whose_folder_is_gone_is_refused() {
    let mut repo = repo();
    let root = repo.dir.path().to_path_buf();
    let link = format!("160000,{},lib", "1".repeat(40));
    git(&root, &["update-index", "--add", "--cacheinfo", &link]);
    git(&root, &["commit", "-q", "-m", "a submodule"]);
    repo.earlier = repo.compared().commits.to;
    refused_for(&repo, "lib", "no folder").await;
    std::fs::create_dir(root.join("lib")).unwrap();
    let choice = chosen(&repo).await.unwrap();
    assert_eq!(choice.sentence(), "acme/app: no changes. Not read.");
}
