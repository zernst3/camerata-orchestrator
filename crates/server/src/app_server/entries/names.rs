//! Whether the names and the method of an entry stand in the code they can come from (#1776).
//!
//! An agent that makes up a name in an answer of the server would hide one that is really missing.
//! A name is held against the entry's own file, and against the files that file leads to: the ones
//! that it names by their path and the ones that define a type, a schema or a function it names, a
//! few steps far. The whole repository is
//! not asked: where the app and its server share one, a name that only the app reads would prove
//! itself. For the same reason a name of the server's side is never held against a file of the app
//! ([`super::sides`]). A list with a name that is nowhere there is not shown; the entry stays.
//!
//! A name counts only in the spelling of the code: a server that sends `dueDate` to an app that
//! reads `due_date` is a fault, and a list that says otherwise would hide it.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use camerata_api_types::app_server::{Entry, Fields, Shown};

use super::shown::{File, Lines};
use super::sides::Sides;
use super::{imports, own_words, words_of, Code};

/// How many steps from file to file a name may come (a route, its service, its table, a type).
const STEPS: usize = 3;

/// The most files that are followed for one entry.
const MAX_FILES: usize = 200;

/// A name that more files define than this says nothing about which one is meant.
const MAX_DEFINED_IN: usize = 5;

/// The files that define a name, by name.
type Definitions<'a> = HashMap<&'a str, BTreeSet<&'a str>>;

/// The code the files of a repository lead to, by file, read when an entry first needs it.
#[derive(Default)]
pub struct Reach<'a> {
    /// The files that define a name.
    defined: RefCell<Option<Arc<Definitions<'a>>>>,
    /// What stands in the files a file leads to, by that file and the side it is asked for.
    of_file: RefCell<HashMap<(&'a str, Side), Arc<Reached<'a>>>>,
    sides: OnceCell<Sides<'a>>,
}

impl<'a> Reach<'a> {
    pub fn sides(&self, files: &HashMap<&'a str, File<'a>>) -> &Sides<'a> {
        self.sides.get_or_init(|| Sides::of(files))
    }
}

/// The side an entry is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Side {
    App,
    Server,
}

/// What stands in the files a file leads to, itself included.
#[derive(Default)]
struct Reached<'a> {
    words: HashSet<&'a str>,
    /// The same as word parts, whatever their spelling.
    spelled: HashSet<String>,
}

/// Mark what an entry says and the code does not hold as not shown.
pub fn hold_against_code(entry: &mut Entry, code: &Code<'_>) {
    let path = entry.place().path.clone();
    let lines = code.lines(entry.place());
    let (side, method, lists) = match entry {
        Entry::Call(call) => (
            Side::App,
            &mut call.method,
            [&mut call.sends, &mut call.reads],
        ),
        Entry::Route(route) => (
            Side::Server,
            &mut route.method,
            [&mut route.needs, &mut route.gives],
        ),
        Entry::Mount(_) | Entry::Rewrite(_) => return,
    };
    if let Some(word) = method.get() {
        if !holds_method(word, &path, side, lines.as_ref(), code) {
            let not_shown = format!("{word} is not in the code it could come from");
            *method = Shown::NotShown { not_shown };
        }
    }
    for list in lists {
        let missing = list.get().and_then(|l| not_in_code(l, &path, side, code));
        if let Some((name, spelled)) = missing {
            let not_shown = own_words(&match spelled {
                true => format!("{name} is in the code only in another spelling"),
                false => format!("{name} is not in the code it could come from"),
            });
            *list = Shown::NotShown { not_shown };
        }
    }
}

/// The first name the code does not hold, and whether it holds it in another spelling.
fn not_in_code(list: &Fields, path: &str, side: Side, code: &Code<'_>) -> Option<(String, bool)> {
    let own = code.files.get(path);
    let there = |word: &str| {
        own.is_some_and(|file| file.words().contains(word))
            || code.reached(path, side).words.contains(word)
    };
    let spelled = |word: &str| {
        let word = parts_of(word).join("_");
        code.reached(path, side).spelled.contains(&word)
    };
    let mut names = list.names.iter();
    let name = names.find(|name| !words_of(name).all(there))?;
    Some((name.clone(), words_of(name).all(spelled)))
}

fn holds_method(
    method: &str,
    path: &str,
    side: Side,
    lines: Option<&Lines<'_>>,
    code: &Code<'_>,
) -> bool {
    // What answers every method is often shown by saying none.
    if method == "*" {
        return true;
    }
    let is = |word: &str, method: &str| {
        let mut parts = word.split('_');
        parts.any(|p| p == method || (method == "delete" && p == "del"))
    };
    let method = method.to_ascii_lowercase();
    let holds = |all: &HashSet<String>| all.iter().any(|w| is(w, &method));
    let on_lines: HashSet<String> = lines.map_or_else(HashSet::new, |l| {
        l.words().iter().map(|w| parts_of(w).join("_")).collect()
    });
    if holds(&on_lines) {
        return true;
    }
    // The lines name another one. (`options` and `get` are words of other things too.)
    if ["post", "put", "patch", "delete"]
        .iter()
        .any(|m| on_lines.iter().any(|w| is(w, m)))
    {
        return false;
    }
    // GET is what a request and most routes are when the code names none.
    method == "get" || holds(&code.spelled(path)) || holds(&code.reached(path, side).spelled)
}

/// The parts of a name in lower case: `dueDate`, `due_date` and `DueDate` are all `due`, `date`.
pub fn parts_of(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut part = String::new();
    for (at, c) in chars.iter().enumerate() {
        let before = at.checked_sub(1).map(|b| chars[b]);
        let begins = c.is_uppercase()
            && before.is_some_and(|b| {
                !b.is_uppercase() || chars.get(at + 1).is_some_and(|n| n.is_lowercase())
            });
        if (*c == '_' || begins) && !part.is_empty() {
            parts.push(std::mem::take(&mut part));
        }
        if *c != '_' {
            part.extend(c.to_lowercase());
        }
    }
    if !part.is_empty() {
        parts.push(part);
    }
    parts
}

/// The name a line defines for other files.
fn defines(line: &str) -> Option<&str> {
    const TYPES: &[&str] = &[
        "class",
        "interface",
        "struct",
        "enum",
        "record",
        "table",
        "type",
        "trait",
        "model",
        "object",
    ];
    const VALUES: &[&str] = &[
        "const", "let", "var", "val", "def", "fn", "func", "function", "fun", "static",
    ];
    const OPENS: &[&str] = &["export", "pub", "public"];
    let outermost = !line.starts_with([' ', '\t']);
    // `orders = Table(...)` of Python.
    if let Some((name, _)) = line.split_once(" = ").filter(|_| outermost) {
        if words_of(name).eq([name]) {
            return Some(name);
        }
    }
    let mut words = words_of(line).take(8);
    let mut open = false;
    let mut first = true;
    while let Some(word) = words.next() {
        let lower = word.to_ascii_lowercase();
        open |= first && OPENS.contains(&lower.as_str());
        first = false;
        // `const { invoice } = answer` takes a name and defines none.
        let end = word.as_ptr() as usize - line.as_ptr() as usize + word.len();
        let takes = line[end..].trim_start().starts_with(['{', '[']);
        let names_next = !takes
            && (TYPES.contains(&lower.as_str()) || (VALUES.contains(&word) && (outermost || open)));
        if names_next {
            // `create table if not exists public.orders`, `export default async function`.
            let skipped = ["if", "not", "exists", "public", "async", "function", "mut"];
            return words.find(|w| !skipped.contains(&w.to_ascii_lowercase().as_str()));
        }
    }
    None
}

impl<'a> Code<'a> {
    fn defined(&self) -> Arc<Definitions<'a>> {
        let made = self.reach.defined.borrow().clone();
        made.unwrap_or_else(|| {
            let mut all: HashMap<&'a str, BTreeSet<&'a str>> = HashMap::new();
            for file in self.files.values() {
                for name in file.text.lines().filter_map(defines) {
                    all.entry(name).or_default().insert(file.path);
                }
            }
            all.retain(|name, files| name.len() >= 3 && files.len() <= MAX_DEFINED_IN);
            let all = Arc::new(all);
            *self.reach.defined.borrow_mut() = Some(all.clone());
            all
        })
    }

    /// Every name in the file, as word parts.
    fn spelled(&self, path: &str) -> Arc<HashSet<String>> {
        self.files
            .get(path)
            .map(|file| file.spelled())
            .unwrap_or_default()
    }

    /// What stands in the files that `path` leads to.
    fn reached(&self, path: &str, side: Side) -> Arc<Reached<'a>> {
        let Some((&path, _)) = self.files.get_key_value(path) else {
            return Arc::default();
        };
        if let Some(done) = self.reach.of_file.borrow().get(&(path, side)) {
            return done.clone();
        }
        let defined = self.defined();
        let sides = self.reach.sides(&self.files);
        let may_prove = |to: &str| side == Side::App || !sides.is_the_apps(to, path);
        let mut seen: BTreeSet<&'a str> = BTreeSet::from([path]);
        let mut last = seen.clone();
        for _ in 0..STEPS {
            let mut next = BTreeSet::new();
            for file in last.iter().filter_map(|p| self.files.get(p)) {
                let into = file.words().iter().filter_map(|w| defined.get(w)).flatten();
                let named = file.imports().iter().filter_map(|named| {
                    let mut paths = imports::paths(file.path, named).into_iter();
                    paths.find_map(|p| self.files.get_key_value(p.as_str()))
                });
                let into = into.copied().chain(named.map(|(path, _)| *path));
                next.extend(into.filter(|p| !seen.contains(p) && may_prove(p)));
            }
            next = next.into_iter().take(MAX_FILES - seen.len()).collect();
            seen.extend(&next);
            last = next;
        }
        let mut out = Reached::default();
        for file in seen.iter().filter_map(|p| self.files.get(p)) {
            out.words.extend(file.words());
            out.spelled.extend(file.spelled().iter().cloned());
        }
        let out = Arc::new(out);
        let mut done = self.reach.of_file.borrow_mut();
        done.insert((path, side), out.clone());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_its_word_parts_whatever_the_spelling() {
        for (word, parts) in [
            ("dueDate", "due date"),
            ("due_date", "due date"),
            ("DueDate", "due date"),
            ("DUE_DATE", "due date"),
            ("userID", "user id"),
            ("HTMLBody", "html body"),
            ("id", "id"),
            ("_id", "id"),
            ("line2", "line2"),
        ] {
            assert_eq!(parts_of(word).join(" "), parts, "{word}");
        }
    }

    #[test]
    fn a_line_says_what_it_defines_for_other_files() {
        for (line, name) in [
            ("export interface Invoice {", Some("Invoice")),
            ("    public class InvoiceDto", Some("InvoiceDto")),
            (
                "create table if not exists public.invoices (",
                Some("invoices"),
            ),
            ("CREATE TABLE invoices (", Some("invoices")),
            (
                "export const invoices = pgTable('invoices', {",
                Some("invoices"),
            ),
            ("export default async function load(id) {", Some("load")),
            ("def load_invoice(id):", Some("load_invoice")),
            ("pub struct Invoice {", Some("Invoice")),
            ("invoices = Table(", Some("invoices")),
            ("  const due = invoice.due;", None),
            ("const { invoice } = await get(url);", None),
            ("  due = invoice.due", None),
            ("return invoice", None),
        ] {
            assert_eq!(defines(line), name, "{line}");
        }
    }
}
