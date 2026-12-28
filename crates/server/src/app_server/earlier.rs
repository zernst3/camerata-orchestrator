//! What a rescan does with the differences that an earlier inspection found (#1839).
//!
//! A rescan reads only the files that changed, so its lists have a gap and the comparison may not say
//! that an address is missing. Such a row is about two places, and either can change without the
//! other: the server gets the address, and the file of the call stays as it was. So an earlier row is
//! no claim any more and doesn't go away either. It becomes a question that says where it comes from
//! ([`add`]). It goes when no file holds the call any more ([`where_it_stands`],
//! [`Compared::in_its_list`]), when the rescan compared the call itself ([`Compared`]): then it fits, or
//! the difference has a row of its own. And it goes with a full inspection.
//!
//! Only the rows that the comparison made are meant. A problem that a review agent wrote under the rule
//! is carried on like any other one.

use camerata_api_types::app_server::{AppServer, Call, Entry, Place, RepoLists, Saved};

use crate::ai_audit::agent_finder::reply::{
    FINDER_FIX_CAPTURE, FINDER_PIECE_CAPTURE, FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use crate::ai_audit::agent_finder::run::compare::PIECE;
use crate::ai_audit::{title_and_explanation, HEADLINE_SEP};
use crate::onboard::{redact, Finding};
use crate::two_ends::in_scan::{InScan, Inspected};

use super::rows::{about, asking_title};
use super::stage::RULE;
use super::{address, entries, every_part_is_listed, fit, pair};

/// What the explanation of such a row begins with.
const FOUND_THEN: &str = "An earlier inspection compared the app with its server and found this:";
/// And how it ends.
const NOT_AGAIN: &str =
    "This inspection read only the files that changed and did not compare these \
                         two places again. Check whether it is still so, or run a full inspection.";
pub(crate) const UNSURE_WHY: &str =
    "An earlier inspection found it, and this one read only the files that \
                          changed. It did not compare the app with its server here again.";

/// The earlier rows of one repository, with its files as they are now.
pub(crate) struct Earlier {
    pub repo: Inspected,
    pub rows: Vec<Finding>,
    /// The rows that their changed file shows nowhere ([`Stands::NotShown`]).
    pub not_shown: Vec<Finding>,
}

/// Whether the comparison of an app and its server made `f`.
pub(crate) fn is_of_the_comparison(f: &Finding) -> bool {
    let piece = f.captures.get(FINDER_PIECE_CAPTURE);
    // A rescan marks the part of the inspection a kept row came from: `compare^commit`.
    let part = piece.and_then(|p| p.split('^').next());
    f.rule_id.eq_ignore_ascii_case(RULE) && part == Some(PIECE)
}

/// Where an earlier row stands now.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stands {
    /// At this place.
    At(Finding),
    /// Its file is still there and shows it nowhere, which doesn't say that it is gone: the address can
    /// stand in another file. The lists of the rescan decide ([`Compared::in_its_list`]).
    NotShown(Finding),
    Gone,
}

/// Where `f` stands in `changed`, the files that changed or are new. `is_there` says that its own file
/// still is.
///
/// In its own file the line that the row quotes says so or, when that was written anew, a line with the
/// last word of the call's address. A row that stands where the app reads a name is looked for by that
/// name, and is gone when the file has it no more. When its own file is gone, it was perhaps renamed,
/// and another file with the quoted line is where the call is now.
pub(crate) fn where_it_stands(f: &Finding, changed: &[(String, String)], is_there: bool) -> Stands {
    let quoted = f.snippet.trim();
    let is_quoted = |line: &str| {
        let line = line.trim();
        // A redacted value has this sign in it.
        let is_redacted = quoted.contains('\u{2026}');
        !quoted.is_empty() && (line == quoted || is_redacted && redacted(line) == quoted)
    };
    let nearest = |text: &str, is_it: &dyn Fn(&str) -> bool| {
        let there = (1usize..).zip(text.lines()).filter(|(_, line)| is_it(line));
        let nearest = there.min_by_key(|(n, _)| n.abs_diff(f.line));
        nearest.map(|(n, _)| n)
    };
    if !is_there {
        let mut all = changed.iter();
        let found = all.find_map(|(path, text)| Some((path, text, nearest(text, &is_quoted)?)));
        return found.map_or(Stands::Gone, |(path, text, line)| {
            Stands::At(at_line(f, path, text, line))
        });
    }
    let Some((path, text)) = changed.iter().find(|(path, _)| *path == f.path) else {
        return Stands::NotShown(f.clone());
    };
    let end = end_of_its_address(f);
    let names_it = |line: &str| end.as_deref().is_some_and(|end| holds_whole(line, end));
    let read = names_read(f);
    let reads_it = |line: &str| read.iter().any(|name| entries::spells_name(line, name));
    let is_where_it_is_read = reads_it(quoted) && !names_it(quoted);
    let line = nearest(text, &is_quoted).or_else(|| match is_where_it_is_read {
        true => nearest(text, &reads_it),
        false => nearest(text, &names_it),
    });
    match line {
        Some(line) => Stands::At(at_line(f, path, text, line)),
        None if is_where_it_is_read => Stands::Gone,
        None => Stands::NotShown(f.clone()),
    }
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

/// `f` as a question. One that a rescan before this one asked stays as it is.
fn as_question(mut f: Finding) -> Finding {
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
    ] {
        f.captures.insert(key.to_string(), said.to_string());
    }
    f
}

/// Whether this inspection found the difference of the question `f` itself.
fn is_found_again(f: &Finding, findings: &[Finding]) -> bool {
    let title = title_and_explanation(f).0;
    findings.iter().any(|now| {
        is_of_the_comparison(now)
            && (&now.repo, &now.path, now.line) == (&f.repo, &f.path, f.line)
            && asking_title(title_and_explanation(now).0) == title
    })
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
    /// fewer files read they can show another one.
    fn has_settled(&self, f: &Finding) -> bool {
        let (Some((method, address)), Some(server)) = (called_by(f), server_of(f)) else {
            return false;
        };
        let calls = self.calls_of_its_file(f).into_iter();
        let same = calls.filter(|call| is_call(call, method, address));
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
        let mut same = same.peekable();
        same.peek().is_some()
            && same.all(|call| !is_open(&call.place) && is_the_server(&call.place))
    }

    fn list_of(&self, f: &Finding) -> Option<&'a RepoLists> {
        self.lists.repos.get(&f.repo).and_then(Saved::read)
    }

    /// The calls that the lists have in the file of `f`.
    fn calls_of_its_file(&self, f: &Finding) -> Vec<&'a Call> {
        let entries = |lists: &'a RepoLists| lists.entries.iter();
        let entries = self.list_of(f).into_iter().flat_map(entries);
        let calls = entries.filter_map(|e| match e {
            Entry::Call(call) => Some(call),
            _ => None,
        });
        calls.filter(|call| call.place.path == f.path).collect()
    }

    /// `f`, which its file shows nowhere, at the call that the list of the file has. `None` when the call
    /// is gone: the list is whole, and none of its calls can be the one. In doubt `f` stays as it is.
    fn in_its_list(&self, f: Finding, files: &[(String, String)]) -> Option<Finding> {
        let Some((method, address)) = called_by(&f) else {
            return Some(f);
        };
        let calls = self.calls_of_its_file(&f);
        let same = calls.iter().filter(|call| is_call(call, method, address));
        let lines = same.map(|call| call.place.line);
        let text = files.iter().find(|(path, _)| *path == f.path);
        if let (Some(line), Some((path, text))) = (lines.min_by_key(|n| n.abs_diff(f.line)), text) {
            return Some(at_line(&f, path, text, line));
        }
        let can_be = |call: &&Call| {
            call.method.get().is_none_or(|m| m == method)
                && call.address.get().is_none_or(|a| a == address)
        };
        let is_whole = self.list_of(&f).is_some_and(every_part_is_listed);
        (!is_whole || calls.iter().any(can_be)).then_some(f)
    }
}

/// Whether the list shows that `call` has this method and address.
fn is_call(call: &Call, method: &str, address: &str) -> bool {
    call.method.get().is_some_and(|m| m == method)
        && call.address.get().is_some_and(|a| a == address)
}

/// The method and the address that the text of a row says the app calls ([`super::rows::as_problem`]).
/// `None` when it names no method.
fn called_by(f: &Finding) -> Option<(&str, &str)> {
    let (_, called) = title_and_explanation(f).1.split_once("The app calls `")?;
    called.split_once('`')?.0.split_once(' ')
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

/// Add the `earlier` rows of all repositories to the report as questions, after the comparison of this
/// rescan, whose lists are `now`. One that it settled or found itself is not asked about. Says how many
/// were added.
pub(crate) fn add(earlier: Vec<Earlier>, now: Option<&AppServer>, scan: &mut InScan<'_>) -> usize {
    if earlier.is_empty() {
        return 0;
    }
    let now = now.and_then(Compared::of);
    let is_settled = |f: &Finding| now.as_ref().is_some_and(|now| now.has_settled(f));
    let mut added = 0;
    for Earlier {
        repo,
        rows,
        not_shown,
    } in earlier
    {
        let not_shown = not_shown.into_iter().filter_map(|f| match &now {
            Some(now) => now.in_its_list(f, &repo.files),
            None => Some(f),
        });
        let rows = rows.into_iter().chain(not_shown);
        let rows = rows.filter(|f| !is_settled(f));
        let mut rows: Vec<Finding> = rows.map(as_question).collect();
        rows.retain(|f| !is_found_again(f, scan.findings));
        added += rows.len();
        if !rows.is_empty() {
            scan.add_rows(&super::in_scan::STEP, &repo, rows);
        }
    }
    added
}

#[cfg(test)]
mod tests;
