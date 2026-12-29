//! Whether an answer is about a place at all. The file of the place has the name the answer followed,
//! or the agent says how the two belong together and code finds that name at both ends.
//!
//! One question often has places in several files: the client of a service and the jobs that use it,
//! a schema that spells a column in its own way, a test, a manifest.

use super::answers::{Answer, Quoted, Tie, Verdict};
use super::judge::{rank, shown, Judge, Row};
use super::others::{names, plain};
use super::proof::is_data;
use super::source::squeezed;
use crate::two_ends::own_words;

/// Words that stand in every file and tie nothing.
const EVERYWHERE: &[&str] = &[
    "args",
    "async",
    "await",
    "body",
    "class",
    "config",
    "const",
    "data",
    "default",
    "error",
    "event",
    "export",
    "false",
    "from",
    "function",
    "import",
    "input",
    "name",
    "null",
    "number",
    "object",
    "params",
    "path",
    "props",
    "request",
    "response",
    "result",
    "return",
    "self",
    "string",
    "this",
    "true",
    "type",
    "undefined",
    "user",
    "value",
];

/// Whether `name` stands in `text` by itself, in any spelling.
fn says(text: &str, name: &str) -> bool {
    let wanted = plain(name);
    let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
    words.any(|word| plain(word) == wanted) || super::suppliers::has_word(text, name)
}

impl Judge<'_> {
    /// How `row` belongs to the answer. `None` when its file has the name the answer followed, or
    /// when the answer followed none.
    pub(super) fn tied(&self, answer: &Answer, row: &Row) -> Result<Option<Tie>, String> {
        let hops = &answer.reached_by;
        if hops.is_empty() || self.is_about(&row.path, hops) {
            return Ok(None);
        }
        let path = own_words(&row.path);
        let Some(tie) = answer.ties.iter().find(|tie| tie.place == row.place) else {
            return Err(format!(
                "{path} does not have the name the answer followed; say in `ties` how this place \
                 belongs to it, or answer for this place alone, with the names of its own file in \
                 `reached_by`"
            ));
        };
        let name = own_words(&crate::name_links::cut(&tie.name, 100));
        let letters = plain(&tie.name);
        if letters.len() < 3 || EVERYWHERE.contains(&letters.as_str()) {
            return Err(format!("`{name}` is no name that ties {path} to anything"));
        }
        let here = Quoted {
            path: row.path.clone(),
            line: tie.line,
            end_line: None,
            quote: tie.quote.clone(),
        };
        if is_data(&row.path) {
            self.stands_in_data(&here)?;
        } else {
            self.holds(&here)?;
        }
        if !says(&here.quote, &tie.name) {
            return Err(format!(
                "the code quoted from {path} does not have `{name}`"
            ));
        }
        // Two files that share a name do not have to share a value, and a file of data shows none.
        let given = answer.severity.as_deref().and_then(rank);
        let lowers = answer.answer == Verdict::NoFault
            || answer.answer == Verdict::Fault && given < rank(&row.severity);
        let only_shares = format!(
            "{path} only shares the name `{name}` with the code the answer is about, which clears \
             nothing; answer for this place alone"
        );
        if lowers && is_data(&row.path) {
            return Err(only_shares);
        }
        // The answer followed the name, or quotes code that carries the value under it.
        let carried = answer
            .quoted()
            .any(|at| names(&at.quote).contains(&letters));
        if carried || hops.iter().any(|hop| plain(&hop.name) == letters) {
            return Ok(Some(tie.clone()));
        }
        let Some(to) = &tie.to else {
            return Err(format!(
                "the answer has `{name}` neither in `reached_by` nor in the code it quotes; quote \
                 in `to` where it stands in the code the answer is about"
            ));
        };
        self.holds(to)?;
        let is_followed =
            self.is_about(&to.path, hops) || answer.quoted().any(|at| at.path == to.path);
        if to.path == row.path || !is_followed || !says(&to.quote, &tie.name) {
            return Err(format!(
                "`to` has to quote `{name}` from a file the answer is about, and it does not"
            ));
        }
        if lowers {
            return Err(only_shares);
        }
        Ok(Some(tie.clone()))
    }

    /// Whether a manifest or another file of data has the quoted text at its lines. Everything in it
    /// may be a text.
    fn stands_in_data(&self, at: &Quoted) -> Result<(), String> {
        let text = crate::two_ends::out_of_room(self.code, &at.path)
            .and_then(|(repo, path)| repo.text_of(path));
        let from = at.line.saturating_sub(1 + super::judge::NEAR);
        let count = at.line + super::judge::NEAR - from;
        let lines = text.map(|text| text.lines().skip(from).take(count).collect::<Vec<_>>());
        let quote = squeezed(&at.quote);
        let stands = lines.is_some_and(|lines| squeezed(&lines.join(" ")).contains(&quote));
        if stands && !quote.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "{}: the quoted code does not stand there",
                shown(at)
            ))
        }
    }
}
