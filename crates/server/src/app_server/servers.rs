//! The servers of an inspection: each repository's addresses, joined with the prefixes other lines
//! put them under, and what keeps its list from being whole (#1776).
//!
//! A repository is one server. When it holds two, their addresses stand in one list: a call may
//! then fit an address of the other one, which is a problem missed and never a wrong one.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::app_server::{Entry, Mount, On, RepoLists, Route, Saved};

use super::entries::OTHER_PART;
use super::fit::{fits, Hole, Parts};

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
}

impl Server<'_> {
    /// Whether an address is found, whatever its method, when every part of it that is not shown
    /// is read in its favour.
    pub fn finds(&self, address: &Parts) -> bool {
        self.answers
            .iter()
            .any(|a| fits(address, &a.parts, Hole::Anything))
    }
}

pub const NO_WHOLE_LIST: &str = "part of the server's code gave no list of its addresses";
pub const DID_NOT_FIT: &str = "some addresses in the server's list did not fit its code";
pub const RUN_TIME: &str = "some of the server's addresses are only known while it runs";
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
    if !lists.gaps.is_empty() {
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
        let whole = prefixes_of(&route.place.path, &mounts, 0, "", &mut prefixes);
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
    Server { repo, answers, gap }
}

/// Every prefix the routers of `file` are put under, from the outside in. `false` when the chain
/// was cut, so there may be more.
fn prefixes_of(
    file: &str,
    mounts: &HashMap<&str, Vec<&Mount>>,
    depth: usize,
    below: &str,
    out: &mut Vec<String>,
) -> bool {
    let Some(here) = mounts.get(file) else {
        // The file that puts the outermost router in place.
        if depth > 0 {
            out.push(below.to_string());
        }
        return true;
    };
    if depth == MAX_DEPTH || out.len() >= MAX_PREFIXES {
        return false;
    }
    let mut whole = true;
    for mount in here {
        let Some(prefix) = mount.address.get() else {
            continue;
        };
        let prefix = join(prefix, below);
        if mount.place.path == file {
            // Written and put in place in one file.
            out.push(prefix);
        } else {
            whole &= prefixes_of(&mount.place.path, mounts, depth + 1, &prefix, out);
        }
    }
    whole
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
