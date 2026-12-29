//! What more than one of the comparisons of two ends (#1808) needs, once: messages, settings,
//! schedules, AI tools and stored data. How their notes are grouped stands in
//! [`crate::ends_notes`].

use std::cell::OnceCell;
use std::collections::HashMap;

use crate::client_server::syntax::{At, Program};
use crate::client_server::Place;

/// A place as a person reads it: `src/jobs.ts:12`.
pub(crate) fn spot(place: &Place) -> String {
    format!("{}:{}", place.file, place.line)
}

/// Whether `word` stands in `text` by itself. Letters and digits belong to a word, and so do the
/// signs in `also`: what counts as a word differs between a script (`-`) and code (`$`).
pub(crate) fn holds_word(text: &str, word: &str, also: &[char]) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || also.contains(&c);
    !word.is_empty()
        && text.match_indices(word).any(|(at, _)| {
            !text[..at].ends_with(is_part) && !text[at + word.len()..].starts_with(is_part)
        })
}

/// The expression a call calls. `None` for a `new`.
pub(crate) fn called(program: &Program<'_>, call: At) -> Option<At> {
    let module = program.module(call.file)?;
    let node = module.tree.child(call.node, "function")?;
    Some(At { node, ..call })
}

/// Every call in JavaScript and TypeScript by the function of the repository it runs. Built on
/// first use.
#[derive(Default)]
pub(crate) struct CallsByFunction(OnceCell<HashMap<At, Vec<At>>>);

impl CallsByFunction {
    /// The calls of `function`, in the order of the files.
    pub(crate) fn of(&self, program: &Program<'_>, function: At) -> &[At] {
        let calls = self.0.get_or_init(|| {
            let mut calls: HashMap<At, Vec<At>> = HashMap::new();
            for (file, module) in program.files() {
                for node in &module.calls {
                    let call = At { file, node: *node };
                    if let Some(function) = program.callee(call) {
                        calls.entry(function).or_default().push(call);
                    }
                }
            }
            calls
        });
        calls.get(&function).map_or(&[], Vec::as_slice)
    }
}

/// Counts the work of a comparison: nodes looked at and names put together. A test on time holds
/// the count and not the seconds, so it says the same on every machine.
#[cfg(test)]
pub(crate) mod steps {
    use std::cell::Cell;

    thread_local! {
        static STEPS: Cell<u64> = const { Cell::new(0) };
    }

    pub(crate) fn add(count: usize) {
        STEPS.with(|steps| steps.set(steps.get() + count as u64));
    }

    /// How many steps `run` takes on this thread.
    pub(crate) fn of<T>(run: impl FnOnce() -> T) -> u64 {
        let before = STEPS.with(Cell::get);
        run();
        STEPS.with(Cell::get) - before
    }

    /// Whether twice the input takes about twice the work and no more.
    #[track_caller]
    pub(crate) fn at_most_evenly(size: usize, run: impl Fn(usize)) {
        let (one, two) = (of(|| run(size)), of(|| run(2 * size)));
        assert!(two < 3 * one, "{size}: {one} steps, {}: {two}", 2 * size);
    }

    /// Whether twice the input takes no more than about four times the work: the work grows with
    /// the square of the input at most. `run` gets the size.
    #[track_caller]
    pub(crate) fn at_most_squared(size: usize, run: impl Fn(usize)) {
        let (one, two) = (of(|| run(size)), of(|| run(2 * size)));
        assert!(two < 5 * one, "{size}: {one} steps, {}: {two}", 2 * size);
    }
}

/// The made-up apps of one text: `=== TITLE` before each app, `--- path` before each of its files.
#[cfg(test)]
pub(crate) fn made_up_apps(text: &str) -> Vec<(&str, Vec<(&str, &str)>)> {
    // A file may be empty: then nothing stands below its path.
    let part = |text| str::split_once(text, '\n').unwrap_or((text, ""));
    let app = |app| {
        let (title, body) = part(app);
        let body = body.strip_prefix("--- ").expect("a first file");
        (title, body.split("\n--- ").map(part).collect())
    };
    let text = &text[text.find("=== ").expect("a first app")..];
    let first = text.strip_prefix("=== ").unwrap_or(text);
    first.split("\n=== ").map(app).collect()
}

/// Read every made-up app of `text` ([`made_up_apps`]) and compare the result with its last file,
/// `--- expected`. All that differ are shown at once.
#[cfg(test)]
pub(crate) fn assert_apps(text: &str, read: impl Fn(&[(&str, &str)]) -> String) {
    let mut wrong = String::new();
    for (title, mut files) in made_up_apps(text) {
        let expected = files.pop().filter(|(path, _)| *path == "expected");
        let (_, expected) = expected.unwrap_or_else(|| panic!("no `--- expected` in {title:?}"));
        let read = read(&files);
        if read.trim() != expected.trim() {
            wrong += &format!("=== {title}\n--- expected\n{expected}\n--- read\n{read}\n\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

/// The word for one of the names of a type. A name that is not in the list stands for itself, so that
/// a type may get more of them without a change here.
#[cfg(test)]
pub(crate) fn word_for(what: impl std::fmt::Debug, words: &[(&str, &str)]) -> String {
    let name = format!("{what:?}");
    let word = words.iter().find(|(known, _)| *known == name);
    word.map_or(name.clone(), |(_, word)| (*word).to_string())
}

/// Read the code of every row `expected | code` of `text` and compare the result with what stands
/// before it. The text before the first empty line says what the rows are, as `#` does.
#[cfg(test)]
pub(crate) fn assert_rows(text: &str, read: impl Fn(&str) -> String) {
    let (_, rows) = text.split_once("\n\n").expect("rows below an empty line");
    let mut wrong = String::new();
    for row in rows
        .lines()
        .filter(|r| !r.is_empty() && !r.starts_with("# "))
    {
        let (expected, code) = row.split_once(" | ").expect("`expected | code`");
        let read = read(code);
        if read != expected {
            wrong += &format!("{code}\n    expected {expected}\n    read     {read}\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[cfg(test)]
mod tests {
    use super::{assert_apps, assert_rows, holds_word, made_up_apps};

    #[test]
    fn the_text_of_made_up_apps_is_read() {
        let text = "What they are for.\n\n=== GOOD 01 one\n--- a.ts\nx --- y\nz\n--- b.ts\n--- c.ts\n\n=== BAD 02\n--- d.ts\nw\n";
        let apps = made_up_apps(text);
        let first = vec![("a.ts", "x --- y\nz"), ("b.ts", ""), ("c.ts", "")];
        let second = vec![("d.ts", "w\n")];
        assert_eq!(apps, [("GOOD 01 one", first), ("BAD 02", second)]);
    }

    const APPS: &str = "=== one\n--- a.ts\nx\n--- expected\na.ts x\n";

    #[test]
    fn rows_and_apps_that_are_read_as_expected() {
        let lines = |files: &[(&str, &str)]| {
            let line = |(path, code): &(&str, &str)| format!("{path} {code}\n");
            files.iter().map(line).collect()
        };
        assert_apps(APPS, lines);
        assert_rows("What.\n\n# Loud.\nA | a\n\nB|C | b|c\n", str::to_uppercase);
    }

    #[test]
    #[should_panic(expected = "read     a")]
    fn a_row_that_is_read_another_way_fails() {
        assert_rows("What.\n\nA | a\n", str::to_string);
    }

    #[test]
    #[should_panic(expected = "--- read\ny")]
    fn an_app_that_is_read_another_way_fails() {
        assert_apps(APPS, |_| "y".to_string());
    }

    #[test]
    fn a_word_stands_by_itself() {
        for (text, word, also, holds) in [
            ("run build now", "build", &['-', '_'][..], true),
            ("run pre-build", "build", &['-', '_'], false),
            ("run pre-build", "build", &['_', '$'], true),
            ("$name = name1", "name", &['_', '$'], false),
            ("a name", "", &[], false),
            ("ébuild build", "build", &[], true),
        ] {
            assert_eq!(holds_word(text, word, also), holds, "{word:?} in {text:?}");
        }
    }
}
