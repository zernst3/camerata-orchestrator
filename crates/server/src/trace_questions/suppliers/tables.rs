//! Who writes to a table, in the code and in files of SQL. A write that the code can't read for
//! certain is a possible one: through a name the table has in its file, through the class of its
//! rows, through a function of the database or to a table whose name isn't shown.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::super::others::plain;
use super::super::source::{words, Source};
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

/// Verbs of code that write.
const WRITES: &str = r"(?i)\b(?:insert|upsert|save|merge|copy|into|set)\w*\b|\b(?:create|update)(?:s|_?many|_?or|_?all|_?one|_?bulk)?\b|\bbulk_\w+|(?-i:\b(?:batch|bulk|mass|many)(?:Insert|Upsert|Save|Update|Create)\w*)";
/// A write to a table, or a call of a function in the database, whose name is no text.
const NOT_SHOWN: &str = r"(?x)
    \b(?:from|table|into|collection|knex|db)\s*\(\s*(?P<table>[^\s'\x22`)\[{][^)\n]*)\)
        \s*\.\s*(?:insert|upsert|update|save|create|put|set)\w*\s*\(
  | (?i:insert\s+into|update|merge\s+into)\s+\$\{\s*(?P<sql>[^}]+)\}
  | \.\s*(?:insert|update)\s*\(\s*(?P<of>[a-z_$][\w$]*\s*(?:\[[^\]\n]*\]))\s*\)";
/// A function of the database that is called by its name.
const CALLS: &str = r#"\.\s*rpc\s*(?:<[^>()]*>)?\(\s*(?:["'`](?P<name>\w+)["'`])?"#;

fn regex(cell: &'static OnceLock<Option<Regex>>, look: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(look).ok()).as_ref()
}

fn writes(text: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    regex(&FIND, WRITES).is_none_or(|look| look.is_match(text))
}

/// The name that keeps the table used at `at`, in this file or behind a function: `t` for
/// `const t = db.from('orders')`, `orders` for `const orders = () => db.from('orders')`.
fn kept_as(source: &Source, at: usize) -> Option<String> {
    let whole = source.statement(at);
    let left = &source.bare[whole.start..at.max(whole.start)];
    let given = left
        .rfind('=')
        .map(|end| &left[..end])
        .filter(|left| !left.contains('(') && !left.ends_with(['=', '!', '<', '>']));
    if let Some(left) = given {
        let left = left.split(':').next().unwrap_or(left);
        return words(left).last().map(str::to_string);
    }
    let first = left.trim_start();
    let gives_back = first.starts_with("return") || left.contains("=>");
    let around = source.around(at);
    let function = around.first().filter(|_| gives_back)?;
    function.name.clone()
}

impl Repo<'_> {
    /// Who writes to the table `name`, in any spelling and through a constant.
    pub(super) fn writes(
        &self,
        name: &str,
        constants: &Constants,
        found: &mut BTreeSet<Place>,
    ) -> Result<(), NoSearch> {
        /// A statement may start some lines before the one with the name.
        const BEFORE: usize = 2;
        /// A statement longer than this is read no further.
        const LINES: usize = 200;
        let wanted = plain(name.rsplit('.').next().unwrap_or(name));
        let one = singular(&wanted);
        let constants_of = constants.words_of(name);
        let mut kept: BTreeSet<String> = BTreeSet::new();
        for (path, text) in self.code.files.iter().filter(|(path, _)| runs(path)) {
            let of_constants = constants_of.iter().flat_map(|word| uses_at(text, *word));
            let mut hits: Vec<(usize, Named)> = of_constants.map(|at| (at, Named::Table)).collect();
            for (at, word) in words_with_places(text) {
                let is_class = word.starts_with(|c: char| c.is_uppercase())
                    && word.contains(|c: char| c.is_lowercase());
                let word_is = plain(word);
                let is_row = is_a_row(&word_is, &one);
                if is_class && (word_is == wanted || is_row) {
                    hits.push((at, Named::Class));
                } else if word_is == wanted {
                    hits.push((at, Named::Table));
                } else if is_row && text[at + word.len()..].trim_start().starts_with('.') {
                    // `prisma.order.create(...)`
                    hits.push((at, Named::Row));
                }
            }
            if hits.is_empty() {
                continue;
            }
            let source = Source::of(path, text);
            let imports = import_lines(text, &name_links::Lines::of(text));
            let types = types::ranges(path, &source);
            let is_sql = path.to_ascii_lowercase().ends_with(".sql");
            for (at, named) in hits {
                let line = source.line(at);
                // What a comment says is nothing that runs.
                let is_comment = source.code[at..].starts_with(' ');
                if imports.contains(&line) || is_comment || types::hold(&types, at) {
                    continue;
                }
                if is_sql {
                    if writes_in_sql(&source.code, at) {
                        self.add(path, line, found)?;
                    }
                    continue;
                }
                let whole = source.statement(at);
                let from = if named == Named::Table {
                    source
                        .line_range(line.saturating_sub(BEFORE).max(1))
                        .start
                        .min(whole.start)
                } else {
                    whole.start.min(at)
                };
                let to = whole.end.min(source.line_range(line + LINES).end);
                let to = to.max(source.line_range(line).end);
                let around = &source.code[from..to.max(from)];
                let is_made = named == Named::Class && is_made_there(&source, at);
                let is_handed = named == Named::Table && is_handed_over(&source, at);
                if writes(around) || is_made || is_handed || is_an_address(around) {
                    self.add(path, line, found)?;
                }
                if let Some(name) = kept_as(&source, at) {
                    self.writes_of(path, text, &name, found)?;
                    if whole_is_handed_out(&source, whole.start, at) {
                        kept.insert(name);
                    }
                }
            }
        }
        // The table that one file keeps under a name is written to in another.
        for (path, text) in self.code.files.iter().filter(|(path, _)| runs(path)) {
            for name in &kept {
                self.writes_of(path, text, name, found)?;
            }
            self.writes_not_shown(path, text, (name, &wanted), constants, found)?;
        }
        Ok(())
    }

    fn add(&self, path: &str, line: usize, found: &mut BTreeSet<Place>) -> Result<(), NoSearch> {
        if found.len() > 10 * MOST_PLACES {
            return Err(NoSearch(
                "the name stands at too many places to look at each".to_string(),
            ));
        }
        found.insert(Place::at(self.code.in_room(path), line));
        Ok(())
    }

    /// Where a file writes through `name`, which holds the table or a row of it: `t.insert(...)`,
    /// `orders().insert(...)`, `order.paid = true`.
    fn writes_of(
        &self,
        path: &str,
        text: &str,
        name: &str,
        found: &mut BTreeSet<Place>,
    ) -> Result<(), NoSearch> {
        if name.len() < 2 && !super::has_word(text, name) {
            return Ok(());
        }
        let source = Source::of(path, text);
        let imports = import_lines(text, &name_links::Lines::of(text));
        for at in super::words_at(&source.bare, name) {
            let line = source.line(at);
            let rest = &source.bare[at + name.len()..];
            let end = source.end_of(at).max(at + name.len());
            let own = &source.bare[at + name.len()..end];
            let is_used = rest.trim_start().starts_with(['.', '(', '!', '?', '[']);
            // `order.paid = true` changes the row that is saved later.
            let is_changed = own.trim_start().starts_with('.')
                && own.find('=').is_some_and(|sign| {
                    !own[sign..].starts_with("==")
                        && !own[sign..].starts_with("=>")
                        && !own[..sign].contains('(')
                });
            // `session.add(order)`, `repo.save(order)`
            let whole = source.statement(at);
            let is_saved = {
                static FIND: OnceLock<Option<Regex>> = OnceLock::new();
                let look = r"\.\s*(?:add|save|merge|persist|insert|upsert|create)\w*\s*\([^()]*$";
                regex(&FIND, look).is_some_and(|f| f.is_match(&source.bare[whole.start..at]))
            };
            if !imports.contains(&line) && (is_used && writes(own) || is_changed || is_saved) {
                self.add(path, line, found)?;
            }
        }
        Ok(())
    }

    /// Writes to a table whose name the code doesn't show, and calls of functions of the database:
    /// each may write to this one.
    fn writes_not_shown(
        &self,
        path: &str,
        text: &str,
        (name, wanted): (&str, &str),
        constants: &Constants,
        found: &mut BTreeSet<Place>,
    ) -> Result<(), NoSearch> {
        static OPEN: OnceLock<Option<Regex>> = OnceLock::new();
        static CALL: OnceLock<Option<Regex>> = OnceLock::new();
        let lines = name_links::Lines::of(text);
        for hit in regex(&OPEN, NOT_SHOWN)
            .into_iter()
            .flat_map(|look| look.captures_iter(text))
        {
            let named = ["table", "sql", "of"].iter().find_map(|of| hit.name(of));
            let (Some(whole), Some(named)) = (hit.get(0), named) else {
                continue;
            };
            // A constant with the name of another table is shown.
            let known = constants.texts_of(named.as_str().trim());
            let is_other = !known.is_empty()
                && !known.contains(&name)
                && named.as_str().chars().all(|c| in_word(c) || c == '.');
            let line = lines.line(named.start().max(whole.start()));
            if !is_other && !name_links::is_comment(lines.text(text, line)) {
                self.add(path, line, found)?;
            }
        }
        for hit in regex(&CALL, CALLS)
            .into_iter()
            .flat_map(|look| look.captures_iter(text))
        {
            let line = lines.line(hit.get(0).map_or(0, |hit| hit.start()));
            let is_other = hit
                .name("name")
                .is_some_and(|of| self.leaves_alone(of.as_str(), wanted));
            if !is_other && !name_links::is_comment(lines.text(text, line)) {
                self.add(path, line, found)?;
            }
        }
        Ok(())
    }

    /// Whether the function of the database stands in a file of SQL and does not name the table.
    fn leaves_alone(&self, function: &str, table: &str) -> bool {
        let files = self.code.files.iter();
        let own = files.filter(|(path, text)| {
            path.to_ascii_lowercase().ends_with(".sql") && super::has_word(text, function)
        });
        let mut own = own.peekable();
        own.peek().is_some()
            && own.all(|(_, text)| {
                let has = |word: &str| plain(word) == table || word.eq_ignore_ascii_case("execute");
                !words_with_places(text).any(|(_, word)| has(word))
            })
    }
}

/// How the code names the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    Table,
    /// `prisma.order`
    Row,
    /// `Order`, the class of its rows.
    Class,
}

/// Whether a word names one row of the table: `Order`, `OrderModel`, `orderRepository`.
fn is_a_row(word: &str, one: &str) -> bool {
    const KINDS: &[&str] = &[
        "",
        "model",
        "entity",
        "record",
        "row",
        "document",
        "repository",
        "repo",
        "dao",
        "store",
        "table",
    ];
    word.strip_prefix(one)
        .is_some_and(|rest| KINDS.contains(&rest))
}

/// Whether the name of the table goes to a call as the first of several things, and the call is
/// none that is known to read: `load('orders', rows)`.
fn is_handed_over(source: &Source, at: usize) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let before = source.code[..at].trim_end();
    let Some(before) = before.strip_suffix(['"', '\'', '`']) else {
        return false;
    };
    let before = before.trim_end();
    let after = source.code[at..].trim_start_matches(in_word);
    let is_first = before.ends_with('(')
        && after
            .strip_prefix(['"', '\'', '`'])
            .is_some_and(|rest| rest.trim_start().starts_with(','));
    let look = r"(?i)(?:^|[^\w$])(?:[\w$]*\.)*(?:select|find|get|query|fetch|count|read|list|search|join|\w+Join|log|on|once|off|t|use|watch|references|foreignKey|pgTable|mysqlTable|sqliteTable|table|createTable|hasTable|model|define|import|require|describe|it|test)\w*\s*(?:<[^>()]*>)?\($";
    is_first && !regex(&FIND, look).is_some_and(|look| look.is_match(before))
}

/// Whether a request writes to the table by the address that the database gives it.
fn is_an_address(code: &str) -> bool {
    let is_sent = ["POST", "PATCH", "PUT"]
        .iter()
        .any(|word| code.contains(word));
    is_sent && code.contains("rest/v1/")
}

/// Whether a row is made of the class at `at`: `new Order(...)`, `session.add(Order(...))`, or the
/// class is handed to something that may write: `getRepository(Order)`.
fn is_made_there(source: &Source, at: usize) -> bool {
    let before = source.bare[..at].trim_end();
    let name = source.bare[at..].find(|c| !in_word(c)).unwrap_or(0);
    let after = source.bare[at + name..].trim_start();
    before.ends_with("new") || after.starts_with('(') && !before.ends_with("class")
}

/// Whether a file hands out what the statement at `start` keeps, or the function around it.
fn whole_is_handed_out(source: &Source, start: usize, at: usize) -> bool {
    let is_out = |from: usize| {
        let line = &source.bare[source.line_range(source.line(from))];
        let line = line.trim_start();
        line.starts_with("export") || line.starts_with("def ") || line.contains("module.exports")
    };
    let around = source.around(at);
    is_out(start) || around.first().is_some_and(|f| is_out(f.range.start))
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
