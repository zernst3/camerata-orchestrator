//! Where an earlier difference stands now, when its own file changed or is gone (#1839).
//!
//! What the rescan listed goes first: a call with the method and the address of the row is the one,
//! wherever it stands. Then come the quoted line and the words of the row, which can only guess. A row
//! goes when neither says where it is, every file that changed gave a whole list, and no call there can
//! be the one. In any other case the question stays.

use camerata_api_types::app_server::{AppServer, Call, Entry, RepoLists, Saved};

use super::{calls_of, Earlier};
use crate::ai_audit::title_and_explanation;
use crate::app_server::not_listed::holds_no_code;
use crate::app_server::rows::about;
use crate::app_server::{address, entries, every_part_is_listed, fit};
use crate::onboard::files::has_code_ext;
use crate::onboard::{redact, Finding};

/// The `rows` whose own file changed or is gone, each where it stands now. `lists` is `None` when the
/// inspection had no app and server to compare.
pub(super) fn places(
    earlier: &Earlier,
    rows: Vec<Finding>,
    lists: Option<&AppServer>,
) -> Vec<Finding> {
    let list = lists.and_then(|l| l.repos.get(&earlier.repo.repo).and_then(Saved::read));
    let now = Now {
        earlier,
        has_lists: lists.is_some(),
        list,
        is_whole: list.is_some_and(every_part_is_listed),
    };
    rows.iter().filter_map(|f| now.place(f)).collect()
}

/// The files as they are now, and what the rescan listed in the changed ones.
struct Now<'a> {
    earlier: &'a Earlier,
    has_lists: bool,
    list: Option<&'a RepoLists>,
    /// Every changed file is in the list with all its calls.
    is_whole: bool,
}

impl<'a> Now<'a> {
    fn place(&self, f: &Finding) -> Option<Finding> {
        if self.earlier.not_read.contains(&f.path) {
            return Some(f.clone());
        }
        match stands_where_it_is_read(f) {
            true => self.reading(f),
            false => self.call(f).or_else(|| self.another_of_its_calls(f)),
        }
    }

    /// The row at the line that reads one of its names. The lists don't hold these lines, so any file of
    /// the app with the name can be where the line went.
    fn reading(&self, f: &Finding) -> Option<Finding> {
        let quoted = |line: &str| is_quoted(f, line);
        let read = names_read(f);
        let reads_it = |line: &str| {
            !takes_a_file_in(line) && read.iter().any(|name| entries::spells_name(line, name))
        };
        // `order.due` reads it, and `due: string` or `const due` can be anything.
        let is_of_it = |line: &str| {
            let last = |name: &str| format!(".{}", name.rsplit('.').next().unwrap_or(name));
            !takes_a_file_in(line) && read.iter().any(|name| holds_whole(line, &last(name)))
        };
        let any = |_: &str, _: usize| true;
        let found = |is_it: &dyn Fn(&str) -> bool| {
            self.nearest(f, is_it, &any)
                .or_else(|| self.elsewhere(f, is_it, &any))
        };
        found(&quoted)
            .or_else(|| found(&is_of_it))
            .or_else(|| found(&reads_it))
    }

    /// The row at its call.
    fn call(&self, f: &Finding) -> Option<Finding> {
        let is_there = self.text_of(&f.path).is_some();
        let called = Called::of(f);
        let calls = || self.list.into_iter().flat_map(calls_of);
        let same: Vec<&Call> = match &called {
            Some(called) => calls().filter(|c| called.is(c)).collect(),
            None => Vec::new(),
        };
        let (own, others): (Vec<&Call>, Vec<&Call>) =
            same.into_iter().partition(|c| c.place.path == f.path);
        if let Some(found) = self.at_a_call(f, &own) {
            return Some(found);
        }

        let end = end_of_its_address(f);
        let names_it = |line: &str| {
            !takes_a_file_in(line) && end.as_deref().is_some_and(|end| holds_whole(line, end))
        };
        let quoted = |line: &str| is_quoted(f, line);
        let any = |_: &str, _: usize| true;
        let free = |path: &str, line: usize| !self.is_another_entry(path, line, called.as_ref());
        let shows_the_address = names_it(f.snippet.trim());
        let quoted_here = || {
            self.nearest(f, &quoted, &free)
                .or_else(|| self.nearest(f, &quoted, &any))
        };
        if others.is_empty() || shows_the_address {
            if let Some(found) = quoted_here() {
                return Some(found);
            }
        }
        if let Some(found) = self.at_a_call(f, &others).or_else(quoted_here) {
            return Some(found);
        }

        let can_be = |c: &&Call| called.as_ref().is_some_and(|called| called.can_be(c));
        // A line without the address, as `api.post(`, is in many files.
        let can_hold = |path: &str, line: usize| {
            shows_the_address
                || free(path, line)
                    && (!self.is_whole || calls().any(|c| c.place.path == path && can_be(&c)))
        };
        let guessed = self
            .elsewhere(f, &quoted, &can_hold)
            .or_else(|| self.nearest(f, &names_it, &free))
            .or_else(|| match self.is_whole {
                true => None,
                false => self.elsewhere(f, &names_it, &free),
            });
        if guessed.is_some() {
            return guessed;
        }
        let possible: Vec<&Call> = calls().filter(can_be).collect();
        match (is_there, self.is_whole) {
            (true, true) => (!possible.is_empty()).then(|| f.clone()),
            (true, false) => Some(f.clone()),
            (false, true) => self.at_a_call(f, &possible),
            (false, false) => self
                .at_a_call(f, &possible)
                .or_else(|| self.has_lists.then(|| f.clone())),
        }
    }

    /// A row about several calls stands at the first one. When that one is gone, it is about the others
    /// all the same.
    fn another_of_its_calls(&self, f: &Finding) -> Option<Finding> {
        let calls = &f.all_calls.as_ref()?.calls;
        let others = calls.iter().filter(|_| calls.len() > 1);
        let places = others.filter_map(|c| Some((path_in(&c.what)?, c.line)));
        let mut there = places.filter_map(|(path, line)| {
            let text = self.text_of(path).filter(|_| path != f.path)?;
            Some(at_line(f, path, text, line))
        });
        there
            .next()
            .or_else(|| (calls.len() > 1).then(|| f.clone()))
    }

    fn text_of(&self, path: &str) -> Option<&'a str> {
        let mut files = self.earlier.repo.files.iter();
        files.find(|(p, _)| p == path).map(|(_, text)| &text[..])
    }

    /// `f` at one of these calls: at one on a line like the quoted one before any other, and at the
    /// nearest of these.
    fn at_a_call(&self, f: &Finding, calls: &[&Call]) -> Option<Finding> {
        let there = calls.iter().filter_map(|call| {
            let (path, line) = (&call.place.path, call.place.line);
            let text = self.text_of(path)?;
            let code = line.checked_sub(1).and_then(|at| text.lines().nth(at))?;
            let order = (!is_quoted(f, code), path, line.abs_diff(f.line));
            Some((order, at_line(f, path, text, line)))
        });
        there.min_by(|(a, _), (b, _)| a.cmp(b)).map(|(_, f)| f)
    }

    /// `f` at the nearest line of its own file that is it and that `may_be` allows.
    fn nearest(
        &self,
        f: &Finding,
        is_it: &dyn Fn(&str) -> bool,
        may_be: &dyn Fn(&str, usize) -> bool,
    ) -> Option<Finding> {
        let text = self.text_of(&f.path)?;
        let line = nearest_line(f, text, &|n, line| is_it(line) && may_be(&f.path, n))?;
        Some(at_line(f, &f.path, text, line))
    }

    /// The same in another file of the app that changed or is new.
    fn elsewhere(
        &self,
        f: &Finding,
        is_it: &dyn Fn(&str) -> bool,
        may_be: &dyn Fn(&str, usize) -> bool,
    ) -> Option<Finding> {
        let files = self.earlier.repo.files.iter();
        let mut changed = files.filter(|(path, _)| {
            *path != f.path
                && self.earlier.changed.contains(path)
                && has_code_ext(path)
                && !holds_no_code(path)
                && !self.is_the_server(f, path)
        });
        changed.find_map(|(path, text)| {
            let line = nearest_line(f, text, &|n, line| is_it(line) && may_be(path, n))?;
            Some(at_line(f, path, text, line))
        })
    }

    /// Whether the file holds the server's side and no call of the app. It names the same addresses and
    /// names.
    fn is_the_server(&self, f: &Finding, path: &str) -> bool {
        let mut listed = self.list.into_iter().flat_map(|l| &l.entries);
        let mut calls = self.list.into_iter().flat_map(calls_of);
        let has_a_call = calls.any(|c| c.place.path == path);
        let is_compared = |to: &camerata_api_types::app_server::ComparedWith| {
            to.repo.eq_ignore_ascii_case(&f.repo) && to.path == path
        };
        !has_a_call
            && (f.compared_with.as_ref().is_some_and(is_compared)
                || listed.any(|e| matches!(e, Entry::Route(route) if route.place.path == path)))
    }

    /// Whether the list has another call or an address of the server at this line, and none that can be
    /// the call of the row or what became of it.
    fn is_another_entry(&self, path: &str, line: usize, called: Option<&Called<'_>>) -> bool {
        let entries = self.list.into_iter().flat_map(|l| &l.entries);
        let mut at_it = entries
            .filter(|e| match e {
                Entry::Call(c) => {
                    c.place.path == path && (c.place.line..=c.place.end_line).contains(&line)
                }
                Entry::Route(r) => r.place.path == path && r.place.line == line,
                _ => false,
            })
            .peekable();
        let is_near = |e: &Entry| match e {
            Entry::Call(c) => called.is_none_or(|called| called.can_have_become(c)),
            _ => false,
        };
        at_it.peek().is_some() && !at_it.any(is_near)
    }
}

/// The call that a row is about, as its text names it ([`crate::app_server::rows::as_problem`]).
struct Called<'a> {
    method: Option<&'a str>,
    address: &'a str,
}

impl<'a> Called<'a> {
    /// `None` when the text names none.
    fn of(f: &'a Finding) -> Option<Self> {
        let several = f.all_calls.as_ref().filter(|all| all.calls.len() > 1);
        let called = match several {
            // `POST /api/orders` in `src/api.ts`
            Some(all) => {
                let own = all.calls.iter();
                let own = own.filter(|c| path_in(&c.what) == Some(&f.path));
                let own = own.min_by_key(|c| c.line.abs_diff(f.line))?;
                own.what.split_once('`')?.1
            }
            None => title_and_explanation(f).1.split_once("The app calls `")?.1,
        };
        let called = called.split_once('`')?.0;
        Some(match called.split_once(' ') {
            Some((method, address)) => Called {
                method: Some(method),
                address,
            },
            None => Called {
                method: None,
                address: called,
            },
        })
    }

    /// Whether the list shows that `call` is this one.
    fn is(&self, call: &Call) -> bool {
        self.has_its_method(call, false) && call.address.get().is_some_and(|a| a == self.address)
    }

    /// Whether `call` can be this one: what the list could not read may be the same. One list can also
    /// write an address with what stands in front of it and the next one without.
    fn can_be(&self, call: &Call) -> bool {
        let ends_the_same =
            |a: &String| a.ends_with(self.address) || self.address.ends_with(a.as_str());
        self.has_its_method(call, true) && call.address.get().is_none_or(ends_the_same)
    }

    /// Whether `call` can be this one after somebody corrected its method or a word of its address.
    /// Nobody compared it with the server since.
    fn can_have_become(&self, call: &Call) -> bool {
        let parts = |address: &str| address.split('/').count();
        let last = |address: &str| address.rsplit('/').next().map(str::to_string);
        let corrected =
            |a: &String| parts(a) == parts(self.address) && last(a) == last(self.address);
        self.can_be(call)
            || call.address.get().is_some_and(|a| a == self.address)
            || self.has_its_method(call, false) && call.address.get().is_some_and(corrected)
    }

    fn has_its_method(&self, call: &Call, when_not_shown: bool) -> bool {
        match (self.method, call.method.get()) {
            (None, _) => true,
            (Some(_), None) => when_not_shown,
            (Some(own), Some(method)) => own == method,
        }
    }
}

/// `src/api.ts` of `POST /api/orders` in `src/api.ts`, line 3.
fn path_in(said: &str) -> Option<&str> {
    said.split_once("` in `")?.1.split_once('`').map(|(p, _)| p)
}

/// Whether the row stands where the app reads a name of the answer, and not at its call. The text says
/// where the call is then. The lines of one row can be in several files, and one of them can be the
/// call's own.
fn stands_where_it_is_read(f: &Finding) -> bool {
    let read = names_read(f);
    let is_read = |name: &&str| entries::spells_name(&f.snippet, name);
    let said = title_and_explanation(f).1;
    let call = said.split_once(" The call is in `");
    let call = call.and_then(|(_, at)| {
        let (path, line) = at.split_once("`, line ")?;
        let digits = line.split(|c: char| !c.is_ascii_digit()).next()?;
        Some((path, digits.parse::<usize>().ok()?))
    });
    call.is_some_and(|call| call != (f.path.as_str(), f.line)) && read.iter().any(is_read)
}

/// Whether `line` takes in another file, as `export * from "./remind";`. The name of a file is often the
/// last word of an address or the name that is read.
fn takes_a_file_in(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("import ")
        || [" from \"", " from '", "require(\"", "require('"]
            .iter()
            .any(|word| line.contains(word))
}

/// Whether `line` is the one that the row quotes.
fn is_quoted(f: &Finding, line: &str) -> bool {
    let (quoted, line) = (f.snippet.trim(), line.trim());
    // A redacted value has this sign in it.
    let is_redacted = quoted.contains('\u{2026}');
    !quoted.is_empty() && (line == quoted || is_redacted && redacted(line) == quoted)
}

fn nearest_line(f: &Finding, text: &str, is_it: &dyn Fn(usize, &str) -> bool) -> Option<usize> {
    let there = (1usize..).zip(text.lines());
    let there = there.filter(|(n, line)| is_it(*n, line));
    there.map(|(n, _)| n).min_by_key(|n| n.abs_diff(f.line))
}

/// `f` at this line of the file, with the code that stands there.
fn at_line(f: &Finding, path: &str, text: &str, line: usize) -> Finding {
    let code = line.checked_sub(1).and_then(|at| text.lines().nth(at));
    Finding {
        path: path.to_string(),
        line,
        snippet: redacted(code.unwrap_or_default().trim()),
        ..f.clone()
    }
}

/// The names that the text of a row says the app reads from the answer ([`super::rows::as_problem`]).
fn names_read(f: &Finding) -> Vec<&str> {
    let said = title_and_explanation(f).1.split_once("` and reads ");
    let names = said.and_then(|(_, behind)| behind.split_once(" from the answer."));
    let names = names.into_iter().flat_map(|(names, _)| names.split(", "));
    names.map(|name| name.trim_matches('`')).collect()
}

fn redacted(line: &str) -> String {
    let mut line = line.to_string();
    redact::redact_string(&mut line);
    line
}

/// `/remind` for the call of `POST /api/orders/{}/remind`.
fn end_of_its_address(f: &Finding) -> Option<String> {
    let called = about::addresses_in(title_and_explanation(f).1);
    let words = address::words(called.first()?).filter(|w| !fit::says_nothing(w));
    words.last().map(|word| format!("/{word}"))
}

/// Whether `end` stands in `line` and is not the beginning of a longer word.
fn holds_whole(line: &str, end: &str) -> bool {
    line.match_indices(end).any(|(at, _)| {
        let behind = line[at + end.len()..].chars().next();
        behind.is_none_or(|c| !c.is_alphanumeric() && c != '_')
    })
}
