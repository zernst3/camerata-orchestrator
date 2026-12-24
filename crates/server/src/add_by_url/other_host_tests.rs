//! The token is for the server it was saved for (#1186, #1197). The first clone, the update and
//! the steps of a re-fetch each meet git settings, or a redirect, that send the request to another
//! server: that server never sees an `Authorization` header. The twin of each step, with nothing
//! in the way, still signs in.

use std::path::{Path, PathBuf};

use camerata_test_env::EnvGuard;

use super::address::GithubRepo;
use super::clone::{clone_repo, CloneJob};
use super::progress::CloneProgress;
use super::test_remote::{Access, Fault, TestRemote};
use super::token_guard::Token;
use super::update::fetch_all_branches;
use crate::client_source::remote::{clone_full_from, fetch_commit_from, probe_remote_from};

const REPO: &str = "acme/portal";
const GITHUB: &str = "https://github.com/acme/portal.git";
const SECRET: &str = "ghp_made0up0for0the0other0server0tests00";

/// A server that holds the repository and wants the token.
fn server() -> TestRemote {
    let remote = TestRemote::start(Access::Token(SECRET.to_string()));
    remote.add_repo("acme", "portal", &[("README.md", "# Portal\n")]);
    remote
}

fn base(remote: &TestRemote) -> String {
    format!("http://127.0.0.1:{}/", remote.port())
}

/// The user's git settings send every address of `from` to `to`, for as long as the guard lives.
struct UserRule {
    _guard: EnvGuard,
    _home: tempfile::TempDir,
}

fn user_rule(from: &str, to: &TestRemote) -> UserRule {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("gitconfig");
    let rule = format!("[url \"{}\"]\n\tinsteadOf = {from}\n", base(to));
    std::fs::write(&file, rule).unwrap();
    UserRule {
        _guard: EnvGuard::set("GIT_CONFIG_GLOBAL", &file),
        _home: home,
    }
}

async fn first_clone(url: &str, parent: &Path) -> Result<PathBuf, String> {
    let job = CloneJob {
        repo: GithubRepo {
            owner: "acme".to_string(),
            name: "portal".to_string(),
        },
        remote_url: url.to_string(),
        token: Token::new(SECRET),
        parent: parent.to_path_buf(),
        create_parent: false,
        keep_parent: false,
    };
    clone_repo(job, CloneProgress::new())
        .await
        .map(|cloned| cloned.path)
        .map_err(|e| e.message())
}

/// Every step that hands the token over, each against `url`, in a folder of its own. `linked` is a
/// clone that is already there. Returns the names of the steps that worked.
async fn every_step(url: &str, linked: &Path, sha: &str) -> Vec<&'static str> {
    let scratch = tempfile::tempdir().unwrap();
    let mut worked = Vec::new();
    if first_clone(url, scratch.path()).await.is_ok() {
        worked.push("first clone");
    }
    let token = Token::new(SECRET);
    if fetch_all_branches(linked, REPO, url, token.as_ref())
        .await
        .is_ok()
    {
        worked.push("update");
    }
    let again = scratch.path().join("again");
    if clone_full_from(url, REPO, &again, SECRET).await.is_ok() {
        worked.push("re-fetch clone");
    }
    if probe_remote_from(url, REPO, SECRET).await.is_ok() {
        worked.push("re-fetch probe");
    }
    if fetch_commit_from(linked, url, sha, REPO, SECRET).await {
        worked.push("re-fetch commit");
    }
    worked
}

const ALL: [&str; 5] = [
    "first clone",
    "update",
    "re-fetch clone",
    "re-fetch probe",
    "re-fetch commit",
];

/// A clone of `from` and a commit it does not have yet.
async fn linked_clone(from: &TestRemote, root: &Path) -> (PathBuf, String) {
    let clone = first_clone(&from.url("acme", "portal"), root)
        .await
        .expect("the setup clone works");
    from.add_commit("acme", "portal", "NEXT.md", "next\n");
    let head = probe_remote_from(&from.url("acme", "portal"), REPO, SECRET)
        .await
        .expect("the setup probe works");
    (clone, head.head_sha)
}

fn signed(remote: &TestRemote, since: usize) -> usize {
    remote.requests()[since..]
        .iter()
        .filter(|r| r.authorization.is_some())
        .count()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_in_the_users_git_settings_takes_the_token_to_no_other_server() {
    let (ours, other) = (server(), server());
    let root = tempfile::tempdir().unwrap();
    let (clone, sha) = linked_clone(&ours, root.path()).await;
    let _rule = user_rule("https://github.com/", &other);

    let worked = every_step(GITHUB, &clone, &sha).await;

    assert!(
        other.requests().len() >= ALL.len(),
        "the rule sent every step to the other server"
    );
    assert_eq!(signed(&other, 0), 0, "of {}", other.requests().len());
    assert_eq!(
        worked,
        Vec::<&str>::new(),
        "that server wants its own token"
    );
}

/// One way a clone's own settings can aim a request at `other`, by its name.
fn aim_at(name: &str, clone: &Path, ours: &TestRemote, other: &TestRemote) {
    let git = |args: &[&str]| crate::test_git::git(clone, args);
    let (from, to) = (base(ours), base(other));
    match name {
        "insteadOf" => {
            git(&["config", &format!("url.{to}.insteadOf"), &from]);
        }
        "pushInsteadOf" => {
            git(&["config", &format!("url.{to}.pushInsteadOf"), &from]);
        }
        "proxy" => {
            git(&["config", "http.proxy", &to]);
            git(&["config", "http.sslVerify", "false"]);
        }
        "proxy for the address" => {
            git(&["config", &format!("http.{from}.proxy"), &to]);
            git(&["config", &format!("http.{from}.sslVerify"), "false"]);
        }
        "included file" => {
            let file = clone.join(".git/more-settings");
            let text = format!("[url \"{to}\"]\n\tinsteadOf = {from}\n[http]\n\tproxy = {to}\n");
            std::fs::write(file, text).unwrap();
            git(&["config", "include.path", "more-settings"]);
        }
        "worktree settings" => {
            git(&["config", "extensions.worktreeConfig", "true"]);
            git(&[
                "config",
                "--worktree",
                &format!("url.{to}.insteadOf"),
                &from,
            ]);
            git(&["config", "--worktree", "http.proxy", &to]);
        }
        other => panic!("no such way: {other}"),
    }
}

/// The clone's own settings name another server or put one in between: no step goes there, and
/// each still signs in to its own.
/// (The HTTP client in use reads no proxy from git's settings today. The proxy cases keep it so.)
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_clones_own_settings_take_no_step_and_no_token_elsewhere() {
    // A machine may have a proxy or exempt loopback addresses from one: only the clone's settings
    // speak here.
    let _machine = [
        "NO_PROXY",
        "no_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .map(EnvGuard::remove);
    let mut wrong = Vec::new();
    for name in [
        "insteadOf",
        "pushInsteadOf",
        "proxy",
        "proxy for the address",
        "included file",
        "worktree settings",
    ] {
        let (ours, other) = (server(), server());
        let root = tempfile::tempdir().unwrap();
        let (clone, sha) = linked_clone(&ours, root.path()).await;
        aim_at(name, &clone, &ours, &other);
        let before = ours.requests().len();

        let worked = every_step(&ours.url("acme", "portal"), &clone, &sha).await;

        let (seen, with_token) = (other.requests().len(), signed(&other, 0));
        if (seen, with_token) != (0, 0) || worked != ALL || signed(&ours, before) < ALL.len() {
            wrong.push(format!(
                "{name}: the other server got {seen} requests, {with_token} with the token; {worked:?} worked"
            ));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// What the clone says about certificates and proxies is not read for a step with a token.
#[test]
fn the_clones_own_certificate_and_proxy_settings_are_left_out() {
    let dir = tempfile::tempdir().unwrap();
    crate::test_git::git(dir.path(), &["init", "-q"]);
    for (key, value) in [
        ("http.sslVerify", "false"),
        ("http.proxy", "http://proxy.example.com"),
        ("gitoxide.https.proxy", "http://proxy.example.com"),
        ("credential.helper", "store"),
    ] {
        crate::test_git::git(dir.path(), &["config", key, value]);
    }
    let mut repo = gix::open_opts(dir.path(), gix::open::Options::isolated()).unwrap();
    assert_eq!(
        repo.config_snapshot().boolean("http.sslVerify"),
        Some(false)
    );
    super::update::leave_out_own_network_settings(&mut repo);
    let left = repo.config_snapshot();
    assert_eq!(left.boolean("http.sslVerify"), None);
    for key in ["http.proxy", "gitoxide.https.proxy", "credential.helper"] {
        assert_eq!(left.string(key), None, "{key}");
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_redirect_takes_the_token_to_no_other_server() {
    let (ours, other) = (server(), server());
    let root = tempfile::tempdir().unwrap();
    let (clone, sha) = linked_clone(&ours, root.path()).await;
    ours.set_fault(Fault::RedirectTo(other.port()));

    let worked = every_step(&ours.url("acme", "portal"), &clone, &sha).await;

    assert!(!other.requests().is_empty(), "the redirect was followed");
    assert_eq!(signed(&other, 0), 0, "of {}", other.requests().len());
    assert_eq!(worked, Vec::<&str>::new());
}

/// The twin: the same steps with nothing in the way, and with a rule for some other address.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn every_step_still_signs_in_to_its_own_server() {
    let (ours, other) = (server(), server());
    let root = tempfile::tempdir().unwrap();
    let (clone, sha) = linked_clone(&ours, root.path()).await;
    let _rule = user_rule("https://git.example.com/", &other);
    let before = ours.requests().len();

    let worked = every_step(&ours.url("acme", "portal"), &clone, &sha).await;

    assert_eq!(worked, ALL);
    assert!(signed(&ours, before) >= ALL.len());
    assert_eq!(other.requests().len(), 0);
}
