//! The one place that decides what a `claude` subprocess inherits from the parent process.
//!
//! Camerata drives the Claude Code CLI (`claude -p ...`) from several crates: the completion
//! seam (`camerata-llm`), the governed agent runtime (`camerata-agent`) and the intake
//! engine / reviewer (`camerata-intake`). That path is the SUBSCRIPTION backend: it must never
//! silently bill the Anthropic API because an `ANTHROPIC_API_KEY` from a `.env` file was
//! inherited into the child. With the variable removed, `claude` can only use its own login.
//!
//! Every non-test spawn of the `claude` binary calls [`scrub_anthropic_key_env`] (a source-scan
//! test in `camerata-server` fails if one does not). The variable's name is private to this
//! module so a caller cannot reach for it; removing it from a child's environment is not a read
//! of the credential.

/// The env var the `claude` CLI would pick up as an API key. Private on purpose.
const ANTHROPIC_API_KEY_ENV: &str = "ANTHROPIC_API_KEY";

/// The variables the app's other saved credentials can come from. Private for the same reason.
const OTHER_CREDENTIAL_ENVS: [&str; 2] = ["OPENROUTER_API_KEY", "CAMERATA_GITHUB_TOKEN"];

/// Remove the Anthropic API key from a `claude` subprocess's environment, and with it every other
/// credential ([`scrub_credentials_env`]). Takes the std command so it works for both
/// `std::process::Command` and, via `as_std_mut()`, `tokio::process::Command`.
pub fn scrub_anthropic_key_env(cmd: &mut std::process::Command) {
    scrub_credentials_env(cmd);
}

/// Remove the app's credentials from the environment a program is started with. For every program
/// that reads or runs a repository's content (git with its hooks, a scan tool, a build): none of
/// them needs one, and the repository can decide what they do.
pub fn scrub_credentials_env(cmd: &mut std::process::Command) {
    cmd.env_remove(ANTHROPIC_API_KEY_ENV);
    for name in OTHER_CREDENTIAL_ENVS {
        cmd.env_remove(name);
    }
}

/// The env var that names the `claude` binary every cli call launches (an absolute path).
pub const CLAUDE_PROGRAM_ENV: &str = "CAMERATA_CLAUDE_PROGRAM";

/// The `claude` program every cli call launches: `CAMERATA_CLAUDE_PROGRAM` (surrounding
/// whitespace trimmed) when set and not blank, else `claude` found on PATH. The one resolver; no
/// spawn names the binary itself. It does not judge the value: [`validated_claude_program`] does,
/// and the cli pre-flight calls that before any model call.
pub fn claude_program() -> std::ffi::OsString {
    program_from(std::env::var_os(CLAUDE_PROGRAM_ENV))
}

/// [`claude_program`], refused when `CAMERATA_CLAUDE_PROGRAM` is set to something that is not an
/// absolute path (a relative name would be looked up from whatever directory the run starts in).
pub fn validated_claude_program() -> Result<std::ffi::OsString, String> {
    validated_from(std::env::var_os(CLAUDE_PROGRAM_ENV))
}

fn program_from(env: Option<std::ffi::OsString>) -> std::ffi::OsString {
    match env {
        Some(v) => match v.to_str().map(str::trim) {
            Some("") => std::ffi::OsString::from("claude"),
            Some(trimmed) => std::ffi::OsString::from(trimmed),
            // Not valid UTF-8: kept as it is, there is nothing safe to trim.
            None => v,
        },
        None => std::ffi::OsString::from("claude"),
    }
}

fn validated_from(env: Option<std::ffi::OsString>) -> Result<std::ffi::OsString, String> {
    let set = env
        .as_ref()
        .is_some_and(|v| !v.to_string_lossy().trim().is_empty());
    let program = program_from(env);
    if set && !std::path::Path::new(&program).is_absolute() {
        return Err(format!(
            "{CLAUDE_PROGRAM_ENV} is set to `{}`, which is not an absolute path. Set it to the \
             full path of the `claude` binary, such as /usr/local/bin/claude, or unset it to use \
             `claude` from PATH.",
            program.to_string_lossy()
        ));
    }
    Ok(program)
}

/// An empty directory the engine owns, for `claude -p` calls that read no repo.
///
/// Claude Code loads the agent instruction files and the operator's own auto-memory that belong
/// to its working directory. A call that does not set one inherits the launcher's, so a run
/// started from a repo checkout put that repo's instructions and the operator's private notes
/// (about 9,000 tokens) into every audit prompt. This directory is created once per process
/// under the system temp dir, holds nothing, and is never a repo.
///
/// If it cannot be created the path is returned anyway: the spawn then fails on the missing
/// directory, so a call never falls back to the launcher's directory.
pub fn engine_empty_cwd() -> std::path::PathBuf {
    static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("{EMPTY_CWD_PREFIX}{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        // The resolved path: Claude Code names the session folder after the real directory, and
        // the recorded session must point at the folder it wrote (macOS temp is a symlink).
        std::fs::canonicalize(&dir).unwrap_or(dir)
    })
    .clone()
}

/// Keep the launcher's and the operator's instructions out of a `claude` call.
///
/// - `--setting-sources user`: project and local settings files are not loaded (the user's own
///   settings still are, which keeps the CLI's login working).
/// - `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`: the operator's per-project auto-memory is not loaded.
/// - When the call reads no repo (`repo_dir` is `None`) it also runs in [`engine_empty_cwd`] and
///   sets `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1`, so no instruction file is discovered at all.
///   A call that reads a repo keeps that repo as its working directory.
///
/// Takes the std command so it works for `tokio::process::Command` via `as_std_mut()`.
pub fn isolate_claude_call(cmd: &mut std::process::Command, repo_dir: Option<&std::path::Path>) {
    cmd.arg("--setting-sources")
        .arg("user")
        .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
    match repo_dir {
        Some(dir) => {
            cmd.current_dir(dir);
        }
        None => {
            cmd.current_dir(engine_empty_cwd())
                .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1");
        }
    }
}

/// Isolation for a clean-room review call (the agent finder's command line transport).
///
/// Like [`isolate_claude_call`], but the settings that load are the PROJECT's only
/// (`--setting-sources project`), never the operator's own: the operator's user settings carry
/// broad allow rules (bare Read, Edit, Write, Bash, WebFetch) and extra directories that would
/// let the reviewer read outside its room. The working directory is `room_dir`, the room's root;
/// a client's own `.claude/` and `.mcp.json` sit in a subfolder of it, so they are reviewed like
/// any other file and never load as project settings or hooks. No instruction file and no
/// auto-memory are read.
pub fn isolate_room_call(cmd: &mut std::process::Command, room_dir: &std::path::Path) {
    cmd.arg("--setting-sources")
        .arg("project")
        .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
        .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
        .current_dir(room_dir);
}

/// The variable that moves Claude Code's temp folder (its documentation, "Environment variables").
const CLAUDE_TMPDIR_ENV: &str = "CLAUDE_CODE_TMPDIR";

/// The folders Claude Code may keep its own temp folder `claude-<user id>` in, which holds a
/// scratch folder for every session: `CLAUDE_CODE_TMPDIR` when set, else `/tmp` on macOS and the
/// system's temp folder elsewhere (as its documentation says). A folder that is a link is named
/// both ways.
pub fn claude_temp_bases() -> Vec<std::path::PathBuf> {
    let set = std::env::var_os(CLAUDE_TMPDIR_ENV).filter(|v| !v.is_empty());
    temp_bases_from(set, cfg!(target_os = "macos"), std::env::temp_dir())
}

fn temp_bases_from(
    set: Option<std::ffi::OsString>,
    macos: bool,
    system: std::path::PathBuf,
) -> Vec<std::path::PathBuf> {
    let base = match set {
        Some(dir) => std::path::PathBuf::from(dir),
        None if macos => std::path::PathBuf::from("/tmp"),
        None => system,
    };
    // Without a trailing slash, so a rule built from it has none in the middle.
    let base: std::path::PathBuf = base.components().collect();
    let resolved = std::fs::canonicalize(&base).ok();
    let mut out = vec![base];
    out.extend(resolved.filter(|r| *r != out[0]));
    out
}

/// Hand a prompt to a `claude` child on its standard input, then close the input so the CLI
/// sees the end of the prompt.
///
/// `claude -p` reads its prompt from stdin when none is given as an argument. The prompt must
/// not ride in the argument list: the OS caps the arguments and environment of one process (about
/// 1 MB on macOS, `ARG_MAX`), and a prompt that carries whole documents is larger, so the spawn
/// fails with "Argument list too long (os error 7)". Stdin has no such cap.
pub async fn write_prompt<W>(mut stdin: W, prompt: Vec<u8>) -> std::io::Result<()>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::AsyncWriteExt;
    stdin.write_all(&prompt).await?;
    stdin.shutdown().await
}

/// A [`write_prompt`] running on its own task, so a child that answers before it has read
/// everything cannot block both sides on full pipes.
///
/// Dropping it aborts the task, so a call that is killed, times out or is dropped leaves no
/// writer behind. [`PromptWriter::finish`] reports how the write ended: any failure, a broken pipe
/// from a child that exited early included, means the prompt did not reach the child whole, and the
/// answer to a truncated prompt must not be taken as the answer.
pub struct PromptWriter {
    handle: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
}

impl PromptWriter {
    /// Start writing `prompt` to `stdin` on a new task. Needs a running tokio runtime.
    pub fn start<W>(stdin: W, prompt: Vec<u8>) -> Self
    where
        W: tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        Self {
            handle: Some(tokio::spawn(write_prompt(stdin, prompt))),
        }
    }

    /// Wait for the write to end, for at most [`PROMPT_WRITE_GRACE`]. Call it once the child has
    /// exited: a writer still unfinished then is stuck (something else, such as a grandchild the
    /// child left running, holds the pipe open) and is aborted rather than waited on forever.
    ///
    /// `Ok` when it completed. `Err` for any write failure (a broken pipe included: the child
    /// closed its input early), and when the grace expires with the write unfinished (the child
    /// has exited, so it cannot have read the whole prompt).
    ///
    /// Limit: a child that exits 0 without reading a prompt smaller than the pipe buffer (about
    /// 64 KB on Linux) still succeeds, because the write completed into the buffer. The guarantee
    /// holds only above that size; the real CLI reads its stdin to the end.
    pub async fn finish(mut self) -> std::io::Result<()> {
        let Some(mut handle) = self.handle.take() else {
            return Ok(());
        };
        match tokio::time::timeout(PROMPT_WRITE_GRACE, &mut handle).await {
            // The child closed its input before the whole prompt was written, so it cannot have
            // answered the whole prompt: the same failure as a writer stuck past the grace.
            Ok(Ok(Err(e))) if e.kind() == std::io::ErrorKind::BrokenPipe => {
                eprintln!(
                    "[camerata] the claude CLI closed its input before the whole prompt was written: {e}"
                );
                Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "the prompt was not fully written before the CLI exited",
                ))
            }
            Ok(Ok(Err(e))) => Err(e),
            // Completed, or the task was cancelled (nothing was left to finish).
            Ok(_) => Ok(()),
            Err(_) => {
                handle.abort();
                Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the prompt was not fully written before the CLI exited",
                ))
            }
        }
    }
}

/// How long [`PromptWriter::finish`] waits for a writer that is still running after the child has
/// exited.
pub const PROMPT_WRITE_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

impl Drop for PromptWriter {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}

/// The engine-owned folder the per-call system prompt files live in:
/// `<Camerata cache dir>/tmp/system-prompts/` ([`crate::state_dir::cache_dir`]), never `$TMPDIR`.
/// The files are disposable (removed after each call and swept at start), so they stay in the
/// cache folder rather than beside the saved runs.
///
/// Each call's file is client data (the chat's carries project layers), so it must not sit in a
/// shared temp folder, and a quit that skips destructors (`process::exit`, SIGKILL, a crash) must
/// not leave it behind for good: [`remove_live_system_prompts`] runs from the shutdown handler and
/// [`sweep_leftover_system_prompts`] at server start.
pub fn system_prompt_root() -> std::path::PathBuf {
    crate::state_dir::cache_dir()
        .join("tmp")
        .join("system-prompts")
}

/// The directories of the system prompt files whose calls are in flight in this process.
fn live_system_prompts() -> &'static std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>
{
    static LIVE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>,
    > = std::sync::OnceLock::new();
    LIVE.get_or_init(Default::default)
}

/// Create `dir` and its missing parents, private to the owner where the platform has modes.
fn create_private_dir_all(dir: &std::path::Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Create the one directory `dir` (its parent must exist), private to the owner where the
/// platform has modes. Fails if anything is already at that path.
fn create_private_leaf(dir: &std::path::Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// A private copy of a system prompt on disk, for `claude --system-prompt-file`.
///
/// A system prompt can be as large as the prompt (the chat's carries the whole manuals), and
/// `--system-prompt <text>` puts it in the argument list, which the OS caps. The file is created
/// in its own private directory (mode 0700) under [`system_prompt_root`], is readable by its owner
/// alone (0600), is registered as live, and is removed with its directory when this value is
/// dropped: on success, error, timeout or kill, whichever way the call ends. A quit that runs no
/// destructors is covered by [`remove_live_system_prompts`] (shutdown) and
/// [`sweep_leftover_system_prompts`] (start). It is a file and not stdin because the flag REPLACES
/// the Claude Code scaffolding, which folding the text into the prompt would not do.
pub struct SystemPromptFile {
    dir: std::path::PathBuf,
    file: std::path::PathBuf,
}

impl SystemPromptFile {
    /// Write `text` to a new private file under [`system_prompt_root`].
    pub fn create(text: &str) -> std::io::Result<Self> {
        Self::create_in(&system_prompt_root(), text)
    }

    /// As [`Self::create`], under `root`.
    pub fn create_in(root: &std::path::Path, text: &str) -> std::io::Result<Self> {
        use std::io::Write;
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        create_private_dir_all(root)?;
        // `<pid>-<n>-<nanos>`: the leading pid is what the start-up sweep reads to tell a dead
        // process's leftovers from a live one's.
        let dir = root.join(format!(
            "{}-{}-{nanos}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        // The leaf is created on its own, never recursively: it fails if the name exists (a
        // planted directory or a symlink included) instead of using it.
        create_private_leaf(&dir)?;
        let file = dir.join("system-prompt.txt");
        // Owned (and so registered and removed on drop) from here on, a failed write included.
        let this = Self { dir, file };
        if let Ok(mut live) = live_system_prompts().lock() {
            live.insert(this.dir.clone());
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(&this.file)
            .and_then(|mut f| f.write_all(text.as_bytes()))?;
        Ok(this)
    }

    /// The file's path, for `--system-prompt-file`.
    pub fn path(&self) -> &std::path::Path {
        &self.file
    }
}

impl Drop for SystemPromptFile {
    fn drop(&mut self) {
        if let Ok(mut live) = live_system_prompts().lock() {
            live.remove(&self.dir);
        }
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

/// Remove the system prompt files of every call in flight in this process. For the shutdown
/// handler, which ends the process with `process::exit` (no destructors run).
pub fn remove_live_system_prompts() {
    if let Ok(mut live) = live_system_prompts().lock() {
        for dir in live.drain() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// At start, remove the system prompt directories under `root` left by a process that is gone
/// (a SIGKILL, a crash, a power cut), and any of this process's own that are not in flight.
/// A directory of ANOTHER live process (the CLI running beside the server) is left alone. Returns
/// how many were removed.
pub fn sweep_leftover_system_prompts_in(root: &std::path::Path) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let own = std::process::id();
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let pid = entry
            .file_name()
            .to_str()
            .and_then(|n| n.split('-').next())
            .and_then(|p| p.parse::<u32>().ok());
        let stale = match pid {
            Some(pid) if pid == own => !live_system_prompts()
                .lock()
                .is_ok_and(|live| live.contains(&path)),
            Some(pid) => !crate::process_alive::is_alive(pid),
            // Not a name this module made: not ours to judge.
            None => false,
        };
        if stale && std::fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// [`sweep_leftover_system_prompts_in`] over [`system_prompt_root`].
pub fn sweep_leftover_system_prompts() -> usize {
    sweep_leftover_system_prompts_in(&system_prompt_root())
}

/// The name of [`engine_empty_cwd`]'s folder, before the process id.
const EMPTY_CWD_PREFIX: &str = "camerata-claude-cwd-";

/// At start, remove the empty working folders ([`engine_empty_cwd`]) under `temp_root` that a
/// process that is gone left behind. The folder lives as long as its process (it is held in a
/// static, which is never dropped), so no destructor can remove it; this sweep is its cleanup
/// (#82). This process's own folder and a live process's are left alone, and so is anything that
/// is not a folder of that exact name. Returns how many were removed.
pub fn sweep_leftover_empty_cwds_in(temp_root: &std::path::Path) -> usize {
    let Ok(entries) = std::fs::read_dir(temp_root) else {
        return 0;
    };
    let own = std::process::id();
    let mut removed = 0;
    for entry in entries.flatten() {
        let pid = entry
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix(EMPTY_CWD_PREFIX))
            .and_then(|p| p.parse::<u32>().ok());
        let Some(pid) = pid else {
            continue;
        };
        // `file_type` does not follow a link: only a real folder of that name is ours.
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if !is_dir || pid == own || crate::process_alive::is_alive(pid) {
            continue;
        }
        if std::fs::remove_dir_all(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// [`sweep_leftover_empty_cwds_in`] over the system temp folder.
pub fn sweep_leftover_empty_cwds() -> usize {
    sweep_leftover_empty_cwds_in(&std::env::temp_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_the_env_value_when_set_else_claude_on_path() {
        assert_eq!(
            program_from(Some("/opt/claude/bin/claude".into())),
            std::ffi::OsString::from("/opt/claude/bin/claude")
        );
        assert_eq!(program_from(None), std::ffi::OsString::from("claude"));
        assert_eq!(
            program_from(Some("  ".into())),
            std::ffi::OsString::from("claude")
        );
        assert_eq!(CLAUDE_PROGRAM_ENV, "CAMERATA_CLAUDE_PROGRAM");
    }

    #[test]
    fn surrounding_whitespace_is_trimmed_from_the_program() {
        assert_eq!(
            program_from(Some("  /opt/claude/bin/claude\n".into())),
            std::ffi::OsString::from("/opt/claude/bin/claude")
        );
    }

    #[test]
    fn a_relative_program_is_refused_with_a_clear_message() {
        let err = validated_from(Some("bin/claude".into())).unwrap_err();
        assert!(err.contains("CAMERATA_CLAUDE_PROGRAM"), "{err}");
        assert!(err.contains("`bin/claude`"), "{err}");
        assert!(err.contains("absolute path"), "{err}");
        assert!(
            !err.contains('\u{2014}') && !err.contains('\u{2013}'),
            "{err}"
        );
        // A bare name is relative too.
        assert!(validated_from(Some("claude".into())).is_err());
        // Absolute, unset and blank pass; the absolute one is trimmed.
        assert_eq!(
            validated_from(Some(" /opt/claude ".into())).unwrap(),
            std::ffi::OsString::from("/opt/claude")
        );
        assert_eq!(
            validated_from(None).unwrap(),
            std::ffi::OsString::from("claude")
        );
        assert_eq!(
            validated_from(Some("   ".into())).unwrap(),
            std::ffi::OsString::from("claude")
        );
    }

    #[test]
    fn the_key_is_explicitly_removed_from_the_child_environment() {
        let mut cmd = std::process::Command::new("claude");
        scrub_anthropic_key_env(&mut cmd);
        for name in [
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "CAMERATA_GITHUB_TOKEN",
        ] {
            assert!(
                cmd.get_envs().any(|(k, v)| k == name && v.is_none()),
                "{name} is handed on"
            );
        }
    }

    /// A writer that fails every write with `kind`.
    struct FailingWriter(std::io::ErrorKind);

    impl tokio::io::AsyncWrite for FailingWriter {
        fn poll_write(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            _buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            std::task::Poll::Ready(Err(std::io::Error::from(self.0)))
        }
        fn poll_flush(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
        fn poll_shutdown(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }

    /// A writer that never accepts a byte: a child that does not read its stdin.
    struct StalledWriter;

    impl tokio::io::AsyncWrite for StalledWriter {
        fn poll_write(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            _buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            std::task::Poll::Pending
        }
        fn poll_flush(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Pending
        }
        fn poll_shutdown(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Pending
        }
    }

    #[tokio::test]
    async fn any_write_failure_other_than_a_broken_pipe_is_returned_as_it_is() {
        let failed = PromptWriter::start(
            FailingWriter(std::io::ErrorKind::PermissionDenied),
            b"prompt".to_vec(),
        )
        .finish()
        .await;
        assert_eq!(
            failed.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }

    #[tokio::test]
    async fn a_broken_pipe_means_the_prompt_was_not_fully_written() {
        let result = PromptWriter::start(
            FailingWriter(std::io::ErrorKind::BrokenPipe),
            b"prompt".to_vec(),
        )
        .finish()
        .await;
        let err = result.expect_err("a child that closed its input early did not read it all");
        assert!(err.to_string().contains("not fully written"), "{err}");
    }

    #[tokio::test]
    async fn a_complete_write_delivers_every_byte_and_closes_the_input() {
        let (mut reader, writer) = tokio::io::duplex(64);
        let sent: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let w = PromptWriter::start(writer, sent.clone());
        let mut got = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut reader, &mut got)
            .await
            .unwrap();
        assert!(w.finish().await.is_ok());
        assert_eq!(got, sent);
    }

    /// A call that is killed or dropped leaves no writer behind.
    #[tokio::test]
    async fn dropping_the_writer_aborts_a_write_that_is_stuck() {
        let writer = PromptWriter::start(StalledWriter, b"prompt".to_vec());
        let handle = writer.handle.as_ref().unwrap().abort_handle();
        drop(writer);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !handle.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the stuck writer task was aborted");
    }

    /// The live-directory registry is process-wide, and the shutdown cleanup empties it: the tests
    /// that create files hold this so one's cleanup never removes another's file mid-test.
    fn registry_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A fresh private root for one test, removed when it drops.
    struct Root(std::path::PathBuf);
    impl Root {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "camerata-api-types-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&p);
            Self(p)
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_system_prompt_file_is_private_holds_the_text_and_goes_when_dropped() {
        let _registry = registry_lock();
        use std::os::unix::fs::PermissionsExt;
        let root = Root::new("private");
        let text = "line one\nline two\n".repeat(100_000);
        let file = SystemPromptFile::create_in(&root.0, &text).unwrap();
        let path = file.path().to_path_buf();
        let dir = path.parent().unwrap().to_path_buf();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&root.0), 0o700);
        drop(file);
        assert!(!path.exists(), "the file is removed on drop");
        assert!(!dir.exists(), "so is its private directory");
    }

    /// The per-call directory is created fresh: a name that already exists (a directory, or a
    /// symlink someone planted) makes creation fail instead of being used.
    #[cfg(unix)]
    #[test]
    fn a_leaf_name_that_already_exists_makes_creation_fail_and_is_left_alone() {
        let _registry = registry_lock();
        let root = Root::new("leaf");
        std::fs::create_dir_all(&root.0).unwrap();
        let existing = root.0.join("existing");
        std::fs::create_dir_all(&existing).unwrap();
        assert!(create_private_leaf(&existing).is_err());
        let target = root.0.join("elsewhere");
        std::fs::create_dir_all(&target).unwrap();
        let link = root.0.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(create_private_leaf(&link).is_err());
        assert!(target.exists(), "what the link points at is untouched");
        assert!(create_private_leaf(&root.0.join("fresh")).is_ok());
    }

    #[test]
    fn the_root_is_the_engine_cache_folder_and_not_the_temp_folder() {
        let root = system_prompt_root();
        assert!(root.ends_with("tmp/system-prompts"), "{root:?}");
        assert!(root.starts_with(crate::state_dir::cache_dir()), "{root:?}");
    }

    /// A process that is gone leaves its directory behind; the next start removes it, and leaves
    /// a live process's and this one's in-flight directories alone.
    #[cfg(unix)]
    #[test]
    fn a_leftover_directory_of_a_dead_process_is_removed_at_start() {
        let _registry = registry_lock();
        let root = Root::new("sweep");
        std::fs::create_dir_all(&root.0).unwrap();
        // A pid that is certainly gone: above any pid the OS hands out.
        let dead = 3_999_999u32;
        let leftover = root.0.join(format!("{dead}-0-1"));
        std::fs::create_dir_all(&leftover).unwrap();
        std::fs::write(leftover.join("system-prompt.txt"), "client data").unwrap();
        // Another live process's (the parent shell of the test run is alive).
        let live_other = root
            .0
            .join(format!("{}-0-1", std::os::unix::process::parent_id()));
        std::fs::create_dir_all(&live_other).unwrap();
        // This process, in flight.
        let in_flight = SystemPromptFile::create_in(&root.0, "now").unwrap();
        // This process, but no longer in flight (a previous life with the same pid).
        let own_stale = root.0.join(format!("{}-999-1", std::process::id()));
        std::fs::create_dir_all(&own_stale).unwrap();
        // Not one of ours.
        let foreign = root.0.join("notes");
        std::fs::create_dir_all(&foreign).unwrap();

        let removed = sweep_leftover_system_prompts_in(&root.0);
        assert_eq!(removed, 2);
        assert!(!leftover.exists(), "the dead process's directory is gone");
        assert!(!own_stale.exists());
        assert!(live_other.exists(), "a live process's is left alone");
        assert!(
            in_flight.path().exists(),
            "an in-flight call's is left alone"
        );
        assert!(
            foreign.exists(),
            "a name this module did not make is left alone"
        );
    }

    /// A pid no process can have: one the OS never hands out. Linux hands out pids below
    /// `/proc/sys/kernel/pid_max`; macOS below 99999 (`PID_MAX`). `offset` picks a distinct one.
    #[cfg(unix)]
    fn never_handed_out_pid(offset: u32) -> u32 {
        #[cfg(target_os = "linux")]
        let first_free: u32 = std::fs::read_to_string("/proc/sys/kernel/pid_max")
            .expect("pid_max is readable")
            .trim()
            .parse()
            .expect("pid_max is a number");
        #[cfg(not(target_os = "linux"))]
        let first_free: u32 = 99_999;
        let pid = first_free + offset;
        assert!(
            !crate::process_alive::is_alive(pid),
            "pid {pid} is above every pid the OS hands out, yet answers"
        );
        pid
    }

    /// Every process makes one empty working folder for its `claude` calls and cannot remove it
    /// itself; the next start removes a gone process's, and leaves the rest alone.
    #[cfg(unix)]
    #[test]
    fn a_gone_process_empty_working_folder_is_removed_at_start() {
        let root = Root::new("cwd-sweep");
        std::fs::create_dir_all(&root.0).unwrap();
        let folder = |suffix: &str| root.0.join(format!("{EMPTY_CWD_PREFIX}{suffix}"));
        // A pid that is certainly gone: one the OS never hands out.
        let gone = folder(&never_handed_out_pid(0).to_string());
        // Another live process's (the parent shell of the test run is alive).
        let live_other = folder(&std::os::unix::process::parent_id().to_string());
        // This process's own, still in use.
        let own = folder(&std::process::id().to_string());
        // Not a name this module makes.
        let foreign = folder("notes");
        for dir in [&gone, &live_other, &own, &foreign] {
            std::fs::create_dir_all(dir).unwrap();
        }
        // A file (not a folder) with a gone process's name.
        let file = folder(&never_handed_out_pid(1).to_string());
        std::fs::write(&file, "not a folder").unwrap();
        // A link with a gone process's name (the temp folder is shared): not ours, even though
        // what it points at is a folder.
        let target = root.0.join("linked");
        std::fs::create_dir_all(&target).unwrap();
        let link = folder(&never_handed_out_pid(2).to_string());
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert_eq!(sweep_leftover_empty_cwds_in(&root.0), 1);
        assert!(!gone.exists(), "the gone process's folder is removed");
        assert!(live_other.exists(), "a live process's is left alone");
        assert!(own.exists(), "this process's own is left alone");
        assert!(
            foreign.exists(),
            "a name this module did not make is left alone"
        );
        assert!(file.exists(), "a file is not a working folder");
        assert!(link.symlink_metadata().is_ok(), "a link is left alone");
        assert!(target.exists());
    }

    /// The start-up entry point sweeps the system temp folder, where [`engine_empty_cwd`] makes
    /// its folder.
    ///
    /// The count is not asserted: the folder is shared, so a server starting in another test
    /// process may sweep it between the plant and this call, and this call then removes nothing.
    /// Every such sweep goes through this same entry point (the server's start-up is its only
    /// caller), so a broken entry point cannot be covered by another's sweep.
    #[cfg(unix)]
    #[test]
    fn the_start_up_sweep_reads_the_system_temp_folder() {
        // A pid that is certainly gone, distinct from the other sweep test's.
        let gone =
            std::env::temp_dir().join(format!("{EMPTY_CWD_PREFIX}{}", never_handed_out_pid(3)));
        std::fs::create_dir_all(&gone).unwrap();
        sweep_leftover_empty_cwds();
        assert!(!gone.exists(), "the start-up sweep left {}", gone.display());
    }

    /// The shutdown handler ends the process without destructors: it removes what is in flight.
    #[test]
    fn the_shutdown_cleanup_removes_a_live_registered_directory() {
        let _registry = registry_lock();
        let root = Root::new("shutdown");
        let file = SystemPromptFile::create_in(&root.0, "client data").unwrap();
        let path = file.path().to_path_buf();
        assert!(path.exists());
        remove_live_system_prompts();
        assert!(!path.exists(), "removed by the shutdown cleanup");
        drop(file); // a later drop is a harmless no-op
    }

    /// As Claude Code's documentation gives them: its own variable first, then `/tmp` on macOS and
    /// the system's temp folder elsewhere.
    #[cfg(unix)]
    #[test]
    fn the_temp_folder_of_claude_code_is_found_as_documented() {
        let root = Root::new("temp-bases");
        std::fs::create_dir_all(&root.0).unwrap();
        let base = std::fs::canonicalize(&root.0).unwrap();
        let (real, link) = (base.join("real"), base.join("link"));
        std::fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let none = std::path::PathBuf::from("/not-there");
        assert_eq!(
            temp_bases_from(Some(link.clone().into()), true, none.clone()),
            [link.clone(), real.clone()],
            "a link is named both ways"
        );
        assert_eq!(
            temp_bases_from(None, true, none.clone())[0],
            std::path::Path::new("/tmp")
        );
        assert_eq!(temp_bases_from(None, false, none.clone()), [none]);
        let slash = format!("{}/", real.display());
        let bases = temp_bases_from(None, false, slash.into());
        assert_eq!(
            bases[0].as_os_str(),
            real.as_os_str(),
            "no slash at its end"
        );
    }
}
