//! Every call of the lists against the addresses of its server (#1776).
//!
//! This part is code alone: no model, no guess. It knows no run and no report, takes the lists
//! and gives back the differences and the counts. A call ends in one of three ways: compared,
//! outside the app, or not compared with its reason. None is lost.
//!
//! A difference is no problem yet: the server's code is searched once more before one is reported.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_server::{
    Base, Call, Comparison, Counted, Difference, Entry, NotCompared, RepoLists, Saved, ServerPlace,
    What,
};

use super::fields;
use super::fit::{fits, most_exact, shows_it_means, Hole, Parts};
use super::servers::{servers, Answer, Server};
use super::target::{targets, Target};

/// The method of an address that answers every one.
const EVERY_METHOD: &str = "*";

/// From how many calls on one base a majority that finds no address means that the app is pointed
/// somewhere else.
const STOP_FROM: usize = 4;

/// Why a call was not compared. The words follow "not compared:".
pub mod reasons {
    pub const NO_SERVER: &str = "no server code for this app is in the inspected code";
    pub const ADDRESS_AT_RUN_TIME: &str = "the address is put together while the app runs";
    pub const BASE_AT_RUN_TIME: &str = "the code does not show where the address starts";
    pub const METHOD_AT_RUN_TIME: &str = "the method is chosen while the app runs";
    pub const TOO_FEW_CALLS: &str =
        "the address of the server is set outside the code and too few other calls use it to \
         work out which server it is";
    pub const CALLS_DO_NOT_SHOW_IT: &str =
        "the address of the server is set outside the code and most other calls that use it fit \
         no server in the inspected code";
    pub const TWO_SERVERS: &str =
        "the address of the server is set outside the code and the calls fit two servers equally \
         well";
    pub const MOST_FIND_NOTHING: &str =
        "most addresses the app calls do not fit this server, so the code does not show where the \
         app is pointed";
    pub const AT_ANOTHER_SERVER: &str =
        "another server in the inspected code has this address and the code does not show that \
         the app reaches it";
    pub const CATCH_ALL: &str = "an address of the server that answers everything below it fits";
    pub const SEVERAL_FIT: &str = "more than one address of the server fits";
    pub const PARTLY_AT_RUN_TIME: &str =
        "which address of the server it is depends on a part the code does not show";
}

/// One call with where it stands.
#[derive(Debug, Clone)]
pub struct Asked<'a> {
    pub repo: &'a str,
    pub call: &'a Call,
    /// Empty when the address is not shown.
    pub parts: Parts,
}

/// How a call ended.
enum Ended {
    Compared,
    Outside,
    NotCompared(&'static str),
}

/// Compare the lists of every repository.
pub fn compare(repos: &BTreeMap<String, Saved<RepoLists>>) -> Comparison {
    let servers = servers(repos);
    let calls: Vec<Asked<'_>> = repos
        .iter()
        .filter_map(|(repo, saved)| Some((repo, saved.read()?)))
        .flat_map(|(repo, lists)| {
            lists.entries.iter().filter_map(move |entry| match entry {
                Entry::Call(call) => Some(Asked {
                    repo,
                    call,
                    parts: Parts::of(call.address.get().map_or("", String::as_str)),
                }),
                _ => None,
            })
        })
        .collect();
    let targets = targets(&calls, &servers);
    let stopped = stopped_bases(&calls, &servers, &targets);

    let mut out = Comparison {
        calls: calls.len(),
        ..Comparison::default()
    };
    let mut left_out: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (asked, target) in calls.iter().zip(&targets) {
        let ended = match target {
            Target::Outside => Ended::Outside,
            Target::NotKnown(reason) => Ended::NotCompared(reason),
            Target::Server { .. } if stopped.contains(&(asked.repo, &asked.call.base)) => {
                Ended::NotCompared(reasons::MOST_FIND_NOTHING)
            }
            Target::Server {
                server,
                prefixes,
                worked_out_from,
            } => Pair {
                asked,
                servers: &servers,
                server: &servers[*server],
                worked_out_from: *worked_out_from,
            }
            .compare(prefixes, &mut out, &mut left_out),
        };
        match ended {
            Ended::Compared => out.compared += 1,
            Ended::Outside => out.outside += 1,
            Ended::NotCompared(reason) => out.not_compared.push(NotCompared {
                repo: asked.repo.to_string(),
                place: asked.call.place.clone(),
                reason: reason.to_string(),
            }),
        }
    }
    out.fields_not_compared = left_out
        .into_iter()
        .map(|(reason, count)| Counted {
            reason: reason.to_string(),
            count,
        })
        .collect();
    out.differences
        .sort_by(|a, b| (a.what, &a.repo, &a.place).cmp(&(b.what, &b.repo, &b.place)));
    out
}

/// The bases on which more than half of at least [`STOP_FROM`] calls find no address. None of the
/// calls there is believed, the ones that fit neither: the app is likely pointed elsewhere.
fn stopped_bases<'a>(
    calls: &[Asked<'a>],
    servers: &[Server<'_>],
    targets: &[Target],
) -> BTreeSet<(&'a str, &'a Base)> {
    let mut counts: BTreeMap<(&str, &Base), (usize, usize)> = BTreeMap::new();
    for (asked, target) in calls.iter().zip(targets) {
        if let Target::Server {
            server, prefixes, ..
        } = target
        {
            let found = prefixes
                .iter()
                .any(|p| servers[*server].finds(&asked.parts.below(p)));
            let (all, missing) = counts.entry((asked.repo, &asked.call.base)).or_default();
            *all += 1;
            *missing += usize::from(!found);
        }
    }
    counts
        .into_iter()
        .filter(|(_, (all, missing))| *all >= STOP_FROM && missing * 2 > *all)
        .map(|(key, _)| key)
        .collect()
}

/// One call and the server it goes to.
struct Pair<'a> {
    asked: &'a Asked<'a>,
    servers: &'a [Server<'a>],
    server: &'a Server<'a>,
    worked_out_from: Option<usize>,
}

impl Pair<'_> {
    fn compare(
        &self,
        prefixes: &[Parts],
        out: &mut Comparison,
        left_out: &mut BTreeMap<&'static str, usize>,
    ) -> Ended {
        let mut wholes = prefixes.iter().map(|p| self.asked.parts.below(p));
        let Some(whole) = wholes.find(|w| self.server.finds(w)) else {
            return self.missing(prefixes, out);
        };
        let Some(method) = self.asked.call.method.get() else {
            return Ended::NotCompared(reasons::METHOD_AT_RUN_TIME);
        };
        let takes = |a: &Answer<'_>| answers_method(a, method);
        let fitting = |hole| {
            let whole = &whole;
            self.server
                .answers
                .iter()
                .filter(move |a| fits(whole, &a.parts, hole))
        };
        let exact: Vec<&Answer<'_>> = fitting(Hole::OneValue).collect();
        if exact.is_empty() {
            return Ended::NotCompared(reasons::PARTLY_AT_RUN_TIME);
        }
        // Browsers and frameworks answer these two by themselves.
        let never_reported = matches!(method.as_str(), "HEAD" | "OPTIONS");
        if !never_reported && !fitting(Hole::Anything).any(takes) {
            if fitting(Hole::Anything).any(|a| a.parts.is_catch_all()) {
                return Ended::NotCompared(reasons::CATCH_ALL);
            }
            if let Some(gap) = self.server.gap {
                return Ended::NotCompared(gap);
            }
            let meant: Vec<&Answer<'_>> = exact
                .into_iter()
                .filter(|a| shows_it_means(&whole, &a.parts))
                .collect();
            let Some(first) = meant.first() else {
                return Ended::NotCompared(reasons::PARTLY_AT_RUN_TIME);
            };
            let methods: BTreeSet<&String> =
                meant.iter().filter_map(|a| a.route.method.get()).collect();
            out.differences.push(self.difference(
                What::WrongMethod,
                Some(first),
                methods.into_iter().cloned().collect(),
            ));
            return Ended::Compared;
        }

        let answering: Vec<(Parts, &Answer<'_>)> = exact
            .into_iter()
            .filter(|a| takes(a))
            .map(|a| (a.parts.clone(), a))
            .collect();
        let mut leave_out = |why| *left_out.entry(why).or_default() += 1;
        match most_exact(&whole, &answering) {
            None if answering.is_empty() => leave_out(reasons::PARTLY_AT_RUN_TIME),
            None => leave_out(reasons::SEVERAL_FIT),
            Some(answer) if answer.parts.is_catch_all() => leave_out(reasons::CATCH_ALL),
            Some(answer) => {
                let names = fields::compare(self.asked.call, answer.route);
                if names.left_out.is_empty() {
                    out.fields_compared += 1;
                }
                names.left_out.into_iter().for_each(leave_out);
                for (what, names) in names.lacking {
                    out.differences
                        .push(self.difference(what, Some(answer), names));
                }
            }
        }
        Ended::Compared
    }

    fn missing(&self, prefixes: &[Parts], out: &mut Comparison) -> Ended {
        if let Some(gap) = self.server.gap {
            return Ended::NotCompared(gap);
        }
        let elsewhere = self.servers.iter().any(|other| {
            other.repo != self.server.repo
                && other.answers.iter().any(|a| {
                    a.parts.shows_a_word() && fits(&self.asked.parts, &a.parts, Hole::OneValue)
                })
        });
        if elsewhere {
            return Ended::NotCompared(reasons::AT_ANOTHER_SERVER);
        }
        let closest = prefixes
            .first()
            .and_then(|p| closest(&self.asked.parts.below(p), self.server));
        out.differences
            .push(self.difference(What::MissingAddress, closest, Vec::new()));
        Ended::Compared
    }

    fn difference(
        &self,
        what: What,
        compared_with: Option<&Answer<'_>>,
        names: Vec<String>,
    ) -> Difference {
        let call = self.asked.call;
        Difference {
            what,
            repo: self.asked.repo.to_string(),
            place: call.place.clone(),
            method: call.method.get().cloned(),
            address: call.address.get().cloned().unwrap_or_default(),
            server: self.server.repo.to_string(),
            compared_with: compared_with.map(|a| ServerPlace {
                place: a.route.place.clone(),
                method: a.route.method.get().cloned(),
                address: a.address.clone(),
            }),
            names,
            worked_out_from: self.worked_out_from,
        }
    }
}

/// Whether the address answers the method. One whose method the code does not show may.
fn answers_method(answer: &Answer<'_>, method: &str) -> bool {
    match answer.route.method.get() {
        None => true,
        Some(own) => own == EVERY_METHOD || own == method || (own == "GET" && method == "HEAD"),
    }
}

/// The address of the server that is closest to `address`: the most words in common, then the
/// longest common beginning. `None` when they share no word that says something.
fn closest<'s, 'a>(address: &Parts, server: &'s Server<'a>) -> Option<&'s Answer<'a>> {
    let mut best: Option<((usize, usize), &Answer<'a>)> = None;
    for answer in &server.answers {
        let near = address.nearness(&answer.parts);
        if near.0 > 0 && best.is_none_or(|(most, _)| near > most) {
            best = Some((near, answer));
        }
    }
    best.map(|(_, answer)| answer)
}

#[cfg(test)]
mod tests;
