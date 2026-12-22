//! A network step of the app in a repository's folder, and a read of its log, starts no program
//! the folder brings, and still does its work.

#![cfg(unix)]

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::project::ProjectStore;
use crate::test_git;
use crate::workspace::{self, test_seams};

const REPO: &str = "acme/app";
const BRANCH: &str = "camerata/onboard-governance";

/// Every hook git may start in a clone on a fetch, a pull or a push.
const HOOKS: [&str; 6] = [
    "pre-push",
    "reference-transaction",
    "post-merge",
    "post-checkout",
    "pre-auto-gc",
    "update",
];

fn made_up_token() -> String {
    format!("made-up-{:x}", std::process::id())
}

/// A clone of a local bare remote, laid out as the workspace folder has it.
struct Fixture {
    tmp: tempfile::TempDir,
    token: String,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let at = Self {
            tmp,
            token: made_up_token(),
        };
        let seed = at.tmp.path().join("seed");
        test_git::init_repo_with_origin(
            &seed,
            "https://github.com/acme/app.git",
            &[("a.txt", "one\n")],
        );
        std::fs::create_dir_all(at.remote().parent().unwrap()).unwrap();
        let bare = at.remote();
        test_git::git(
            at.tmp.path(),
            &["clone", "-q", "--bare", "seed", &bare.to_string_lossy()],
        );
        std::fs::create_dir_all(at.clone().parent().unwrap()).unwrap();
        test_git::git(
            at.tmp.path(),
            &[
                "clone",
                "-q",
                &bare.to_string_lossy(),
                &at.clone().to_string_lossy(),
            ],
        );
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
        ] {
            test_git::git(&at.clone(), &["config", key, value]);
        }
        at
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().join("work")
    }

    fn clone(&self) -> PathBuf {
        self.root().join(REPO)
    }

    fn remote(&self) -> PathBuf {
        self.tmp.path().join("remotes/acme/app.git")
    }

    /// Where a planted program writes how it was started and what it read.
    fn marker(&self) -> PathBuf {
        self.tmp.path().join("ran")
    }

    /// The address the app gives git, answered by `to` instead.
    fn github_is(&self, to: &str) -> test_seams::RewriteGuard {
        let from = workspace::authed_url("", &self.token).replace(".git", "");
        test_seams::rewrite_remote(&from, to)
    }

    fn program(&self, file: &Path) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let marker = self.marker();
        std::fs::write(
            file,
            format!(
                "#!/bin/sh\necho \"$0 $@\" >> '{0}'\ncat >> '{0}'\n",
                marker.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Plant every hook, in the clone's own hooks folder or in one its configuration names.
    fn plant_hooks(&self, named_by_config: bool) {
        let folder = if named_by_config {
            test_git::git(&self.clone(), &["config", "core.hooksPath", "tools"]);
            self.clone().join("tools")
        } else {
            self.clone().join(".git/hooks")
        };
        for hook in HOOKS {
            self.program(&folder.join(hook));
        }
    }

    fn assert_nothing_ran(&self, label: &str) {
        let ran = std::fs::read_to_string(self.marker()).unwrap_or_default();
        assert!(
            ran.is_empty(),
            "{label}: the repository's program ran: {ran}"
        );
        assert_no_file_holds(self.tmp.path(), &self.token, label);
    }

    fn on_remote(&self, branch: &str) -> bool {
        let at = format!("refs/heads/{branch}");
        !test_git::git(&self.remote(), &["for-each-ref", &at]).is_empty()
    }

    /// Run one step by name. A push that the remote refuses is an error that says so.
    async fn step(&self, step: &str) -> anyhow::Result<()> {
        let (clone, token) = (self.clone(), self.token.as_str());
        let projects = own_project();
        match step {
            "apply" => workspace::apply_local(
                &projects,
                &clone,
                REPO,
                None,
                BRANCH,
                &[("docs/AGENTS.md".to_string(), "the rules\n".to_string())],
                "rules",
                token,
                true,
                true,
            )
            .await
            .map(drop),
            "push" => workspace::push_branch(&projects, &clone, REPO, BRANCH, token).await,
            "ship" => workspace::ship(&projects, REPO, BRANCH, "t", "b", &self.root(), token)
                .await
                .map(drop),
            "pull" => workspace::pull_branch(&clone, REPO, "main", token)
                .await
                .map(drop),
            "fetch" => workspace::fetch_branch(&clone, REPO, "main", token).await,
            "fetch all" => workspace::fetch_all(&clone, REPO, token).await.map(drop),
            "update" => {
                let out = workspace::clone_or_pull(&self.root(), REPO, token).await;
                anyhow::ensure!(out.cloned, "{}", out.detail);
                Ok(())
            }
            other => panic!("no step {other}"),
        }
    }

    /// A commit on the remote's main that the clone does not have.
    fn remote_moves_on(&self) {
        let seed = self.tmp.path().join("seed");
        test_git::write_file(&seed, "b.txt", "two\n");
        test_git::commit_all(&seed, "next");
        let bare = self.remote();
        test_git::git(&seed, &["push", "-q", &bare.to_string_lossy(), "main"]);
    }
}

fn own_project() -> ProjectStore {
    let projects = ProjectStore::new();
    let project = projects
        .create("Acme tools", vec![REPO.to_string()])
        .unwrap();
    projects
        .set_client_engagement(&project.id, false, false)
        .unwrap();
    projects
}

fn assert_no_file_holds(dir: &Path, token: &str, label: &str) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            assert_no_file_holds(&path, token, label);
        } else {
            let bytes = std::fs::read(&path).unwrap_or_default();
            let held = bytes.windows(token.len()).any(|w| w == token.as_bytes());
            assert!(!held, "{label}: {} holds the token", path.display());
        }
    }
}

/// Every push, with hooks in both places and with none: the branch reaches the remote, no hook
/// runs and the token is in no file.
#[tokio::test]
async fn a_push_starts_no_hook_of_the_repository() {
    for step in ["apply", "push", "ship"] {
        for hooks in [None, Some(false), Some(true)] {
            let label = format!("{step}, hooks {hooks:?}");
            let at = Fixture::new();
            let _github = at.github_is(&format!("{}/remotes/", at.tmp.path().display()));
            if step != "apply" {
                test_git::git(&at.clone(), &["branch", BRANCH]);
            }
            if step == "ship" {
                // The remote refuses, so the step ends at its push and asks GitHub for no PR.
                let refuse = at.remote().join("hooks/pre-receive");
                std::fs::create_dir_all(refuse.parent().unwrap()).unwrap();
                std::fs::write(&refuse, "#!/bin/sh\necho arrived >&2\nexit 1\n").unwrap();
                std::fs::set_permissions(&refuse, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            if let Some(named_by_config) = hooks {
                at.plant_hooks(named_by_config);
            }
            let done = at.step(step).await;
            at.assert_nothing_ran(&label);
            if step == "ship" {
                let why = done.expect_err("refused by the remote").to_string();
                assert!(why.contains("arrived"), "{label}: {why}");
            } else {
                done.unwrap_or_else(|e| panic!("{label}: {e}"));
                assert!(at.on_remote(BRANCH), "{label}: not pushed");
            }
        }
    }
}

/// The steps that bring commits in do so and start no hook either.
#[tokio::test]
async fn a_fetch_or_pull_starts_no_hook_of_the_repository() {
    for step in ["pull", "fetch", "fetch all", "update"] {
        for named_by_config in [false, true] {
            let label = format!("{step}, named by config {named_by_config}");
            let at = Fixture::new();
            let _github = at.github_is(&format!("{}/remotes/", at.tmp.path().display()));
            at.remote_moves_on();
            at.plant_hooks(named_by_config);
            at.step(step)
                .await
                .unwrap_or_else(|e| panic!("{label}: {e}"));
            at.assert_nothing_ran(&label);
            if ["pull", "update"].contains(&step) {
                assert!(at.clone().join("b.txt").exists(), "{label}: not updated");
            }
        }
    }
}

/// A web server that refuses every sign-in, so git tells the credential helpers to forget it.
fn refusing_server() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut head = [0u8; 4096];
            let _ = stream.read(&mut head);
            let _ = stream.write_all(
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\n\
                  Content-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    format!("127.0.0.1:{port}")
}

/// A sign-in program the repository's own configuration names is not told about a sign-in,
/// whether it is named for every address or for this one.
#[tokio::test]
async fn a_network_step_starts_no_sign_in_program_of_the_repository() {
    let host = refusing_server();
    for step in [
        "apply",
        "push",
        "ship",
        "pull",
        "fetch",
        "fetch all",
        "update",
    ] {
        for key in [
            "credential.helper".to_string(),
            format!("credential.http://{host}.helper"),
            "core.askPass".to_string(),
        ] {
            let label = format!("{step}, {key}");
            let at = Fixture::new();
            let _github = at.github_is(&format!("http://x-access-token:{}@{host}/", at.token));
            if step != "apply" {
                test_git::git(&at.clone(), &["branch", BRANCH]);
            }
            let helper = at.tmp.path().join("helper");
            at.program(&helper);
            test_git::git(&at.clone(), &["config", &key, &helper.to_string_lossy()]);
            let done = at.step(step).await;
            assert!(
                done.is_err() || step == "update",
                "{label}: the server refuses every sign-in"
            );
            at.assert_nothing_ran(&label);
        }
    }
}

/// The log of a repository whose newest commit is signed is read without the signature program its
/// own configuration names, and so is a pull of that commit.
#[tokio::test]
async fn the_log_and_a_pull_start_no_signature_program_of_the_repository() {
    let at = Fixture::new();
    let _github = at.github_is(&format!("{}/remotes/", at.tmp.path().display()));
    let checker = at.tmp.path().join("checker");
    at.program(&checker);
    let seed = at.tmp.path().join("seed");
    test_git::write_file(&seed, "b.txt", "two\n");
    test_git::commit_all(&seed, "next");
    let plain = test_git::git(&seed, &["cat-file", "commit", "HEAD"]);
    let (head, message) = plain.split_once("\n\n").unwrap();
    let signature = "gpgsig -----BEGIN PGP SIGNATURE-----\n \n AAAA\n -----END PGP SIGNATURE-----";
    test_git::write_file(
        at.tmp.path(),
        "signed",
        &format!("{head}\n{signature}\n\n{message}\n"),
    );
    let signed = test_git::git(&seed, &["hash-object", "-t", "commit", "-w", "../signed"]);
    let bare = at.remote();
    test_git::git(
        &seed,
        &[
            "push",
            "-q",
            &bare.to_string_lossy(),
            &format!("{signed}:refs/heads/main"),
        ],
    );
    for (key, value) in [
        ("log.showSignature", "true"),
        ("merge.verifySignatures", "true"),
        ("gpg.program", &*checker.to_string_lossy()),
    ] {
        test_git::git(&at.clone(), &["config", key, value]);
    }

    at.step("pull").await.unwrap();
    let log = workspace::git_log(&at.clone(), 5).await.unwrap();

    at.assert_nothing_ran("log and pull");
    assert_eq!(log.len(), 2, "{log:?}");
}
