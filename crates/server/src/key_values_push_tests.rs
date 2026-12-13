//! The key value check on what a push sends and on the sends an inspection in progress cannot
//! be checked for (#1127, the follow-up of #1006): the code and commit messages of a branch push
//! (a unit's branch and Ship), the branch name, the governance files emitted locally and pushed
//! later, and every send while an inspection is still running.
//!
//! Each test plants a fixture key (`camerata_secrets::fixtures`, never a real one) in what the
//! send carries. The code host is the recording fake in [`crate::workspace::outbound`]: a push
//! that reaches it is recorded, and a refused one leaves no record. The clean twin of each test
//! shows the same send going through.

use super::*;
// Named apart, as the other tests do, so the scan of `push_branch`'s callers (#415) reads only
// the files that call it in the app.
use crate::workspace::push_branch as push_primitive;

/// A git repository in `dir` with a first commit, as the unit's worktree or Ship's clone is.
fn init_repo(dir: &std::path::Path) {
    run_git(dir, &["init", "-q", "-b", "work"]);
    run_git(dir, &["config", "user.email", "tests@example.invalid"]);
    run_git(dir, &["config", "user.name", "Test"]);
    run_git(dir, &["config", "commit.gpgsign", "false"]);
}

fn run_git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Commit `content` as `path` with `message` on the current branch.
fn commit_file(dir: &std::path::Path, path: &str, content: &str, message: &str) {
    let full = dir.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, content).unwrap();
    run_git(dir, &["add", "--", path]);
    run_git(dir, &["commit", "-q", "-m", message]);
}

/// A machine whose only list holds the fixture key `seed`; returns the key and the check.
fn planted(seed: u64) -> (String, FoundKeyValues) {
    let (key, record) = found(seed);
    (
        key,
        FoundKeyValues::records(vec![("(planted)".to_string(), record)]),
    )
}

fn push(
    keys: &FoundKeyValues,
    repo: &str,
    dir: &std::path::Path,
    branch: &str,
) -> impl std::future::Future<Output = anyhow::Result<()>> {
    let projects = crate::project::ProjectStore::with_internal_repos_for_test(&[repo]);
    let (keys, repo, dir, branch) = (
        keys.clone(),
        repo.to_string(),
        dir.to_path_buf(),
        branch.to_string(),
    );
    async move { push_primitive(&projects, &keys, &dir, &repo, &branch, "tok").await }
}

/// The refusal names no value: not in its sentence, not in the error chain.
fn assert_sentence_without_value(err: &anyhow::Error, key: &str, what: &str) {
    assert_refused_err(what, err, key);
    let all = format!("{err:#} {err:?}");
    assert!(
        !all.contains(key.trim_start_matches("0x")),
        "{what}: the error names the value: {all}"
    );
}

// ── The code of a push ───────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_branch_push_whose_code_holds_a_found_key_is_refused_and_pushes_nothing() {
    let (key, keys) = planted(201);
    let repo = "recorded-own/kvp-code";
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());
    commit_file(
        dir.path(),
        "app/config/wallet.ts",
        &format!("const signer = new Wallet(\"{key}\");\n"),
        "Add the signer",
    );

    let err = push(&keys, repo, dir.path(), "work").await.unwrap_err();
    assert_sentence_without_value(&err, &key, "a push whose code holds a found key");
    assert!(
        err.to_string().contains("app/config/wallet.ts"),
        "the sentence names the file of the push, not only where the search found the value: {err}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

#[tokio::test]
async fn a_branch_push_of_clean_code_still_goes_through() {
    let (_key, keys) = planted(202);
    let repo = "recorded-own/kvp-code-clean";
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());
    commit_file(
        dir.path(),
        "src/signer.ts",
        "const signer = vault.signer();\n",
        "Move the signer to the vault",
    );
    let _ = push(&keys, repo, dir.path(), "work").await;
    assert_eq!(outbound::calls_for(repo), vec!["push_branch".to_string()]);
}

// ── The commit messages of a push ────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_branch_push_whose_commit_message_holds_a_found_key_is_refused_and_pushes_nothing() {
    let (key, keys) = planted(203);
    let repo = "recorded-own/kvp-message";
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());
    commit_file(
        dir.path(),
        "README.md",
        "Notes.\n",
        &format!("Rotate the signer, the old one was {key}"),
    );

    let err = push(&keys, repo, dir.path(), "work").await.unwrap_err();
    assert_sentence_without_value(&err, &key, "a push whose commit message holds a found key");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    // A clean message on the same files is sent.
    let clean = TempDir::new().unwrap();
    init_repo(clean.path());
    commit_file(clean.path(), "README.md", "Notes.\n", "Rotate the signer");
    let repo = "recorded-own/kvp-message-clean";
    let _ = push(&keys, repo, clean.path(), "work").await;
    assert_eq!(outbound::calls_for(repo), vec!["push_branch".to_string()]);
}

#[tokio::test]
async fn a_push_reads_only_the_commits_it_would_send() {
    // The first commit holds the key and is already on the remote (its remote-tracking branch
    // points at it): the push sends only the second, clean one.
    let (key, keys) = planted(204);
    let repo = "recorded-own/kvp-only-new";
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());
    commit_file(
        dir.path(),
        "notes/old.md",
        &format!("An earlier note: {key}\n"),
        "Earlier note",
    );
    let sent = run_git(dir.path(), &["rev-parse", "HEAD"]);
    run_git(
        dir.path(),
        &["update-ref", "refs/remotes/origin/work", &sent],
    );
    commit_file(dir.path(), "notes/new.md", "A clean note.\n", "Clean note");

    let _ = push(&keys, repo, dir.path(), "work").await;
    assert_eq!(outbound::calls_for(repo), vec!["push_branch".to_string()]);
}

#[tokio::test]
async fn a_push_whose_history_cannot_be_read_is_refused_with_a_plain_sentence() {
    // Fail closed: a blob of the commit to send is gone, so git cannot show what the push holds.
    let (key, keys) = planted(205);
    let repo = "recorded-own/kvp-unreadable";
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());
    commit_file(dir.path(), "src/a.ts", "export const a = 1;\n", "Add a");
    let blob = run_git(dir.path(), &["rev-parse", "HEAD:src/a.ts"]);
    let (head, tail) = blob.split_at(2);
    let object = dir.path().join(".git/objects").join(head).join(tail);
    std::fs::remove_file(&object).expect("a loose blob object");

    let err = push(&keys, repo, dir.path(), "work").await.unwrap_err();
    let text = err.to_string();
    assert!(
        text.contains("cannot be read") && text.contains("value-aware seal sweep"),
        "a plain sentence saying why: {text}"
    );
    assert!(!text.contains(key.trim_start_matches("0x")), "{text}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

// ── Ship's push, through its route ───────────────────────────────────────────────────────────

/// The workspace clone `repo` has under the rig's workspace folder, with `content` committed.
fn clone_of(rig: &Rig, repo: &str, content: &str, message: &str) -> std::path::PathBuf {
    let root = rig
        .state
        .settings
        .workspace_root()
        .expect("a workspace folder");
    let dir = crate::workspace::repo_dir(std::path::Path::new(&root), repo);
    std::fs::create_dir_all(&dir).unwrap();
    init_repo(&dir);
    commit_file(&dir, "src/signer.ts", content, message);
    dir
}

#[tokio::test]
async fn ship_whose_branch_code_holds_a_found_key_is_refused_before_the_push() {
    let repo = "recorded-own/kvp-ship-code";
    let rig = rig(&[repo]);
    let key = plant(&rig, 206);
    clone_of(
        &rig,
        repo,
        &format!("const signer = new Wallet(\"{key}\");\n"),
        "Add the signer",
    );
    let pid = rig.internal.clone();
    let (status, json, raw) = call(
        &rig.state,
        &format!("/api/projects/{pid}/ship"),
        serde_json::json!({
            "repo": repo, "branch": "work", "title": "Add the signer", "body": "A clean description."
        }),
    )
    .await;
    assert_refused("ship with key code", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

#[tokio::test]
async fn ship_whose_branch_commit_message_holds_a_found_key_is_refused_before_the_push() {
    let repo = "recorded-own/kvp-ship-message";
    let rig = rig(&[repo]);
    let key = plant(&rig, 207);
    clone_of(
        &rig,
        repo,
        "const signer = vault.signer();\n",
        &format!("Move the signer away from {key}"),
    );
    let pid = rig.internal.clone();
    let (status, json, raw) = call(
        &rig.state,
        &format!("/api/projects/{pid}/ship"),
        serde_json::json!({
            "repo": repo, "branch": "work", "title": "Move the signer", "body": "A clean description."
        }),
    )
    .await;
    assert_refused("ship with key message", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

#[tokio::test]
async fn ship_of_a_clean_branch_still_goes_through() {
    let repo = "recorded-own/kvp-ship-clean";
    let rig = rig(&[repo]);
    let _key = plant(&rig, 208);
    clone_of(
        &rig,
        repo,
        "const signer = vault.signer();\n",
        "Move the signer to the vault",
    );
    let pid = rig.internal.clone();
    let _ = call(
        &rig.state,
        &format!("/api/projects/{pid}/ship"),
        serde_json::json!({
            "repo": repo, "branch": "work", "title": "Move the signer", "body": "A clean description."
        }),
    )
    .await;
    assert_eq!(outbound::calls_for(repo), vec!["ship".to_string()]);
}

// ── Branch names ─────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_branch_name_that_holds_a_found_key_is_refused_by_every_send_that_carries_it() {
    let (key, keys) = planted(209);
    let bad = format!("camerata/{key}");
    let owner = "recorded-own";
    let names = [
        "kvp-bn-push",
        "kvp-bn-ship",
        "kvp-bn-apply",
        "kvp-bn-pr",
        "kvp-bn-gov",
    ];
    let repos: Vec<String> = names.iter().map(|n| format!("{owner}/{n}")).collect();
    let listed: Vec<&str> = repos.iter().map(String::as_str).collect();
    let p = &crate::project::ProjectStore::with_internal_repos_for_test(&listed);
    let work = TempDir::new().unwrap();
    init_repo(work.path());
    commit_file(work.path(), "src/a.ts", "export const a = 1;\n", "Add a");

    // The push of a branch with that name.
    let err = push(&keys, &repos[0], work.path(), &bad).await.unwrap_err();
    assert_sentence_without_value(&err, &key, "push_branch");
    assert!(
        outbound::calls_for(&repos[0]).is_empty(),
        "push_branch: the host was asked"
    );
    let _ = push(&keys, &repos[0], work.path(), "work").await;
    assert_eq!(
        outbound::calls_for(&repos[0]),
        vec!["push_branch".to_string()]
    );

    // Ship's push.
    let root = TempDir::new().unwrap();
    let err = crate::workspace::ship(
        p,
        &keys,
        &repos[1],
        &bad,
        "Rotate",
        "Body",
        root.path(),
        "tok",
    )
    .await
    .unwrap_err();
    assert_sentence_without_value(&err, &key, "ship");
    assert!(
        outbound::calls_for(&repos[1]).is_empty(),
        "ship: the host was asked"
    );
    let _ = crate::workspace::ship(
        p,
        &keys,
        &repos[1],
        "work",
        "Rotate",
        "Body",
        root.path(),
        "tok",
    )
    .await;
    assert_eq!(outbound::calls_for(&repos[1]), vec!["ship".to_string()]);

    // The governance branch force push.
    let clone = TempDir::new().unwrap();
    init_repo(clone.path());
    let files = [(
        ".camerata/rules.md".to_string(),
        "A clean rule.".to_string(),
    )];
    let err = crate::workspace::apply_local(
        p,
        &keys,
        clone.path(),
        &repos[2],
        None,
        &bad,
        &files,
        "Add governance",
        "tok",
        true,
        true,
    )
    .await
    .unwrap_err();
    assert_sentence_without_value(&err, &key, "apply_local");
    assert!(
        outbound::calls_for(&repos[2]).is_empty(),
        "apply_local: the host was asked"
    );
    let _ = crate::workspace::apply_local(
        p,
        &keys,
        clone.path(),
        &repos[2],
        None,
        "camerata/onboard-governance",
        &files,
        "Add governance",
        "tok",
        true,
        true,
    )
    .await;
    assert_eq!(
        outbound::calls_for(&repos[2]),
        vec!["apply_local push".to_string()]
    );

    // The pull request's head and its base.
    let err = crate::workspace::open_pr_with_base(
        p, &keys, &repos[3], &bad, None, "Rotate", "Body", "tok",
    )
    .await
    .map(|_| ())
    .unwrap_err();
    assert_sentence_without_value(&err, &key, "open_pr_with_base head");
    let err = crate::workspace::open_pr_with_base(
        p,
        &keys,
        &repos[3],
        "work",
        Some(&bad),
        "Rotate",
        "Body",
        "tok",
    )
    .await
    .map(|_| ())
    .unwrap_err();
    assert_sentence_without_value(&err, &key, "open_pr_with_base base");
    assert!(
        outbound::calls_for(&repos[3]).is_empty(),
        "open_pr_with_base: the host was asked"
    );
    let _ = crate::workspace::open_pr_with_base(
        p, &keys, &repos[3], "work", None, "Rotate", "Body", "tok",
    )
    .await;
    assert_eq!(
        outbound::calls_for(&repos[3]),
        vec!["open_pr_with_base".to_string()]
    );

    // The governance pull request from an already pushed branch.
    let err = crate::workspace::open_branch_pr(p, &keys, &repos[4], &bad, "Rotate", "Body", "tok")
        .await
        .unwrap_err();
    assert_sentence_without_value(&err, &key, "open_branch_pr");
    assert!(
        outbound::calls_for(&repos[4]).is_empty(),
        "open_branch_pr: the host was asked"
    );
}

#[tokio::test]
async fn a_branch_name_that_is_not_a_plain_branch_name_is_refused_without_naming_it() {
    // A name such as `HEAD:refs/heads/x` is a refspec, not a branch: what it pushes cannot be
    // read as a branch's commits, so it is refused (fail closed), and the sentence never names it.
    let (_key, keys) = planted(210);
    let repo = "recorded-own/kvp-refspec";
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());
    commit_file(dir.path(), "src/a.ts", "export const a = 1;\n", "Add a");
    let err = push(&keys, repo, dir.path(), "HEAD:refs/heads/elsewhere")
        .await
        .unwrap_err();
    let text = err.to_string();
    assert!(
        text.contains("not a plain branch name") && !text.contains("elsewhere"),
        "{text}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

// ── Governance files emitted locally and pushed later ────────────────────────────────────────

#[tokio::test]
async fn governance_files_emitted_locally_with_a_found_key_are_refused_when_the_branch_is_pushed_later(
) {
    let (key, keys) = planted(211);
    let repo = "recorded-own/kvp-emit-later";
    let p = &crate::project::ProjectStore::with_internal_repos_for_test(&[repo]);
    let clone = TempDir::new().unwrap();
    init_repo(clone.path());
    commit_file(clone.path(), "README.md", "Notes.\n", "Initial");
    let branch = "camerata/onboard-governance";

    // Emitted locally: written and committed on the branch, nothing sent (the local write is
    // the operator's own machine, the check is on the send).
    crate::workspace::apply_local(
        p,
        &keys,
        clone.path(),
        repo,
        None,
        branch,
        &[(
            ".camerata/rules.md".to_string(),
            format!("Never log {key}.\n"),
        )],
        "Add governance",
        "tok",
        true,
        false,
    )
    .await
    .expect("a local emit sends nothing");
    assert!(outbound::calls_for(repo).is_empty());

    // Pushed later: by the Git settings push, by Ship and by the next governance push.
    let err = push(&keys, repo, clone.path(), branch).await.unwrap_err();
    assert_sentence_without_value(&err, &key, "a later push of an emitted branch");
    assert!(
        err.to_string().contains(".camerata/rules.md"),
        "names the file: {err}"
    );
    let err = crate::workspace::apply_local(
        p,
        &keys,
        clone.path(),
        repo,
        None,
        branch,
        &[(
            ".camerata/rules.md".to_string(),
            "A clean rule.\n".to_string(),
        )],
        "Add governance",
        "tok",
        true,
        true,
    )
    .await
    .unwrap_err();
    assert_sentence_without_value(&err, &key, "a later governance push over a local emit");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

#[tokio::test]
async fn governance_files_emitted_locally_without_a_found_key_are_pushed_later() {
    let (_key, keys) = planted(212);
    let repo = "recorded-own/kvp-emit-clean";
    let p = &crate::project::ProjectStore::with_internal_repos_for_test(&[repo]);
    let clone = TempDir::new().unwrap();
    init_repo(clone.path());
    commit_file(clone.path(), "README.md", "Notes.\n", "Initial");
    let branch = "camerata/onboard-governance";
    crate::workspace::apply_local(
        p,
        &keys,
        clone.path(),
        repo,
        None,
        branch,
        &[(
            ".camerata/rules.md".to_string(),
            "A clean rule.\n".to_string(),
        )],
        "Add governance",
        "tok",
        true,
        false,
    )
    .await
    .expect("a local emit sends nothing");
    let _ = push(&keys, repo, clone.path(), branch).await;
    assert_eq!(outbound::calls_for(repo), vec!["push_branch".to_string()]);
}

// ── Sends while an inspection is still running ───────────────────────────────────────────────

#[tokio::test]
async fn a_send_while_an_inspection_is_running_is_refused_because_its_key_values_are_not_known_yet()
{
    let repo = "recorded-own/kvp-running";
    let rig = rig(&[repo]);
    // The inspection is reading the client's code: its values are in the run, not in any list.
    let key = wallet_hex_key(213);
    let job = rig.state.jobs.create("audit", Some(rig.client.clone()));
    let send = |text: &str| {
        call(
            &rig.state,
            "/api/workitems/comment",
            serde_json::json!({ "work_item_id": format!("github:{repo}#1"), "body": text }),
        )
    };
    let (status, json, raw) = send(&format!("The signer uses {key}.")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{raw}");
    assert_eq!(json["refused"], SEND_REFUSED, "{raw}");
    let message = json["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("still running") && message.contains("(value-aware seal sweep)"),
        "a plain sentence saying why: {message}"
    );
    assert!(
        !raw.contains(key.trim_start_matches("0x")),
        "the answer names the value: {raw}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    // A push is refused the same way.
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());
    commit_file(dir.path(), "src/a.ts", "export const a = 1;\n", "Add a");
    let keys = FoundKeyValues::of(&rig.state);
    let err = push(&keys, repo, dir.path(), "work").await.unwrap_err();
    assert!(err.to_string().contains("still running"), "{err}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    // The run ends (here: it is stopped): its record, or none, is read again and the send goes.
    rig.state.jobs.cancel(&job);
    let _ = send("The signer key was rotated.").await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["comment_on_issue".to_string()]
    );
}

#[tokio::test]
async fn an_inspection_that_finished_or_failed_does_not_hold_back_a_send() {
    let repo = "recorded-own/kvp-not-running";
    let rig = rig(&[repo]);
    let failed = rig.state.jobs.create("audit", None);
    rig.state.jobs.fail(&failed, "the model was unreachable");
    let _ = call(
        &rig.state,
        "/api/workitems/comment",
        serde_json::json!({ "work_item_id": format!("github:{repo}#1"), "body": "A clean comment." }),
    )
    .await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["comment_on_issue".to_string()]
    );
}

// ── Source scans: a new push cannot skip the check ───────────────────────────────────────────

/// The functions in `workspace.rs` that run `git push`, each of which must run the push check
/// before it does anything else that can send.
const PUSHERS: &[&str] = &["push_branch", "ship", "apply_local"];

#[test]
fn every_function_that_pushes_runs_the_push_check_before_it_sends() {
    let live = live_source("workspace.rs");
    for name in PUSHERS {
        let body = functions(&live)
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, b)| b)
            .unwrap_or_else(|| panic!("workspace.rs: no fn {name}"));
        let check = body
            .find("refuse_unchecked_push(")
            .unwrap_or_else(|| panic!("{name} does not run the push check"));
        for later in ["intercept(", "[\"push\"", "\"push\","] {
            if let Some(at) = body.find(later) {
                assert!(check < at, "{name} runs `{later}` before the push check");
            }
        }
    }
}

#[test]
fn no_function_pushes_without_being_listed() {
    let live = live_source("workspace.rs");
    for (name, body) in functions(&live) {
        let pushes = body.contains("[\"push\"") || body.contains("\"push\",");
        assert!(
            !pushes || PUSHERS.contains(&name.as_str()),
            "workspace.rs: `{name}` runs git push but is not in PUSHERS (it must run \
             refuse_unchecked_push first, #1127)"
        );
    }
}

#[test]
fn every_other_crate_file_that_runs_git_push_is_known() {
    // A push anywhere else in the server would skip the check; test files are left out.
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs")
                // Test modules loaded from their own files push to local bare repositories.
                && !path.to_string_lossy().contains("test")
            {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let live = text
                    .split("#[cfg(test)]\nmod tests")
                    .next()
                    .unwrap_or_default();
                if live.contains("[\"push\"") || live.contains("\"push\",") {
                    out.push(
                        path.strip_prefix(root)
                            .unwrap()
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
            }
        }
    }
    walk(&src, &src, &mut found);
    found.sort();
    assert_eq!(
        found,
        vec!["workspace.rs".to_string()],
        "a git push outside workspace.rs"
    );
}
