//! Who writes to a table, in the code and in files of SQL.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::super::others::plain;
use super::super::source::Source;
use super::{import_lines, in_word, runs, types, uses_at, NoSearch, Place, Repo, MOST_PLACES};
use crate::name_links::{self, Constants};

/// The statement of SQL around `at`.
fn statement_of_sql(code: &str, at: usize) -> Range<usize> {
    let from = code[..at].rfind(';').map_or(0, |end| end + 1);
    let to = code[at..].find(';').map_or(code.len(), |end| at + end);
    from..to
}

/// Whether the table named at `at` is written to there: its name stands behind the verb, or the
/// statement lets others write to it, or puts something in by itself. Every other statement is
/// about the table and not about what is in it.
fn writes_in_sql(code: &str, at: usize) -> bool {
    static VERB: OnceLock<Option<Regex>> = OnceLock::new();
    static OTHER: OnceLock<Option<Regex>> = OnceLock::new();
    static ONLY_READS: OnceLock<Option<Regex>> = OnceLock::new();
    let verb = VERB.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(?:(?:insert|replace|merge|upsert|overwrite)\b[\w\s]*?\binto|update(?:\s+only)?|upsert|copy|insert\s+overwrite(?:\s+table)?)\s+(?:["`\[]?\w+["`\]]?\s*\.\s*)*["`\[]?$"#,
        )
        .ok()
    });
    let other = OTHER.get_or_init(|| {
        Regex::new(r"(?i)\b(?:execute|exec|format|trigger|grant|policy|rule|load)\b").ok()
    });
    let only_reads = ONLY_READS.get_or_init(|| {
        Regex::new(
            r"(?i)\bpolicy\b[^;]*?\bfor\s+(?:select|delete)\b|^\s*grant\s+(?:select|delete|usage|[\s,])+\bon\b",
        )
        .ok()
    });
    let is = |find: &Option<Regex>, text: &str| find.as_ref().is_none_or(|f| f.is_match(text));
    let statement = &code[statement_of_sql(code, at)];
    let reads = only_reads.as_ref().is_some_and(|f| f.is_match(statement));
    is(verb, &code[..at]) || (is(other, statement) && !reads)
}

impl Repo<'_> {
    /// Who writes to the table `name`, in any spelling and through a constant.
    pub(super) fn writes(
        &self,
        name: &str,
        constants: &Constants,
        found: &mut BTreeSet<Place>,
    ) -> Result<(), NoSearch> {
        static WRITES: OnceLock<Option<Regex>> = OnceLock::new();
        let writes = WRITES.get_or_init(|| {
            Regex::new(
                r"(?i)\b(?:insert|upsert|save|merge|copy|into|set)\w*\b|\b(?:create|update)(?:s|_?many|_?or|_?all|_?one|_?bulk)?\b|\bbulk_\w+",
            )
            .ok()
        });
        /// A statement may start some lines before the one with the name.
        const BEFORE: usize = 2;
        /// A statement longer than this is read no further.
        const LINES: usize = 200;
        let wanted = plain(name.rsplit('.').next().unwrap_or(name));
        let one = singular(&wanted);
        let words = constants.words_of(name);
        let mut places = 0;
        for (path, text) in self.code.files.iter().filter(|(path, _)| runs(path)) {
            let of_constants = words.iter().flat_map(|word| uses_at(text, *word));
            let mut hits: Vec<(usize, bool)> = of_constants.map(|at| (at, false)).collect();
            for (at, word) in words_with_places(text) {
                let word_is = plain(word);
                if word_is == wanted {
                    hits.push((at, false));
                } else if word_is == one && text[at + word.len()..].trim_start().starts_with('.') {
                    // `prisma.order.create(...)`, `Order.objects.create(...)`
                    hits.push((at, true));
                }
            }
            if hits.is_empty() {
                continue;
            }
            let source = Source::of(path, text);
            let imports = import_lines(text, &name_links::Lines::of(text));
            let types = types::ranges(path, &source);
            let is_sql = path.to_ascii_lowercase().ends_with(".sql");
            for (at, is_one) in hits {
                let line = source.line(at);
                // What a comment says is nothing that runs.
                let is_comment = source.code[at..].starts_with(' ');
                if imports.contains(&line) || is_comment || types::hold(&types, at) {
                    continue;
                }
                let whole = source.statement(at);
                let from = if is_one {
                    at
                } else {
                    source
                        .line_range(line.saturating_sub(BEFORE).max(1))
                        .start
                        .min(whole.start)
                };
                let to = whole.end.min(source.line_range(line + LINES).end);
                let to = to.max(source.line_range(line).end);
                let around = &source.code[from..to.max(from)];
                let is_written = if is_sql {
                    writes_in_sql(&source.code, at)
                } else {
                    writes.as_ref().is_none_or(|writes| writes.is_match(around))
                };
                if !is_written {
                    continue;
                }
                places += 1;
                if places > 10 * MOST_PLACES {
                    return Err(NoSearch(
                        "the name stands at too many places to look at each".to_string(),
                    ));
                }
                found.insert(Place {
                    path: self.code.in_room(path),
                    line,
                    supplies: false,
                });
            }
        }
        Ok(())
    }
}

/// The words of a text with where they stand.
fn words_with_places(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let start = text.as_ptr() as usize;
    text.split(|c| !in_word(c))
        .filter(|word| !word.is_empty())
        .map(move |word| (word.as_ptr() as usize - start, word))
}

/// `orders` is written `order` where one of them is meant.
pub(in super::super) fn singular(plural: &str) -> String {
    if let Some(start) = plural.strip_suffix("ies") {
        return format!("{start}y");
    }
    for end in ["ses", "xes", "ches", "shes"] {
        if plural.ends_with(end) {
            return plural[..plural.len() - 2].to_string();
        }
    }
    plural.strip_suffix('s').unwrap_or(plural).to_string()
}
