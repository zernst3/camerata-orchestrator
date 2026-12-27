//! Where the code of a delivered place still is in the files that changed. A fault that was only
//! moved is not fixed, and the later inspection may have missed it at its new place.
//!
//! Code is compared without its spaces, so that a line a formatter broke in several is still the
//! same line. A file with a secret is searched as it is and with its secrets masked, because the
//! original report quotes them masked.

use std::borrow::Cow;

use super::super::evidence::{repo_key, FileRead, Files};
use super::ChangedFile;

/// A line of the final commit: repository key, path and line.
pub(super) type LineAt = (String, String, usize);

/// Add `line` to `text` without its spaces, and without a comma that stands before a closing
/// bracket: a formatter adds one when it breaks a call. Where the line starts in `text`; `None`
/// when it has no code.
fn push_dense(text: &mut String, line: &str) -> Option<usize> {
    let mut start = None;
    for c in line.chars().filter(|c| !c.is_whitespace()) {
        if matches!(c, ')' | ']' | '}') && text.ends_with(',') {
            text.pop();
        }
        start = start.or(Some(text.len()));
        text.push(c);
    }
    start
}

/// `code` as the search compares it.
pub(super) fn dense(code: &str) -> String {
    let mut out = String::new();
    push_dense(&mut out, code);
    out
}

/// `text` with its secrets masked, as the original report quotes code.
pub(super) fn masked(text: &str) -> Cow<'_, str> {
    crate::onboard::redact::redact_visible_for_client(text)
}

/// The text of one changed file as it is compared, and where each line starts in it.
struct ChangedText<'a> {
    file: &'a ChangedFile,
    text: String,
    /// The offset in `text` and the line number, for each line that has any code.
    lines: Vec<(usize, usize)>,
}

impl<'a> ChangedText<'a> {
    fn new(file: &'a ChangedFile, whole: &str) -> Self {
        let mut text = String::new();
        let mut lines = Vec::new();
        for (i, line) in whole.lines().enumerate() {
            if let Some(start) = push_dense(&mut text, line) {
                lines.push((start, i + 1));
            }
        }
        Self { file, text, lines }
    }

    /// The first and the last line of every place that has `code`.
    fn spans(&self, code: &str) -> Vec<(usize, usize)> {
        let line_of = |offset: usize| {
            let after = self.lines.partition_point(|(start, _)| *start <= offset);
            after.checked_sub(1).map_or(0, |i| self.lines[i].1)
        };
        self.text
            .match_indices(code)
            .map(|(at, found)| (line_of(at), line_of(at + found.len() - 1)))
            .collect()
    }

    fn is_file(&self, repo: &str, path: &str) -> bool {
        self.file.path == path && repo_key(&self.file.repo) == repo_key(repo)
    }
}

/// A place in a changed file that has the code that was looked for.
pub(super) struct Copy<'a> {
    pub(super) file: &'a ChangedFile,
    pub(super) first: usize,
    last: usize,
}

impl Copy<'_> {
    /// Whether `line` of `file` is a part of it.
    pub(super) fn covers(&self, file: &ChangedFile, line: usize) -> bool {
        std::ptr::eq(self.file, file) && (self.first..=self.last).contains(&line)
    }
}

/// The changed files of every repository, ready to be searched.
pub(super) struct ChangedTexts<'a> {
    texts: Vec<ChangedText<'a>>,
    /// The changed files with source code that were handed in without their text.
    missing: Vec<&'a ChangedFile>,
}

impl<'a> ChangedTexts<'a> {
    pub(super) fn new(changed: &'a [ChangedFile], files: &Files) -> Self {
        let mut missing = Vec::new();
        let mut texts = Vec::new();
        for file in changed {
            let text = files
                .get(&file.repo, &file.path)
                .and_then(|f| f.text.as_deref());
            match text {
                Some(text) => {
                    texts.push(ChangedText::new(file, text));
                    if let Cow::Owned(masked) = masked(text) {
                        texts.push(ChangedText::new(file, &masked));
                    }
                }
                None if file.read == FileRead::NotCode => {}
                None => missing.push(file),
            }
        }
        Self { texts, missing }
    }

    /// Whether every changed file could be searched, or the one that `only` names. `unread`: a
    /// file that is not counted, because it is known that nobody read it.
    pub(super) fn complete(
        &self,
        only: Option<(&str, &str)>,
        unread: Option<(&str, &str)>,
    ) -> bool {
        let is = |file: &ChangedFile, (repo, path): (&str, &str)| {
            file.path == path && repo_key(&file.repo) == repo_key(repo)
        };
        !self
            .missing
            .iter()
            .filter(|file| only.is_none_or(|one| is(file, one)))
            .any(|file| unread.is_none_or(|one| !is(file, one)))
    }

    /// Every place in the changed files that has `code` (as [`dense`] gives it) on lines other
    /// than `known`. `only`: look in this one file.
    pub(super) fn with_code(
        &self,
        code: &str,
        known: &[LineAt],
        only: Option<(&str, &str)>,
    ) -> Vec<Copy<'a>> {
        let mut out: Vec<Copy<'a>> = Vec::new();
        if code.is_empty() {
            return out;
        }
        for text in &self.texts {
            if only.is_some_and(|(repo, path)| !text.is_file(repo, path)) {
                continue;
            }
            let known: Vec<usize> = known
                .iter()
                .filter(|(repo, path, _)| text.is_file(repo, path))
                .map(|(_, _, line)| *line)
                .collect();
            for (first, last) in text.spans(code) {
                let copy = Copy {
                    file: text.file,
                    first,
                    last,
                };
                let is_known = known.iter().any(|l| (first..=last).contains(l));
                // A file with a secret is searched twice, and a line can have the code twice.
                let is_listed = out
                    .iter()
                    .any(|c| std::ptr::eq(c.file, text.file) && c.first == first);
                if !is_known && !is_listed {
                    out.push(copy);
                }
            }
        }
        out
    }

    /// Whether `code` is in the changed file `path` within `reach` lines of `line`; anywhere in
    /// it when `line` is 0.
    pub(super) fn is_near(
        &self,
        code: &str,
        (repo, path): (&str, &str),
        line: usize,
        reach: usize,
    ) -> bool {
        self.texts
            .iter()
            .filter(|text| text.is_file(repo, path))
            .flat_map(|text| text.spans(code))
            .any(|(first, last)| line == 0 || (first <= line + reach && line <= last + reach))
    }
}
