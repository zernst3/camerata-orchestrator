//! Other findings that may be about the value a question is about. Two parts of a review can say
//! different things about one value ("any text" and "a unique id"), and a question may ask for
//! something that another part already reported. The agent is shown both.

use std::collections::BTreeSet;

use super::suppliers::Suppliers;
use super::Question;
use crate::onboard::Finding;
use crate::two_ends::RepoCode;

/// The most findings shown beside one question.
const MOST: usize = 8;
/// A name shorter than this, without its signs, says little.
const SHORTEST: usize = 6;

/// The names in the text and the code of every finding, once for all questions.
pub struct Named {
    rows: Vec<Row>,
}

struct Row {
    names: BTreeSet<String>,
    /// All its words without spaces and signs, so that "order number" is `orderNumber`.
    text: String,
}

/// The letters of a name without case and signs: `orderNumber` and `order_number` are one.
pub(super) fn plain(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// The names such as `orderNumber` and `order_number` in a text, each without case and signs.
pub(super) fn names(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| {
            let inner = word.trim_matches('_');
            let letters: Vec<char> = inner.chars().collect();
            let is_camel = letters
                .windows(2)
                .any(|w| w[0].is_lowercase() && w[1].is_uppercase());
            is_camel || inner.contains('_')
        })
        .map(plain)
        .filter(|name| name.len() >= SHORTEST)
        .collect()
}

impl Named {
    pub fn of(findings: &[Finding]) -> Self {
        let rows = findings.iter().map(|f| {
            let all = format!("{}\n{}", f.detail, f.snippet);
            Row {
                names: names(&all),
                text: plain(&f.detail),
            }
        });
        Self {
            rows: rows.collect(),
        }
    }

    /// The findings beside `question`, those that share a name with it first, then those of the
    /// same file and of a file with the same event, queue, job or address.
    pub fn beside(
        &self,
        question: &Question,
        findings: &[Finding],
        code: &[RepoCode],
        suppliers: &Suppliers<'_>,
    ) -> Vec<usize> {
        let mut own = names(&question.open);
        for &row in &question.rows {
            own.extend(self.rows[row].names.iter().cloned());
        }
        let place = |f: &Finding| {
            let repo = code.iter().find(|c| c.repo == f.repo);
            repo.map(|repo| repo.in_room(&f.path))
        };
        let files: BTreeSet<String> = question
            .rows
            .iter()
            .filter_map(|&row| place(&findings[row]))
            .collect();
        let hops: Vec<_> = files
            .iter()
            .flat_map(|f| suppliers.received_in(f))
            .collect();
        let mut found: Vec<(u8, usize)> = Vec::new();
        for (at, f) in findings.iter().enumerate() {
            if question.rows.contains(&at) || crate::engine_discard::is_discarded(f) {
                continue;
            }
            let row = &self.rows[at];
            let shares = own
                .iter()
                .any(|name| row.names.contains(name) || row.text.contains(name.as_str()));
            let is_near = || {
                place(f).is_some_and(|path| {
                    files.contains(&path) || hops.iter().any(|hop| suppliers.has_name(&path, hop))
                })
            };
            if shares {
                found.push((0, at));
            } else if is_near() {
                found.push((1, at));
            }
        }
        found.sort_unstable();
        found.into_iter().take(MOST).map(|(_, at)| at).collect()
    }
}
