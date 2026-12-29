//! Messages, settings, schedules, AI tools and stored data in an inspection (#1808): the comparisons
//! of two ends that so far speak to the operator only.
//!
//! Code reads both ends and holds them against each other ([`camerata_checks::message_ends`],
//! [`camerata_checks::setting_ends`], [`camerata_checks::schedule_ends`],
//! [`camerata_checks::tool_ends`], [`camerata_checks::stored_ends`]). No model is asked, so it costs
//! nothing. What comes out are lines for the run's notes, or for stderr on the command line. It is
//! no finding and changes neither the report nor the estimate.
//!
//! Each has a switch of its own, off by default ([`MoreEnds::from_env`]). With all of them off
//! nothing here runs. The table of what was decided is `docs/design/three-comparisons.md`.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use camerata_api_types::features::Feature;
use camerata_checks::arch_checker::RepoView;
use camerata_checks::client_server::Place;
use camerata_checks::ends_files::{is_env_file, may_hold_code, may_name_something};
use camerata_checks::ends_stop::Stop;
use camerata_checks::extract::highlight_budget::HighlightBudget;
use camerata_checks::{message_ends, schedule_ends, setting_ends, stored_ends, tool_ends};
use serde::{Deserialize, Serialize};

use crate::onboard::files::{is_regular_file_inside, ExtractedRepo, MAX_FILE_BYTES};

#[cfg(test)]
mod tests;

/// Which of these comparisons a run makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MoreEnds {
    pub messages: bool,
    pub settings: bool,
    pub schedules: bool,
    pub ai_tools: bool,
    /// A count only: nobody has decided on a comparison.
    pub stored_data: bool,
}

impl MoreEnds {
    /// What the operator's environment switches on.
    pub fn from_env() -> Self {
        Self {
            messages: Feature::CompareMessages.on_in_environment(),
            settings: Feature::CompareSettings.on_in_environment(),
            schedules: Feature::CompareSchedules.on_in_environment(),
            ai_tools: Feature::CompareAiTools.on_in_environment(),
            stored_data: Feature::CountStoredData.on_in_environment(),
        }
    }

    /// Whether none is switched on.
    pub fn is_off(&self) -> bool {
        *self == Self::default()
    }

    /// Each by its name, with whether it is on.
    fn each(&self) -> [(&'static str, bool); 5] {
        [
            ("messages", self.messages),
            ("settings", self.settings),
            ("schedules", self.schedules),
            ("AI tools", self.ai_tools),
            ("stored data", self.stored_data),
        ]
    }

    /// The names of those that are on.
    pub fn names(&self) -> Vec<String> {
        let on = self.each().into_iter().filter(|(_, on)| *on);
        on.map(|(name, _)| name.to_string()).collect()
    }

    /// Take over what a run started with (`recorded`), and return the note when that differs.
    pub(crate) fn hold(&mut self, recorded: Self) -> Option<String> {
        let chosen = std::mem::replace(self, recorded);
        let both = recorded.each().into_iter().zip(chosen.each());
        let kept: Vec<String> = both
            .filter(|((_, recorded), (_, chosen))| recorded != chosen)
            .map(|((name, on), _)| format!("{name} {}", if on { "on" } else { "off" }))
            .collect();
        (!kept.is_empty()).then(|| {
            format!(
                "Comparing two ends stays as this run started: {}.",
                kept.join(", ")
            )
        })
    }
}

/// How the lines of each comparison start. The message of a run in the app shows the first line of
/// each and counts the others (`run_store::in_short`).
pub(crate) const STARTS: [&str; 5] = [
    "Compared messages",
    "Compared settings",
    "Compared schedules",
    "Compared AI tools",
    "Counted stored data",
];

/// The lines a run has for its operator. Every copy of the run's controls writes into the same
/// list, and whoever started the run takes them out at its end.
#[derive(Clone, Default)]
pub struct OperatorLines(Arc<Mutex<Vec<String>>>);

impl OperatorLines {
    fn list(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn add(&self, of: &str, lines: Vec<String>) {
        /// The most lines one comparison gives of one repository. The rest is counted.
        const MOST: usize = 60;
        let more = lines.len().saturating_sub(MOST);
        let mut list = self.list();
        if lines.is_empty() {
            list.push(format!("{of}: nothing to compare."));
        }
        let shown = lines.iter().take(MOST).map(|line| {
            // Names from the code: on one line, and without a secret they may hold.
            format!("{of}: {}", crate::two_ends::own_words(line))
        });
        list.extend(shown);
        if more > 0 {
            list.push(format!("{of}: {more} more lines are not shown."));
        }
    }

    /// The lines so far. The list is empty afterwards.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.list())
    }
}

impl std::fmt::Debug for OperatorLines {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OperatorLines({})", self.list().len())
    }
}

/// What a run says is no setting of it.
impl PartialEq for OperatorLines {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// One repository, with the files that no comparison can see.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Repo {
    files: Vec<(String, String)>,
    /// Files that exist and are not in `files`, each with the reason. An end may stand there.
    missing: Vec<(String, String)>,
    /// Where the files stand.
    root: std::path::PathBuf,
}

/// A file that may hold code and that no agent is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotShown {
    pub path: String,
    pub why: String,
    /// What stands in it, when it could be read on this machine.
    pub text: Option<String>,
}

const TOO_LARGE: &str = "it is too large to read";
const LONG_LINE: &str = "a line in it is too long";

/// The most that is read beside the inspected files.
const MAX_MORE_BYTES: usize = 64 * 1024 * 1024;

impl Repo {
    /// The files of the inspection, and those it leaves out that may still hold an end: files that a
    /// tool wrote, and files of a type the inspection does not read (`Makefile`, `lib/router.ex`).
    /// They are read here on this machine only. A file excluded by agreement is not opened.
    pub(crate) fn read(root: &Path, found: &ExtractedRepo) -> Self {
        let mut files = [found.files.as_slice(), &found.reference_files].concat();
        let mut missing: Vec<(String, String)> = Vec::new();
        let left_out: [(&str, &[String]); 9] = [
            (TOO_LARGE, &found.skipped_oversize),
            (
                "over the limit on the number of files",
                &found.skipped_beyond_cap,
            ),
            ("it could not be read as text", &found.skipped_unreadable),
            (LONG_LINE, &found.skipped_long_line),
            ("it is too deeply nested to read", &found.skipped_too_deep),
            ("it is too deeply nested to read", &found.too_deep_on_disk),
            ("excluded by agreement", &found.excluded_by_agreement),
            ("its name cannot be read", &found.names_not_text),
            ("links are not followed", &links_out(root, found)),
        ];
        for (why, paths) in left_out {
            let paths = paths.iter().filter(|path| may_name_something(path));
            missing.extend(paths.map(|path| (path.clone(), why.to_string())));
        }
        let folder = |path: &String| (path.clone(), "a submodule that was not fetched".to_string());
        missing.extend(found.submodules.iter().map(folder));
        if found.reference_truncated {
            let why = "over the limit on the number of files".to_string();
            missing.push(("(more files that a tool wrote)".to_string(), why));
        }
        if found.git_read_failure.is_some() {
            let why = "the list of committed files could not be read".to_string();
            missing.push(("(files that git ignores)".to_string(), why));
        }
        let mut left = MAX_MORE_BYTES;
        for (paths, is_text) in [
            (&found.generated, true),
            (&found.not_inspected, true),
            (&found.unrecognized, false),
        ] {
            for path in paths.iter().filter(|path| may_name_something(path)) {
                match read_text(&root.join(path), root, left) {
                    Ok(text) => {
                        left -= text.len();
                        files.push((path.clone(), text));
                    }
                    // A file of an unknown type that is no text holds data.
                    Err(NOT_TEXT) if !is_text => {}
                    Err(why) => missing.push((path.clone(), why.to_string())),
                }
            }
        }
        Self {
            files,
            missing,
            root: root.to_path_buf(),
        }
    }

    /// The files, and those that code may stand in and that no agent is shown. For the step that
    /// traces open questions ([`crate::trace_questions`]). A file that is only too large is read
    /// here, to look for a name in it. One excluded by agreement is not opened.
    pub(crate) fn into_code(self) -> (Vec<(String, String)>, Vec<NotShown>) {
        let mut left = MAX_MORE_BYTES;
        let missing = self.missing_code().map(|(path, why)| {
            let may_open = [TOO_LARGE, LONG_LINE].contains(&why.as_str());
            let full = self.root.join(path);
            let text = (may_open && is_regular_file_inside(&self.root, &full))
                .then(|| std::fs::metadata(&full).ok())
                .flatten()
                .filter(|m| m.len() <= left as u64)
                .and_then(|_| std::fs::read_to_string(&full).ok());
            left -= text.as_ref().map_or(0, String::len).min(left);
            NotShown {
                path: path.clone(),
                why: why.clone(),
                text,
            }
        });
        let missing = missing.collect();
        (self.files, missing)
    }

    /// A repository whose every file was read.
    #[cfg(test)]
    pub(crate) fn whole(files: Vec<(String, String)>) -> Self {
        Self {
            files,
            ..Self::default()
        }
    }

    /// The missing files that code may stand in.
    fn missing_code(&self) -> impl Iterator<Item = &(String, String)> {
        self.missing.iter().filter(|(path, _)| may_hold_code(path))
    }
}

/// The links whose target the inspection does not know. One to a file or a folder of the repository
/// hides nothing: what stands there is read, or named itself. The target is looked up by its path
/// and never opened.
fn links_out(root: &Path, found: &ExtractedRepo) -> Vec<String> {
    let Ok(top) = root.canonicalize() else {
        return found.symlinks.clone();
    };
    let read = [&found.files, &found.reference_files];
    let named = [
        &found.skipped_oversize,
        &found.skipped_beyond_cap,
        &found.skipped_unreadable,
        &found.skipped_long_line,
        &found.skipped_too_deep,
        &found.too_deep_on_disk,
        &found.excluded_by_agreement,
        &found.excluded_noise_paths,
        &found.generated,
        &found.not_inspected,
        &found.unrecognized,
    ];
    let read = read.into_iter().flatten().map(|(path, _)| path);
    let known: Vec<&Path> = read
        .chain(named.into_iter().flatten())
        .map(Path::new)
        .collect();
    let is_known = |link: &String| {
        let target = root.join(link).canonicalize().ok();
        let inside = target.as_deref().and_then(|t| t.strip_prefix(&top).ok());
        inside.is_some_and(|target| known.iter().any(|path| path.starts_with(target)))
    };
    let links = found.symlinks.iter();
    links.filter(|link| !is_known(link)).cloned().collect()
}

const NOT_TEXT: &str = "it could not be read as text";

fn read_text(full: &Path, root: &Path, left: usize) -> Result<String, &'static str> {
    if !is_regular_file_inside(root, full) {
        return Err("links are not followed");
    }
    let size = std::fs::metadata(full).map_or(u64::MAX, |m| m.len());
    if size > MAX_FILE_BYTES.min(left) as u64 {
        return Err(TOO_LARGE);
    }
    let text = std::fs::read(full).ok().map(String::from_utf8);
    match text {
        Some(Ok(text)) if !text.contains('\0') => Ok(text),
        _ => Err(NOT_TEXT),
    }
}

/// One comparison inside a repository: its lines.
type Compare = fn(&RepoView<'_>, &Repo) -> Vec<String>;

/// Compare what stands inside one repository, and hand the repository back when its messages are to
/// be compared with those of the others.
pub(crate) async fn of_repo(
    on: MoreEnds,
    spec: &str,
    repo: Repo,
    highlight_budget: HighlightBudget,
    lines: &OperatorLines,
) -> Option<Repo> {
    let repo = Arc::new(repo);
    let [_, of_settings, of_schedules, of_tools, of_stored] = STARTS;
    let each: [(bool, &str, Compare); 4] = [
        (on.settings, of_settings, settings),
        (on.schedules, of_schedules, schedules),
        (on.ai_tools, of_tools, ai_tools),
        (on.stored_data, of_stored, stored_data),
    ];
    for (_, name, compare) in each.into_iter().filter(|(on, _, _)| *on) {
        let (of, repo) = (spec.to_string(), repo.clone());
        let found = within(MAX_TIME, move || {
            let view = RepoView {
                spec: &of,
                files: &repo.files,
                highlight_budget,
            };
            compare(&view, &repo)
        });
        lines.add(&format!("{name} in {spec}"), found.await);
    }
    on.messages.then(|| Arc::unwrap_or_clone(repo))
}

/// How long one comparison may take. The slowest repository seen takes a few seconds.
const MAX_TIME: Duration = Duration::from_secs(120);

/// The lines of a comparison. One that fails or takes too long says so and holds nothing else up.
///
/// It gets a thread of its own, which unlike a task of the runtime does not keep the program from
/// ending. Nobody can stop a thread from outside, so the comparison looks at a sign ([`Stop`]). It
/// is given when the time is up and when nobody waits any more, because the run was ended.
async fn within(
    limit: Duration,
    compare: impl FnOnce() -> Vec<String> + Send + 'static,
) -> Vec<String> {
    let (tell, found) = tokio::sync::oneshot::channel();
    let thread = std::thread::Builder::new().name("compare two ends".to_string());
    let stop = StopAtTheEnd(Stop::default());
    let sign = stop.0.clone();
    let started = thread.spawn(move || {
        let compare = std::panic::AssertUnwindSafe(|| sign.over(compare));
        // Nobody listens any more once the time is up.
        let _ = tell.send(std::panic::catch_unwind(compare));
    });
    if started.is_err() {
        return vec!["not compared, because no thread could be started".to_string()];
    }
    match tokio::time::timeout(limit, found).await {
        Ok(Ok(Ok(lines))) => lines,
        Ok(_) => {
            let left_out = crate::crash_text::LEFT_OUT;
            vec![format!(
                "not compared, because it failed: it crashed; {left_out}"
            )]
        }
        Err(_) => vec!["took too long, not compared.".to_string()],
    }
}

/// Gives the sign when it goes, whatever the reason.
struct StopAtTheEnd(Stop);

impl Drop for StopAtTheEnd {
    fn drop(&mut self) {
        self.0.give();
    }
}

fn settings(view: &RepoView<'_>, repo: &Repo) -> Vec<String> {
    let found = setting_ends::in_repo(view, repo.missing.is_empty(), true);
    found.map_or_else(Vec::new, |found| found.lines())
}

fn schedules(view: &RepoView<'_>, repo: &Repo) -> Vec<String> {
    // A schedule and a route stand in no file of settings.
    let all_read = repo.missing.iter().all(|(path, _)| is_env_file(path));
    let found = schedule_ends::in_repo(view, all_read, true);
    found.map_or_else(Vec::new, |found| found.lines())
}

fn ai_tools(view: &RepoView<'_>, repo: &Repo) -> Vec<String> {
    let mut ends = tool_ends::tool_ends(view);
    // Without a tool there is nothing that a missing file could hide.
    if ends.described.is_empty() {
        return tool_ends::compare::compare(&ends).lines();
    }
    let missing = repo.missing_code();
    ends.unread
        .extend(missing.map(|(path, why)| tool_ends::form::NotRead {
            place: top(path),
            reason: why.clone(),
            hides_code: true,
        }));
    tool_ends::compare::compare(&ends).lines()
}

fn stored_data(view: &RepoView<'_>, repo: &Repo) -> Vec<String> {
    let mut ends = stored_ends::stored_ends(view);
    if !ends.uses.is_empty() {
        let missing = repo.missing_code();
        ends.not_counted
            .extend(missing.map(|(path, why)| stored_ends::form::NotCounted {
                place: top(path),
                reason: why.clone(),
            }));
    }
    stored_ends::count::count(&ends).lines()
}

fn top(path: &str) -> Place {
    Place {
        file: path.to_string(),
        line: 1,
        end_line: 1,
    }
}

/// Compare the messages of all repositories together. A sender may have its receiver in another
/// one, so nothing is compared while one was not read (`all_read`).
pub(crate) async fn messages(repos: Vec<(String, Repo)>, all_read: bool, lines: &OperatorLines) {
    let of = STARTS[0];
    if !all_read {
        let why = "not compared, because a repository was not read.";
        lines.add(of, vec![why.to_string()]);
        return;
    }
    let found = within(MAX_TIME, move || {
        let missing: Vec<Vec<(String, String)>> = repos
            .iter()
            .map(|(_, repo)| repo.missing_code().cloned().collect())
            .collect();
        let sources: Vec<message_ends::Source<'_>> = repos
            .iter()
            .zip(&missing)
            .map(|((spec, repo), not_given)| message_ends::Source {
                spec,
                files: &repo.files,
                not_given,
            })
            .collect();
        let lists = message_ends::read(&sources);
        message_ends::compare(&lists).lines(&lists)
    });
    lines.add(of, found.await);
}
