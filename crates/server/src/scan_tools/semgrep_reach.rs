//! Which files Semgrep looks at, and which it did not.
//!
//! Semgrep has an ignore list of its own (`tests/`, `vendor/`, `*.min.js`, `*_test.go` and more), a
//! limit on the size of a file, kinds of files it never opens, and a limit on the time that a check
//! may follow one function. It says nothing of any of them beside its results, and of a file that is
//! no code to it at all it says no more than of one with a mistake in one place. So:
//!
//! 1. An ignore file of our own in the private copy ([`let_our_lists_decide`]) switches its list
//!    off, as Semgrep documents it, and its size limit is the inspection's. The private copy holds
//!    what our own lists admit, and no ignore file of the client's.
//! 2. The record that Semgrep writes beside its results ([`record_file`]) names the files it read.
//!    A file with code that is not in it, one that it could read nothing of, and every function that
//!    a check gave up on becomes a note, and no rule whose check is in such a note reads as clean
//!    ([`not_looked_at`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::semgrep_gaps::{checks_without_folder, notes_of, Gap};
use crate::onboard::files::MAX_FILE_BYTES;
use crate::onboard::CoverageNote;
use crate::tool_provisioning::SEMGREP_RULES;

/// The name of Semgrep's ignore file.
const IGNORE_FILE: &str = ".semgrepignore";
/// It has no pattern: a file of this name replaces Semgrep's own list, whatever is in it.
const NOTHING_IGNORED: &str =
    "# Written by Camerata into its own copy: Semgrep reads every file that is here.\n";

/// Put our ignore file into the private copy `dir`. Every other folder may be the client's, so
/// nothing is written there. A client's *folder* of that name switches Semgrep's list off just as
/// well, and the code in it is read, so it stays.
pub(super) fn let_our_lists_decide(dir: &Path) -> std::io::Result<()> {
    if crate::scan_mirror::cargo_target_dir_for(dir).is_none() {
        return Ok(());
    }
    let ours = dir.join(IGNORE_FILE);
    if ours.is_dir() {
        return Ok(());
    }
    std::fs::write(ours, NOTHING_IGNORED)
}

/// Where Semgrep writes for a run on `dir`.
pub(super) struct RecordFile {
    pub path: PathBuf,
    /// The folder for its temporary files. One of them lists the paths of the client's files, and a
    /// run that was ended leaves it behind.
    pub temp: PathBuf,
    /// The folder it is in, when that is no part of the private copy. Removed with this value.
    _folder: Option<tempfile::TempDir>,
}

/// A place for the record and the temporary files outside `dir`. For the private copy it is the folder beside it that is
/// removed with it, also after a run that was killed.
pub(super) fn record_file(dir: &Path) -> std::io::Result<RecordFile> {
    let within = |place: &Path, folder| {
        let temp = place.join("semgrep-temp");
        std::fs::create_dir_all(&temp)?;
        Ok(RecordFile {
            path: place.join("semgrep-record.json"),
            temp,
            _folder: folder,
        })
    };
    if let Some(beside) = crate::scan_mirror::cargo_target_dir_for(dir) {
        return within(&beside, None);
    }
    let folder = tempfile::Builder::new()
        .prefix("camerata-semgrep-")
        .tempdir()?;
    let place = folder.path().to_path_buf();
    within(&place, Some(folder))
}

/// The parts of Semgrep's JSON output that are read here. Each must be there: without one of them
/// nobody knows what was left out.
#[derive(Deserialize)]
pub(super) struct Record {
    paths: Paths,
    errors: Vec<Trouble>,
    time: Time,
}

/// Something that went wrong, with the check and the file if it was about one.
#[derive(Deserialize)]
struct Trouble {
    /// Its kind by name, or a list that starts with the name.
    #[serde(rename = "type")]
    kind: serde_json::Value,
    rule_id: Option<String>,
    path: Option<String>,
    /// The parts of the file that are no code to Semgrep.
    #[serde(default)]
    spans: Vec<Span>,
}

/// A part of a file, up to and without `end`.
#[derive(Deserialize)]
struct Span {
    start: Position,
    end: Position,
}

/// Both count from one, and the column counts bytes, also after a sign of several.
#[derive(Deserialize)]
struct Position {
    line: usize,
    col: usize,
}

impl Record {
    /// An error when there is no whole record at `path`, since a run that cannot say what it left
    /// out proves nothing.
    pub(super) fn read(path: &Path) -> anyhow::Result<Self> {
        std::fs::read(path)
            .map_err(anyhow::Error::from)
            .and_then(|text| Ok(serde_json::from_slice(&text)?))
            .map_err(|e| {
                anyhow::anyhow!("semgrep did not leave the record of the files it read ({e})")
            })
    }

    /// The files in `dir` that Semgrep opened and could read nothing of. Its list of files read holds
    /// them too. A trouble with a file that is not about one check stopped it before the checks, but
    /// for the kind `PartialParsing`, where Semgrep read around some parts. When the parts are all of
    /// the file, it read nothing there either. Nor does it in UTF-16, of which it often says no word:
    /// it looks for the words of its checks in the bytes first, and finds none.
    pub(super) fn not_read_at_all(&self, dir: &Path) -> BTreeSet<String> {
        let scanned = self.paths.scanned.iter();
        let mut files: BTreeSet<String> = scanned
            .filter(|file| is_utf_16(&dir.join(file)))
            .cloned()
            .collect();
        for trouble in self.errors.iter().filter(|e| e.rule_id.is_none()) {
            let Some(file) = &trouble.path else {
                continue;
            };
            let kind = trouble.kind.get(0).unwrap_or(&trouble.kind);
            let nothing_is_left = || {
                std::fs::read(dir.join(file))
                    .is_ok_and(|text| !has_code_beside(&text, &trouble.spans))
            };
            if kind != "PartialParsing" || nothing_is_left() {
                files.insert(file.clone());
            }
        }
        files
    }
}

/// Whether the file starts with the mark of UTF-16.
fn is_utf_16(file: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; 2];
    std::fs::File::open(file)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| matches!(start, [0xFF, 0xFE] | [0xFE, 0xFF]))
}

/// The mark that some editors write at the start of a file. Semgrep's columns count its bytes, and
/// no part holds them.
const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";

/// Whether `text` holds more than blanks and comments outside of `spans`.
fn has_code_beside(text: &[u8], spans: &[Span]) -> bool {
    let mark = if text.starts_with(BYTE_ORDER_MARK) {
        BYTE_ORDER_MARK.len()
    } else {
        0
    };
    let mut left = Vec::new();
    for (line, n) in text.split(|byte| *byte == b'\n').zip(1..) {
        let is_missing = |col: usize| {
            (n == 1 && col <= mark)
                || spans.iter().any(|span| {
                    (span.start.line, span.start.col) <= (n, col)
                        && (n, col) < (span.end.line, span.end.col)
                })
        };
        let bytes = line.iter().zip(1..);
        left.extend(bytes.filter(|(_, col)| !is_missing(*col)).map(|(b, _)| *b));
        left.push(b'\n');
    }
    has_code(&left)
}

/// Whether `text` goes on after the blanks and comments at its start. A text in triple quotes that
/// stands there by itself is Python's way to write one.
fn has_code(mut text: &[u8]) -> bool {
    const BLOCKS: [(&str, &str); 4] = [
        ("/*", "*/"),
        ("=begin", "=end"),
        ("\"\"\"", "\"\"\""),
        ("'''", "'''"),
    ];
    const LINES: [&str; 3] = ["#", "//", "*"];
    let is_at = |text: &[u8], sign: &str| text.starts_with(sign.as_bytes());
    loop {
        text = text.trim_ascii_start();
        let end = if let Some((start, end)) = BLOCKS.iter().find(|(start, _)| is_at(text, start)) {
            text = &text[start.len()..];
            end
        } else if LINES.iter().any(|sign| is_at(text, sign)) {
            "\n"
        } else {
            return !text.is_empty();
        };
        let Some(at) = text.windows(end.len()).position(|w| w == end.as_bytes()) else {
            return false;
        };
        text = &text[at + end.len()..];
    }
}

#[derive(Deserialize)]
struct Paths {
    scanned: BTreeSet<String>,
}

#[derive(Deserialize)]
struct Time {
    fixpoint_timeouts: Vec<GivenUp>,
}

/// One function that Semgrep stopped to follow.
#[derive(Deserialize)]
struct GivenUp {
    #[serde(default)]
    message: String,
    location: Option<Place>,
}

#[derive(Deserialize)]
struct Place {
    path: String,
}

/// The endings of the files with code that a bundled check is for, and the language of the check.
/// Semgrep opens only some of them.
const LANGUAGES: &[(&str, &str)] = &[
    ("rs", "rust"),
    ("ts", "typescript"),
    ("tsx", "typescript"),
    ("mts", "typescript"),
    ("cts", "typescript"),
    ("js", "javascript"),
    ("jsx", "javascript"),
    ("mjs", "javascript"),
    ("cjs", "javascript"),
    ("vue", "javascript"),
    ("svelte", "javascript"),
    ("astro", "javascript"),
    ("py", "python"),
    ("pyi", "python"),
    ("go", "go"),
    ("java", "java"),
    ("rb", "ruby"),
    ("cs", "csharp"),
];

fn language_of(path: &str) -> Option<&'static str> {
    let ending = Path::new(path).extension()?.to_str()?;
    let (_, language) = LANGUAGES
        .iter()
        .find(|(known, _)| ending.eq_ignore_ascii_case(known))?;
    Some(language)
}

/// One bundled check.
struct Check {
    name: String,
    languages: Vec<String>,
    /// It follows a value through a function, so it can give up on one.
    follows_values: bool,
}

/// The bundled checks, read off the rule files that Semgrep is given.
fn bundled_checks() -> Vec<Check> {
    let mut checks: Vec<Check> = Vec::new();
    for line in SEMGREP_RULES.iter().flat_map(|(_, text)| text.lines()) {
        let line = line.trim();
        if let Some(id) = line.strip_prefix("- id:") {
            checks.push(Check {
                name: checks_without_folder(id.trim()),
                languages: Vec::new(),
                follows_values: false,
            });
        }
        let Some(check) = checks.last_mut() else {
            continue;
        };
        if let Some(list) = line.strip_prefix("languages:") {
            let list = list.trim().trim_matches(['[', ']']);
            check.languages = list.split(',').map(|l| l.trim().to_string()).collect();
        }
        check.follows_values |= line == "mode: taint";
    }
    checks
}

/// What Semgrep did not look at.
pub(super) struct NotLookedAt {
    /// One note for each set of checks. It names the first files.
    pub notes: Vec<CoverageNote>,
    /// Every file that was left out after a run that took too long.
    pub left_out: BTreeSet<String>,
}

/// What `record` says was not looked at in `dir`, in a run that was given the files of up to
/// `read_up_to` bytes. `is_reported` as for [`super::semgrep_gaps::unfinished_checks`].
pub(super) fn not_looked_at(
    dir: &Path,
    record: &Record,
    read_up_to: u64,
    is_reported: impl Fn(&str) -> bool,
) -> NotLookedAt {
    let checks = bundled_checks();
    let mut left_out = BTreeSet::new();
    let mut gaps: BTreeMap<Gap, BTreeSet<String>> = BTreeMap::new();
    for (file, size) in code_in(dir) {
        if record.paths.scanned.contains(&file) || !is_reported(&file) {
            continue;
        }
        let of_it = checks_for(&checks, &file);
        let gap = if size > read_up_to {
            left_out.insert(file.clone());
            Gap::LeftOut(of_it)
        } else {
            Gap::NotOpened(of_it)
        };
        gaps.entry(gap).or_default().insert(file);
    }
    for file in record.not_read_at_all(dir) {
        if is_reported(&file) {
            let gap = Gap::NothingRead(checks_for(&checks, &file));
            gaps.entry(gap).or_default().insert(file);
        }
    }
    for (gap, file) in given_up(&checks, &record.time.fixpoint_timeouts) {
        if file.as_deref().is_none_or(&is_reported) {
            gaps.entry(gap).or_default().extend(file);
        }
    }
    NotLookedAt {
        notes: notes_of(&gaps),
        left_out,
    }
}

/// The checks for the language of `file`. For a file whose name does not say it (Semgrep reads a
/// script by its first line too) every check may be one of them.
fn checks_for(checks: &[Check], file: &str) -> Vec<String> {
    let language = language_of(file);
    names(checks, |c| language.is_none() || speaks(c, language))
}

fn names(checks: &[Check], wanted: impl Fn(&Check) -> bool) -> Vec<String> {
    let mut names: Vec<String> = checks
        .iter()
        .filter(|c| wanted(c))
        .map(|c| c.name.clone())
        .collect();
    names.sort();
    names
}

fn speaks(check: &Check, language: Option<&str>) -> bool {
    language.is_some_and(|l| check.languages.iter().any(|of| of == l))
}

/// The files with code in `dir` that Semgrep had to read, with their sizes. A larger one than the
/// inspection reads is not here: Coverage names it, for every check. Links are not followed, by
/// Semgrep neither.
pub(super) fn code_in(dir: &Path) -> BTreeMap<String, u64> {
    let mut files = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if entry.file_name() != ".git" {
                    folders.push(path);
                }
                continue;
            }
            let Some(name) = path.strip_prefix(dir).ok().and_then(Path::to_str) else {
                continue;
            };
            let name = name.replace('\\', "/");
            if !kind.is_file() || language_of(&name).is_none() {
                continue;
            }
            if let Some(size) = entry.metadata().ok().map(|m| m.len()) {
                if size <= MAX_FILE_BYTES as u64 {
                    files.insert(name, size);
                }
            }
        }
    }
    files
}

/// The checks that gave up on a function, by file.
///
/// Semgrep names one check and how many tries ended: `… at src/a.js:1:0 [rules: 3, first: <id>]`.
/// With more than one it does not say which the others were, so each check of the file's language
/// that follows values may be among them. Without a name it was a step before all checks, so each
/// check of the language may lack something.
fn given_up(checks: &[Check], timeouts: &[GivenUp]) -> Vec<(Gap, Option<String>)> {
    let mut by_file: BTreeMap<Option<String>, (BTreeSet<String>, BTreeSet<String>)> =
        BTreeMap::new();
    for one in timeouts {
        let file = one.location.as_ref().map(|at| at.path.clone());
        let named = one.message.rsplit_once("[rules: ").and_then(|(_, rest)| {
            let (tries, first) = rest.split_once(", first: ")?;
            let check = checks_without_folder(first.trim_end().trim_end_matches(']'));
            Some((tries.trim() == "1", check))
        });
        let (sure, maybe) = by_file.entry(file.clone()).or_default();
        let alone = matches!(named, Some((true, _)));
        if !alone {
            let language = file.as_deref().and_then(language_of);
            let any_check = named.is_none();
            maybe.extend(names(checks, |c| {
                (language.is_none() || speaks(c, language)) && (any_check || c.follows_values)
            }));
        }
        sure.extend(named.map(|(_, check)| check));
    }
    let mut gaps = Vec::new();
    for (file, (sure, maybe)) in by_file {
        let maybe: Vec<String> = maybe.difference(&sure).cloned().collect();
        if !maybe.is_empty() {
            gaps.push((Gap::MayHaveGivenUp(maybe), file.clone()));
        }
        gaps.extend(sure.into_iter().map(|c| (Gap::GaveUp(c), file.clone())));
    }
    gaps
}

#[cfg(test)]
#[path = "semgrep_reach_tests.rs"]
mod tests;
