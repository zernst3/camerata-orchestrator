//! Files outside the room that belong to one call of Claude Code itself.
//!
//! A call that names a path outside its review room is not counted as reviewed. Two kinds of file
//! are no such path, because only this very call can have put them there: the copy Claude Code
//! saves of a large tool result, and a note the agent wrote itself into the scratch folder Claude
//! Code offers every session. Everything here is decided from the records Claude Code printed for
//! the call. What they do not prove stays outside.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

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

    /// Whether `path` is a file in the scratch folder of this very session:
    /// `<temp>/claude-<user id>/<this room's project folder>/<session>/scratchpad/<file>`, written
    /// without `.`, `..` or a doubled slash, and with no symbolic link on the way.
    fn in_own_scratch(&self, path: &str, sessions: &HashSet<String>) -> bool {
        self.temp.iter().any(|temp| {
            let Some(tail) = plain_parts(path, temp) else {
                return false;
            };
            let [project, session, folder, _, ..] = tail[..] else {
                return false;
            };
            folder == "scratchpad"
                && self.is_project_of_room(project)
                && sessions.contains(session)
                && !temp.is_symlink()
                && !has_link(temp, &tail)
        })
    }
}

/// How a Write ended, as far as the scratch folder is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Written {
    /// Refused: nothing was written.
    Refused,
    /// Claude Code says it made a new file.
    Created,
    /// Anything else: the file was there before, or the records do not say.
    Unclear,
}

/// The notes the agent of one call keeps in its session's scratch folder. It starts empty, and a
/// file counts only once this call has made it, so nothing of another part or project can be read
/// through it.
pub(crate) struct ScratchNotes<'a> {
    folders: &'a ClaudeFolders,
    /// The session ids Claude Code uses for this call. Its records carry one, and its own folders
    /// can carry another (seen with `--no-session-persistence`), which a saved result shows.
    sessions: HashSet<String>,
    made: HashSet<String>,
}

impl<'a> ScratchNotes<'a> {
    pub(crate) fn new(
        folders: &'a ClaudeFolders,
        stream_session: Option<&str>,
        saved: &[String],
    ) -> Self {
        let announced = saved.iter().filter_map(|s| folders.saved_result_session(s));
        Self {
            folders,
            sessions: stream_session
                .map(str::to_string)
                .into_iter()
                .chain(announced)
                .filter(|s| !s.is_empty())
                .collect(),
            made: HashSet::new(),
        }
    }

    /// Whether a Write to `path` is one of the agent's own notes. A refused one left nothing.
    pub(crate) fn write(&mut self, path: &str, how: Written) -> bool {
        if !self.folders.in_own_scratch(path, &self.sessions) {
            return false;
        }
        match how {
            Written::Refused => true,
            Written::Created => {
                self.made.insert(path.to_string());
                true
            }
            Written::Unclear => self.made.contains(path),
        }
    }

    /// Whether a Read, a Grep or an Edit of `path` stays in a note this call made before it.
    pub(crate) fn is_own_note(&self, path: &str) -> bool {
        self.made.contains(path) && self.folders.in_own_scratch(path, &self.sessions)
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
