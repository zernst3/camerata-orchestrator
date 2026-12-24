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

/// Every step that talks to the remote.
const STEPS: [&str; 7] = [
    "apply",
    "push",
    "ship",
    "pull",
    "fetch",
    "fetch all",
    "update",
];

fn made_up_token() -> String {
    format!("made-up-{:x}", std::process::id())
}

/// A clone of a local bare remote, laid out as the workspace folder has it.
struct Fixture {
    tmp: tempfile::TempDir,
    token: String,
    /// The step under test is the update: it asks for the address without the sign-in, and
    /// refuses a clone whose files hold the token.
    updates: bool,
}

impl Fixture {
    fn for_step(step: &str) -> Self {
        Self {
            updates: step == "update",
            ..Self::new()
        }
    }

    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let at = Self {
            tmp,
            token: made_up_token(),
            updates: false,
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

    /// The address the app gives git, answered by `to` instead. So is the address without the
    /// sign-in: the update of a clone runs in this process and keeps the token out of its address.
    fn github_is(&self, to: &str) -> test_seams::RewriteGuard {
        let sign_in = format!("x-access-token:{}@", self.token);
        // Dropping a guard forgets every pair, so only the second one is kept.
        std::mem::forget(test_seams::rewrite_remote(
            &workspace::clean_url("").replace(".git", ""),
            &to.replace(&sign_in, ""),
        ));
        let from = workspace::authed_url("", &self.token).replace(".git", "");
        test_seams::rewrite_remote(&from, to)
    }

    fn local_github(&self) -> test_seams::RewriteGuard {
        self.github_is(&format!("{}/remotes/", self.tmp.path().display()))
    }

    /// A rewrite rule in the folder's own configuration that is longer than the one that stands
    /// for GitHub here, so only the step itself can keep it from applying.
    fn rewrite_in_folder(&self, to: &str, rule: &str) {
        let prefix = if self.updates {
            workspace::clean_url("acme/a").replace(".git", "")
        } else {
            self.prefix_of_the_address()
        };
        self.config(&format!("url.{to}.{rule}"), &prefix);
    }

    fn prefix_of_the_address(&self) -> String {
        workspace::authed_url("acme/a", &self.token).replace(".git", "")
    }

    fn config(&self, key: &str, value: &str) {
        test_git::git(&self.clone(), &["config", key, value]);
    }

    fn program(&self, file: &Path) {
        let keeps_what_it_reads = format!("cat >> '{}'\n", self.marker().display());
        self.program_that(file, &keeps_what_it_reads);
    }

    /// A program that ends at once, for a place where git gives it nothing to read and waits.
    fn brief_program(&self, file: &Path) {
        self.program_that(file, "");
    }

    /// A program that leaves a mark and then does `more`.
    fn program_that(&self, file: &Path, more: &str) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            file,
            format!(
                "#!/bin/sh\necho \"$0 $@\" >> '{}'\n{more}",
                self.marker().display()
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
        self.assert_no_program_ran(label);
        assert_no_file_holds(self.tmp.path(), &self.token, label);
    }

    /// For a folder whose configuration names the token itself ([`Self::rewrite_in_folder`]).
    fn assert_no_program_ran(&self, label: &str) {
        let ran = std::fs::read_to_string(self.marker()).unwrap_or_default();
        assert!(
            ran.is_empty(),
            "{label}: the repository's program ran: {ran}"
        );
    }

    /// Forget what ran while the test set the folder up.
    fn forget_the_marks(&self) {
        let _ = std::fs::remove_file(self.marker());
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

    /// The same, and the commit claims a signature.
    fn remote_moves_on_signed(&self) {
        let seed = self.tmp.path().join("seed");
        test_git::write_file(&seed, "b.txt", "two\n");
        test_git::commit_all(&seed, "next");
        let plain = test_git::git(&seed, &["cat-file", "commit", "HEAD"]);
        let (head, message) = plain.split_once("\n\n").unwrap();
        let signature =
            "gpgsig -----BEGIN PGP SIGNATURE-----\n \n AAAA\n -----END PGP SIGNATURE-----";
        test_git::write_file(
            self.tmp.path(),
            "signed",
            &format!("{head}\n{signature}\n\n{message}\n"),
        );
        let signed = test_git::git(&seed, &["hash-object", "-t", "commit", "-w", "../signed"]);
        let bare = self.remote();
        test_git::git(
            &seed,
            &[
                "push",
                "-q",
                &bare.to_string_lossy(),
                &format!("{signed}:refs/heads/main"),
            ],
        );
    }

    /// A submodule `sub`, fetched in the clone, with a newer commit on the remote's main and one
    /// in the clone. A program is planted as every hook of the submodule's own repository.
    fn plant_submodule(&self) {
        let tmp = self.tmp.path();
        let origin = tmp.join("sub.git");
        let from = tmp.join("sub-seed");
        test_git::git(tmp, &["init", "-q", "sub-seed"]);
        test_git::write_file(&from, "s.txt", "one\n");
        test_git::commit_all(&from, "one");
        test_git::git(tmp, &["clone", "-q", "--bare", "sub-seed", "sub.git"]);
        let (seed, bare, origin) = (tmp.join("seed"), self.remote(), origin.to_string_lossy());
        fn with_file<'a>(args: &[&'a str]) -> Vec<&'a str> {
            [&["-c", "protocol.file.allow=always"], args].concat()
        }
        test_git::git(
            &seed,
            &with_file(&["submodule", "--quiet", "add", &origin, "sub"]),
        );
        test_git::commit_all(&seed, "with a submodule");
        test_git::git(&seed, &["push", "-q", &bare.to_string_lossy(), "main"]);
        test_git::git(&self.clone(), &["pull", "-q", "--ff-only"]);
        test_git::git(
            &self.clone(),
            &with_file(&["submodule", "--quiet", "update", "--init"]),
        );
        test_git::write_file(&seed.join("sub"), "s.txt", "two\n");
        test_git::commit_all(&seed.join("sub"), "two");
        test_git::git(&seed.join("sub"), &["push", "-q", "origin", "HEAD:main"]);
        test_git::commit_all(&seed, "a newer submodule");
        test_git::git(&seed, &["push", "-q", &bare.to_string_lossy(), "main"]);
        let inner = self.clone().join("sub");
        for (key, value) in [
            ("protocol.file.allow", "always"),
            ("push.default", "current"),
        ] {
            test_git::git(&inner, &["config", key, value]);
        }
        for hook in HOOKS {
            self.brief_program(&self.clone().join(".git/modules/sub/hooks").join(hook));
        }
    }

    /// The clone borrows the objects of another repository.
    fn borrow_objects(&self) {
        let lender = self.tmp.path().join("lender.git");
        test_git::git(
            self.tmp.path(),
            &["clone", "-q", "--bare", "seed", "lender.git"],
        );
        test_git::write_file(
            &self.clone(),
            ".git/objects/info/alternates",
            &format!("{}\n", lender.join("objects").display()),
        );
    }

    /// Loose objects enough for git to clean up after the next step, and inside it. Git counts the
    /// ones whose id starts with 17, and these three do.
    fn due_for_a_clean_up(&self) {
        for n in [857, 868, 1169] {
            test_git::write_file(self.tmp.path(), "blob", &format!("blob {n}\n"));
            let id = test_git::git(&self.clone(), &["hash-object", "-w", "../../../blob"]);
            assert!(id.starts_with("17"), "{id}");
        }
        for (key, value) in [
            // A newer git cleans up in another way unless it is told; an older one always does this.
            ("maintenance.strategy", "gc"),
            ("gc.auto", "1"),
            ("gc.autoDetach", "false"),
            ("gc.pruneExpire", "now"),
        ] {
            self.config(key, value);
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
    for step in STEPS {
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
    at.remote_moves_on_signed();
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

/// A local web server that answers "not found" and keeps what it was asked.
fn listening_server() -> (String, std::sync::Arc<std::sync::Mutex<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let heard = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let hears = heard.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut head = [0u8; 4096];
            let n = stream.read(&mut head).unwrap_or(0);
            hears
                .lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(&head[..n]));
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    (format!("http://127.0.0.1:{port}"), heard)
}

/// A program the folder's configuration puts in the way of a step does not run, and the step
/// still does its work.
#[tokio::test]
async fn a_network_step_starts_no_program_the_folder_puts_in_its_way() {
    type Plant = fn(&Fixture, &str);
    let plants: [(&str, Plant); 8] = [
        ("a rewritten address", |at, program| {
            at.config("protocol.ext.allow", "always");
            at.rewrite_in_folder(&format!("ext::{program} "), "insteadOf");
        }),
        ("a rewritten push address", |at, program| {
            at.config("protocol.ext.allow", "always");
            at.rewrite_in_folder(&format!("ext::{program} "), "pushInsteadOf");
        }),
        ("submodules, for a fetch", |at, _| {
            at.plant_submodule();
            at.config("fetch.recurseSubmodules", "true");
        }),
        ("submodules, for every step", |at, _| {
            at.plant_submodule();
            at.config("submodule.recurse", "true");
        }),
        ("one submodule", |at, _| {
            at.plant_submodule();
            at.config("submodule.sub.fetchRecurseSubmodules", "true");
        }),
        ("submodules, for a push", |at, _| {
            at.plant_submodule();
            let inner = at.clone().join("sub");
            test_git::write_file(&inner, "s.txt", "mine\n");
            test_git::git(&inner, &["checkout", "-q", "-b", "mine"]);
            test_git::commit_all(&inner, "mine");
            test_git::commit_all(&at.clone(), "my submodule");
            at.config("push.recurseSubmodules", "on-demand");
        }),
        ("borrowed objects", |at, program| {
            at.borrow_objects();
            at.config("core.alternateRefsCommand", program);
        }),
        ("the clean-up", |at, program| {
            at.due_for_a_clean_up();
            at.config("gc.recentObjectsHook", program);
        }),
    ];
    let mut ran = Vec::new();
    for (name, plant) in plants {
        for step in ["apply", "push", "pull", "fetch", "fetch all", "update"] {
            let pushes = ["apply", "push"].contains(&step);
            if name == "submodules, for a push" && !pushes {
                continue;
            }
            let label = format!("{step}, {name}");
            let at = Fixture::for_step(step);
            let _github = at.local_github();
            let program = at.tmp.path().join("program");
            at.brief_program(&program);
            plant(&at, &program.to_string_lossy());
            if step == "push" {
                test_git::git(&at.clone(), &["branch", BRANCH]);
            }
            at.remote_moves_on();
            at.forget_the_marks();
            let done = at.step(step).await;
            if at.marker().exists() {
                ran.push(label);
                continue;
            }
            done.unwrap_or_else(|e| panic!("{label}: {e}"));
            match step {
                "apply" | "push" => assert!(at.on_remote(BRANCH), "{label}: not pushed"),
                "pull" | "update" => {
                    assert!(at.clone().join("b.txt").exists(), "{label}: not updated");
                }
                _ => {}
            }
        }
    }
    assert!(ran.is_empty(), "a program ran in: {ran:#?}");
}

/// The address of a step, with the sign-in in it, goes to no other server the folder names, and
/// no such server is asked for anything.
#[tokio::test]
async fn a_network_step_asks_no_other_server_the_folder_names() {
    let mut asked = Vec::new();
    for step in ["apply", "push", "pull", "fetch", "fetch all", "update"] {
        for key in ["insteadOf", "pushInsteadOf", "fetch.bundleURI"] {
            let label = format!("{step}, {key}");
            let at = Fixture::for_step(step);
            let _github = at.local_github();
            let (other, heard) = listening_server();
            if key == "fetch.bundleURI" {
                at.config(key, &format!("{other}/bundle"));
            } else {
                at.rewrite_in_folder(&format!("{other}/"), key);
            }
            if step == "push" {
                test_git::git(&at.clone(), &["branch", BRANCH]);
            }
            let done = at.step(step).await;
            if !heard.lock().unwrap().is_empty() {
                asked.push(label);
                continue;
            }
            done.unwrap_or_else(|e| panic!("{label}: {e}"));
        }
    }
    assert!(
        asked.is_empty(),
        "the other server was asked in: {asked:#?}"
    );
}

/// A folder that decides how the connection is made gets no step, and the error says which
/// setting. One that only sets sizes and times does.
#[tokio::test]
async fn a_folder_that_sets_how_the_connection_is_made_gets_no_step() {
    for step in STEPS {
        for key in [
            "http.proxy",
            "http.https://github.com/.proxy",
            "http.sslVerify",
        ] {
            let label = format!("{step}, {key}");
            let at = Fixture::new();
            let _github = at.github_is("http://github.invalid/");
            let (other, heard) = listening_server();
            at.config(
                key,
                if key == "http.sslVerify" {
                    "false"
                } else {
                    &other
                },
            );
            if key == "http.sslVerify" {
                at.config("http.proxy", &other);
            }
            if step != "apply" {
                test_git::git(&at.clone(), &["branch", BRANCH]);
            }
            let done = at.step(step).await;
            assert_eq!(*heard.lock().unwrap(), "", "{label}");
            if step != "update" {
                let why = done.expect_err(&label).to_string();
                assert!(why.contains("the folder's own git configuration sets http."));
                assert!(!why.contains(&at.token), "{label}: {why}");
            }
        }
    }
    let at = Fixture::new();
    let _github = at.local_github();
    at.config("http.postBuffer", "524288000");
    at.config("http.https://github.com/.extraHeader", "X-A: b");
    at.step("fetch").await.unwrap();
}

/// A folder whose configuration keeps its files in another folder is neither updated nor written.
#[tokio::test]
async fn a_folder_that_keeps_its_files_elsewhere_gets_no_step() {
    for step in STEPS {
        let at = Fixture::new();
        let _github = at.local_github();
        let elsewhere = at.tmp.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        if step != "apply" {
            test_git::git(&at.clone(), &["branch", BRANCH]);
        }
        at.remote_moves_on();
        at.config("core.worktree", &elsewhere.to_string_lossy());
        let done = at.step(step).await;
        let written: Vec<_> = std::fs::read_dir(&elsewhere).unwrap().flatten().collect();
        assert!(written.is_empty(), "{step}: {written:?}");
        assert!(step == "update" || done.is_err(), "{step}");
        // Named, but as the folder itself: nothing is in the way.
        at.config("core.worktree", &at.clone().to_string_lossy());
        test_git::git(&at.clone(), &["checkout", "-q", "-f", "main"]);
        if step != "ship" {
            at.step(step).await.unwrap();
        }
    }
}

/// A signing program in the second configuration file a repository can have is not run either.
#[tokio::test]
async fn a_commit_starts_no_signing_program_of_the_worktree_configuration() {
    let at = Fixture::new();
    let _github = at.local_github();
    let signer = at.tmp.path().join("signer");
    at.brief_program(&signer);
    at.config("extensions.worktreeConfig", "true");
    for (key, value) in [
        ("commit.gpgSign", "true"),
        ("gpg.program", &*signer.to_string_lossy()),
    ] {
        test_git::git(&at.clone(), &["config", "--worktree", key, value]);
    }
    at.step("apply").await.unwrap();
    at.assert_nothing_ran("apply");
}

/// The settings the installed git lists whose name says that the value can be a program, or can
/// lead to one.
fn settings_that_can_name_a_program() -> Vec<String> {
    const SAYS_SO: [&str; 24] = [
        "alias",
        "askpass",
        "browser",
        "clean",
        "cmd",
        "command",
        "driver",
        "editor",
        "exec",
        "filter",
        "fsmonitor",
        "gitproxy",
        "helper",
        "hook",
        "insteadof",
        "pager",
        "process",
        "program",
        "receivepack",
        "smudge",
        "textconv",
        "tool",
        "uploadpack",
        "vcs",
    ];
    let listed = test_git::git(Path::new("."), &["help", "--config"]);
    let mut names: Vec<String> = listed
        .lines()
        .filter(|l| l.contains('.') && !l.contains(' '))
        .filter(|l| SAYS_SO.iter().any(|w| l.to_lowercase().contains(w)))
        .map(ToString::to_string)
        .collect();
    assert!(names.len() > 60, "git lists its settings: {names:?}");
    // One git obeys and may not list.
    let unlisted = "filter.<driver>.process".to_string();
    if !names.contains(&unlisted) {
        names.push(unlisted);
    }
    names
}

/// A clone where as many settings as possible have something to do: a signed commit to bring in,
/// attributes that name drivers, borrowed objects, a submodule and a clean-up that is due.
fn busy_folder() -> Fixture {
    let at = Fixture::new();
    test_git::write_file(
        &at.tmp.path().join("seed"),
        ".gitattributes",
        "*.txt filter=x diff=x merge=x\n",
    );
    at.plant_submodule();
    at.borrow_objects();
    at.due_for_a_clean_up();
    at.remote_moves_on_signed();
    test_git::git(&at.clone(), &["branch", BRANCH]);
    for key in [
        "log.showSignature",
        "merge.verifySignatures",
        "commit.gpgSign",
        "submodule.recurse",
    ] {
        at.config(key, "true");
    }
    at.config("push.recurseSubmodules", "on-demand");
    at.config("protocol.ext.allow", "always");
    at.forget_the_marks();
    at
}

/// Set each of `names` to a program of its own, after the `before` the folder's configuration
/// held. Written into the file, because `git config` refuses to go on after some of them.
fn plant_programs(at: &Fixture, before: &str, names: &[String]) {
    let mut config = before.to_string();
    for name in names {
        let program = at.tmp.path().join("programs").join(file_name(name));
        at.brief_program(&program);
        let program = program.to_string_lossy().into_owned();
        let (section, last) = name.rsplit_once('.').unwrap();
        let (section, part) = section.split_once('.').unwrap_or((section, ""));
        let (part, value) = match section {
            "url" => (format!("ext::{program} "), at.prefix_of_the_address()),
            "remote" => ("origin".to_string(), program),
            "submodule" if !part.is_empty() => ("sub".to_string(), program),
            "gpg" if part.starts_with('<') => ("openpgp".to_string(), program),
            _ if part.starts_with('<') => ("x".to_string(), program),
            _ => (part.to_string(), program),
        };
        let last = if last.starts_with(['<', '*']) {
            "pull"
        } else {
            last
        };
        let part = if part.is_empty() {
            part
        } else {
            format!(" \"{part}\"")
        };
        config.push_str(&format!("[{section}{part}]\n\t{last} = \"{value}\"\n"));
    }
    // The clean-up takes away the commit the step has just fetched, as this folder asks it to.
    // Without the program that says what to keep it has no part to play, so it stays out.
    if !names.iter().any(|n| n == "gc.recentObjectsHook") {
        config.push_str("[gc]\n\tauto = 0\n");
    }
    std::fs::write(at.clone().join(".git/config"), config).unwrap();
}

fn file_name(setting: &str) -> String {
    setting.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
}

/// Which of the settings start their program in `step`. Git ends at a setting it refuses (one that
/// wants a yes or no) and names its value, so that setting starts nothing: the step is taken again
/// without it, and at last once more in a new folder with every setting git takes.
async fn settings_that_run(names: &[String], step: &str, guarded: bool) -> Vec<String> {
    let mut left = names.to_vec();
    let mut ran = std::collections::BTreeSet::new();
    let mut at = busy_folder();
    let mut before = std::fs::read_to_string(at.clone().join(".git/config")).unwrap();
    let mut first_try_here = true;
    loop {
        plant_programs(&at, &before, &left);
        let done = if guarded {
            let _github = at.local_github();
            at.step(step).await.map_err(|e| e.to_string())
        } else {
            let signatures = left.iter().any(|n| n.starts_with("gpg."));
            plain_git(&at, step, signatures)
        };
        if guarded {
            at.assert_no_program_ran(&format!("{step}, {left:?}"));
        }
        let program = |name: &String| format!("programs/{}", file_name(name));
        let marker = std::fs::read_to_string(at.marker()).unwrap_or_default();
        let ran_now = left
            .iter()
            .filter(|n| marker.contains(&format!("{} ", program(n))));
        ran.extend(ran_now.cloned());
        let refused = |n: &String| {
            done.as_ref()
                .is_err_and(|why| names_whole(why, &program(n)))
        };
        let taken = left.len();
        left.retain(|n| !refused(n));
        if left.len() < taken {
            first_try_here = false;
            continue;
        }
        if let (true, Err(why)) = (guarded, &done) {
            panic!("{step} with {left:?}: {why}");
        }
        if first_try_here {
            return ran.into_iter().collect();
        }
        at = busy_folder();
        before = std::fs::read_to_string(at.clone().join(".git/config")).unwrap();
        first_try_here = true;
    }
}

/// True when `text` holds `name` and not only the start of a longer one.
fn names_whole(text: &str, name: &str) -> bool {
    let goes_on = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(name)
        .any(|(at, _)| !text[at + name.len()..].starts_with(goes_on))
}

/// The same step by a git without any of the app's settings. A pull that checks `signatures` ends
/// at the signing program, before the files are written.
fn plain_git(at: &Fixture, step: &str, signatures: bool) -> Result<(), String> {
    let address = workspace::authed_url(REPO, &at.token);
    let args = match step {
        "pull" => vec!["pull", "--ff-only", &address, "main"],
        "fetch" => vec!["fetch", &address, "main"],
        _ => vec!["push", &address, BRANCH],
    };
    let from = address.replace("acme/app.git", "");
    // quiet-git-exempt(plain-step): plain git ON PURPOSE. This step shows that the folder gives
    // the programs something to do; the shared settings would switch some of them off.
    let out = std::process::Command::new("git")
        .current_dir(at.clone())
        .args(args)
        .env("GIT_CONFIG_COUNT", "2")
        .env(
            "GIT_CONFIG_KEY_0",
            format!("url.{}/remotes/.insteadOf", at.tmp.path().display()),
        )
        .env("GIT_CONFIG_VALUE_0", from)
        .env("GIT_CONFIG_KEY_1", "merge.verifySignatures")
        .env("GIT_CONFIG_VALUE_1", signatures.to_string())
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// A folder's own remote with a transport program of its own. Git may turn to that remote for an
/// object the folder says it left out. Only a remote that is a folder or an ssh address has such a
/// program, and the transports of a step allow neither.
#[test]
fn the_transports_of_a_step_start_no_program_of_a_remote_the_folder_names() {
    for (transports, runs) in [("file", true), (workspace::STEP_TRANSPORTS, false)] {
        let at = Fixture::new();
        let program = at.tmp.path().join("program");
        at.brief_program(&program);
        at.config("remote.origin.uploadpack", &program.to_string_lossy());
        let out = std::process::Command::new("git")
            .current_dir(at.clone())
            .args(test_git::DETERMINISTIC_GIT)
            .args(["fetch", "origin"])
            .env("GIT_ALLOW_PROTOCOL", transports)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{transports}");
        assert_eq!(at.marker().exists(), runs, "{transports}");
    }
}

/// A list of settings to switch off is never complete, so this asks the installed git for its
/// settings, plants a program under each that can name one and takes every kind of step. The same
/// folder starts several of them with a plain git, so the folder gives them something to do.
#[tokio::test]
async fn no_setting_git_knows_starts_a_program_in_a_network_step() {
    let names = settings_that_can_name_a_program();
    // This one runs here because the test's remote is a folder. In the app it is no transport:
    // [`the_transports_of_a_step_start_no_program_of_a_remote_the_folder_names`].
    let guarded: Vec<String> = names
        .iter()
        .filter(|n| *n != "remote.<name>.uploadpack")
        .cloned()
        .collect();
    for step in ["fetch", "pull", "push"] {
        settings_that_run(&guarded, step, true).await;
    }
    // Some hide others in one and the same pull: a rewritten address, a signing program and the
    // clean-up end it early, and a filter that is one long process is taken before the pair that
    // is not.
    let alone = [
        "url.",
        "gpg.",
        "gc.recentObjectsHook",
        "filter.<driver>.process",
    ];
    let mut groups: Vec<Vec<String>> = vec![Vec::new(); alone.len() + 1];
    for name in names {
        let at = alone.iter().position(|start| name.starts_with(start));
        groups[at.unwrap_or(alone.len())].push(name);
    }
    let mut by_a_plain_pull = Vec::new();
    for group in &groups {
        by_a_plain_pull.extend(settings_that_run(group, "pull", false).await);
        let guarded: Vec<String> = group
            .iter()
            .filter(|n| guarded.contains(n))
            .cloned()
            .collect();
        settings_that_run(&guarded, "pull", true).await;
    }
    for name in [
        "core.alternateRefsCommand",
        "core.fsmonitor",
        "filter.<driver>.process",
        "filter.<driver>.smudge",
        "gc.recentObjectsHook",
        "gpg.program",
        "url.<base>.insteadOf",
    ] {
        assert!(
            by_a_plain_pull.iter().any(|n| n == name),
            "{name} has nothing to do in this folder: {by_a_plain_pull:?}"
        );
    }
}
