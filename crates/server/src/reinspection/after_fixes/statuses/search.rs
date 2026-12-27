//! Where the code of a delivered place still is in the files that changed. A fault that was only
//! moved is not fixed, and the later inspection may have missed it at its new place.

use std::collections::BTreeMap;

use super::super::evidence::{repo_key, FileRead, Files};
use super::super::matching::code_key;
use super::ChangedFile;

/// A line of the final commit: repository key, path and line.
pub(super) type LineAt = (String, String, usize);

/// The text of one changed file with its spacing evened out, and where each line starts in it.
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
            let line = code_key(line);
            if line.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            lines.push((text.len(), i + 1));
            text.push_str(&line);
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
}

/// The changed files of every repository, ready to be searched.
pub(super) struct ChangedTexts<'a> {
    texts: Vec<ChangedText<'a>>,
    /// Whether every changed file with source code was handed in with its text.
    pub complete: bool,
}

impl<'a> ChangedTexts<'a> {
    pub(super) fn new(changed: &'a [ChangedFile], files: &Files) -> Self {
        let mut complete = true;
        let mut texts = Vec::new();
        for file in changed {
            let text = files
                .get(&file.repo, &file.path)
                .and_then(|f| f.text.as_deref());
            match text {
                Some(text) => texts.push(ChangedText::new(file, text)),
                None => complete &= file.read == FileRead::NotCode,
            }
        }
        Self { texts, complete }
    }

    /// The first changed file that has `code` (as [`code_key`] gives it) on lines other than
    /// `known`.
    pub(super) fn with_code(&self, code: &str, known: &[LineAt]) -> Option<&'a ChangedFile> {
        let mut known_in: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (repo, path, line) in known {
            known_in.entry((repo, path)).or_default().push(*line);
        }
        let has_it = |text: &&ChangedText| {
            let repo = repo_key(&text.file.repo);
            let known = known_in.get(&(repo.as_str(), text.file.path.as_str()));
            text.spans(code).into_iter().any(|(first, last)| {
                known.is_none_or(|known| !known.iter().any(|line| (first..=last).contains(line)))
            })
        };
        self.texts.iter().find(has_it).map(|text| text.file)
    }
}
