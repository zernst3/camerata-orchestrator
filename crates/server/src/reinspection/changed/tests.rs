//! #421 and #450: the files of an inspection of changed code. Made-up repositories; no model.

use super::*;
use crate::onboard::scope::ScanScope;
use crate::reinspection::delivered::{
    DeliveredList, DeliveredPlace, PlaceRole, Producer, RowId, Severity,
};
use crate::test_git::{commit_all, git, init_repo, write_file};

const NOT_IN_COMMIT: &str = "The commit does not hold this file.";
const NOT_READ: &str = "An inspection does not read this file.";

/// The registry's own limits: these repositories belong to no project.
#[allow(clippy::disallowed_methods)]
pub(super) fn limits() -> Limits {
    Limits::defaults()
}

/// `n` lines that no other file has.
pub(super) fn code(name: &str, n: usize) -> String {
    (1..=n)
        .map(|i| format!("fn {name}_{i}() {{ run({i}); }}\n"))
        .collect()
}

/// A repository of five files of ten lines, `src/a.rs` to `src/e.rs`.
pub(super) struct Repo {
    pub dir: tempfile::TempDir,
    name: String,
    pub earlier: CommitId,
    excluded: RepoScope,
}

impl Repo {
    pub fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let files = ["a", "b", "c", "d", "e"].map(|f| (format!("src/{f}.rs"), code(f, 10)));
        let files = files
            .each_ref()
            .map(|(path, text)| (path.as_str(), text.as_str()));
        Self {
            earlier: CommitId::new(&init_repo(dir.path(), &files)).unwrap(),
            name: name.to_string(),
            excluded: RepoScope::none(),
            dir,
        }
    }

    pub fn put(&self, path: &str, text: &str) {
        write_file(self.dir.path(), path, text);
    }

    pub fn commit(&self) -> CommitId {
        CommitId::new(&commit_all(self.dir.path(), "work")).unwrap()
    }

    /// From the first commit to the last one.
    pub fn compared(&self) -> Compared {
        let last = git(self.dir.path(), &["rev-parse", "HEAD"]);
        Compared {
            commits: CommitPair {
                repo: self.name.clone(),
                from: self.earlier.clone(),
                to: CommitId::new(&last).unwrap(),
            },
            folder: self.dir.path().to_path_buf(),
            excluded: self.excluded.clone(),
        }
    }

    async fn choose(&self, purpose: &Purpose) -> RepoChoice {
        let repos = [self.compared()];
        let mut chosen = choose(&repos, purpose, &limits()).await.unwrap();
        chosen.remove(0).choice
    }
}

fn reasons(choice: &RepoChoice) -> Vec<(&str, String)> {
    let files = choice.files.iter();
    files
        .map(|f| (f.path.as_str(), f.reason.to_string()))
        .collect()
}

fn problem(repo: &str, path: &str, severity: Severity) -> DeliveredRow {
    DeliveredRow {
        id: RowId(path.to_string()),
        site_key: String::new(),
        list: DeliveredList::Findings,
        severity,
        kind: "defect".to_string(),
        headline: "The caller is not checked".to_string(),
        producer: Producer::Model,
        also_rules: Vec::new(),
        places: vec![DeliveredPlace {
            role: PlaceRole::Own,
            repo: repo.to_string(),
            path: path.to_string(),
            line: 1,
            rule_id: "SEC-TWO-1".to_string(),
            code: String::new(),
        }],
        carried_by: None,
        decision: None,
        engine_status: None,
    }
}

#[tokio::test]
async fn each_file_has_its_reason_and_the_rest_is_counted() {
    let repo = Repo::new("acme/app");
    repo.put("src/a.rs", &(code("a", 9) + "fn other() {}\n"));
    git(repo.dir.path(), &["mv", "src/b.rs", "src/moved.rs"]);
    std::fs::remove_file(repo.dir.path().join("src/c.rs")).unwrap();
    repo.put("src/d.rs", &code("d", 10).replace("{ run", "{\n    run"));
    repo.put("src/new.rs", &code("new", 4));
    let current = repo.commit();

    let choice = repo.choose(&Purpose::ChangedCode).await;
    assert_eq!(
        reasons(&choice),
        [
            ("src/a.rs", "changed".to_string()),
            ("src/d.rs", "changed, whitespace only".to_string()),
            ("src/moved.rs", "renamed from src/b.rs".to_string()),
            ("src/new.rs", "new".to_string()),
        ]
    );
    assert_eq!(choice.removed, ["src/c.rs"]);
    assert_eq!(choice.not_chosen, 1, "src/e.rs");
    assert_eq!(
        (choice.commits.to.clone(), choice.left_out.len()),
        (current, 0)
    );

    let lines = |reason: &str| {
        let part = choice.size.by_reason.iter().find(|b| b.reason == reason);
        part.map(|b| (b.amount.files, b.amount.lines))
    };
    assert_eq!(lines("changed"), Some((1, 10)));
    assert_eq!(lines("renamed"), Some((1, 10)));
    assert_eq!(lines("new"), Some((1, 4)));
    assert_eq!(lines("changed, whitespace only"), Some((1, 20)));
    assert_eq!(
        choice.size.chosen(),
        size::Amount {
            files: 4,
            lines: 44
        }
    );
    assert_eq!(
        choice.size.whole,
        size::Amount {
            files: 5,
            lines: 54
        }
    );
    assert_eq!(choice.sentence(), "acme/app: 4 files, 44 lines.");
}

#[tokio::test]
async fn an_earlier_problem_counts_after_the_fixes_and_its_file_is_followed() {
    let repo = Repo::new("acme/app");
    git(repo.dir.path(), &["mv", "src/b.rs", "src/moved.rs"]);
    std::fs::remove_file(repo.dir.path().join("src/c.rs")).unwrap();
    repo.commit();
    let rows = [
        problem("acme/app", "src/a.rs", Severity::Critical),
        problem("acme/app", "src/b.rs", Severity::High),
        problem("acme/app", "src/c.rs", Severity::High),
        problem("acme/app", "src/d.rs", Severity::Medium),
        problem("acme/other", "src/e.rs", Severity::High),
        problem("acme/app", "", Severity::High),
    ];
    let choice = repo
        .choose(&Purpose::AfterFixes(HoldingFiles::of(&rows)))
        .await;
    assert_eq!(
        reasons(&choice),
        [
            (
                "src/a.rs",
                "holds an original critical or high problem".to_string()
            ),
            ("src/moved.rs", "renamed from src/b.rs".to_string()),
        ]
    );
    assert_eq!(choice.removed, ["src/c.rs"]);

    let monthly = repo.choose(&Purpose::ChangedCode).await;
    assert_eq!(reasons(&monthly).len(), 1, "only the changed file");
}

#[tokio::test]
async fn a_changed_file_no_inspection_reads_is_named_with_the_reason() {
    let mut repo = Repo::new("acme/app");
    repo.excluded = ScanScope::from_patterns(&["app/src/private/**".to_string()])
        .unwrap()
        .for_repo("acme/app");
    repo.put(
        "src/api.gen.rs",
        "// Code generated by a tool. DO NOT EDIT.\nfn x() {}\n",
    );
    repo.put("node_modules/lib/index.js", "module.exports = 1;\n");
    repo.put("src/private/key.rs", "fn key() {}\n");
    std::fs::write(
        repo.dir.path().join("logo.png"),
        [137u8, 80, 78, 71, 0, 1, 2],
    )
    .unwrap();
    repo.commit();
    let choice = repo.choose(&Purpose::ChangedCode).await;
    assert!(choice.files.is_empty(), "{:?}", choice.files);
    let named: Vec<&str> = choice.left_out.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(
        named,
        [
            "logo.png",
            "node_modules/lib/index.js",
            "src/api.gen.rs",
            "src/private/key.rs"
        ]
    );
    for left in &choice.left_out {
        assert_ne!(left.why, NOT_IN_COMMIT, "{}", left.path);
    }
    assert_eq!(
        choice.sentence(),
        "acme/app: no changes in files an inspection reads. Not read."
    );
    assert_eq!(choice.size.full_is_better(size::FULL_ABOVE_PERCENT), None);
}

/// The walk of the folder leaves these out without a reason of its own.
#[cfg(unix)]
#[tokio::test]
async fn a_file_that_is_there_is_never_said_to_be_missing() {
    let repo = Repo::new("acme/app");
    let root = repo.dir.path();
    repo.put("Cargo.lock", "version = 4\n");
    repo.put("yarn.lock", "# yarn lockfile v1\n");
    repo.put("dist/app.js.map", "{\"version\": 3}\n");
    repo.put("target/out.o", "binary");
    std::fs::write(root.join("logo.png"), [137u8, 80, 78, 71, 13, 10]).unwrap();
    std::fs::create_dir_all(root.join("node_modules")).unwrap();
    std::os::unix::fs::symlink("../src", root.join("node_modules/own")).unwrap();
    // Only Linux takes a file name that is not text.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::OsStr::from_bytes(b"src/caf\xe9.rs");
        std::fs::write(root.join(name), "fn x() {}\n").unwrap();
    }
    repo.commit();
    let choice = repo.choose(&Purpose::ChangedCode).await;
    let expected = if cfg!(target_os = "linux") { 7 } else { 6 };
    let all: Vec<_> = choice.left_out.iter().map(|l| (&l.path, &l.why)).collect();
    assert_eq!(all.len(), expected, "{all:?} {:?}", choice.files);
    assert!(all.iter().all(|(_, why)| *why != NOT_IN_COMMIT), "{all:?}");
    let own_words = all.iter().filter(|(_, why)| *why == NOT_READ).count();
    assert!(own_words > 0, "{all:?}");
}

#[tokio::test]
async fn a_changed_binary_file_is_listed_and_a_link_that_became_a_file_is_not_removed() {
    let mut repo = Repo::new("acme/app");
    let root = repo.dir.path().to_path_buf();
    std::fs::write(root.join("data.bin"), [0u8, 1, 2]).unwrap();
    repo.put("target.txt", "src/a.rs");
    commit_all(&root, "a binary file");
    // A link, written straight into the index so that every system can make it.
    let blob = git(&root, &["hash-object", "-w", "target.txt"]);
    let link = format!("120000,{blob},src/link.rs");
    git(&root, &["update-index", "--add", "--cacheinfo", &link]);
    git(&root, &["commit", "-q", "-m", "a link"]);
    repo.earlier = CommitId::new(&git(&root, &["rev-parse", "HEAD"])).unwrap();

    std::fs::write(root.join("data.bin"), [0u8, 1, 3]).unwrap();
    repo.put("src/link.rs", "fn linked() {}\n");
    repo.commit();
    let choice = repo.choose(&Purpose::ChangedCode).await;
    let left: Vec<_> = choice.left_out.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(left, ["data.bin"]);
    let read: Vec<_> = choice.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(read, ["src/link.rs"]);
    assert!(choice.removed.is_empty(), "{:?}", choice.removed);
}

#[tokio::test]
async fn a_high_problem_and_an_absorbed_place_count_after_the_fixes() {
    let repo = Repo::new("acme/app");
    let mut merged = problem("acme/app", "src/b.rs", Severity::High);
    let mut absorbed = merged.places[0].clone();
    absorbed.role = PlaceRole::Absorbed;
    absorbed.path = "src/d.rs".to_string();
    merged.places.push(absorbed);
    let holding = HoldingFiles::of(&[merged]);
    let choice = repo.choose(&Purpose::AfterFixes(holding)).await;
    let read: Vec<_> = choice.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(read, ["src/b.rs", "src/d.rs"]);
}

#[tokio::test]
async fn a_folder_inside_the_repository_is_refused() {
    let repo = Repo::new("acme/app");
    repo.put("src/a.rs", "fn other() {}\n");
    repo.commit();
    let mut inside = repo.compared();
    inside.folder.push("src");
    let refused = choose(&[inside], &Purpose::ChangedCode, &limits()).await;
    let why = refused.err().unwrap();
    assert!(
        matches!(
            &why,
            NotChosen::Folder {
                why: TreeRefused::NotTheRoot(_),
                ..
            }
        ),
        "{why}"
    );
    assert!(why.to_string().contains("not its root"), "{why}");
}

/// `git status` says nothing about these, so nothing can vouch for what is in the folder.
#[tokio::test]
async fn a_file_hidden_from_the_status_is_refused() {
    for flag in ["--assume-unchanged", "--skip-worktree"] {
        let repo = Repo::new("acme/app");
        git(repo.dir.path(), &["update-index", flag, "src/a.rs"]);
        repo.put("src/a.rs", "fn edited() {}\n");
        let refused = choose(&[repo.compared()], &Purpose::ChangedCode, &limits()).await;
        let why = refused.err().unwrap().to_string();
        assert!(
            why.ends_with("not in the commit: src/a.rs."),
            "{flag}: {why}"
        );
    }
}

#[tokio::test]
async fn several_repositories_are_each_compared_and_one_without_changes_says_so() {
    let (app, web) = (Repo::new("acme/app"), Repo::new("acme/web"));
    app.put("src/a.rs", "fn a() {}\n");
    app.commit();
    let repos = [app.compared(), web.compared()];
    let chosen = choose(&repos, &Purpose::ChangedCode, &limits())
        .await
        .unwrap();
    let said: Vec<String> = chosen.iter().map(|c| c.choice.sentence()).collect();
    assert_eq!(
        said,
        [
            "acme/app: 1 file, 1 line.",
            "acme/web: no changes. Not read."
        ]
    );
    let all = size::Size::sum(chosen.iter().map(|c| &c.choice.size));
    assert_eq!(all.chosen(), size::Amount { files: 1, lines: 1 });
    assert_eq!(
        all.whole,
        size::Amount {
            files: 10,
            lines: 91
        }
    );
}

#[tokio::test]
async fn a_file_whose_mode_alone_changed_is_not_read() {
    let repo = Repo::new("acme/app");
    git(repo.dir.path(), &["update-index", "--chmod=+x", "src/a.rs"]);
    git(repo.dir.path(), &["commit", "-q", "-m", "mode"]);
    git(repo.dir.path(), &["checkout", "-q", "--", "src/a.rs"]);
    let choice = repo.choose(&Purpose::ChangedCode).await;
    assert_eq!(choice.sentence(), "acme/app: no changes. Not read.");
    assert_eq!(choice.not_chosen, 5);
}

#[tokio::test]
async fn a_rewritten_history_is_refused_in_the_words_of_the_rescan() {
    let (app, mut web) = (Repo::new("acme/app"), Repo::new("acme/web"));
    let gone = "0123456789abcdef0123456789abcdef01234567";
    web.earlier = CommitId::new(gone).unwrap();
    let repos = [app.compared(), web.compared()];
    let refused = choose(&repos, &Purpose::ChangedCode, &limits()).await;
    assert_eq!(
        refused.err().unwrap().to_string(),
        format!(
            "The inspected commit {gone} of acme/web is not in this clone (history was \
             rewritten). Run a full re-inspection instead."
        )
    );
}

#[tokio::test]
async fn code_that_was_not_committed_is_refused() {
    let repo = Repo::new("acme/app");
    repo.put("src/a.rs", "fn edited() {}\n");
    let refused = choose(&[repo.compared()], &Purpose::ChangedCode, &limits()).await;
    assert_eq!(
        refused.err().unwrap().to_string(),
        "acme/app: The folder has changes that are not in the commit: src/a.rs."
    );

    git(repo.dir.path(), &["checkout", "-q", "--", "src/a.rs"]);
    std::fs::remove_file(repo.dir.path().join("src/b.rs")).unwrap();
    let repos = [repo.compared()];
    let refused = choose(&repos, &Purpose::ChangedCode, &limits()).await;
    let refused = refused.err().unwrap().to_string();
    assert!(
        refused.ends_with("not in the commit: src/b.rs."),
        "{refused}"
    );
}

#[tokio::test]
async fn a_saved_choice_reads_back_as_it_was_and_the_folder_stays_clean() {
    let repo = Repo::new("acme/app");
    git(repo.dir.path(), &["mv", "src/b.rs", "src/moved.rs"]);
    repo.commit();
    let choice = repo.choose(&Purpose::ChangedCode).await;
    let saved = serde_json::to_string(&choice).unwrap();
    assert_eq!(serde_json::from_str::<RepoChoice>(&saved).unwrap(), choice);
    assert_eq!(git(repo.dir.path(), &["status", "--porcelain"]), "");
}

#[test]
fn a_full_inspection_is_recommended_above_the_share() {
    let of = |lines| size::Size {
        by_reason: vec![size::ByReason {
            reason: "changed".to_string(),
            amount: size::Amount { files: 1, lines },
        }],
        whole: size::Amount {
            files: 9,
            lines: 1000,
        },
    };
    assert_eq!(of(600).full_is_better(60), None);
    let warning = of(601).full_is_better(60).unwrap();
    assert!(
        warning.starts_with("61 percent of the code would be read."),
        "{warning}"
    );
    assert_eq!(size::Size::default().full_is_better(60), None);
}
