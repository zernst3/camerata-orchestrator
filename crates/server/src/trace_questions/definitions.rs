//! A question about what a function does ("does this helper hide secrets?"). Its definition answers
//! that, whoever calls it, so the answer needs every definition of the name and no supplier.

use std::sync::OnceLock;

use regex::Regex;

use super::answers::{Answer, By};
use super::judge::{shown, Judge, Row};
use super::proof::is_data;
use super::suppliers::{has_word, last_name, runs};
use crate::two_ends::own_words;

/// Whether what is open is about who hands something to the code.
fn asks_for_senders(open: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let find = FIND.get_or_init(|| {
        Regex::new(
            r"(?ix)\b(?:callers?|call\ssites?|calls?\s(?:it|this|the|them)|who|whose|whoever
              |senders?|sen[dt]|producers?|suppl(?:y|ies|iers?|ied)|upstream|com(?:es?|ing)\s(?:from|in)
              |pass(?:es)?|passed\s(?:in|to)|hand(?:s|ed)|provid\w+|trigger\w*|reach\w*|trust\w*
              |attackers?|outsiders?|anybody|anyone|somebody|input)\b",
        )
        .ok()
    });
    find.as_ref().is_none_or(|find| find.is_match(open))
}

impl Judge<'_> {
    /// Why an answer that says what code does can't rest on the code it shows.
    pub(super) fn not_defined(&self, answer: &Answer, rows: &[&Row]) -> Vec<String> {
        let mut lacks = Vec::new();
        let hops = &answer.reached_by;
        let Some(first) = hops.first() else {
            return vec!["`asks` is `code`, so `reached_by` has to name the function".to_string()];
        };
        let name = last_name(&first.name);
        for row in rows {
            if !has_word(&row.open, name) || asks_for_senders(&row.open) {
                lacks.push(format!(
                    "`asks` is `code`, and what is open does not only ask what `{}` does; follow \
                     the value to its suppliers",
                    own_words(&crate::name_links::cut(name, 100))
                ));
                return lacks;
            }
            if let Some(open) = self.comes_in(row) {
                lacks.push(format!(
                    "`asks` is `code`, and a value of the reported line comes in from outside its \
                     function ({}), so it matters who hands it in; follow it to its suppliers",
                    open.why
                ));
                return lacks;
            }
        }
        for at in &answer.shown_by {
            if !runs(&at.path) || is_data(&at.path) {
                lacks.push(format!(
                    "{} is a test, a document or a file with data, and shows nothing",
                    shown(at)
                ));
            }
        }
        for hop in hops {
            let name = last_name(&hop.name);
            let said = own_words(&crate::name_links::cut(name, 100));
            if hop.kind != By::Function || name.len() < 3 {
                lacks.push(format!(
                    "`asks` is `code`, and `{said}` in `reached_by` is no function"
                ));
                continue;
            }
            if let Some(file) = self.suppliers.unread_with(hop).first() {
                lacks.push(format!(
                    "`{said}` may also stand in {}, which nobody was shown",
                    own_words(file)
                ));
            }
            let all = self.suppliers.definitions(name);
            if all.is_empty() {
                lacks.push(format!(
                    "the code's own search finds no function `{said}` in these repositories, so \
                     what it does is not known; then the answer is `cannot_tell`"
                ));
            }
            for one in all {
                let is_shown = answer.shown_by.iter().any(|at| {
                    let there = self.stands(at).filter(|_| at.path == one.path);
                    there.is_some_and(|(source, quote)| {
                        (one.from..=one.to).contains(&source.line(quote.start))
                    })
                });
                let path = own_words(&one.path);
                if !is_shown {
                    lacks.push(format!(
                        "`{said}` is also defined at {path} line {}; read it and quote from it in \
                         `shown_by`",
                        one.from
                    ));
                }
                let other = one.stands_for.as_deref();
                if let Some(other) =
                    other.filter(|other| !hops.iter().any(|hop| last_name(&hop.name) == *other))
                {
                    lacks.push(format!(
                        "at {path} line {} `{said}` is another name for `{}`; name that in \
                         `reached_by` too",
                        one.from,
                        own_words(&crate::name_links::cut(other, 100))
                    ));
                }
            }
        }
        lacks
    }
}
