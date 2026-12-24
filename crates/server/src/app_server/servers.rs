//! The servers of an inspection: each repository's addresses, joined with the prefixes other lines
//! put them under, and what keeps its list from being whole (#1776).
//!
//! A repository is one server. When it holds two, their addresses stand in one list: a call may
//! then fit an address of the other one, which is a problem missed and never a wrong one.

use std::collections::{BTreeMap, HashMap, HashSet};

use camerata_api_types::app_server::{Entry, Mount, On, Place, RepoLists, Route, Saved};

use super::entries::OTHER_PART;
use super::fit::{fits, shares_a_word, Hole, Parts};
use super::rewrites::{self, Rule};

/// How many addresses of a server must share a beginning for it to be one that a base may hold.
const SHARED_BY: usize = 3;

/// How deep such a beginning is looked for (`/api`, `/api/v1`).
const PREFIX_DEPTH: usize = 2;

/// How deep prefixes are joined.
const MAX_DEPTH: usize = 8;

/// The most addresses one line of a router becomes when it is put under several prefixes.
const MAX_PREFIXES: usize = 50;

/// One address a server answers.
#[derive(Debug, Clone)]
pub struct Answer<'a> {
    pub parts: Parts,
    /// The whole address, with its prefix.
    pub address: String,
    pub route: &'a Route,
}

/// One server.
#[derive(Debug, Clone)]
pub struct Server<'a> {
    pub repo: &'a str,
    pub answers: Vec<Answer<'a>>,
    /// Why its list is not whole, so an address that is not in it may still exist.
    pub gap: Option<&'static str>,
    /// What a base may add in front of an address: nothing, or a beginning that many of the
    /// server's addresses share. The shortest first.
    pub prefixes: Vec<Parts>,
    /// The addresses it hands on to somewhere else.
    pub rules: Vec<Rule<'a>>,
}

impl Server<'_> {
    /// Whether an address is found, whatever its method, when every part of it that is not shown
    /// is read in its favour.
    pub fn finds(&self, address: &Parts) -> bool {
        self.answers
            .iter()
            .any(|a| fits(address, &a.parts, Hole::Anything))
    }

    /// Whether an address shows that it is one of this server's: it fits one by a word of its own.
    /// One that fits only what answers everything, or only where the server takes any word, says
    /// nothing either way.
    pub fn knows(&self, whole: &Parts) -> bool {
        self.answers.iter().any(|a| {
            !a.parts.is_catch_all()
                && shares_a_word(whole, &a.parts)
                && fits(whole, &a.parts, Hole::OneValue)
        })
    }

    /// Whether the server may answer an address, also with one that answers everything below a
    /// place. The app's page for every address (`/*`) is no answer to a call.
    pub fn may_answer(&self, whole: &Parts) -> bool {
        self.answers.iter().any(|a| {
            !(a.parts.is_catch_all() && a.parts.len() == 1) && fits(whole, &a.parts, Hole::OneValue)
        })
    }

    /// Whether the server knows `own` behind any of its beginnings.
    pub fn knows_behind_a_prefix(&self, own: &Parts) -> bool {
        self.prefixes.iter().any(|p| self.knows(&own.below(p)))
    }

    /// Whether a rule of the server hands the address on, other than the one at `except`.
    pub fn hands_on(&self, whole: &Parts, except: Option<&Place>) -> bool {
        self.rules
            .iter()
            .filter(|rule| Some(&rule.rewrite.place) != except)
            .any(|rule| fits(whole, &rule.takes, Hole::Anything))
    }
}

pub const NO_WHOLE_LIST: &str = "part of the server's code gave no list of its addresses";
pub const DID_NOT_FIT: &str = "some addresses in the server's list did not fit its code";
pub const RUN_TIME: &str = "some of the server's addresses are only known while it runs";
pub const CONTRADICTS: &str = "the server's list says two things about one of its files";
pub const EMPTY_ROUTER: &str = "a router of the server has no address in the list";
pub const NO_PREFIX: &str = "the code does not show where a router of the server is put";

/// The servers among the repositories, in the order of their names. One that answers no address is
/// no server, unless its list is not whole: then nobody can say.
pub fn servers(repos: &BTreeMap<String, Saved<RepoLists>>) -> Vec<Server<'_>> {
    repos
        .iter()
        .filter_map(|(repo, saved)| {
            let server = match saved.read() {
                Some(lists) => server(repo, lists),
                None => Server {
                    repo,
                    answers: Vec::new(),
                    gap: Some(NO_WHOLE_LIST),
                    prefixes: Vec::new(),
                    rules: Vec::new(),
                },
            };
            (!server.answers.is_empty() || server.gap.is_some()).then_some(server)
        })
        .collect()
}

fn server<'a>(repo: &'a str, lists: &'a RepoLists) -> Server<'a> {
    let mut mounts: HashMap<&str, Vec<&Mount>> = HashMap::new();
    let mut gap = None;
    let mut note = |why| {
        gap.get_or_insert(why);
    };
    if lists.gaps.iter().any(|gap| !gap.only_calls) {
        note(NO_WHOLE_LIST);
    }
    if lists
        .thrown_out
        .iter()
        .any(|t| t.kind != "call" && t.reason != OTHER_PART)
    {
        note(DID_NOT_FIT);
    }
    for entry in &lists.entries {
        let Entry::Mount(mount) = entry else { continue };
        match (mount.file.get(), mount.address.get()) {
            (Some(file), Some(_)) => mounts.entry(file).or_default().push(mount),
            _ => note(RUN_TIME),
        }
    }
    if let Some(why) = contradiction(lists, &mounts) {
        note(why);
    }
    let mut answers = Vec::new();
    for entry in &lists.entries {
        let Entry::Route(route) = entry else { continue };
        let Some(own) = route.address.get() else {
            note(RUN_TIME);
            continue;
        };
        let mut add = |mut address: String| {
            if address.is_empty() {
                address.push('/');
            }
            answers.push(Answer {
                parts: Parts::of(&address),
                address,
                route,
            });
        };
        if route.on == On::Server {
            add(own.clone());
            continue;
        }
        let mut prefixes = Vec::new();
        let whole = prefixes_of(
            &route.place.path,
            &mounts,
            &mut Vec::new(),
            "",
            &mut prefixes,
        );
        if prefixes.is_empty() || !whole {
            note(NO_PREFIX);
        }
        prefixes.sort();
        prefixes.dedup();
        for prefix in prefixes {
            // An agent that already wrote the whole address: it answers there as well.
            let behind = own.strip_prefix(prefix.as_str());
            if !prefix.is_empty() && behind.is_some_and(|b| b.is_empty() || b.starts_with('/')) {
                add(own.clone());
            }
            add(join(&prefix, own));
        }
    }
    let (rules, whole) = rewrites::rules(lists);
    if !whole && !answers.is_empty() {
        note(RUN_TIME);
    }
    Server {
        repo,
        prefixes: shared_beginnings(&answers),
        answers,
        gap,
        rules,
    }
}

/// What two entries of a list say against each other about one file, so that an address of it may
/// be written down wrongly or not at all.
fn contradiction(lists: &RepoLists, mounts: &HashMap<&str, Vec<&Mount>>) -> Option<&'static str> {
    let mut whole: HashSet<&str> = HashSet::new();
    let mut router: HashSet<&str> = HashSet::new();
    for entry in &lists.entries {
        let (on, place) = match entry {
            Entry::Route(route) => (route.on, &route.place),
            Entry::Mount(mount) => (mount.on, &mount.place),
            _ => continue,
        };
        let side = match on {
            On::Server => &mut whole,
            On::Router => &mut router,
        };
        side.insert(&place.path);
    }
    // Put under a prefix by another file, and yet an address in it is said to be whole.
    let from_elsewhere = |file: &str, all: &[&Mount]| all.iter().any(|m| m.place.path != file);
    if mounts
        .iter()
        .any(|(file, all)| whole.contains(file) && from_elsewhere(file, all))
    {
        return Some(CONTRADICTS);
    }
    mounts
        .keys()
        .any(|file| !router.contains(file))
        .then_some(EMPTY_ROUTER)
}

/// Every prefix the routers of `file` are put under, from the outside in. `false` when the chain
/// has no known end, so there may be more. `used` holds the lines the chain came through.
fn prefixes_of<'m>(
    file: &str,
    mounts: &HashMap<&str, Vec<&'m Mount>>,
    used: &mut Vec<&'m Mount>,
    below: &str,
    out: &mut Vec<String>,
) -> bool {
    if used.len() == MAX_DEPTH || out.len() >= MAX_PREFIXES {
        return false;
    }
    let all = mounts.get(file).map_or(&[][..], Vec::as_slice);
    let here: Vec<&'m Mount> = all
        .iter()
        .copied()
        .filter(|m| !used.iter().any(|u| std::ptr::eq(*u, *m)))
        .collect();
    let mut whole = !here.is_empty();
    for mount in here {
        let Some(prefix) = mount.address.get() else {
            continue;
        };
        let prefix = join(prefix, below);
        match mount.on {
            On::Server => out.push(prefix),
            On::Router => {
                used.push(mount);
                whole &= prefixes_of(&mount.place.path, mounts, used, &prefix, out);
                used.pop();
            }
        }
    }
    whole
}

/// Nothing, and the first words that at least [`SHARED_BY`] addresses share.
fn shared_beginnings(answers: &[Answer<'_>]) -> Vec<Parts> {
    let mut counts: BTreeMap<(usize, Parts), usize> = BTreeMap::new();
    for depth in 1..=PREFIX_DEPTH {
        for prefix in answers.iter().filter_map(|a| a.parts.text_prefix(depth)) {
            *counts.entry((depth, prefix)).or_default() += 1;
        }
    }
    let shared = counts.into_iter().filter(|(_, n)| *n >= SHARED_BY);
    std::iter::once(Parts::of(""))
        .chain(shared.map(|((_, prefix), _)| prefix))
        .collect()
}

/// `prefix` and what stands below it, as one address.
fn join(prefix: &str, below: &str) -> String {
    let joined = format!(
        "{}/{}",
        prefix.trim_end_matches('/'),
        below.trim_start_matches('/')
    );
    match joined.trim_end_matches('/') {
        "" => String::new(),
        whole => whole.to_string(),
    }
}

#[cfg(test)]
mod tests;
