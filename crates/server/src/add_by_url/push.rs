//! Push one branch to GitHub, with the token handled as the clone and the update handle it
//! (#1263): the address holds no credentials, and the token is the answer to GitHub's request for
//! them.
//!
//! gitoxide cannot push, so this step starts the system `git`:
//!
//! * the token goes to it over a pipe and only the credential helper named here reads the pipe,
//!   when GitHub asks. It is on no command line, in no environment variable and in no file. The
//!   helper is bound to the address of the push, so another host is answered with nothing;
//! * it runs in a throwaway repository that borrows the clone's objects, so the clone's own git
//!   configuration (which comes with a folder the operator linked) and its hooks take no part.
//!   The operator's own configuration (a proxy, a certificate) still applies;
//! * git's message is passed through [`scrub`] before it is returned.

use std::path::Path;
use std::process::Stdio;

use tokio::io::AsyncWriteExt as _;

use super::clone::token_may_travel;
use super::token_guard::{scrub, Token};
use crate::workspace::{git, git_command, git_command_with_a_pipe, stderr_of, GitEnv};

/// How the remote branch may move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PushKind {
    /// Forward only: a remote branch with other commits refuses the push.
    FastForward,
    /// The remote branch becomes the local one, whatever it held.
    Replace,
}

/// The credential helper: answers a request for credentials with what the pipe holds, once.
const HELPER: &str = r#"!f() { if test "$1" = get; then cat <&3; fi; }; f"#;

/// Push local `branch` of the clone at `dir` to the branch of the same name at `remote_url` (an
/// address without credentials). `Err` says why, and holds no token.
pub(crate) async fn push_branch_to(
    dir: &Path,
    remote_url: &str,
    branch: &str,
    token: Option<&Token>,
    kind: PushKind,
) -> Result<(), String> {
    let commit = read(
        dir,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/heads/{branch}^{{commit}}"),
        ],
    )
    .await?;
    let scratch = tempfile::tempdir().map_err(|e| format!("no scratch folder: {e}"))?;
    borrow_objects(dir, scratch.path()).await?;

    let mut cmd = git_command_with_a_pipe(scratch.path());
    cmd.args(["-c", "credential.helper=", "-c", "core.askPass="])
        .arg("-c")
        .arg(format!(
            "credential.{}.helper={HELPER}",
            host_of(remote_url)
        ))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_ASKPASS")
        .env_remove("SSH_ASKPASS")
        .arg("push");
    if kind == PushKind::Replace {
        cmd.arg("--force");
    }
    cmd.arg(remote_url)
        .arg(format!("{commit}:refs/heads/{branch}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(test)]
    crate::workspace::test_seams::record(cmd.as_std());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("git could not start: {e}"))?;
    if let (Some(mut pipe), Some(token)) = (
        child.stdin.take(),
        token.filter(|_| token_may_travel(remote_url)),
    ) {
        let answer = format!("username=x-access-token\npassword={}\n", token.expose());
        // A git that ended before it read this says why in its own message.
        let _ = pipe.write_all(answer.as_bytes()).await;
    }
    let out = child
        .wait_with_output()
        .await
        .map_err(|e| format!("git stopped: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(scrub(&stderr_of(&out), token))
}

/// `scheme://host[:port]` of an address, which is what git matches a credential helper against.
fn host_of(url: &str) -> &str {
    let after_scheme = url.find("://").map_or(0, |at| at + 3);
    let end = url[after_scheme..]
        .find('/')
        .map_or(url.len(), |at| after_scheme + at);
    &url[..end]
}

/// Make `scratch` a bare repository that reads its objects from the clone at `dir`.
async fn borrow_objects(dir: &Path, scratch: &Path) -> Result<(), String> {
    let made = git_command(Some(scratch), GitEnv::Isolated)
        .args(["init", "-q", "--bare", "--template="])
        .output()
        .await
        .map_err(|e| format!("git could not start: {e}"))?;
    if !made.status.success() {
        return Err(stderr_of(&made));
    }
    let shared = dir.join(read(dir, &["rev-parse", "--git-common-dir"]).await?);
    let shared = std::fs::canonicalize(&shared)
        .map_err(|e| format!("the clone's git folder could not be read: {e}"))?;
    let objects = shared.join("objects");
    let Some(line) = objects.to_str().filter(|path| !path.contains('\n')) else {
        return Err("the clone's folder name cannot be used for a push".to_string());
    };
    let info = scratch.join("objects").join("info");
    std::fs::create_dir_all(&info)
        .and_then(|()| std::fs::write(info.join("alternates"), format!("{line}\n")))
        .map_err(|e| format!("the push could not be prepared: {e}"))?;
    // A clone with a cut history lists where it was cut.
    let cut = shared.join("shallow");
    if cut.exists() {
        std::fs::copy(&cut, scratch.join("shallow"))
            .map_err(|e| format!("the push could not be prepared: {e}"))?;
    }
    Ok(())
}

/// What a local `git` step in the clone printed.
async fn read(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = git(Some(dir), args)
        .await
        .map_err(|e| format!("git could not start: {e}"))?;
    if !out.status.success() {
        return Err(stderr_of(&out));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
