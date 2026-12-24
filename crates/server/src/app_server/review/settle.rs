//! What the reviewer read, compared in place of what the lists say.
//!
//! The entries the reviewer read differently are corrected for this one comparison, held against
//! the code like any entry, and the call is compared again by the same rules. So a wrong list
//! never makes a problem, and a reviewer that says one thing and reads another settles nothing.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{
    Call, Comparison, Corrected, Difference, Entry, Fields, On, Place, RepoLists, Route, Saved,
    Shown, What,
};

use super::answers::{Answer, ServerRead, Verdict};
use super::spelling::Held;
use super::{own_words, reasons, Confirmed, Ended, Lists};
use crate::app_server::entries::{self, Code};
use crate::app_server::servers::servers;
use crate::app_server::{address, pair};

type Repos = BTreeMap<String, Saved<RepoLists>>;

pub fn settle(
    difference: &Difference,
    answer: &Answer,
    held: Option<Held>,
    lists: &Lists<'_>,
    first: &Comparison,
    corrected: &mut Vec<Corrected>,
) -> Ended {
    let mut repos = lists.repos.clone();
    let mut notes = Vec::new();
    let read = read_call(difference, answer, lists, &mut repos, &mut notes).and_then(|call| {
        if let Some(server) = &answer.server {
            read_route(difference, server, lists, &mut repos, &mut notes)?;
        }
        Ok(call)
    });
    let again = !notes.is_empty();
    corrected.append(&mut notes);
    let call = match read {
        Ok(call) => call,
        Err(why) => return Ended::Open(why),
    };
    let compared;
    let now = if again {
        compared = pair::compare(&repos);
        &compared
    } else {
        first
    };
    let changed_at = held.as_ref().and_then(|held| held.changed_at.as_ref());
    match (shows(now, first, difference, &call), answer.answer) {
        // A line that changes the names is no problem, and nothing that code can check either.
        (Shows::Same(_), Verdict::Agree) if changed_at.is_some() => {
            let at = changed_at.map_or("", String::as_str);
            Ended::Open(format!("{}: {at}", reasons::SPELLING))
        }
        // Only the spelling differs: whatever the reviewer says, a person decides.
        (Shows::Same(same), verdict) if verdict == Verdict::Differ || held.is_some() => {
            Ended::Confirmed(Box::new(Confirmed {
                severity: severity(answer, &same),
                covered_by: answer.covered_by,
                read_at: read_at(&same, answer, lists),
                difference: *same,
                held,
            }))
        }
        (Shows::Nothing, Verdict::Agree) => Ended::Agrees(own_words(&answer.why)),
        (Shows::Left(why), _) => Ended::Open(why),
        (Shows::Another, _) => Ended::Open(reasons::ANOTHER_DIFFERENCE.to_string()),
        _ => Ended::Open(reasons::CONTRADICTS_ITSELF.to_string()),
    }
}

/// A server that was only worked out from the other calls keeps a doubt, and so does a name that
/// only its spelling sets apart: whatever differs there is at most `medium`.
fn severity(answer: &Answer, difference: &Difference) -> String {
    let given = answer.severity.as_deref().unwrap_or("").trim();
    let given = given.to_ascii_lowercase();
    let doubt = difference.worked_out_from.is_some() || !difference.other_spelling.is_empty();
    match given.as_str() {
        "critical" | "high" if doubt => "medium".to_string(),
        "critical" | "high" | "medium" | "low" => given,
        _ => "medium".to_string(),
    }
}

/// The line the reviewer says reads the missing name, when the name stands there.
fn read_at(difference: &Difference, answer: &Answer, lists: &Lists<'_>) -> Option<Place> {
    let at = answer.call.read_at.as_ref()?;
    if difference.what != What::NotGiven {
        return None;
    }
    let app = lists.code_of(&difference.repo)?;
    let path = at.path.strip_prefix(&app.folder)?.strip_prefix('/')?;
    let (_, text) = app.files.iter().find(|(p, _)| p == path)?;
    let line = text.lines().nth(at.line.checked_sub(1)?)?;
    let mut names = difference.names.iter();
    names
        .any(|name| entries::spells_name(line, name))
        .then(|| Place {
            path: path.to_string(),
            line: at.line,
            end_line: at.line,
        })
}

/// What a comparison says about the call of a difference.
enum Shows {
    /// The difference, as this comparison has it.
    Same(Box<Difference>),
    /// Only a difference the first comparison did not have.
    Another,
    /// It was not compared, or not in what the difference is about.
    Left(String),
    /// The two sides agree there.
    Nothing,
}

/// Names that are gone and names that are only spelled differently are two questions.
fn kind(d: &Difference) -> (What, bool) {
    (d.what, d.other_spelling.is_empty())
}

fn shows(now: &Comparison, first: &Comparison, was: &Difference, call: &Call) -> Shows {
    let at_call = |d: &&Difference| {
        d.repo == was.repo
            && d.place == was.place
            && Some(&d.address) == call.address.get()
            && d.method.as_ref() == call.method.get()
    };
    if let Some(same) = now
        .differences
        .iter()
        .filter(at_call)
        .find(|d| kind(d) == kind(was))
    {
        return Shows::Same(Box::new(same.clone()));
    }
    let known = |d: &&Difference| {
        let mut before = first.differences.iter();
        before.any(|b| (kind(b), &b.repo, &b.place) == (kind(d), &d.repo, &d.place))
    };
    if now.differences.iter().filter(at_call).any(|d| !known(&d)) {
        return Shows::Another;
    }
    let fields = matches!(was.what, What::NotSent | What::NotGiven);
    let left = now
        .not_compared
        .iter()
        .chain(now.fields_not_compared.iter().filter(|_| fields));
    match { left }.find(|l| (&l.repo, &l.place) == (&was.repo, &was.place)) {
        Some(left) => Shows::Left(left.reason.clone()),
        None => Shows::Nothing,
    }
}

/// Put what the reviewer read at the call into the list. The call as it is then.
fn read_call(
    difference: &Difference,
    answer: &Answer,
    lists: &Lists<'_>,
    repos: &mut Repos,
    notes: &mut Vec<Corrected>,
) -> Result<Call, String> {
    let list = entries_of(repos, &difference.repo)?;
    let is_it = |entry: &&mut Entry| match entry {
        Entry::Call(call) => {
            call.place == difference.place
                && call.method.get() == difference.method.as_ref()
                && call.address.get() == Some(&difference.address)
        }
        _ => false,
    };
    let Some(entry @ Entry::Call(_)) = list.iter_mut().find(is_it) else {
        return Err(reasons::DID_NOT_RUN.to_string());
    };
    let Entry::Call(was) = &*entry else {
        return Err(reasons::DID_NOT_RUN.to_string());
    };
    let was = was.clone();
    let mut read = was.clone();
    read.method = answer.call.method.clone();
    read.address = answer.call.address.clone();
    take(&mut read.sends, answer.call.sends.as_ref());
    take(&mut read.reads, answer.call.reads.as_ref());
    let read = reread(Entry::Call(read), lists, &difference.repo)?;
    let Entry::Call(now) = &read else {
        return Err(reasons::DID_NOT_RUN.to_string());
    };
    let now = now.clone();
    // A word at the end of the list's address that stands on the lines is part of the call.
    if let (Some(before), Some(after)) = (was.address.get(), now.address.get()) {
        let left_out = last_word(before).filter(|w| !address::words(after).any(|a| a == *w));
        if left_out.is_some_and(|w| stands_at(w, &was.place, lists, &difference.repo)) {
            return Err(reasons::OTHER_ADDRESS.to_string());
        }
    }
    let keys = [
        ("method", !same(&was.method, &now.method)),
        ("address", !same(&was.address, &now.address)),
        ("sends", !same_names(&was.sends, &now.sends)),
        ("reads", !same_names(&was.reads, &now.reads)),
    ];
    if let Some(note) = note(&difference.repo, &was.place, "call", &keys) {
        notes.push(note);
        *entry = read;
        return Ok(now);
    }
    Ok(was)
}

/// Put what the reviewer read at the server into the list.
fn read_route(
    difference: &Difference,
    server: &ServerRead,
    lists: &Lists<'_>,
    repos: &mut Repos,
    notes: &mut Vec<Corrected>,
) -> Result<(), String> {
    let mut all = lists.code.iter();
    let there = all.find_map(|c| {
        let path = server.path.strip_prefix(&c.folder)?.strip_prefix('/')?;
        Some((c.repo.clone(), path.to_string()))
    });
    let Some((repo, path)) = there else {
        return Err("the code the reviewer names is in no inspected repository".to_string());
    };
    let whole = match &server.address {
        Shown::Shown(text) => Some(address::normal(text).map_err(|why| {
            format!("the address the reviewer read at the server cannot be used: it {why}")
        })?),
        Shown::NotShown { .. } => None,
    };
    let lines = server.line..=server.last_line();
    let was = listed(difference, server, &repo, &path, repos);
    let (on, own) = own_address(&repo, &path, whole.as_deref(), was.as_ref(), repos)?;
    let mut read = was.clone().unwrap_or_else(|| {
        let hidden = || "the reviewer was not asked for them".to_string();
        Route {
            method: server.method.clone(),
            address: server.address.clone(),
            on,
            place: Place {
                path,
                line: *lines.start(),
                end_line: *lines.end(),
            },
            needs: Shown::NotShown {
                not_shown: hidden(),
            },
            gives: Shown::NotShown {
                not_shown: hidden(),
            },
        }
    });
    read.method = server.method.clone();
    read.address = match own {
        Some(own) => Shown::Shown(own),
        None => server.address.clone(),
    };
    take(&mut read.needs, server.needs.as_ref());
    take(&mut read.gives, server.gives.as_ref());
    let read = reread(Entry::Route(read), lists, &repo)?;
    let Entry::Route(now) = &read else {
        return Err(reasons::DID_NOT_RUN.to_string());
    };
    // An address the list does not hold is there only when the lines show how it ends: one word of
    // it stands on many lines, and a missing address would be read into any of them.
    if was.as_ref().is_none_or(|w| !same(&w.address, &now.address)) {
        let end = now.address.get().and_then(|a| last_word(a));
        if end.is_some_and(|w| !stands_at(w, &now.place, lists, &repo)) {
            return Err(reasons::OTHER_ADDRESS.to_string());
        }
    }
    let list = entries_of(repos, &repo)?;
    let Some(was) = was else {
        notes.push(Corrected {
            repo,
            place: now.place.clone(),
            kind: "route".to_string(),
            keys: Vec::new(),
        });
        list.push(read);
        return Ok(());
    };
    let keys = [
        ("method", !same(&was.method, &now.method)),
        ("address", !same(&was.address, &now.address)),
        ("needs", !same_names(&was.needs, &now.needs)),
        ("gives", !same_names(&was.gives, &now.gives)),
    ];
    if let Some(note) = note(&repo, &was.place, "route", &keys) {
        notes.push(note);
        if let Some(entry) = list.iter_mut().find(|e| **e == Entry::Route(was.clone())) {
            *entry = read;
        }
    }
    Ok(())
}

/// The address of the list the reviewer read: the one the call was compared with when it stands on
/// the same lines, else the one whose method and address come closest.
fn listed(
    difference: &Difference,
    server: &ServerRead,
    repo: &str,
    path: &str,
    repos: &Repos,
) -> Option<Route> {
    let lists = repos.get(repo).and_then(Saved::read)?;
    let on_the_lines = |place: &Place| {
        place.path == path && place.line <= server.last_line() && server.line <= place.end_line
    };
    let there: Vec<&Route> = lists
        .entries
        .iter()
        .filter_map(|e| match e {
            Entry::Route(route) if on_the_lines(&route.place) => Some(route),
            _ => None,
        })
        .collect();
    let to = difference
        .compared_with
        .as_ref()
        .filter(|to| difference.server == repo && on_the_lines(&to.place));
    let upper = server.method.get().map(|m| m.trim().to_ascii_uppercase());
    let whole = server.address.get().and_then(|a| address::normal(a).ok());
    // Several addresses may stand on one line. What was read tells which of them is meant.
    let near = |route: &&&Route| {
        let method = route.method.get() == upper.as_ref();
        let own = route.address.get().map_or("", String::as_str);
        let ends = whole.as_ref().is_some_and(|w| w.ends_with(own));
        let asked = to
            .is_some_and(|to| route.place == to.place && route.method.get() == to.method.as_ref());
        (ends && method, asked, ends, method)
    };
    // The first of the nearest, as the list has them.
    there.iter().rev().max_by_key(near).copied().cloned()
}

/// The address as the file of the route writes it, for a `whole` one with its prefixes.
fn own_address(
    repo: &str,
    path: &str,
    whole: Option<&str>,
    was: Option<&Route>,
    repos: &Repos,
) -> Result<(On, Option<String>), String> {
    let Some(whole) = whole else {
        return Ok((was.map_or(On::Server, |r| r.on), None));
    };
    let servers = servers(repos);
    let mut there: Vec<_> = servers
        .iter()
        .filter(|s| s.repo == repo)
        .flat_map(|s| &s.answers)
        .filter(|a| a.route.place.path == path)
        .collect();
    if let Some(was) = was {
        if there.iter().any(|a| a.route == was && a.address == whole) {
            return Ok((was.on, was.address.get().cloned()));
        }
        if was.on == On::Server {
            return Ok((On::Server, Some(whole.to_string())));
        }
        there.retain(|a| a.route.on == On::Router);
    }
    if there.iter().all(|a| a.route.on == On::Server) {
        return Ok((On::Server, Some(whole.to_string())));
    }
    let own = there.iter().find_map(|a| {
        let own = a.route.address.get()?;
        let prefix = a.address.strip_suffix(own.trim_end_matches('/'))?;
        let rest = whole.strip_prefix(prefix.trim_end_matches('/'))?;
        (rest.is_empty() || rest.starts_with('/')).then(|| rest.to_string())
    });
    match own {
        Some(own) => Ok((On::Router, Some(own))),
        None => Err(
            "the code does not show how the address the reviewer read at the server begins"
                .to_string(),
        ),
    }
}

fn entries_of<'r>(repos: &'r mut Repos, repo: &str) -> Result<&'r mut Vec<Entry>, String> {
    match repos.get_mut(repo) {
        Some(Saved::Read(lists)) => Ok(&mut lists.entries),
        _ => Err(reasons::DID_NOT_RUN.to_string()),
    }
}

/// What the reviewer read, held against the code like an entry of a list.
fn reread(entry: Entry, lists: &Lists<'_>, repo: &str) -> Result<Entry, String> {
    let Some(code) = lists.code_of(repo) else {
        return Err(reasons::DID_NOT_RUN.to_string());
    };
    let all = Code::new(&code.files, code.files.iter().map(|(p, _)| p.as_str()));
    entries::reread(entry, &all)
        .map_err(|why| format!("what the reviewer read does not fit the code: {why}"))
}

/// The last word of an address that tells it apart.
fn last_word(address: &str) -> Option<&str> {
    address::words(address)
        .filter(|w| !crate::app_server::fit::says_nothing(w))
        .last()
}

/// Whether a word stands on the lines of a place, or in the path of its file: some frameworks
/// write an address as folders.
fn stands_at(word: &str, place: &Place, lists: &Lists<'_>, repo: &str) -> bool {
    let file = lists
        .code_of(repo)
        .and_then(|c| c.files.iter().find(|(path, _)| *path == place.path));
    let Some((path, text)) = file else {
        return false;
    };
    let lines = text.lines().skip(place.line.saturating_sub(1));
    lines
        .take(place.end_line.saturating_sub(place.line) + 1)
        .chain([path.as_str()])
        .any(|line| entries::words_of(word).all(|w| entries::holds_name(line, w)))
}

fn take(own: &mut Shown<Fields>, read: Option<&Shown<Fields>>) {
    if let Some(read) = read {
        *own = read.clone();
    }
}

fn note(repo: &str, place: &Place, kind: &str, keys: &[(&str, bool)]) -> Option<Corrected> {
    let wrong: Vec<String> = keys
        .iter()
        .filter(|(_, wrong)| *wrong)
        .map(|(key, _)| key.to_string())
        .collect();
    (!wrong.is_empty()).then(|| Corrected {
        repo: repo.to_string(),
        place: place.clone(),
        kind: kind.to_string(),
        keys: wrong,
    })
}

/// Whether two readings are one. The words of a reason do not matter.
fn same<T: PartialEq>(a: &Shown<T>, b: &Shown<T>) -> bool {
    a.get() == b.get()
}

fn same_names(a: &Shown<Fields>, b: &Shown<Fields>) -> bool {
    let sorted = |fields: &Shown<Fields>| {
        fields.get().map(|f| {
            let mut names = f.names.clone();
            names.sort();
            (names, f.all)
        })
    };
    sorted(a) == sorted(b)
}
