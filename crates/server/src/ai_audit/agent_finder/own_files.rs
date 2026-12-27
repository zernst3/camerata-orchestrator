//! Files outside the room that belong to one call of Claude Code itself.
//!
//! A call that names a path outside its review room is not counted as reviewed. Two kinds of file
//! are no such path, because only this very call can have put them there: the copy Claude Code
//! saves of a large tool result, and a note the agent wrote itself into the scratch folder Claude
//! Code offers every session. Everything here is decided from the records Claude Code printed for
//! the call. What they do not prove stays outside.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

/// Where Claude Code keeps files of its own for a call in one room.
pub(crate) struct ClaudeFolders {
    /// The room, as the call knows it (its resolved path and the path as given).
    pub roots: Vec<PathBuf>,
    /// The state folder: `CLAUDE_CONFIG_DIR` when set, else `<home>/.claude`.
    pub state: PathBuf,
    /// The temp folders of this user: `<temp>/claude-<user id>`. Empty = none is known, so no
    /// scratch folder is recognized.
    pub temp: Vec<PathBuf>,
}

impl ClaudeFolders {
    /// The folders on this machine, for a call in the room at `roots`.
    pub(crate) fn of_this_machine(roots: &[PathBuf]) -> Self {
        Self {
            roots: roots.to_vec(),
            state: state_folder(),
            temp: user_temp_folders(roots),
        }
    }

    /// Whether `name` is the project folder Claude Code uses for this room: the room's absolute
    /// path with every character that is not a letter or digit replaced by `-`. Each call has a
    /// room folder of its own with a random name, so no other call has this project folder.
    fn is_project_of_room(&self, name: &str) -> bool {
        self.roots.iter().any(|root| {
            let derived: String = root
                .to_string_lossy()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            derived == name
        })
    }

    /// The session folder of a saved tool result: `path` is
    /// `<state folder>/projects/<this room's project folder>/<session>/tool-results/<file>`, and
    /// no part of it below the state folder is a symbolic link. A file that is gone by now passes:
    /// the agent has no tool that makes or removes a link.
    fn saved_result_session(&self, path: &str) -> Option<String> {
        let tail = plain_parts(path, &self.state)?;
        let [projects, project, session, results, _] = tail[..] else {
            return None;
        };
        (projects == "projects"
            && results == "tool-results"
            && self.is_project_of_room(project)
            && !has_link(&self.state, &tail))
        .then(|| session.to_string())
    }

    /// Whether a Read or a Grep names, exactly, a file Claude Code announced in this call's
    /// stream as the saved copy of one of its tool results.
    pub(crate) fn is_own_saved_result(&self, path: &str, saved: &[String]) -> bool {
        saved.iter().any(|s| s == path) && self.saved_result_session(path).is_some()
    }

    /// The session whose scratch folder in this room's project folder holds `path`:
    /// `<temp>/claude-<user id>/<this room's project folder>/<session>/scratchpad/<file>`, written
    /// without `.`, `..` or a doubled slash, and with no symbolic link on the way.
    fn scratch_session(&self, path: &str) -> Option<String> {
        self.temp.iter().find_map(|temp| {
            let tail = plain_parts(path, temp)?;
            let [project, session, folder, _, ..] = tail[..] else {
                return None;
            };
            (folder == "scratchpad"
                && self.is_project_of_room(project)
                && !temp.is_symlink()
                && !has_link(temp, &tail))
            .then(|| session.to_string())
        })
    }
}

/// The notes the agent of one call keeps in its session's scratch folder. It starts empty, and a
/// file counts only once this call has made it, so nothing of another part or project can be read
/// through it.
pub(crate) struct ScratchNotes<'a> {
    folders: &'a ClaudeFolders,
    /// The session ids Claude Code uses for this call. Its records carry one, and its own folders
    /// can carry another (seen with `--no-session-persistence`). Its first record may name the
    /// scratch folder itself, and a saved result shows the id too.
    sessions: HashSet<String>,
    made: HashSet<String>,
}

impl<'a> ScratchNotes<'a> {
    /// `init` is the first record Claude Code printed for the call.
    pub(crate) fn new(folders: &'a ClaudeFolders, init: &Value, saved: &[String]) -> Self {
        let announced = saved.iter().filter_map(|s| folders.saved_result_session(s));
        // Not a documented field, so it is known by its value: the path of a scratch folder.
        let named = init.as_object().into_iter().flat_map(|o| o.values());
        let named = named
            .filter_map(Value::as_str)
            .filter_map(|v| folders.scratch_session(&format!("{}/x", v.trim_end_matches('/'))));
        let stream = init["session_id"].as_str().map(str::to_string);
        Self {
            folders,
            sessions: stream
                .into_iter()
                .chain(announced)
                .chain(named)
                .filter(|s| !s.is_empty())
                .collect(),
            made: HashSet::new(),
        }
    }

    fn in_own_scratch(&self, path: &str) -> bool {
        self.folders
            .scratch_session(path)
            .is_some_and(|s| self.sessions.contains(&s))
    }

    /// Whether a Write or an Edit that Claude Code refused was aimed at a scratch folder of this
    /// call's own room. It wrote nothing and showed nothing, and the room's random name belongs to
    /// this call alone, so the session id does not matter here. This is how a call ends that keeps
    /// to Claude Code's advice: the deny rule for that folder refuses the write.
    pub(crate) fn is_refused_note(&self, path: &str) -> bool {
        self.folders.scratch_session(path).is_some()
    }

    /// Whether a Write to `path` that went through is one of the agent's own notes. `new_file` is
    /// whether Claude Code says it made a file that was not there before.
    pub(crate) fn write(&mut self, path: &str, new_file: bool) -> bool {
        if !self.in_own_scratch(path) {
            return false;
        }
        if new_file {
            self.made.insert(path.to_string());
        }
        self.made.contains(path)
    }

    /// Whether a Read, a Grep or an Edit of `path` stays in a note this call made before it.
    pub(crate) fn is_own_note(&self, path: &str) -> bool {
        self.made.contains(path) && self.in_own_scratch(path)
    }
}

/// The parts of `path` below `base`, or `None` when it is not below it or is not written plainly
/// (`.`, `..`, a doubled slash, a part that is not text).
fn plain_parts<'p>(path: &'p str, base: &Path) -> Option<Vec<&'p str>> {
    let rest = Path::new(path).strip_prefix(base).ok()?;
    let parts = rest
        .components()
        .map(|c| match c {
            Component::Normal(n) => n.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    // `components` drops `.` and doubled slashes, so the parts have to give the same text again.
    path.ends_with(&format!("/{}", parts.join("/")))
        .then_some(parts)
}

/// Whether a part of `tail` below `base` is a symbolic link on this disk.
fn has_link(base: &Path, tail: &[&str]) -> bool {
    let mut at = base.to_path_buf();
    tail.iter().any(|part| {
        at.push(part);
        at.is_symlink()
    })
}

fn state_folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".claude"))
        .unwrap_or_default()
}

/// `<temp>/claude-<user id>` for each temp folder Claude Code may use. The user id is the owner of
/// the room, which this program made just before the call.
#[cfg(unix)]
fn user_temp_folders(roots: &[PathBuf]) -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let Some(owner) = roots.iter().find_map(|r| std::fs::metadata(r).ok()) else {
        return Vec::new();
    };
    camerata_api_types::claude_cli::claude_temp_bases()
        .into_iter()
        .map(|base| base.join(format!("claude-{}", owner.uid())))
        .collect()
}

#[cfg(not(unix))]
fn user_temp_folders(_: &[PathBuf]) -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
#[path = "own_files_tests.rs"]
mod tests;
