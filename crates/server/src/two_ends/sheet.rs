//! The questions the reviewer is given: the code at both places and what to find out.

use std::ops::RangeInclusive;

use camerata_api_types::app_server::Place;

use super::spelling::{on_sheet, Spelling};
use super::RepoCode;

/// Where the reviewer finds the questions.
pub const SHEET_PATH: &str = "_camerata/compare/questions.md";

/// How many lines are shown before and after the lines of a place.
const AROUND: usize = 8;

/// The most lines shown of one place. The rest is read in the file.
const MOST_LINES: usize = 90;

/// A problem the review already reported that may be the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    /// Its number for the reviewer.
    pub n: u32,
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub title: String,
    /// Everything it says, to see which addresses it names.
    pub text: String,
}

/// Lines of a file that stand on the sheet.
#[derive(Debug, Clone)]
pub struct Excerpt {
    pub path: String,
    pub lines: RangeInclusive<usize>,
    /// The line of the sheet that shows the first of them.
    pub at: usize,
}

#[derive(Debug, Clone)]
pub struct Sheet<Q> {
    pub text: String,
    pub questions: Vec<Q>,
    pub excerpts: Vec<Excerpt>,
}

impl<Q> Default for Sheet<Q> {
    fn default() -> Self {
        Sheet {
            text: String::new(),
            questions: Vec::new(),
            excerpts: Vec::new(),
        }
    }
}

impl<Q> Sheet<Q> {
    pub(crate) fn line(&mut self, text: &str) {
        self.text.push_str(text);
        self.text.push('\n');
    }

    /// Name the reported problems that may be the same. Their numbers.
    pub(crate) fn offer(&mut self, known: Vec<&Reported>) -> Vec<u32> {
        if !known.is_empty() {
            self.line("");
            self.line("Already reported, and maybe the same:");
            for r in &known {
                self.line(&format!("- problem {}: {}", r.n, r.title));
            }
        }
        known.iter().map(|r| r.n).collect()
    }

    /// Say that only the spelling differs, and name the lines that could change it.
    pub(crate) fn spelling(&mut self, pairs: &[(&str, &str)], spelling: &Spelling) {
        let pairs: Vec<String> = pairs
            .iter()
            .map(|(one, other)| format!("`{one}` and `{other}`"))
            .collect();
        self.line("");
        self.line(&format!(
            "These names differ only in their spelling: {}. A setting, an alias, a mapper, a \
             serializer or a helper around the requests may change one into the other. Look for \
             it, and write `spelling` for this question when you find it.",
            pairs.join(", ")
        ));
        if spelling.places.is_empty() {
            return;
        }
        let more = match spelling.more {
            0 => String::new(),
            n => format!(" There are {n} more that are not named."),
        };
        self.line(&format!("Read these lines, which could do it.{more}"));
        for place in on_sheet(&spelling.places) {
            self.line(&format!("- {place}"));
        }
    }

    /// Show the lines of a place, and what stands around them.
    pub(crate) fn code(
        &mut self,
        repo: &RepoCode,
        place: &Place,
    ) -> (String, RangeInclusive<usize>) {
        let path = repo.in_room(&place.path);
        let own = place.line..=place.end_line;
        let lines: Vec<&str> = repo
            .text_of(&place.path)
            .unwrap_or_default()
            .lines()
            .collect();
        let from = place.line.saturating_sub(AROUND).max(1);
        let to = (place.end_line + AROUND)
            .min(lines.len())
            .min(from + MOST_LINES - 1);
        self.line(&format!(
            "{path}, lines {} to {}",
            place.line, place.end_line
        ));
        self.line("```");
        let at = self.text.lines().count() + 1;
        for n in from..=to {
            self.line(&format!("{n:>5}  {}", lines[n - 1]));
        }
        self.line("```");
        if to < place.end_line {
            self.line(&format!("The rest is in the file, from line {}.", to + 1));
        }
        self.excerpts.push(Excerpt {
            path: path.clone(),
            lines: from..=to,
            at,
        });
        (path, own)
    }
}
