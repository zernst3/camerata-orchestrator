//! The review room: the small in-memory file tree one agent works in (design section 1). It is
//! built from already redacted files and serves six tools (Read, Glob, Grep, LS, Write, Edit). A
//! path that is not in the room does not exist; a write or an edit is accepted only under
//! `_camerata/out/`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Mutex;

use super::Piece;
use crate::onboard::left_out_names::LeftOutNames;

/// Where the agent writes its output files.
pub const OUT_DIR: &str = "_camerata/out/";
/// Where the agent may keep notes of its own. Nobody reads them ([`super::reply`]).
pub(super) const NOTES_PATH: &str = "_camerata/out/notes.md";
/// The most lines one Read returns.
pub const MAX_READ_LINES: usize = 2_000;
/// The share of the piece's bytes that context files may take, in percent.
pub const CONTEXT_PERCENT: usize = 30;
/// The most hits one Grep returns.
pub const MAX_GREP_HITS: usize = 200;
/// The most bytes one written file may hold.
pub const MAX_WRITE_BYTES: usize = 1_000_000;
/// The most bytes of text one Read returns (the numbered lines together). A read that would pass
/// it stops at the last whole line that fits.
pub const MAX_READ_BYTES: usize = 100_000;
/// The longest line, in bytes, a Read page can carry: the page limit less the line number, tab and
/// line feed the page adds. An admitted file with a longer line cannot be read in full, so the
/// walk treats it like an over-limit file ([`crate::onboard::files::long_line_label`]).
pub const MAX_READ_LINE_BYTES: usize = MAX_READ_BYTES - 16;
/// The most distinct files the agent may write. Writing a path again replaces it and does not
/// count twice.
pub const MAX_WRITE_FILES: usize = 200;
/// The folder the room keeps for its own files. A repository file under this name (in any case) cannot be
/// served (see [`NotServed`]), so a client file can never shadow or replace a room file.
pub const RESERVED_DIR: &str = "_camerata";

/// The folder of the room that holds each rule's own file when the agent finder's rule index is
/// on (#787): `_camerata/rules/<rule id>.md`. Only [`Room::with_rule_files`] puts a file here, so
/// the text under it is always the engine's, from its rule corpus, never client text.
pub const RULES_DIR: &str = "_camerata/rules/";

/// The folder, below the root of a room on disk, that holds the repository's files (see
/// [`Room::materialize_under_code`]).
pub const CODE_DIR: &str = "code";
/// The longest line, in characters, the Read tool returns whole. Claude Code cuts a longer line.
pub const MAX_READ_LINE_CHARS: usize = 2_000;

/// How many Read calls it takes to read `text` whole: a Read returns at most
/// [`MAX_READ_LINES`] lines and [`MAX_READ_BYTES`] bytes, so the larger of the two page counts,
/// and at least one. The turn limit of a piece ([`super::PieceLimits::turns_for_reading`]) is
/// built from this, so a file at the read limit (1 MiB) is never given fewer turns than its
/// own reading needs.
pub fn read_pages(text: &str) -> usize {
    let by_lines = text.lines().count().div_ceil(MAX_READ_LINES);
    let by_bytes = text.len().div_ceil(MAX_READ_BYTES);
    by_lines.max(by_bytes).max(1)
}

/// Why a tool call was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RoomError {
    #[error("no such file: {0}")]
    NotFound(String),
    #[error("writes are accepted only under {OUT_DIR}: {0}")]
    OutsideOut(String),
    #[error("{0}")]
    Invalid(String),
}

/// What one Read returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOutput {
    /// The returned lines, numbered, one per line.
    pub text: String,
    /// The first line returned (1-based).
    pub first_line: usize,
    /// How many lines came back (at most [`MAX_READ_LINES`]).
    pub lines_returned: usize,
    /// How many lines the file has.
    pub total_lines: usize,
}

/// One Grep hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepHit {
    pub path: String,
    pub line: usize,
    pub text: String,
}

/// A piece file the room could not serve, and why. The file stays owed in coverage and is reported
/// as not reviewed with this reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotServed {
    pub path: String,
    pub reason: String,
}

/// What [`Room::build`] returns: the room and the piece files it could not serve.
#[derive(Debug)]
pub struct BuiltRoom {
    pub room: Room,
    /// Piece files missing from the repository set, or named like the room's own files. Never
    /// dropped quietly.
    pub not_served: Vec<NotServed>,
}

/// Which files outside its piece a room serves. None of them is ever owed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Serves {
    /// The files the piece imports, up to a share of its size: every full inspection.
    Linked,
    /// Every file of the repository: a run over chosen files (#264), whose agent has to be able to
    /// follow a change into the files that did not change.
    EveryFile,
}

/// The room. Methods take `&self`; the output files sit behind a lock so a transport can share
/// the room across turns.
#[derive(Debug)]
pub struct Room {
    files: BTreeMap<String, String>,
    piece_files: Vec<String>,
    context_files: Vec<String>,
    /// Read-only files added for a call that needs more than the piece (the joints call).
    extra_files: Vec<String>,
    /// Each rule's own file under [`RULES_DIR`] when the rule index is on (#787). Empty off.
    rule_files: Vec<String>,
    out: Mutex<BTreeMap<String, String>>,
}

/// Whether `path` names the room's own checklist: the harness's instructions, written by the
/// engine from its rule corpus. A repository file cannot occupy this path (`Room::build` leaves
/// out every file under `_camerata/`, in any letter case), so the text at it is never client text.
pub(super) fn is_checklist_path(path: &str) -> bool {
    normalize(path).as_deref() == Some(CHECKLIST_PATH)
}

/// Whether `path` names one of the room's rule files (#787): a `.md` file directly under
/// [`RULES_DIR`]. Like the checklist, the text there is the engine's own, so it is served plain.
pub(super) fn is_rule_file_path(path: &str) -> bool {
    normalize(path).is_some_and(|p| {
        p.strip_prefix(RULES_DIR).is_some_and(|name| {
            name.len() > ".md".len() && name.ends_with(".md") && !name.contains('/')
        })
    })
}

/// Whether `path` names text the engine wrote for the agent to follow (the checklist or a rule
/// file), which is served as it is stored, never numbered or framed as client text.
pub(super) fn is_engine_text_path(path: &str) -> bool {
    is_checklist_path(path) || is_rule_file_path(path)
}

/// The tree file: every file of the repository, grouped by folder (see [`group_tree`]).
const TREE_PATH: &str = "_camerata/context/tree.txt";
/// The names of the files the repository holds and the room does not show, when there are any
/// ([`Room::with_left_out`]).
pub(super) const NOT_SHOWN_PATH: &str = "_camerata/context/not-shown.txt";
const NEIGHBOURS_PATH: &str = "_camerata/context/neighbours.md";
const CONTEXT_LIST_PATH: &str = "_camerata/context/context-files.txt";
pub(crate) const CHECKLIST_PATH: &str = "_camerata/checklist.md";
/// The most outline lines the neighbours file holds on each side.
const MAX_NEIGHBOUR_LINES: usize = 400;

/// A path as the room names it: no leading `./`, no empty or `.` parts. `None` for an absolute
/// path, a path with `..`, a backslash or a NUL: those name nothing in the room.
pub(super) fn normalize(path: &str) -> Option<String> {
    if path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// Whether a repository's `path` is one the room keeps for its own files. Compared without regard
/// to case: on a case-insensitive disk a client folder `_Camerata/` is the room's own `_camerata/`
/// folder.
pub(crate) fn is_room_path(path: &str) -> bool {
    path.eq_ignore_ascii_case(RESERVED_DIR)
        || (path.len() > RESERVED_DIR.len()
            && path.is_char_boundary(RESERVED_DIR.len())
            && path[..RESERVED_DIR.len()].eq_ignore_ascii_case(RESERVED_DIR)
            && path.as_bytes()[RESERVED_DIR.len()] == b'/')
}

/// The first line of the tree file: it tells the reader how to read the rest.
pub(super) const TREE_HEADER: &str = "Folders end with /. The files of a folder are listed under it, indented. Join them to get a path, for example src/ then  a.rs is src/a.rs. A search of this file shows only the file name; its folder is the nearest line above that ends with /.";

/// The tree file's text: the [`TREE_HEADER`] line, then for each folder that holds a file, one
/// line with the folder's path from the root and a closing `/` (the root is `./`), then the names
/// of its files, one a line, each indented by two spaces. A folder's path is written once, not before every file. A line ending
/// in `/` is a folder (a file name never holds a `/`), and every other line is a file of the
/// folder above it, so every path can be rebuilt ([`expand_tree`]). Folders come in path order,
/// the root first, so `src/` is followed by `src/a/` and then `src-x/`.
pub(super) fn group_tree(paths: &[&str]) -> String {
    let mut folders: BTreeMap<Vec<&str>, Vec<&str>> = BTreeMap::new();
    for path in paths {
        let mut parts: Vec<&str> = path.split('/').collect();
        let name = parts.pop().unwrap_or("");
        folders.entry(parts).or_default().push(name);
    }
    let mut out = format!("{TREE_HEADER}\n");
    for (folder, names) in &folders {
        if folder.is_empty() {
            out.push_str("./\n");
        } else {
            out.push_str(&folder.join("/"));
            out.push_str("/\n");
        }
        for name in names {
            out.push_str("  ");
            out.push_str(name);
            out.push('\n');
        }
    }
    out
}

/// The paths a grouped tree text names, in the order it lists them: the inverse of
/// [`group_tree`], which skips the header line (tests only).
#[cfg(test)]
pub(super) fn expand_tree(text: &str) -> Vec<String> {
    let mut folder = String::new();
    let mut paths = Vec::new();
    for line in text.lines().skip(1) {
        if let Some(path) = line.strip_suffix('/') {
            folder = if path == "." {
                String::new()
            } else {
                format!("{path}/")
            };
        } else {
            let name = line.strip_prefix("  ").unwrap_or(line);
            paths.push(format!("{folder}{name}"));
        }
    }
    paths
}

/// How many leading folders `a` and `b` share.
fn shared_folders(a: &str, b: &str) -> usize {
    let a: Vec<&str> = a.split('/').collect();
    let b: Vec<&str> = b.split('/').collect();
    let (a, b) = (&a[..a.len() - 1], &b[..b.len() - 1]);
    a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count()
}

impl Room {
    /// Build the room for `piece` from `repo_files` (the whole repository, already redacted) and
    /// the rendered checklist text. The files the room shows, whole or as an outline, are redacted
    /// once more here, so a room built from raw text still serves no credential value. Only those:
    /// the search for secrets is slow, and every piece of the repository has a room.
    pub fn build(piece: &Piece, repo_files: &[(String, String)], checklist_md: &str) -> BuiltRoom {
        Self::build_serving(piece, repo_files, checklist_md, Serves::Linked, None)
    }

    /// [`Self::build`], with the files that are linked to the piece by a name shown beside those
    /// it imports. Without `links` the room is the one [`Self::build`] makes, byte for byte.
    pub fn build_linked(
        piece: &Piece,
        repo_files: &[(String, String)],
        checklist_md: &str,
        links: Option<&crate::name_links::NameLinks>,
    ) -> BuiltRoom {
        Self::build_serving(piece, repo_files, checklist_md, Serves::Linked, links)
    }

    /// [`Self::build_linked`], with the files outside the piece that the room serves chosen by
    /// `serves`.
    pub fn build_serving(
        piece: &Piece,
        repo_files: &[(String, String)],
        checklist_md: &str,
        serves: Serves,
        links: Option<&crate::name_links::NameLinks>,
    ) -> BuiltRoom {
        // A repository file named like the room's own files is left out of the room entirely: it
        // is neither served nor listed, so it cannot shadow a room file. A piece file among them
        // stays owed and is reported below.
        let mut repo: Vec<(String, String)> = repo_files
            .iter()
            .filter(|(p, _)| !is_room_path(p))
            .cloned()
            .collect();
        let by_path: HashMap<String, usize> = repo
            .iter()
            .enumerate()
            .map(|(i, (p, _))| (p.clone(), i))
            .collect();
        let (imports, importers) = super::super::repo_map::import_graph(&repo, &by_path);

        let mut not_served: Vec<NotServed> = Vec::new();
        let mut piece_idx: Vec<usize> = Vec::new();
        for path in &piece.files {
            if let Some(&i) = by_path.get(path) {
                piece_idx.push(i);
            } else if is_room_path(path) {
                not_served.push(NotServed {
                    path: path.clone(),
                    reason: format!(
                        "its path is under {RESERVED_DIR}/, which the review room keeps for its own files"
                    ),
                });
            } else {
                not_served.push(NotServed {
                    path: path.clone(),
                    reason: "the file is not in the repository set the room was built from"
                        .to_string(),
                });
            }
        }
        piece_idx.sort_unstable();
        piece_idx.dedup();
        let in_piece: BTreeSet<usize> = piece_idx.iter().copied().collect();

        // What the piece imports, and what imports the piece.
        let mut candidates: BTreeSet<usize> = BTreeSet::new();
        let mut importing: BTreeSet<usize> = BTreeSet::new();
        for &i in &piece_idx {
            candidates.extend(imports[i].iter().copied().filter(|j| !in_piece.contains(j)));
            importing.extend(
                importers[i]
                    .iter()
                    .copied()
                    .filter(|j| !in_piece.contains(j)),
            );
        }

        // The files that send what the piece receives, or receive what it sends. Imports don't show
        // them.
        let in_part: BTreeSet<&str> = piece_idx.iter().map(|&i| repo[i].0.as_str()).collect();
        let linked: BTreeMap<usize, crate::name_links::Linked> = links
            .map(|links| links.of_part(&in_part))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|file| Some((*by_path.get(&file.path)?, file)))
            .collect();

        // Every file whose text the room shows is one of these; nothing below reads the text
        // of another.
        let shown: Vec<usize> = in_piece
            .iter()
            .chain(&candidates)
            .chain(&importing)
            .chain(linked.keys())
            .copied()
            .collect::<BTreeSet<usize>>()
            .into_iter()
            .collect();
        let raw: Vec<(String, String)> = shown
            .iter()
            .map(|&i| std::mem::take(&mut repo[i]))
            .collect();
        for (&i, masked) in shown
            .iter()
            .zip(crate::onboard::redact::files_for_model(&raw))
        {
            repo[i] = masked;
        }
        let piece_bytes: usize = piece_idx.iter().map(|&i| repo[i].1.len()).sum();

        // Context files: what the piece imports, nearest folder first, within the budget.
        let mut ranked: Vec<usize> = candidates.iter().copied().collect();
        ranked.sort_by_key(|&j| {
            let nearest = piece_idx
                .iter()
                .map(|&i| shared_folders(&repo[i].0, &repo[j].0))
                .max()
                .unwrap_or(0);
            (std::cmp::Reverse(nearest), repo[j].0.clone())
        });
        let budget = piece_bytes * CONTEXT_PERCENT / 100;
        let mut used = 0usize;
        let mut context_idx: Vec<usize> = Vec::new();
        // Of the files linked by a name, those that send into the piece come first, within half of
        // the budget: they say where its values come from. The others take what the imports leave.
        let (senders, receivers): (Vec<usize>, Vec<usize>) = linked
            .keys()
            .filter(|&&j| !candidates.contains(&j))
            .partition(|j| linked[*j].sends);
        for j in senders {
            let len = repo[j].1.len();
            if used + len <= budget / 2 {
                used += len;
                context_idx.push(j);
            }
        }
        for j in ranked.into_iter().chain(receivers) {
            let len = repo[j].1.len();
            if used + len <= budget {
                used += len;
                context_idx.push(j);
            }
        }
        context_idx.sort_by(|&a, &b| repo[a].0.cmp(&repo[b].0));

        // The neighbours: outlines of what the piece imports and what imports the piece.
        let outline = |set: &BTreeSet<usize>| -> String {
            let mut text = String::new();
            let mut names: Vec<&usize> = set.iter().collect();
            names.sort_by(|a, b| repo[**a].0.cmp(&repo[**b].0));
            for &&j in names.iter().take(MAX_NEIGHBOUR_LINES) {
                text.push_str(&super::super::repo_map_line(&repo[j].0, &repo[j].1));
            }
            if names.len() > MAX_NEIGHBOUR_LINES {
                text.push_str(&format!(
                    "  ({} more not shown)\n",
                    names.len() - MAX_NEIGHBOUR_LINES
                ));
            }
            if text.is_empty() {
                text.push_str("  none\n");
            }
            text
        };
        let mut neighbours = format!(
            "# Neighbours of this part\n\nFiles this part imports (outline of their public names):\n{}\nFiles that import this part:\n{}",
            outline(&candidates),
            outline(&importing)
        );
        if !linked.is_empty() {
            let shown: BTreeSet<usize> = context_idx.iter().copied().collect();
            let all = serves == Serves::EveryFile;
            let files = linked
                .iter()
                .map(|(j, file)| (file, repo[*j].1.as_str(), all || shown.contains(j)));
            neighbours.push_str(&crate::name_links::section(files));
        }

        let mut tree_paths: Vec<&str> = repo.iter().map(|(p, _)| p.as_str()).collect();
        tree_paths.sort_unstable();
        let tree = group_tree(&tree_paths);

        // Serving every file, the list still names only the files linked to the piece by an import
        // in either direction or by a name, so the agent knows where to look first.
        let mut listed = context_idx.clone();
        if serves == Serves::EveryFile {
            let mut near: BTreeSet<usize> = candidates.union(&importing).copied().collect();
            near.extend(linked.keys());
            listed = near.into_iter().collect();
            listed.sort_by(|&a, &b| repo[a].0.cmp(&repo[b].0));
            context_idx = (0..repo.len()).filter(|i| !in_piece.contains(i)).collect();
            context_idx.sort_by(|&a, &b| repo[a].0.cmp(&repo[b].0));
        }
        let context_list = if listed.is_empty() {
            "none\n".to_string()
        } else {
            listed.iter().map(|&j| format!("{}\n", repo[j].0)).collect()
        };

        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for &i in piece_idx.iter().chain(&context_idx) {
            files.insert(repo[i].0.clone(), repo[i].1.clone());
        }
        files.insert(TREE_PATH.to_string(), tree);
        files.insert(NEIGHBOURS_PATH.to_string(), neighbours);
        files.insert(CONTEXT_LIST_PATH.to_string(), context_list);
        files.insert(CHECKLIST_PATH.to_string(), checklist_md.to_string());
        not_served.sort_by(|a, b| a.path.cmp(&b.path));
        not_served.dedup_by(|a, b| a.path == b.path);
        BuiltRoom {
            room: Room {
                files,
                piece_files: piece_idx.iter().map(|&i| repo[i].0.clone()).collect(),
                context_files: context_idx.iter().map(|&j| repo[j].0.clone()).collect(),
                extra_files: Vec::new(),
                rule_files: Vec::new(),
                out: Mutex::new(BTreeMap::new()),
            },
            not_served,
        }
    }

    /// Add read-only files that are not piece files (the cards, the leads and the problem list
    /// of the joints call). Each path must be under `_camerata/`, outside the output folder, and
    /// must not replace a file the room already has. They are never owed in coverage.
    pub fn with_extra_files(mut self, extras: &[(String, String)]) -> Result<Room, RoomError> {
        for (path, text) in extras {
            let normal = normalize(path)
                .filter(|p| p.starts_with(&format!("{RESERVED_DIR}/")))
                .filter(|p| !p.starts_with(OUT_DIR))
                .filter(|p| !p.starts_with(RULES_DIR))
                .ok_or_else(|| {
                    RoomError::Invalid(format!(
                        "an extra file must be under {RESERVED_DIR}/ and outside {OUT_DIR} and \
                         {RULES_DIR}: {path}"
                    ))
                })?;
            if self.files.contains_key(&normal) {
                return Err(RoomError::Invalid(format!(
                    "an extra file would replace a file of the room: {normal}"
                )));
            }
            self.files.insert(normal.clone(), text.clone());
            self.extra_files.push(normal);
        }
        self.extra_files.sort();
        Ok(self)
    }

    /// Name the files the repository holds and the tree leaves out, beside the tree
    /// ([`NOT_SHOWN_PATH`]). With none, the room stays as it is.
    #[must_use]
    pub fn with_left_out(mut self, left_out: &LeftOutNames) -> Room {
        if !left_out.is_empty() {
            self.files
                .insert(NOT_SHOWN_PATH.to_string(), left_out.text());
        }
        self
    }

    /// The extra read-only files, sorted.
    pub fn extra_files(&self) -> &[String] {
        &self.extra_files
    }

    /// Add each rule's own file (#787, the rule index): engine text the agent opens when a rule
    /// is relevant. Each path must name a `.md` file directly under [`RULES_DIR`] and must not
    /// replace a file the room already has. They are never piece files and never owed in coverage;
    /// they are served plain, like the checklist.
    pub fn with_rule_files(mut self, files: &[(String, String)]) -> Result<Room, RoomError> {
        // With rule files the checklist is the rule index, and a `not_applicable` answer may rest
        // on its line alone: a line of it the command line Read would cut is never served.
        if !files.is_empty() {
            if let Some(n) = self.files.get(CHECKLIST_PATH).and_then(|text| {
                text.lines()
                    .position(|l| l.chars().count() > MAX_READ_LINE_CHARS)
            }) {
                return Err(RoomError::Invalid(format!(
                    "line {} of {CHECKLIST_PATH} is longer than the {MAX_READ_LINE_CHARS} \
                     characters one read shows whole",
                    n + 1
                )));
            }
        }
        for (path, text) in files {
            let normal = normalize(path)
                .filter(|p| is_rule_file_path(p))
                .ok_or_else(|| {
                    RoomError::Invalid(format!(
                        "a rule file must be a .md file directly under {RULES_DIR}: {path}"
                    ))
                })?;
            if self.files.contains_key(&normal) {
                return Err(RoomError::Invalid(format!(
                    "a rule file would replace a file of the room: {normal}"
                )));
            }
            // The command line Read cuts a longer line on every read, so such a rule file could
            // never be read whole and every answer that needs it would stay not completed. The
            // checklist wraps every rule's text within the limit, so this is a backstop. Both
            // transports refuse it, so they agree on which parts use the rule index.
            if let Some(n) = text
                .lines()
                .position(|l| l.chars().count() > MAX_READ_LINE_CHARS)
            {
                return Err(RoomError::Invalid(format!(
                    "line {} of the rule file {normal} is longer than the {MAX_READ_LINE_CHARS} \
                     characters one read shows whole",
                    n + 1
                )));
            }
            self.files.insert(normal.clone(), text.clone());
            self.rule_files.push(normal);
        }
        self.rule_files.sort();
        Ok(self)
    }

    /// The rule files, sorted. Empty when the rule index is off.
    pub fn rule_files(&self) -> &[String] {
        &self.rule_files
    }

    /// The piece files the room serves with their line counts, in path order. Every caller counts
    /// lines through this one rule (the lines the Read tool numbers).
    pub fn piece_line_counts(&self) -> Vec<(String, usize)> {
        self.piece_files
            .iter()
            .map(|p| {
                let lines = self.files.get(p).map_or(0, |t| t.lines().count());
                (p.clone(), lines)
            })
            .collect()
    }

    /// The whole text of a piece file, numbered like a Read, with no line or byte limit. `None`
    /// for any file that is not a piece file. For the message that sends a file again.
    pub fn piece_file_text(&self, path: &str) -> Option<String> {
        let path = normalize(path)?;
        if !self.piece_files.contains(&path) {
            return None;
        }
        let text = self.files.get(&path)?;
        Some(
            text.lines()
                .enumerate()
                .map(|(i, line)| format!("{:>6}\t{line}\n", i + 1))
                .collect(),
        )
    }

    /// The same room with only `paths` of the piece's files (for the send-again step). Context,
    /// tree, neighbours, checklist and rule files stay.
    pub fn only(&self, paths: &[String]) -> Room {
        let keep: BTreeSet<String> = paths.iter().filter_map(|p| normalize(p)).collect();
        let piece_files: Vec<String> = self
            .piece_files
            .iter()
            .filter(|p| keep.contains(*p))
            .cloned()
            .collect();
        let mut files = self.files.clone();
        for dropped in self.piece_files.iter().filter(|p| !keep.contains(*p)) {
            files.remove(dropped);
        }
        Room {
            files,
            piece_files,
            context_files: self.context_files.clone(),
            extra_files: self.extra_files.clone(),
            rule_files: self.rule_files.clone(),
            out: Mutex::new(BTreeMap::new()),
        }
    }

    /// The same room with nothing written in it, for an attempt from the start.
    pub(super) fn fresh(&self) -> Room {
        self.only(&self.piece_files)
    }

    /// The piece's own files: the ones the agent owes a full read.
    pub fn piece_files(&self) -> &[String] {
        &self.piece_files
    }

    /// The context files (outside the piece, shown in full).
    pub fn context_files(&self) -> &[String] {
        &self.context_files
    }

    fn out_lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        self.out
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The text of a served file, if the room has it.
    fn text_of(&self, path: &str) -> Option<String> {
        let path = normalize(path)?;
        if let Some(t) = self.files.get(&path) {
            return Some(t.clone());
        }
        self.out_lock().get(&path).cloned()
    }

    /// Every path the room serves, sorted (the output files included).
    pub fn paths(&self) -> Vec<String> {
        let mut all: BTreeSet<String> = self.files.keys().cloned().collect();
        all.extend(self.out_lock().keys().cloned());
        all.into_iter().collect()
    }

    /// The path and text of every file the room serves, the output files included: the texts a
    /// frame token must avoid (`FrameNonce::generate_avoiding_files`).
    pub fn file_pairs(&self) -> Vec<(String, String)> {
        let mut all: BTreeMap<String, String> = self.files.clone();
        all.extend(self.out_lock().iter().map(|(k, v)| (k.clone(), v.clone())));
        all.into_iter().collect()
    }

    /// Whether `path` names a file of the room.
    pub fn contains(&self, path: &str) -> bool {
        self.text_of(path).is_some()
    }

    /// Read `count` lines from `first_line` (1-based). At most [`MAX_READ_LINES`] come back.
    pub fn read(
        &self,
        path: &str,
        first_line: usize,
        count: usize,
    ) -> Result<ReadOutput, RoomError> {
        let text = self
            .text_of(path)
            .ok_or_else(|| RoomError::NotFound(path.to_string()))?;
        let first_line = first_line.max(1);
        let total_lines = text.lines().count();
        let take = count.min(MAX_READ_LINES);
        let mut out = String::new();
        let mut returned = 0usize;
        let mut cut_by_bytes = false;
        for (i, line) in text.lines().enumerate().skip(first_line - 1).take(take) {
            let numbered = format!("{:>6}\t{line}\n", i + 1);
            if out.len() + numbered.len() > MAX_READ_BYTES {
                cut_by_bytes = true;
                break;
            }
            out.push_str(&numbered);
            returned += 1;
        }
        if cut_by_bytes {
            // The lines not returned are not read: the trace counts only `returned`.
            out.push_str(&format!(
                "(output stopped at the {MAX_READ_BYTES} byte limit; read again from line {} for the rest)\n",
                first_line + returned
            ));
        }
        Ok(ReadOutput {
            text: out,
            first_line,
            lines_returned: returned,
            total_lines,
        })
    }

    /// Read the room's own checklist, or one of its rule files (#787), as it is: no line numbers,
    /// and no byte limit. `count` lines from `first_line` (1-based), at most [`MAX_READ_LINES`];
    /// the text is cut from the stored text at line ends, so a read of every line is byte for byte
    /// the stored text. Any other path is refused: client text is only ever served numbered and
    /// framed ([`Room::read`]). A page cut at the line cap ends with one notice line naming the
    /// offset to read next.
    pub fn read_plain(
        &self,
        path: &str,
        first_line: usize,
        count: usize,
    ) -> Result<ReadOutput, RoomError> {
        if !is_engine_text_path(path) {
            return Err(RoomError::Invalid(format!(
                "only the checklist and the rule files are served as plain text: {path}"
            )));
        }
        let text = self.text_of(path).ok_or_else(|| {
            if is_rule_file_path(path) {
                // A rule file this part does not have (#787): say where its rule files are
                // listed, so the agent is not left guessing at ids.
                RoomError::Invalid(format!(
                    "no such rule file: {}. The rule files of this part are the ones the rule \
                     index in {CHECKLIST_PATH} names; a rule that is not listed there is not on \
                     this part's checklist.",
                    normalize(path).unwrap_or_else(|| path.to_string())
                ))
            } else {
                RoomError::NotFound(path.to_string())
            }
        })?;
        let first_line = first_line.max(1);
        let take = count.min(MAX_READ_LINES);
        let mut out = String::new();
        let mut returned = 0usize;
        let mut total_lines = 0usize;
        for (i, line) in text.split_inclusive('\n').enumerate() {
            total_lines += 1;
            if i + 1 >= first_line && returned < take {
                out.push_str(line);
                returned += 1;
            }
        }
        // A page that stopped at the line cap with lines left says so, and where to go on. The
        // notice is not a line of the checklist: `lines_returned` does not count it. A text that
        // fits, or a page the caller's own limit ended, has none, so it stays byte for byte.
        let remaining = total_lines.saturating_sub(first_line - 1 + returned);
        if returned == MAX_READ_LINES && remaining > 0 {
            out.push_str(&format!(
                "{remaining} more lines; read again with offset {} to see them.\n",
                first_line + returned
            ));
        }
        Ok(ReadOutput {
            text: out,
            first_line,
            lines_returned: returned,
            total_lines,
        })
    }

    fn glob_options() -> glob::MatchOptions {
        glob::MatchOptions {
            case_sensitive: true,
            require_literal_separator: true,
            require_literal_leading_dot: false,
        }
    }

    /// The paths matching a glob pattern, sorted. A pattern with no `/` also matches a file name
    /// in any folder.
    pub fn glob(&self, pattern: &str) -> Vec<String> {
        let Some(pattern) = normalize(pattern) else {
            return Vec::new();
        };
        let Ok(pat) = glob::Pattern::new(&pattern) else {
            return Vec::new();
        };
        let opts = Self::glob_options();
        let bare = !pattern.contains('/');
        self.paths()
            .into_iter()
            .filter(|p| {
                pat.matches_with(p, opts)
                    || (bare && pat.matches_with(p.rsplit('/').next().unwrap_or(p), opts))
            })
            .collect()
    }

    /// Search the room's files line by line for a regular expression. `glob` limits the files.
    pub fn grep(&self, pattern: &str, glob: Option<&str>) -> Result<Vec<GrepHit>, RoomError> {
        let re = regex::Regex::new(pattern)
            .map_err(|e| RoomError::Invalid(format!("not a valid pattern: {e}")))?;
        let paths = match glob {
            Some(g) => self.glob(g),
            None => self.paths(),
        };
        let mut hits = Vec::new();
        'files: for path in paths {
            let Some(text) = self.text_of(&path) else {
                continue;
            };
            for (i, line) in text.lines().enumerate() {
                if re.is_match(line) {
                    hits.push(GrepHit {
                        path: path.clone(),
                        line: i + 1,
                        text: line.to_string(),
                    });
                    if hits.len() >= MAX_GREP_HITS {
                        break 'files;
                    }
                }
            }
        }
        Ok(hits)
    }

    /// The immediate children of a directory (a folder has a trailing slash).
    pub fn ls(&self, dir: &str) -> Result<Vec<String>, RoomError> {
        let dir = normalize(dir).ok_or_else(|| RoomError::NotFound(dir.to_string()))?;
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let mut children: BTreeSet<String> = BTreeSet::new();
        for path in self.paths() {
            if let Some(rest) = path.strip_prefix(&prefix) {
                match rest.split_once('/') {
                    Some((folder, _)) => children.insert(format!("{folder}/")),
                    None => children.insert(rest.to_string()),
                };
            }
        }
        if children.is_empty() && !dir.is_empty() {
            return Err(RoomError::NotFound(dir));
        }
        Ok(children.into_iter().collect())
    }

    /// Write an output file. Accepted only under [`OUT_DIR`].
    pub fn write(&self, path: &str, text: &str) -> Result<(), RoomError> {
        let normal = normalize(path).ok_or_else(|| RoomError::OutsideOut(path.to_string()))?;
        if !normal.starts_with(OUT_DIR) || normal.len() == OUT_DIR.len() {
            return Err(RoomError::OutsideOut(path.to_string()));
        }
        if text.len() > MAX_WRITE_BYTES {
            return Err(RoomError::Invalid(format!(
                "a file may hold at most {MAX_WRITE_BYTES} bytes"
            )));
        }
        let mut out = self.out_lock();
        if !out.contains_key(&normal) && out.len() >= MAX_WRITE_FILES {
            return Err(RoomError::Invalid(format!(
                "at most {MAX_WRITE_FILES} files may be written"
            )));
        }
        out.insert(normal, text.to_string());
        Ok(())
    }

    /// Change an output file in place: replace `old` with `new` in the text of `path`. Accepted
    /// only under [`OUT_DIR`], only for a file already written, and only when `old` is not empty
    /// and occurs exactly once (occurrences may overlap, so `aa` in `aaa` is two). The check and
    /// the change happen under one lock, so a refused edit leaves the file as it was.
    pub fn edit(&self, path: &str, old: &str, new: &str) -> Result<(), RoomError> {
        let normal = normalize(path).ok_or_else(|| RoomError::OutsideOut(path.to_string()))?;
        if !normal.starts_with(OUT_DIR) || normal.len() == OUT_DIR.len() {
            return Err(RoomError::OutsideOut(path.to_string()));
        }
        if old.is_empty() {
            return Err(RoomError::Invalid(
                "old_string must not be empty".to_string(),
            ));
        }
        if old == new {
            return Err(RoomError::Invalid(
                "old_string and new_string are the same".to_string(),
            ));
        }
        let mut out = self.out_lock();
        let Some(text) = out.get(&normal) else {
            return Err(RoomError::NotFound(path.to_string()));
        };
        let first = text.find(old).ok_or_else(|| {
            RoomError::Invalid(format!(
                "old_string was not found in {path}; nothing changed"
            ))
        })?;
        // Count every position, overlapping ones too: step one character past each hit.
        let mut matches = 1usize;
        let mut from = first + text[first..].chars().next().map_or(1, char::len_utf8);
        while let Some(at) = text[from..].find(old) {
            matches += 1;
            let hit = from + at;
            from = hit + text[hit..].chars().next().map_or(1, char::len_utf8);
        }
        if matches > 1 {
            return Err(RoomError::Invalid(format!(
                "old_string matches {matches} places in {path}; give more of the surrounding \
                 text so it matches exactly once. Nothing changed."
            )));
        }
        let mut changed = String::with_capacity(text.len() - old.len() + new.len());
        changed.push_str(&text[..first]);
        changed.push_str(new);
        changed.push_str(&text[first + old.len()..]);
        if changed.len() > MAX_WRITE_BYTES {
            return Err(RoomError::Invalid(format!(
                "a file may hold at most {MAX_WRITE_BYTES} bytes"
            )));
        }
        // A JSON output that stops parsing is a broken file for the reader: refuse the edit and
        // keep the file, so the model's one repair turn is not spent on a second breakage.
        if normal.to_ascii_lowercase().ends_with(".json")
            && serde_json::from_str::<serde_json::Value>(&changed).is_err()
        {
            return Err(RoomError::Invalid(format!(
                "this edit would break the JSON in {path}, so nothing changed. Change the text so \
                 the whole file stays valid JSON, or write the whole file again with Write."
            )));
        }
        out.insert(normal, changed);
        Ok(())
    }

    /// The files written so far: path to text.
    pub fn outputs(&self) -> BTreeMap<String, String> {
        self.out_lock().clone()
    }

    /// The lines of each served file that are longer than [`MAX_READ_LINE_CHARS`] characters:
    /// path to the 1-based line numbers. The command line tool cuts such a line, so a Read that
    /// returned it did not show it whole.
    pub fn long_lines(&self) -> BTreeMap<String, Vec<usize>> {
        let mut out = BTreeMap::new();
        for path in self.paths() {
            let Some(text) = self.text_of(&path) else {
                continue;
            };
            let long: Vec<usize> = text
                .lines()
                .enumerate()
                .filter(|(_, l)| l.chars().count() > MAX_READ_LINE_CHARS)
                .map(|(i, _)| i + 1)
                .collect();
            if !long.is_empty() {
                out.insert(path, long);
            }
        }
        out
    }

    /// Where a path of the room lands on disk under [`Room::materialize_under_code`]: the room's
    /// own files (`_camerata/...`) stay at the root and every other file goes under `code/`.
    pub fn disk_path(path: &str) -> String {
        let own = path.len() > RESERVED_DIR.len()
            && path.is_char_boundary(RESERVED_DIR.len())
            && path[..RESERVED_DIR.len()].eq_ignore_ascii_case(RESERVED_DIR)
            && path.as_bytes()[RESERVED_DIR.len()] == b'/';
        if own {
            path.to_string()
        } else {
            format!("{CODE_DIR}/{path}")
        }
    }

    /// Write the room to `dir` for the command line transport, the repository's files under
    /// `dir/code/` and the room's own files (`_camerata/`) at `dir`. The session runs with `dir`
    /// as its working directory, so a client's own `.claude/` folder or `.mcp.json`, now under
    /// `code/`, is read like any other file and never loads as project settings, hooks or an MCP
    /// server. Returns the room paths written.
    pub fn materialize_under_code(&self, dir: &Path) -> std::io::Result<Vec<String>> {
        let mut written = Vec::new();
        for path in self.paths() {
            let Some(text) = self.text_of(&path) else {
                continue;
            };
            let target = dir.join(Self::disk_path(&path));
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, text)?;
            written.push(path);
        }
        std::fs::create_dir_all(dir.join(OUT_DIR))?;
        Ok(written)
    }

    /// Write the room to `dir` for the command line transport. Returns the paths written.
    pub fn materialize(&self, dir: &Path) -> std::io::Result<Vec<String>> {
        let mut written = Vec::new();
        for path in self.paths() {
            let Some(text) = self.text_of(&path) else {
                continue;
            };
            let target = dir.join(&path);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, text)?;
            written.push(path);
        }
        std::fs::create_dir_all(dir.join(OUT_DIR))?;
        Ok(written)
    }
}
