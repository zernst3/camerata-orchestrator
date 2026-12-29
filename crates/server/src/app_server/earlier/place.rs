//! Where an earlier difference stands now, when its own file changed or is gone (#1839).
//!
//! What the rescan listed goes first: a call with the method and the address of the row is the one,
//! wherever it stands. Then come the quoted line and the words of the row, which can only guess. A row
//! goes when neither says where it is, every file that changed gave a whole list, and no call there can
//! be the one. In any other case the question stays.
//!
//! One problem with several places has a row for each, all in the same words. Each goes to a place of its
//! own as long as there is one.
//!
//! A row can stand at another call than its own. Then its place is a guess, and the row says so
//! ([`super::PLACE_CAPTURE`]).

use std::collections::{HashMap, HashSet};

use camerata_api_types::app_server::{AppServer, Call, Entry, RepoLists, Saved};

use super::reads::{holds_whole, reads};
use super::{calls_of, is_a_guess, mark_as_a_guess, note_its_line, said_first, Earlier};
use crate::ai_audit::title_and_explanation;
use crate::app_server::not_listed::holds_no_code;
use crate::app_server::rows::about;
use crate::app_server::{address, entries, every_part_is_listed, fit};
use crate::onboard::files::has_code_ext;
use crate::onboard::{redact, Finding};

/// Which of the calls that the lists show with the method and the address of a row is its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Own {
    /// The one at the place of the row: it still stands on the line that the row quotes.
    Here,
    /// One of them, and nobody can say which.
    AnyOfThem,
    /// It can be a call that the lists don't show, or not with its address.
    NotShown,
}

/// The `rows` whose own file changed or is gone, each where it stands now and with what the lists say of
/// its call. `lists` is `None` when the inspection had no app and server to compare.
pub(super) fn places(
    earlier: &Earlier,
    rows: Vec<Finding>,
    lists: Option<&AppServer>,
) -> Vec<(Finding, Own)> {
    let mut now = Now::of(earlier, lists);
    for f in &rows {
        let quoted = (f.path.clone(), f.snippet.trim().to_string());
        now.quoted_at.entry(quoted).or_default().insert(f.line);
    }
    // The rows whose place is known best choose first.
    let mut in_order: Vec<(usize, &Finding)> = rows.iter().enumerate().collect();
    in_order.sort_by_key(|(_, f)| (is_a_guess(f), now.doubt(f)));
    let mut found = Vec::new();
    for (at, f) in in_order {
        // The lists hold only the files that changed this time, and the call can be in another one.
        let stays = || is_a_guess(f).then(|| f.clone());
        if let Some(mut there) = now.place(f).or_else(stays) {
            now.taken.insert(Taken::by(&there, &there.path, there.line));
            let own = now.own_call(f, &there);
            if !now.is_known(f, &there, own) {
                mark_as_a_guess(&mut there);
            }
            note_its_line(f, &mut there);
            found.push((at, (there, own)));
        }
    }
    found.sort_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, f)| f).collect()
}

/// The row `f`, whose own file stayed as it was, and what the lists say of its call. When the call stands
/// in another file and went away from there, nobody knows where it is.
pub(super) fn stayed(
    earlier: &Earlier,
    mut f: Finding,
    lists: Option<&AppServer>,
) -> (Finding, Own) {
    let now = Now::of(earlier, lists);
    let own = now.own_call(&f, &f);
    if !now.knows_its_call(&f, own) {
        mark_as_a_guess(&mut f);
    }
    (f, own)
}

/// A line of a file.
pub(super) struct Spot<'t> {
    pub path: &'t str,
    pub text: &'t str,
    pub number: usize,
    pub line: &'t str,
}

/// A line that a row took, and the words of that row.
#[derive(PartialEq, Eq, Hash)]
struct Taken {
    words: String,
    path: String,
    line: usize,
}

impl Taken {
    fn by(f: &Finding, path: &str, line: usize) -> Self {
        Taken {
            words: said_first(f).to_string(),
            path: path.to_string(),
            line,
        }
    }
}

/// The files as they are now, and what the rescan listed in the changed ones.
struct Now<'a> {
    earlier: &'a Earlier,
    has_lists: bool,
    list: Option<&'a RepoLists>,
    /// Every changed file is in the list with all its calls.
    is_whole: bool,
    /// Where the rows stand that were placed so far.
    taken: HashSet<Taken>,
    /// The lines that earlier rows stood on, by their file and their code.
    quoted_at: HashMap<(String, String), HashSet<usize>>,
}

impl<'a> Now<'a> {
    fn of(earlier: &'a Earlier, lists: Option<&'a AppServer>) -> Self {
        let list = lists.and_then(|l| l.repos.get(&earlier.repo.repo).and_then(Saved::read));
        Now {
            earlier,
            has_lists: lists.is_some(),
            list,
            is_whole: list.is_some_and(every_part_is_listed),
            taken: HashSet::new(),
            quoted_at: HashMap::new(),
        }
    }

    /// Whether the call of `f` is at `there` for sure, or the line that reads its name. In any other case
    /// the place is a guess, and stays one: the next rescan would take the line there for its own.
    fn is_known(&self, f: &Finding, there: &Finding, own: Own) -> bool {
        let reads_a_name = call_of(f).is_some();
        let is_in_its_file = there.path == f.path;
        let is_its_line =
            || is_in_its_file && self.is_its_line(f, there, |line| reads_a_name || shows(f, line));
        let nobody_looked = self.earlier.not_read.contains(&f.path);
        !is_a_guess(f)
            && self.knows_its_call(f, own)
            && (nobody_looked
                || is_its_line()
                || match own {
                    Own::Here => true,
                    // The lists say where the call is, and not where the name is read.
                    Own::AnyOfThem => {
                        self.only_call(f).is_some() && (is_in_its_file || !reads_a_name)
                    }
                    Own::NotShown => false,
                })
    }

    /// The one call that the lists show with the method and the address of `f`, if there is only one.
    fn only_call(&self, f: &Finding) -> Option<&'a Call> {
        let called = Called::of(f)?;
        let calls = self.list.into_iter().flat_map(calls_of);
        let mut same = calls.filter(|c| called.is(c));
        same.next().filter(|_| same.next().is_none())
    }

    /// Whether the call of a row that stands where a name is read is still in the file that the row says:
    /// that one stayed as it was or was not read, or it has the only call with the address. True of a row
    /// that stands at its call.
    fn knows_its_call(&self, f: &Finding, own: Own) -> bool {
        let Some(path) = call_of(f) else {
            return true;
        };
        let stayed = self.text_of(path).is_some() && !self.earlier.changed.contains(path);
        stayed
            || self.earlier.not_read.contains(path)
            || own == Own::AnyOfThem && self.only_call(f).is_some_and(|c| c.place.path == path)
    }

    /// Whether the line at `there`, in the file of `f`, is the one that `f` quotes. When several rows of the
    /// file quoted such a line and fewer of them are left, it can be the line of another one.
    fn is_its_line(&self, f: &Finding, there: &Finding, is_it: impl Fn(&str) -> bool) -> bool {
        let quoted = (f.path.clone(), f.snippet.trim().to_string());
        let before = self.quoted_at.get(&quoted).map_or(1, HashSet::len);
        let text = self.text_of(&f.path).unwrap_or_default();
        let left = text.lines().filter(|line| is_quoted(f, line)).count();
        let is_one = |line: &str| is_quoted(f, line) && is_it(line);
        left >= before && self.line_of(there).is_some_and(is_one)
    }

    /// The code at the place of `f`.
    fn line_of(&self, f: &Finding) -> Option<&'a str> {
        self.text_of(&f.path)?.lines().nth(f.line.checked_sub(1)?)
    }

    /// What the lists say of the call of `f`, which stands at `there` now. Another call can have the same
    /// address, and the comparison of that one says nothing of this one. Of a row whose place is a guess
    /// they say nothing.
    fn own_call(&self, f: &Finding, there: &Finding) -> Own {
        let Some(called) = Called::of(f).filter(|_| !is_a_guess(f)) else {
            return Own::NotShown;
        };
        // The row stands where a name is read, and nobody read the file of its call this time: the calls in
        // the lists are other ones.
        if call_of(f).is_some_and(|path| !self.earlier.changed.contains(path)) {
            return Own::NotShown;
        }
        let calls = || self.list.into_iter().flat_map(calls_of);
        let is_listed_there = calls()
            .any(|c| (&c.place.path, c.place.line) == (&there.path, there.line) && called.is(c));
        let is_its_line = || self.is_its_line(f, there, |line| shows(f, line));
        if there.path == f.path && is_listed_there && is_its_line() {
            return Own::Here;
        }
        // A list that isn't whole can lack the call, also when another one with the address is still in
        // the file.
        let can_be_hidden = calls().any(|c| called.can_be(c) && !called.is(c));
        match self.is_whole && !can_be_hidden {
            true => Own::AnyOfThem,
            false => Own::NotShown,
        }
    }

    /// How little says where the row stands now: nothing when a call of its file is on the line it quotes,
    /// then when its file has the call or the line.
    fn doubt(&self, f: &Finding) -> u8 {
        let text = self.text_of(&f.path).unwrap_or_default();
        let called = Called::of(f);
        let is_own = |c: &&Call| {
            c.place.path == f.path && called.as_ref().is_some_and(|called| called.is(c))
        };
        let own: Vec<&Call> = self
            .list
            .into_iter()
            .flat_map(calls_of)
            .filter(is_own)
            .collect();
        let is_on_it = |c: &&Call| {
            let code = c.place.line.checked_sub(1);
            code.and_then(|at| text.lines().nth(at))
                .is_some_and(|code| is_quoted(f, code))
        };
        match (own.iter().any(is_on_it), own.is_empty()) {
            (true, _) => 0,
            (false, false) => 1,
            (false, true) if text.lines().any(|line| is_quoted(f, line)) => 2,
            (false, true) => 3,
        }
    }

    /// Whether a row with the same words has this line.
    fn is_taken(&self, f: &Finding, path: &str, line: usize) -> bool {
        self.taken.contains(&Taken::by(f, path, line))
    }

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
        let read = names_read(f);
        let quoted = |at: &Spot<'_>| is_quoted(f, at.line);
        let reads_it =
            |at: &Spot<'_>| !takes_a_file_in(at.line) && read.iter().any(|name| reads(at, name));
        // `due: string` or `const due` can be anything.
        let names_it = |at: &Spot<'_>| {
            !takes_a_file_in(at.line) && read.iter().any(|name| entries::spells_name(at.line, name))
        };
        let found = |is_it: &dyn Fn(&Spot<'_>) -> bool| {
            self.nearest(f, is_it).or_else(|| self.elsewhere(f, is_it))
        };
        found(&quoted)
            .or_else(|| found(&reads_it))
            .or_else(|| self.with_another_row(f, &|at| quoted(at) || reads_it(at)))
            .or_else(|| found(&names_it))
            .or_else(|| self.with_another_row(f, &names_it))
    }

    /// The row at its call.
    fn call(&self, f: &Finding) -> Option<Finding> {
        let is_there = self.text_of(&f.path).is_some();
        let called = Called::of(f);
        let calls = || self.list.into_iter().flat_map(calls_of);
        let is_same = |c: &&Call| called.as_ref().is_some_and(|called| called.is(c));
        let can_be = |c: &&Call| called.as_ref().is_some_and(|called| called.can_be(c));
        let same: Vec<&Call> = calls().filter(is_same).collect();
        let is_free = |c: &&Call| !self.is_taken(f, &c.place.path, c.place.line);
        let (own, others): (Vec<&Call>, Vec<&Call>) = same
            .iter()
            .copied()
            .filter(is_free)
            .partition(|c| c.place.path == f.path);
        if let Some(found) = self.at_a_call(f, &own) {
            return Some(found);
        }

        let end = end_of_its_address(f);
        let names_it = |line: &str| {
            !takes_a_file_in(line) && end.as_deref().is_some_and(|end| holds_whole(line, end))
        };
        let quoted = |at: &Spot<'_>| is_quoted(f, at.line);
        let is_no_other =
            |at: &Spot<'_>| !self.is_another_entry(at.path, at.number, called.as_ref());
        let shows_the_address = names_it(f.snippet.trim());
        let quoted_here = || {
            self.nearest(f, &|at| quoted(at) && is_no_other(at))
                .or_else(|| self.nearest(f, &quoted))
        };
        if same.is_empty() || shows_the_address {
            if let Some(found) = quoted_here() {
                return Some(found);
            }
        }
        if let Some(found) = self.at_a_call(f, &others) {
            return Some(found);
        }
        // Each call with the address has a row of the same words. This one's is gone when the lists show
        // every call that it can be.
        let is_shown = self.is_whole && !calls().any(|c| can_be(&c) && !is_same(&c));
        if is_shown && !same.is_empty() {
            return self.at_a_call(f, &same);
        }
        if let Some(found) = quoted_here() {
            return Some(found);
        }

        // A line without the address, as `api.post(`, is in many files.
        let can_hold = |at: &Spot<'_>| {
            shows_the_address
                || is_no_other(at)
                    && (!self.is_whole || calls().any(|c| c.place.path == at.path && can_be(&c)))
        };
        let names_no_other = |at: &Spot<'_>| names_it(at.line) && is_no_other(at);
        let guessed = self
            .elsewhere(f, &|at| quoted(at) && can_hold(at))
            .or_else(|| self.nearest(f, &names_no_other))
            .or_else(|| match self.is_whole {
                true => None,
                false => self.elsewhere(f, &names_no_other),
            });
        if guessed.is_some() {
            return guessed;
        }
        let possible: Vec<&Call> = calls().filter(can_be).filter(is_free).collect();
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

    /// `f` at the nearest line of its own file that is it and that no row with the same words has.
    fn nearest(&self, f: &Finding, is_it: &dyn Fn(&Spot<'_>) -> bool) -> Option<Finding> {
        let text = self.text_of(&f.path)?;
        let is_free = |at: &Spot<'_>| !self.is_taken(f, at.path, at.number);
        let line = nearest_line(f, &f.path, text, &|at| is_it(at) && is_free(at))?;
        Some(at_line(f, &f.path, text, line))
    }

    /// The same in another file of the app that changed or is new.
    fn elsewhere(&self, f: &Finding, is_it: &dyn Fn(&Spot<'_>) -> bool) -> Option<Finding> {
        let files = self.earlier.repo.files.iter();
        let mut changed = files.filter(|(path, _)| {
            *path != f.path
                && self.earlier.changed.contains(path)
                && has_code_ext(path)
                && !holds_no_code(path)
                && !self.is_the_server(f, path)
        });
        let is_free = |at: &Spot<'_>| !self.is_taken(f, at.path, at.number);
        changed.find_map(|(path, text)| {
            let line = nearest_line(f, path, text, &|at| is_it(at) && is_free(at))?;
            Some(at_line(f, path, text, line))
        })
    }

    /// `f` at a line of its own file that is it and that a row with the same words has.
    fn with_another_row(&self, f: &Finding, is_it: &dyn Fn(&Spot<'_>) -> bool) -> Option<Finding> {
        let text = self.text_of(&f.path)?;
        let line = nearest_line(f, &f.path, text, is_it)?;
        Some(at_line(f, &f.path, text, line))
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

/// The file of the call, when the text of the row says that the row stands where a name is read and the call
/// somewhere else ([`crate::app_server::rows::as_problem`]).
fn call_of(f: &Finding) -> Option<&str> {
    let (_, at) = title_and_explanation(f).1.split_once(" The call is in `")?;
    at.split_once("`, line ").map(|(path, _)| path)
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

fn nearest_line(
    f: &Finding,
    path: &str,
    text: &str,
    is_it: &dyn Fn(&Spot<'_>) -> bool,
) -> Option<usize> {
    let there = (1usize..).zip(text.lines());
    let there = there.map(|(number, line)| Spot {
        path,
        text,
        number,
        line,
    });
    let there = there.filter(|at| is_it(at));
    there.map(|at| at.number).min_by_key(|n| n.abs_diff(f.line))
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

/// Whether `line` shows the address of the call of `f`, by its last word.
fn shows(f: &Finding, line: &str) -> bool {
    end_of_its_address(f).is_some_and(|end| holds_whole(line, &end))
}

/// `/remind` for the call of `POST /api/orders/{}/remind`.
fn end_of_its_address(f: &Finding) -> Option<String> {
    let called = about::addresses_in(title_and_explanation(f).1);
    let words = address::words(called.first()?).filter(|w| !fit::says_nothing(w));
    words.last().map(|word| format!("/{word}"))
}
