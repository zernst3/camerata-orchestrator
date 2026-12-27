//! Everything the app asks the operating system for: file dialogs and the clipboard.
//!
//! [`Platform`] is the one seam. The desktop app uses [`DesktopPlatform`] (the native dialogs of
//! `rfd`, and the clipboard through the page, exactly as the call sites did before this file
//! existed). The liveview build that the click-through tests drive installs a
//! [`RecordingPlatform`] instead: a browser has no native dialog to click, so a test scripts the
//! answers ("the operator picks this folder", "saves to this path", "cancels") and reads back what
//! the app asked for. The call sites are one line each: `platform::current().save_file(...)`.
//!
//! `rfd` and the clipboard scripts are used here and nowhere else; a test below fails if a new
//! call site goes around this file.

use std::collections::VecDeque;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

/// What every method answers with: a boxed future that need not be `Send` (the native dialogs
/// and the page-script clipboard run on the UI thread).
pub type PlatformFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// A file the operator picked and the app read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// What came of a save dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveOutcome {
    /// The operator chose a place and the bytes were written there.
    Saved,
    /// The operator closed the dialog. Nothing was written and nothing is wrong.
    Cancelled,
    /// The operator chose a place and the write failed.
    Failed,
}

/// What came of a save dialog that knows places to ask about first, with the place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedAt {
    Saved(PathBuf),
    /// Nothing was written there: `hold` of [`Platform::save_file_in`] named the place.
    Held(PathBuf),
    Cancelled,
    Failed,
}

impl SavedAt {
    fn outcome(&self) -> SaveOutcome {
        match self {
            SavedAt::Saved(_) => SaveOutcome::Saved,
            // Nothing was written, and nothing is wrong.
            SavedAt::Held(_) | SavedAt::Cancelled => SaveOutcome::Cancelled,
            SavedAt::Failed => SaveOutcome::Failed,
        }
    }
}

/// The operating system, as far as the app is concerned.
pub trait Platform: Send + Sync {
    /// A folder picker. `None` when the operator cancels.
    fn pick_folder<'a>(&'a self, title: &'a str) -> PlatformFuture<'a, Option<PathBuf>>;
    /// A file picker for one kind of file, read in full. `None` when the operator cancels.
    fn pick_file<'a>(
        &'a self,
        filter_name: &'a str,
        extensions: &'a [&'a str],
    ) -> PlatformFuture<'a, Option<PickedFile>>;
    /// A file picker that answers the chosen path and reads nothing (for a field that holds a
    /// path). `None` when the operator cancels.
    fn pick_path<'a>(&'a self, title: &'a str) -> PlatformFuture<'a, Option<PathBuf>>;
    /// A save dialog that writes `content` where the operator chooses.
    fn save_file<'a>(
        &'a self,
        default_name: &'a str,
        content: &'a [u8],
    ) -> PlatformFuture<'a, SaveOutcome> {
        Box::pin(async move {
            self.save_file_in(None, default_name, content, &|_| false)
                .await
                .outcome()
        })
    }
    /// A save dialog that opens in `folder`. Where `hold` says yes to the chosen place nothing is
    /// written, and the place is answered so that the app can ask first.
    fn save_file_in<'a>(
        &'a self,
        folder: Option<&'a Path>,
        default_name: &'a str,
        content: &'a [u8],
        hold: &'a dyn Fn(&Path) -> bool,
    ) -> PlatformFuture<'a, SavedAt>;
    /// Put `text` on the system clipboard. `true` when something took it.
    fn copy_text<'a>(&'a self, text: &'a str) -> PlatformFuture<'a, bool>;
}

// ── The real thing ────────────────────────────────────────────────────────────────────────

/// The desktop app's platform: native dialogs and the webview clipboard.
#[derive(Debug, Clone, Copy, Default)]
pub struct DesktopPlatform;

impl Platform for DesktopPlatform {
    fn pick_folder<'a>(&'a self, title: &'a str) -> PlatformFuture<'a, Option<PathBuf>> {
        Box::pin(async move {
            rfd::AsyncFileDialog::new()
                .set_title(title)
                .pick_folder()
                .await
                .map(|folder| folder.path().to_path_buf())
        })
    }

    fn pick_file<'a>(
        &'a self,
        filter_name: &'a str,
        extensions: &'a [&'a str],
    ) -> PlatformFuture<'a, Option<PickedFile>> {
        Box::pin(async move {
            let file = rfd::AsyncFileDialog::new()
                .add_filter(filter_name, extensions)
                .pick_file()
                .await?;
            Some(PickedFile {
                name: file.file_name(),
                bytes: file.read().await,
            })
        })
    }

    fn pick_path<'a>(&'a self, title: &'a str) -> PlatformFuture<'a, Option<PathBuf>> {
        Box::pin(async move {
            rfd::AsyncFileDialog::new()
                .set_title(title)
                .pick_file()
                .await
                .map(|file| file.path().to_path_buf())
        })
    }

    fn save_file_in<'a>(
        &'a self,
        folder: Option<&'a Path>,
        default_name: &'a str,
        content: &'a [u8],
        hold: &'a dyn Fn(&Path) -> bool,
    ) -> PlatformFuture<'a, SavedAt> {
        Box::pin(async move {
            let mut dialog = rfd::AsyncFileDialog::new().set_file_name(default_name);
            if let Some(folder) = folder {
                dialog = dialog.set_directory(folder);
            }
            let Some(file) = dialog.save_file().await else {
                return SavedAt::Cancelled;
            };
            let path = file.path().to_path_buf();
            if hold(&path) {
                SavedAt::Held(path)
            } else if file.write(content).await.is_ok() {
                SavedAt::Saved(path)
            } else {
                SavedAt::Failed
            }
        })
    }

    fn copy_text<'a>(&'a self, text: &'a str) -> PlatformFuture<'a, bool> {
        Box::pin(copy_through(text, |script| async move {
            matches!(
                dioxus::document::eval(&script).await,
                Ok(serde_json::Value::Bool(true))
            )
        }))
    }
}

/// The desktop copy, with the page-script runner passed in so the order can be tested without a
/// webview: the clipboard bridge's own channel first when it is installed (the desktop webview
/// cannot reliably copy from page script), and when the bridge is absent or declines, the
/// page-script copy ([`copy_script`]: a selected textarea and `execCommand`, then the async API).
/// `run` evaluates one script and says whether it returned `true`.
pub async fn copy_through<R, Fut>(text: &str, mut run: R) -> bool
where
    R: FnMut(String) -> Fut,
    Fut: Future<Output = bool>,
{
    if let Some(script) = bridge_copy_script(text) {
        if run(script).await {
            return true;
        }
    }
    let Some(script) = copy_script(text) else {
        return false;
    };
    run(script).await
}

/// The text a permalink is copied with, through the clipboard bridge's own channel when it is
/// installed. Returns the script for the bridge. Pure.
pub fn bridge_copy_script(text: &str) -> Option<String> {
    let literal = serde_json::to_string(text).ok()?;
    Some(format!(
        "if (window.__camerataClipboardBridgeSend) {{ \
           window.__camerataClipboardBridgeSend({{ op: 'copy', text: {literal} }}); return true; \
         }} return false;"
    ))
}

/// The eval statement that copies `text` to the system clipboard. The text is embedded as a JSON
/// string literal so quotes, newlines and unicode round-trip verbatim. A hidden textarea plus
/// `execCommand('copy')` is the primary path (it works in the desktop webview, where the async
/// clipboard API is not available); the async API is the fallback. Pure.
pub fn copy_script(text: &str) -> Option<String> {
    let literal = serde_json::to_string(text).ok()?;
    Some(format!(
        "var t = {literal}; \
         var a = document.createElement('textarea'); \
         a.value = t; a.setAttribute('readonly', ''); \
         a.style.position = 'fixed'; a.style.opacity = '0'; \
         document.body.appendChild(a); a.select(); \
         var ok = false; \
         try {{ ok = document.execCommand('copy'); }} catch (e) {{ ok = false; }} \
         document.body.removeChild(a); \
         if (!ok && navigator.clipboard && navigator.clipboard.writeText) {{ \
           navigator.clipboard.writeText(t); ok = true; \
         }} \
         return ok;"
    ))
}

/// A picked path as a file field holds it: relative to the repo's own folder. A path that is
/// already relative is kept. An absolute one is cut after the first folder named like the repo
/// (`acme/portal` is the folder `portal`); with no such folder it stays whole, for the reviewer to
/// fix by hand.
pub fn path_in_repo(picked: &std::path::Path, repo: &str) -> String {
    let whole = picked.to_string_lossy().into_owned();
    let folder = repo.rsplit('/').next().unwrap_or_default();
    if !picked.is_absolute() || folder.is_empty() {
        return whole;
    }
    let parts: Vec<&std::ffi::OsStr> = picked
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(p) => Some(p),
            _ => None,
        })
        .collect();
    match parts.iter().position(|p| p.to_string_lossy() == folder) {
        Some(i) if i + 1 < parts.len() => parts[i + 1..]
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        _ => whole,
    }
}

// ── Which platform is installed ───────────────────────────────────────────────────────────

static PLATFORM: OnceLock<Arc<dyn Platform>> = OnceLock::new();

/// Install the platform for this process. The liveview build calls this first thing in `main`.
/// Fails (and changes nothing) when one is already installed, which includes the default having
/// been used.
///
/// # Errors
/// The platform that was refused, handed back.
pub fn install(platform: Arc<dyn Platform>) -> Result<(), Arc<dyn Platform>> {
    PLATFORM.set(platform)
}

/// The platform this process runs on: whatever [`install`] set, else [`DesktopPlatform`].
pub fn current() -> Arc<dyn Platform> {
    PLATFORM.get_or_init(|| Arc::new(DesktopPlatform)).clone()
}

// ── The test double ───────────────────────────────────────────────────────────────────────

/// The answers a test scripts, in the order the app will ask. A dialog asked with nothing
/// scripted is cancelled, and the call is recorded all the same.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    /// Answers to `pick_folder`; `None` is "the operator cancelled".
    #[serde(default)]
    pub folders: VecDeque<Option<PathBuf>>,
    /// Answers to `pick_file`: the path of a real file to read, or `None` to cancel.
    #[serde(default)]
    pub files: VecDeque<Option<PathBuf>>,
    /// Answers to `pick_path`: the path the operator chose, or `None` to cancel.
    #[serde(default)]
    pub paths: VecDeque<Option<PathBuf>>,
    /// Answers to `save_file`: the path to write to, or `None` to cancel.
    #[serde(default)]
    pub saves: VecDeque<Option<PathBuf>>,
    /// Answers to `copy_text`; with none left the clipboard takes the text.
    #[serde(default)]
    pub clipboard: VecDeque<bool>,
}

/// One thing the app asked of the platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "call", rename_all = "snake_case")]
pub enum Call {
    PickFolder {
        title: String,
        answer: Option<PathBuf>,
    },
    PickFile {
        filter_name: String,
        extensions: Vec<String>,
        answer: Option<PathBuf>,
    },
    PickPath {
        title: String,
        answer: Option<PathBuf>,
    },
    SaveFile {
        /// The folder the dialog was opened in, when the app named one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<PathBuf>,
        default_name: String,
        bytes: usize,
        path: Option<PathBuf>,
        outcome: SaveOutcome,
        /// The place was answered for a question, not written.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        held: bool,
    },
    CopyText {
        text: String,
        taken: bool,
    },
}

#[derive(Debug, Default)]
struct Recorded {
    script: Script,
    calls: Vec<Call>,
}

/// A platform for tests: it answers from a [`Script`] and records every call.
#[derive(Debug, Default)]
pub struct RecordingPlatform {
    inner: Mutex<Recorded>,
}

impl RecordingPlatform {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Recorded> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Add answers behind the ones already scripted.
    pub fn script(&self, more: Script) {
        let mut inner = self.lock();
        inner.script.folders.extend(more.folders);
        inner.script.files.extend(more.files);
        inner.script.paths.extend(more.paths);
        inner.script.saves.extend(more.saves);
        inner.script.clipboard.extend(more.clipboard);
    }

    /// Every call so far, oldest first.
    pub fn calls(&self) -> Vec<Call> {
        self.lock().calls.clone()
    }
}

impl Platform for RecordingPlatform {
    fn pick_folder<'a>(&'a self, title: &'a str) -> PlatformFuture<'a, Option<PathBuf>> {
        let mut inner = self.lock();
        let answer = inner.script.folders.pop_front().flatten();
        inner.calls.push(Call::PickFolder {
            title: title.to_string(),
            answer: answer.clone(),
        });
        Box::pin(std::future::ready(answer))
    }

    fn pick_file<'a>(
        &'a self,
        filter_name: &'a str,
        extensions: &'a [&'a str],
    ) -> PlatformFuture<'a, Option<PickedFile>> {
        let mut inner = self.lock();
        let answer = inner.script.files.pop_front().flatten();
        inner.calls.push(Call::PickFile {
            filter_name: filter_name.to_string(),
            extensions: extensions.iter().map(ToString::to_string).collect(),
            answer: answer.clone(),
        });
        let picked = answer.and_then(|path| {
            let bytes = std::fs::read(&path).ok()?;
            let name = path.file_name()?.to_string_lossy().to_string();
            Some(PickedFile { name, bytes })
        });
        Box::pin(std::future::ready(picked))
    }

    fn pick_path<'a>(&'a self, title: &'a str) -> PlatformFuture<'a, Option<PathBuf>> {
        let mut inner = self.lock();
        let answer = inner.script.paths.pop_front().flatten();
        inner.calls.push(Call::PickPath {
            title: title.to_string(),
            answer: answer.clone(),
        });
        Box::pin(std::future::ready(answer))
    }

    fn save_file_in<'a>(
        &'a self,
        folder: Option<&'a Path>,
        default_name: &'a str,
        content: &'a [u8],
        hold: &'a dyn Fn(&Path) -> bool,
    ) -> PlatformFuture<'a, SavedAt> {
        let mut inner = self.lock();
        let path = inner.script.saves.pop_front().flatten();
        let answer = match path.clone() {
            None => SavedAt::Cancelled,
            Some(p) if hold(&p) => SavedAt::Held(p),
            Some(p) if std::fs::write(&p, content).is_ok() => SavedAt::Saved(p),
            Some(_) => SavedAt::Failed,
        };
        inner.calls.push(Call::SaveFile {
            folder: folder.map(Path::to_path_buf),
            default_name: default_name.to_string(),
            bytes: content.len(),
            path,
            outcome: answer.outcome(),
            held: matches!(answer, SavedAt::Held(_)),
        });
        Box::pin(std::future::ready(answer))
    }

    fn copy_text<'a>(&'a self, text: &'a str) -> PlatformFuture<'a, bool> {
        let mut inner = self.lock();
        let taken = inner.script.clipboard.pop_front().unwrap_or(true);
        inner.calls.push(Call::CopyText {
            text: text.to_string(),
            taken,
        });
        Box::pin(std::future::ready(taken))
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Poll, Waker};

    use super::*;

    /// Run a platform future that is already ready. The recording platform never waits.
    fn ready<T>(mut f: PlatformFuture<'_, T>) -> T {
        match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("the recording platform answered later than now"),
        }
    }

    /// The package of a client in the repository of the client: asked about, not written.
    #[test]
    fn a_place_to_ask_about_is_answered_and_nothing_is_written_there() {
        let dir = tempfile::tempdir().unwrap();
        let (code, ours) = (dir.path().join("code.zip"), dir.path().join("ours.zip"));
        let platform = RecordingPlatform::new();
        platform.script(Script {
            saves: VecDeque::from([Some(code.clone()), Some(ours.clone()), None]),
            ..Script::default()
        });
        let hold = |p: &Path| p.ends_with("code.zip");
        let save = || ready(platform.save_file_in(Some(dir.path()), "p.zip", b"PK", &hold));
        assert_eq!(save(), SavedAt::Held(code.clone()));
        assert!(!code.exists());
        assert_eq!(save(), SavedAt::Saved(ours.clone()));
        assert_eq!(std::fs::read(&ours).unwrap(), b"PK");
        assert_eq!(save(), SavedAt::Cancelled);
        assert!(matches!(
            &platform.calls()[0],
            Call::SaveFile { folder: Some(at), held: true, .. } if at == dir.path()
        ));
    }

    #[test]
    fn platform_trait_stubs_dialogs_and_clipboard() {
        let dir = tempfile::tempdir().unwrap();
        let save_to = dir.path().join("export.zip");
        let import = dir.path().join("project.json");
        std::fs::write(&import, b"{\"name\":\"acme\"}").unwrap();

        let platform = RecordingPlatform::new();
        platform.script(Script {
            folders: VecDeque::from([Some(PathBuf::from("/Users/auditor/clones")), None]),
            files: VecDeque::from([Some(import)]),
            paths: VecDeque::new(),
            saves: VecDeque::from([Some(save_to.clone()), None]),
            clipboard: VecDeque::from([false]),
        });

        // The folder picker answers what was scripted, then cancels once the script runs out.
        assert_eq!(
            ready(platform.pick_folder("Choose a folder")),
            Some(PathBuf::from("/Users/auditor/clones"))
        );
        assert_eq!(ready(platform.pick_folder("Choose a folder")), None);
        assert_eq!(ready(platform.pick_folder("Choose a folder")), None);

        // The file picker reads the real file it was pointed at.
        let picked = ready(platform.pick_file("JSON", &["json"])).unwrap();
        assert_eq!(picked.name, "project.json");
        assert_eq!(picked.bytes, b"{\"name\":\"acme\"}");
        assert_eq!(ready(platform.pick_file("JSON", &["json"])), None);

        // A save writes the bytes where the script said; the next one is cancelled and writes
        // nothing.
        assert_eq!(
            ready(platform.save_file("export.zip", b"PK-bytes")),
            SaveOutcome::Saved
        );
        assert_eq!(std::fs::read(&save_to).unwrap(), b"PK-bytes");
        assert_eq!(
            ready(platform.save_file("other.zip", b"x")),
            SaveOutcome::Cancelled
        );

        // The clipboard refuses once (scripted), then takes everything.
        assert!(!ready(platform.copy_text("first")));
        assert!(ready(platform.copy_text("second")));

        let calls = platform.calls();
        assert_eq!(calls.len(), 9, "{calls:?}");
        assert!(matches!(
            &calls[3],
            Call::PickFile { filter_name, extensions, .. }
                if filter_name == "JSON" && extensions == &["json".to_string()]
        ));
        assert!(matches!(
            &calls[5],
            Call::SaveFile { default_name, bytes: 8, outcome: SaveOutcome::Saved, .. }
                if default_name == "export.zip"
        ));
        assert!(matches!(
            &calls[8],
            Call::CopyText { text, taken: true } if text == "second"
        ));
    }

    #[test]
    fn a_picked_path_is_given_relative_to_the_repo_folder() {
        use std::path::Path;
        assert_eq!(
            path_in_repo(
                Path::new("/Users/auditor/clones/portal/src/orders/repo.rs"),
                "acme/portal"
            ),
            "src/orders/repo.rs"
        );
        assert_eq!(
            path_in_repo(Path::new("src/orders/repo.rs"), "acme/portal"),
            "src/orders/repo.rs",
            "a relative path is kept"
        );
        assert_eq!(
            path_in_repo(Path::new("/Users/auditor/elsewhere/repo.rs"), "acme/portal"),
            "/Users/auditor/elsewhere/repo.rs",
            "no folder named like the repo: kept whole"
        );
        assert_eq!(
            path_in_repo(Path::new("/Users/auditor/portal"), "acme/portal"),
            "/Users/auditor/portal"
        );
        assert_eq!(
            path_in_repo(Path::new("/a/portal/x.rs"), ""),
            "/a/portal/x.rs"
        );
    }

    #[test]
    fn pick_path_answers_the_scripted_path_and_cancels_when_the_script_runs_out() {
        let platform = RecordingPlatform::new();
        platform.script(Script {
            paths: VecDeque::from([Some(PathBuf::from("/Users/auditor/portal/a.rs"))]),
            ..Script::default()
        });
        assert_eq!(
            ready(platform.pick_path("Choose the file")),
            Some(PathBuf::from("/Users/auditor/portal/a.rs"))
        );
        assert_eq!(ready(platform.pick_path("Choose the file")), None);
        assert!(matches!(
            &platform.calls()[0],
            Call::PickPath { title, answer: Some(_) } if title == "Choose the file"
        ));
    }

    #[test]
    fn a_script_round_trips_through_json_so_a_test_can_post_it() {
        let script = Script {
            folders: VecDeque::from([Some(PathBuf::from("/Users/auditor/a")), None]),
            saves: VecDeque::from([Some(PathBuf::from("/Users/auditor/out.zip"))]),
            clipboard: VecDeque::from([true, false]),
            ..Script::default()
        };
        let json = serde_json::to_string(&script).unwrap();
        assert_eq!(serde_json::from_str::<Script>(&json).unwrap(), script);
        assert!(
            serde_json::from_str::<Script>("{\"fodlers\":[]}").is_err(),
            "a misspelt key is refused, not ignored"
        );
    }

    #[test]
    fn the_clipboard_scripts_escape_the_text_as_one_literal() {
        let script =
            bridge_copy_script("acme/app@abc1234:src/a \"b\".rs:3\nhttps://x/y#L3").unwrap();
        assert!(script.contains("window.__camerataClipboardBridgeSend"));
        assert!(script.contains("\\n"), "{script}");
        assert!(script.contains("\\\"b\\\""), "{script}");
        let copy = copy_script("line1\n\"quoted\" </script>").unwrap();
        assert!(copy.contains("execCommand('copy')"));
        assert!(copy.contains("\\n"), "{copy}");
    }

    /// WO16b changed one desktop behaviour: every page-script copy tries the clipboard bridge
    /// first. A copy must still reach the page-script path (the selected textarea and
    /// `execCommand('copy')`, which is what lands on the system clipboard in the webview) when the
    /// bridge is absent or declines, and must not run it when the bridge took the text.
    #[tokio::test]
    async fn a_desktop_copy_falls_through_to_the_page_script_when_the_bridge_is_absent() {
        use std::cell::RefCell;
        let text = "acme/app@abc1234:src/a.rs:3";
        let ran = RefCell::new(Vec::<String>::new());

        // The bridge is absent: its script answers false, then the page-script copy answers true.
        let ok = copy_through(text, |script| {
            ran.borrow_mut().push(script.clone());
            async move { !script.contains("__camerataClipboardBridgeSend") }
        })
        .await;
        assert!(ok, "the page-script copy reports the copy");
        let ran_now = ran.borrow().clone();
        assert_eq!(ran_now.len(), 2, "{ran_now:?}");
        assert!(ran_now[0].contains("__camerataClipboardBridgeSend"));
        assert!(ran_now[1].contains("execCommand('copy')"), "{}", ran_now[1]);
        assert!(ran_now[1].contains(text), "the text is in the script");

        // The bridge took it: the page-script copy never runs.
        ran.borrow_mut().clear();
        let ok = copy_through(text, |script| {
            ran.borrow_mut().push(script);
            async { true }
        })
        .await;
        assert!(ok);
        assert_eq!(ran.borrow().len(), 1, "{:?}", ran.borrow());

        // Neither takes it: the copy reports failure.
        assert!(!copy_through(text, |_| async { false }).await);
    }

    /// The rule the file's header states: native dialogs and clipboard scripts live here and
    /// nowhere else, so a host closure can always be driven with the recording platform.
    #[test]
    fn no_dialog_or_clipboard_call_goes_around_the_platform() {
        fn walk(dir: &std::path::Path, hits: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, hits);
                    continue;
                }
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                if path.extension().and_then(|e| e.to_str()) != Some("rs") || name == "platform.rs"
                {
                    continue;
                }
                // The two files that legitimately drive the webview's own editing commands: the
                // native Cmd C / Cmd X / Cmd A bridge and the clipboard probe. Neither is a
                // page-script copy; any other file calling `execCommand` in any quoting is a
                // bypass of the Platform.
                let may_edit = matches!(name, "desktop_chrome.rs" | "clipboard_probe.rs");
                let text = std::fs::read_to_string(&path).unwrap();
                for (n, line) in text.lines().enumerate() {
                    let code = line.trim_start();
                    if code.starts_with("//") {
                        continue;
                    }
                    if code.contains("rfd::")
                        || (!may_edit && code.contains("execCommand("))
                        || code.contains("clipboard.writeText")
                    {
                        hits.push(format!("{}:{}: {code}", path.display(), n + 1));
                    }
                }
            }
        }
        let mut hits = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut hits,
        );
        assert!(
            hits.is_empty(),
            "go through crate::platform instead:\n{}",
            hits.join("\n")
        );
    }
}
