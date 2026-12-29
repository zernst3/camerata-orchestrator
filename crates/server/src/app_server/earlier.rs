//! What a rescan does with the differences that an earlier inspection found (#1839).
//!
//! A rescan reads only the files that changed, so its lists have a gap and the comparison may not say
//! that an address is missing. Such a row is about two places, and either can change without the
//! other: the server gets the address, and the file of the call stays as it was. So an earlier row is
//! no claim any more and doesn't go away either. It becomes a question that says where it comes from
//! ([`add`]). It goes when no file holds the call any more ([`place`]) and when the rescan compared the
//! call itself ([`Compared`]): then it fits, or the difference has a row of its own. Another call with the
//! same address settles nothing ([`Own`]), and nothing settles a question that may stand at another call
//! ([`PLACE_CAPTURE`]). And it goes with a full inspection.
//!
//! Only the rows that the comparison made are meant. A problem that a review agent wrote under the rule
//! is carried on like any other one.

use std::collections::HashSet;

use camerata_api_types::app_server::{AppServer, Call, Entry, Place, RepoLists, Saved, What};

use crate::ai_audit::agent_finder::reply::{
    FINDER_FIX_CAPTURE, FINDER_PIECE_CAPTURE, FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use crate::ai_audit::agent_finder::run::compare::PIECE;
use crate::ai_audit::{title_and_explanation, HEADLINE_SEP};
use crate::onboard::Finding;
use crate::two_ends::in_scan::{InScan, Inspected};
use crate::two_ends::rows::{MAY_BE_THE_SAME, SEE_ALSO};

use super::pair;
use super::rows::asking_title;
use super::stage::RULE;
use place::Own;

/// What the explanation of such a row begins with.
const FOUND_THEN: &str = "An earlier inspection compared the app with its server and found this:";
/// And how it ends.
const NOT_AGAIN: &str =
    "This inspection read only the files that changed and did not compare these \
                         two places again. Check whether it is still so, or run a full inspection.";
pub(crate) const UNSURE_WHY: &str =
    "An earlier inspection found it, and this one read only the files that \
                          changed. It did not compare the app with its server here again.";

/// Whether the place of a question is known ([`KNOWN`]) or only a guess ([`GUESS`]). It is saved with the
/// row. A guess stays one in every further rescan, and only a full inspection settles it: the line where
/// it stands can be another call's. A bookkeeping key, so no client file holds it.
pub(crate) const PLACE_CAPTURE: &str = "earlier-place";
const KNOWN: &str = "known";
const GUESS: &str = "guess";

/// What the key of a question is made of when it stands on another line of code than before: that line
/// and what the question says ([`note_its_line`]). Another finding can have stood there, and what a person
/// decided of it hangs on the file, the rule and the line alone. A bookkeeping key too.
pub(crate) const LINE_CAPTURE: &str = "earlier-line";

/// Whether nobody knows where the call of `f` stands now. A question without the note was saved before
/// there was one, and then nobody can say.
fn is_a_guess(f: &Finding) -> bool {
    match f.captures.get(PLACE_CAPTURE) {
        Some(place) => place != KNOWN,
        None => {
            let why = f.captures.get(FINDER_UNSURE_WHY_CAPTURE);
            why.is_some_and(|why| why == UNSURE_WHY)
        }
    }
}

/// Whether the row `f` stands at a guess, also one that this inspection found itself: then it is about an
/// earlier finding too, and nobody knows which of its places that one had.
pub(crate) fn stands_at_a_guess(f: &Finding) -> bool {
    f.captures
        .get(PLACE_CAPTURE)
        .is_some_and(|place| place == GUESS)
}

/// Give the question `there` a key of its own when it doesn't stand on the line of `f` any more.
fn note_its_line(f: &Finding, there: &mut Finding) {
    if (&there.path, there.snippet.trim()) != (&f.path, f.snippet.trim()) {
        let line = format!("{}\n{}", there.snippet.trim(), said_first(f));
        there.captures.insert(LINE_CAPTURE.to_string(), line);
    }
}

fn mark_as_a_guess(f: &mut Finding) {
    f.captures
        .insert(PLACE_CAPTURE.to_string(), GUESS.to_string());
}

/// The earlier rows of one repository, with its files as they are now.
pub(crate) struct Earlier {
    pub repo: Inspected,
    /// The rows of the unchanged files.
    pub rows: Vec<Finding>,
    /// The rows whose own file changed or is gone. Each is looked for ([`place`]).
    pub to_look_for: Vec<Finding>,
    /// The files that changed or are new.
    pub changed: HashSet<String>,
    /// The files that are there and that this inspection did not read, as one that is too large now.
    pub not_read: HashSet<String>,
}

/// Whether the comparison of an app and its server made `f`.
pub(crate) fn is_of_the_comparison(f: &Finding) -> bool {
    let piece = f.captures.get(FINDER_PIECE_CAPTURE);
    // A rescan marks the part of the inspection a kept row came from: `compare^commit`.
    let part = piece.and_then(|p| p.split('^').next());
    f.rule_id.eq_ignore_ascii_case(RULE) && part == Some(PIECE)
}

/// `f` as a question. One that a rescan before this one asked stays as it is.
fn as_question(mut f: Finding) -> Finding {
    let place = if is_a_guess(&f) { GUESS } else { KNOWN };
    let (title, found) = title_and_explanation(&f);
    if !found.ends_with(NOT_AGAIN) {
        let title = asking_title(title);
        f.detail = format!("{title}{HEADLINE_SEP}{FOUND_THEN} {found} {NOT_AGAIN}");
        let fix = f.fix_specific.as_deref().unwrap_or_default();
        // The row about a spelling already says when its fix is due.
        if !fix.is_empty() && !fix.starts_with("When ") {
            let fix = format!("When it is still so: {fix}");
            f.captures
                .insert(FINDER_FIX_CAPTURE.to_string(), fix.clone());
            f.fix_specific = Some(fix);
        }
    }
    f.needs_review = true;
    f.confidence = Some("needs-review".to_string());
    for (key, said) in [
        (FINDER_SURE_CAPTURE, "unsure"),
        (FINDER_UNSURE_WHY_CAPTURE, UNSURE_WHY),
        (PLACE_CAPTURE, place),
    ] {
        f.captures.insert(key.to_string(), said.to_string());
    }
    f
}

/// Whether this inspection found the difference of the question `f` itself: a row at its place that says
/// the same. The place and the title are not enough. Two calls of one address can each read a name that
/// the server doesn't send, and the title is one for both. When the place of the question is a guess, the
/// row that was found stands for both, and the note goes to it.
fn is_found_again(f: &Finding, findings: &mut [Finding]) -> bool {
    let title = title_and_explanation(f).0;
    let found = findings.iter_mut().find(|now| {
        is_of_the_comparison(now)
            && (&now.repo, &now.path, now.line) == (&f.repo, &f.path, f.line)
            && asking_title(title_and_explanation(now).0) == title
            && say_the_same(now, f)
    });
    let is_found = found.is_some();
    if let Some(found) = found.filter(|_| is_a_guess(f)) {
        mark_as_a_guess(found);
    }
    is_found
}

/// What this rescan compared itself.
struct Compared<'a> {
    lists: &'a AppServer,
    /// The calls that the comparison left open, by repository. It says of each in one of its lists that
    /// it was not compared, or not all of it, or that nobody confirmed what differs.
    open: Vec<(String, Place)>,
    /// The server of each call. A call that goes outside the app has none here: the app's own server
    /// under its public name is outside when its file was not read again.
    held_against: Vec<pair::HeldAgainst>,
}

impl<'a> Compared<'a> {
    /// `None` when the lists were not compared.
    fn of(lists: &'a AppServer) -> Option<Self> {
        let done = lists.comparison.as_ref().and_then(Saved::read)?;
        let left = done.not_compared.iter().chain(&done.fields_not_compared);
        let mut open: Vec<_> = left.map(|n| (n.repo.clone(), n.place.clone())).collect();
        let look = done.second_look.as_ref();
        let differs = look
            .into_iter()
            .flat_map(|look| &look.not_confirmed)
            .map(|n| &n.difference)
            // Without a second look nothing is confirmed, and no difference has a row.
            .chain(done.differences.iter().filter(|_| look.is_none()));
        open.extend(differs.map(|d| (d.repo.clone(), d.place.clone())));
        Some(Compared {
            lists,
            open,
            held_against: pair::held_against(&lists.repos),
        })
    }

    /// Whether this rescan compared the call that `f` names with the server that it names: the list of
    /// its file has a call with the same method and address, none of these is open, and each was held
    /// against that server. Where a setting names the server, the calls show which one it is, and with
    /// fewer files read they can show another one. When nobody can say which of the calls with the address
    /// is the one of `f`, this holds for those in the other files too.
    fn has_settled(&self, f: &Finding, own: Own) -> bool {
        let (Some((method, address)), Some(server)) = (called_by(f), server_of(f)) else {
            return false;
        };
        let list = self.lists.repos.get(&f.repo).and_then(Saved::read);
        let calls = list.into_iter().flat_map(calls_of);
        let same: Vec<&Call> = calls.filter(|c| is_call(c, method, address)).collect();
        let is_beside_it = |call: &&&Call| call.place.path == f.path;
        let mut can_be_its_own = same.iter().filter(|call| match own {
            Own::Here => is_beside_it(call),
            Own::AnyOfThem | Own::NotShown => true,
        });
        let is_open = |place: &Place| {
            self.open
                .iter()
                .any(|(repo, p)| *repo == f.repo && p == place)
        };
        let is_the_server = |place: &Place| {
            let there = self.held_against.iter();
            there
                .filter(|held| held.repo == f.repo && held.place == *place)
                .all(|held| held.server.as_deref() == Some(server))
        };
        own != Own::NotShown
            && same.iter().any(|call| is_beside_it(&call))
            && can_be_its_own.all(|call| !is_open(&call.place) && is_the_server(&call.place))
    }
}

fn calls_of(lists: &RepoLists) -> impl Iterator<Item = &Call> {
    lists.entries.iter().filter_map(|e| match e {
        Entry::Call(call) => Some(call),
        _ => None,
    })
}

/// Whether the list shows that `call` has this method and address.
fn is_call(call: &Call, method: &str, address: &str) -> bool {
    call.method.get().is_some_and(|m| m == method)
        && call.address.get().is_some_and(|a| a == address)
}

/// The method and the address that the text of a row says the app calls ([`super::rows::as_problem`]).
/// `None` when it names no method.
fn called_by(f: &Finding) -> Option<(&str, &str)> {
    let (method, address) = called(f)?;
    Some((method?, address))
}

/// The same, also when the code doesn't show the method.
fn called(f: &Finding) -> Option<(Option<&str>, &str)> {
    let (_, called) = title_and_explanation(f).1.split_once("The app calls `")?;
    let called = called.split_once('`')?.0;
    Some(match called.split_once(' ') {
        Some((method, address)) => (Some(method), address),
        None => (None, called),
    })
}

/// The repository of the server that a row names: beside its own place or, when no address of the
/// server comes close, in its text ([`super::rows::as_problem`]).
fn server_of(f: &Finding) -> Option<&str> {
    if let Some(to) = &f.compared_with {
        return Some(&to.repo);
    }
    let (_, said) = title_and_explanation(f).1.split_once("The server in ")?;
    Some(said.split_once(" has no such address")?.0)
}

/// One problem with several places has a row for each, all in the same words. When one of the places
/// went and its row was found at another one, that place needs no second question. When the place of one
/// of them is a guess, the place of the one that is left is a guess too.
fn leave_one_of_each(rows: &mut Vec<Finding>) {
    let at = |f: &Finding| (f.path.clone(), f.line, f.detail.clone());
    let guesses: HashSet<_> = rows.iter().filter(|f| is_a_guess(f)).map(at).collect();
    let mut known = HashSet::new();
    rows.retain(|f| known.insert(at(f)));
    let guessed = rows.iter_mut().filter(|f| guesses.contains(&at(f)));
    guessed.for_each(mark_as_a_guess);
}

/// What the comparison said in the row `f`, also when it is a question now.
fn said_first(f: &Finding) -> &str {
    let said = title_and_explanation(f).1;
    let Some((_, found)) = said.split_once(FOUND_THEN) else {
        return said.trim();
    };
    found.split_once(NOT_AGAIN).map_or(found, |(f, _)| f).trim()
}

/// Whether two rows tell of one difference. The lines that they name move without it, and so do the other
/// rows that they point to.
fn say_the_same(a: &Finding, b: &Finding) -> bool {
    let what = |f: &Finding| {
        let mut said = said_first(f).to_string();
        while let Some((before, link)) = said.split_once(SEE_ALSO) {
            let behind = link.split_once(MAY_BE_THE_SAME).map_or("", |(_, b)| b);
            said = format!("{before}{behind}");
        }
        let mut parts = said.split("`, line ");
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |said, part| {
            let behind = part.trim_start_matches(|c: char| c.is_ascii_digit());
            format!("{said}`, line{behind}")
        })
    };
    what(a) == what(b)
}

/// Whether the row `f` is about the difference that the row `earlier` reported. A question holds the words
/// of that row, and the rescan finds it again in the same words, so the line where it stands says nothing
/// here.
pub(crate) fn asks_about(f: &Finding, earlier: &Finding) -> bool {
    f.repo.eq_ignore_ascii_case(&earlier.repo) && say_the_same(f, earlier)
}

/// Whether the row `f` can be what is left of the difference that the row `earlier` reported: the same call
/// and the same server, and at least one of the names. One commit can mend one name of two, or move the
/// address of the server to another file, and the rest is found in other words. A method that only one of
/// the rows knows says nothing.
pub(crate) fn can_be_left_of(f: &Finding, earlier: &Finding) -> bool {
    let is_same_call = match (called(f), called(earlier)) {
        (Some((method, address)), Some((then, before))) => {
            address == before && (method == then || method.is_none() || then.is_none())
        }
        _ => false,
    };
    let is_same_server = server_of(f).is_some_and(|server| server_of(earlier) == Some(server));
    let has_one_of = |names: &[&str], of: &[&str]| {
        names.is_empty() && of.is_empty() || names.iter().any(|name| of.contains(name))
    };
    f.repo.eq_ignore_ascii_case(&earlier.repo)
        && is_same_call
        && is_same_server
        && match (differs_in(f), differs_in(earlier)) {
            (Some((what, names)), Some((then, of))) => what == then && has_one_of(&names, &of),
            _ => false,
        }
}

/// Whether two rows say the same about the method of their call, also when neither knows it.
pub(crate) fn show_one_method(a: &Finding, b: &Finding) -> bool {
    let method = |f| called(f).map(|(method, _)| method);
    method(a) == method(b)
}

/// In what the two sides of a row differ, and the names that it is about ([`super::rows::as_problem`]). A
/// row about the address or the method has none.
fn differs_in(f: &Finding) -> Option<(What, Vec<&str>)> {
    let said = said_first(f);
    if said.contains(" has no such address") {
        return Some((What::MissingAddress, Vec::new()));
    }
    if said.contains(" answers only ") {
        return Some((What::WrongMethod, Vec::new()));
    }
    let between = |begin: &str, end: &str| Some(said.split_once(begin)?.1.split_once(end)?.0);
    let sent = || between("` without ", ". For this").or_else(|| between(" asks for ", ". "));
    let (what, names) = match between("` and reads ", " from the answer.") {
        Some(read) => (What::NotGiven, read),
        None => (What::NotSent, sent()?),
    };
    let names = names.split(", ").map(|name| name.trim_matches('`'));
    Some((what, names.collect()))
}

/// Add the `earlier` rows of all repositories to the report as questions, after the comparison of this
/// rescan, whose lists are `now`. One that it settled or found itself is not asked about. Says how many
/// were added.
pub(crate) fn add(earlier: Vec<Earlier>, now: Option<&AppServer>, scan: &mut InScan<'_>) -> usize {
    if earlier.is_empty() {
        return 0;
    }
    let compared = now.and_then(Compared::of);
    let is_settled = |(f, own): &(Finding, Own)| {
        compared
            .as_ref()
            .is_some_and(|now| now.has_settled(f, *own))
    };
    let mut added = 0;
    for mut earlier in earlier {
        let looked_for = std::mem::take(&mut earlier.to_look_for);
        let found = place::places(&earlier, looked_for, now);
        let stayed = std::mem::take(&mut earlier.rows).into_iter();
        let stayed = stayed.map(|f| place::stayed(&earlier, f, now));
        let rows = stayed.chain(found).filter(|row| !is_settled(row));
        let mut rows: Vec<Finding> = rows.map(|(f, _)| as_question(f)).collect();
        rows.retain(|f| !is_found_again(f, scan.findings));
        leave_one_of_each(&mut rows);
        added += rows.len();
        if !rows.is_empty() {
            scan.add_rows(&super::in_scan::STEP, &earlier.repo, rows);
        }
    }
    added
}

mod place;
mod reads;

#[cfg(test)]
mod tests;
