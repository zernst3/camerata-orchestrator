//! Every call of the lists against the addresses of its server (#1776).
//!
//! This part is code alone: no model, no guess. It knows no run and no report, takes the lists
//! and gives back the differences and the counts. A call ends in one of three ways: compared,
//! outside the app, or not compared with its reason. None is lost.
//!
//! A difference is no problem yet: the server's code is searched once more before one is reported.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_server::{
    Base, Call, Comparison, Difference, Entry, NotCompared, Place, RepoLists, Rewrite, Saved,
    ServerPlace, What,
};

use super::fields;
use super::fit::{fits, meets_a_parameter, most_exact, shows_it_means, Hole, Parts};
use super::methods;
use super::rewrites::{self, lead, Leads, Rule};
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
    pub const NO_ADDRESS_LISTED: &str =
        "the inspected code shows a server, and the lists hold no address of one";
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
    pub const NAMES_A_FILE: &str = "the address names a file, which something else may serve";
    pub const NOT_ITS_PART: &str =
        "no address of the server starts the same way, so something else may answer it";
    pub const REWRITTEN: &str =
        "a rewrite or proxy rule stands in between and the code does not show where it leads";
    pub const RULE_OR_OWN: &str =
        "a rewrite or proxy rule and the app's own server both take the address, and the code does \
         not show which comes first";
    pub const METHOD_NOT_SHOWN: &str =
        "the code does not show which method the server answers there";
    pub const OTHER_PREFIX: &str =
        "the address fits the server only with another beginning than the other calls have";
    pub const HOST_UNCLEAR: &str =
        "some calls to this host fit a server in the inspected code, and too few to say that it is \
         the one";
    pub const ANSWERED_BY_ITSELF: &str =
        "servers answer this method by themselves, and the code does not show how";
    pub const GAP_ELSEWHERE: &str =
        "part of another repository gave no whole list of its addresses, and the address may stand \
         there";
    pub const CATCH_ALL: &str = "an address of the server that answers everything below it fits";
    pub const SEVERAL_FIT: &str = "more than one address of the server fits";
    pub const PARTLY_AT_RUN_TIME: &str =
        "which address of the server it is depends on a part the code does not show";
}

/// One call with where it stands and where it goes.
#[derive(Debug, Clone)]
pub struct Asked<'a> {
    pub repo: &'a str,
    pub call: &'a Call,
    /// Where it is sent: its own base, or the one a rewrite of its repository leads to.
    pub base: &'a Base,
    /// The address there. Empty when the address is not shown.
    pub parts: Parts,
    /// The rule that sent it on.
    pub through: Option<&'a Rewrite>,
    /// Its own address, when a rule sent it on and the app's own server may answer it as well. The
    /// lists do not say which of the two comes first: some frameworks ask the rules before their
    /// own addresses, some only before the ones with a parameter.
    pub or_own: Option<Parts>,
    /// A rule takes it and does not show where it leads.
    pub lost: bool,
    /// A rule nobody can read may take it.
    pub may_be_sent_on: bool,
}

impl<'a> Asked<'a> {
    /// `call` after the `rules` of its repository, of which `whole` says whether all can be read.
    /// `own` is the repository's own server.
    fn of(
        repo: &'a str,
        call: &'a Call,
        own: Option<&Server<'_>>,
        rules: &[Rule<'a>],
        whole: bool,
    ) -> Self {
        let mut asked = Asked {
            repo,
            call,
            base: &call.base,
            parts: Parts::of(call.address.get().map_or("", String::as_str)),
            through: None,
            or_own: None,
            lost: false,
            may_be_sent_on: false,
        };
        if call.base != Base::SameOrigin || call.address.get().is_none() {
            return asked;
        }
        asked.may_be_sent_on = !whole;
        match lead(rules, &asked.parts) {
            Leads::Nowhere => {}
            Leads::NotShown => asked.lost = true,
            Leads::To {
                address,
                base,
                rule,
            } => {
                let answered = own.is_some_and(|server| server.may_answer(&asked.parts));
                asked.or_own = answered.then(|| asked.parts.clone());
                asked.base = base;
                asked.parts = address;
                asked.through = Some(rule);
            }
        }
        asked
    }
}

/// How a call ended.
enum Ended {
    Compared,
    Outside,
    NotCompared(&'static str),
}

/// One call, and the repository of the server that it was held against.
pub struct HeldAgainst {
    pub repo: String,
    pub place: Place,
    /// `None` when the lists don't show it, or when the call goes to an address outside the app. A
    /// [`Comparison`] only counts those. A call to the app's own server by its public name is one too,
    /// when the lists don't hold that server.
    pub server: Option<String>,
}

/// The server of each call, worked out as [`compare`] does it.
pub fn held_against(repos: &BTreeMap<String, Saved<RepoLists>>) -> Vec<HeldAgainst> {
    let servers = servers(repos);
    let calls = calls(repos, &servers);
    let targets = whom_they_ask(&calls, &servers).into_iter().zip(&calls);
    targets
        .map(|(target, asked)| HeldAgainst {
            repo: asked.repo.to_string(),
            place: asked.call.place.clone(),
            server: match target {
                Target::Server { server, .. } => Some(servers[server].repo.to_string()),
                Target::Outside | Target::NotKnown(_) => None,
            },
        })
        .collect()
}

/// The calls of every list.
fn calls<'a>(
    repos: &'a BTreeMap<String, Saved<RepoLists>>,
    servers: &[Server<'_>],
) -> Vec<Asked<'a>> {
    let mut calls: Vec<Asked<'a>> = Vec::new();
    for (repo, saved) in repos {
        let Some(lists) = saved.read() else { continue };
        let own = servers.iter().find(|s| s.repo == repo);
        let (rules, whole) = rewrites::rules(lists);
        calls.extend(lists.entries.iter().filter_map(|entry| match entry {
            Entry::Call(call) => Some(Asked::of(repo, call, own, &rules, whole)),
            _ => None,
        }));
    }
    calls
}

/// Where each of the `calls` goes, in their order.
fn whom_they_ask(calls: &[Asked<'_>], servers: &[Server<'_>]) -> Vec<Target> {
    targets(calls, servers)
        .into_iter()
        .zip(calls)
        .map(|(target, asked)| asked.whoever_comes_first(target, servers))
        .collect()
}

/// Compare the lists of every repository.
pub fn compare(repos: &BTreeMap<String, Saved<RepoLists>>) -> Comparison {
    let servers = servers(repos);
    let calls = calls(repos, &servers);
    let targets = whom_they_ask(&calls, &servers);
    let stopped = stopped_bases(&calls, &servers, &targets);

    let mut out = Comparison {
        calls: calls.len(),
        ..Comparison::default()
    };
    for (asked, target) in calls.iter().zip(&targets) {
        let ended = match target {
            Target::Outside => Ended::Outside,
            Target::NotKnown(reason) => Ended::NotCompared(reason),
            Target::Server { .. } if stopped.contains(&(asked.repo, asked.base)) => {
                Ended::NotCompared(reasons::MOST_FIND_NOTHING)
            }
            Target::Server {
                server,
                prefixes,
                worked_out_from,
                shown_too_by,
            } => Pair {
                asked,
                servers: &servers,
                server: &servers[*server],
                worked_out_from: *worked_out_from,
                shown_too_by: *shown_too_by,
            }
            .compare(prefixes, &mut out),
        };
        match ended {
            Ended::Compared => out.compared += 1,
            Ended::Outside => out.outside += 1,
            Ended::NotCompared(reason) => out.not_compared.push(asked.left(reason.to_string())),
        }
    }
    out.differences
        .sort_by(|a, b| (a.what, &a.repo, &a.place).cmp(&(b.what, &b.repo, &b.place)));
    out
}

impl Asked<'_> {
    /// Where the call goes when a rule and the app's own server both take it: only when both ways
    /// end at the same address of the same server.
    fn whoever_comes_first(&self, target: Target, servers: &[Server<'_>]) -> Target {
        let Some(own) = &self.or_own else {
            return target;
        };
        match &target {
            Target::Server {
                server, prefixes, ..
            } if servers[*server].repo == self.repo
                && prefixes
                    .iter()
                    .any(|p| self.parts.below(p).is_the_same(own)) =>
            {
                target
            }
            _ => Target::NotKnown(reasons::RULE_OR_OWN),
        }
    }

    /// This call as one that is left over, for a reason.
    fn left(&self, reason: String) -> NotCompared {
        NotCompared {
            repo: self.repo.to_string(),
            place: self.call.place.clone(),
            reason,
        }
    }
}

/// The bases on which more than half of at least [`STOP_FROM`] calls find no address. None of the
/// calls there is believed, the ones that fit neither: the app is likely pointed elsewhere. A
/// file, and an address the server hands on, say nothing about that.
fn stopped_bases<'a>(
    calls: &[Asked<'a>],
    servers: &[Server<'_>],
    targets: &[Target],
) -> BTreeSet<(&'a str, &'a Base)> {
    let mut counts: BTreeMap<(&str, &Base), (usize, usize)> = BTreeMap::new();
    for (asked, target) in calls.iter().zip(targets) {
        let Target::Server {
            server, prefixes, ..
        } = target
        else {
            continue;
        };
        let server = &servers[*server];
        let through = asked.through.map(|rule| &rule.place);
        let wholes: Vec<Parts> = prefixes.iter().map(|p| asked.parts.below(p)).collect();
        let found =
            wholes.iter().any(|w| server.finds(w)) || server.knows_behind_a_prefix(&asked.parts);
        let handed_on = wholes.iter().any(|w| server.hands_on(w, through));
        if !found && (asked.parts.names_a_file() || handed_on) {
            continue;
        }
        let (all, missing) = counts.entry((asked.repo, asked.base)).or_default();
        *all += 1;
        *missing += usize::from(!found);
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
    shown_too_by: Option<usize>,
}

impl Pair<'_> {
    fn compare(&self, prefixes: &[Parts], out: &mut Comparison) -> Ended {
        let mut wholes = prefixes.iter().map(|p| self.asked.parts.below(p));
        let Some(whole) = wholes.find(|w| self.server.finds(w)) else {
            return self.missing(prefixes, out);
        };
        let Some(method) = self.asked.call.method.get() else {
            return Ended::NotCompared(reasons::METHOD_AT_RUN_TIME);
        };
        let exact: Vec<&Answer<'_>> = self
            .server
            .answers
            .iter()
            .filter(|a| fits(&whole, &a.parts, Hole::OneValue))
            .collect();
        if exact.is_empty() {
            return Ended::NotCompared(reasons::PARTLY_AT_RUN_TIME);
        }
        let answering: Vec<(Parts, &Answer<'_>)> = exact
            .iter()
            .filter(|a| answers_method(a, method))
            .map(|a| (a.parts.clone(), *a))
            .collect();
        if answering.is_empty() {
            return self.other_method(&whole, method, &exact, out);
        }

        // `/{}/orders` fits `/orders/{}`, and nothing says that it is that one.
        if !answering.iter().any(|(own, _)| shows_it_means(&whole, own)) {
            return Ended::NotCompared(reasons::PARTLY_AT_RUN_TIME);
        }

        let mut left_out: Vec<&'static str> = Vec::new();
        match most_exact(&whole, &answering) {
            None => left_out.push(reasons::SEVERAL_FIT),
            Some(answer) if answer.parts.is_catch_all() => left_out.push(reasons::CATCH_ALL),
            Some(answer) => {
                // The address the call means may be one the list does not hold.
                match self.server.gap {
                    Some(gap) if meets_a_parameter(&whole, &answer.parts) => left_out.push(gap),
                    _ => {
                        let names = fields::compare(self.asked.call, answer.route);
                        left_out = names.left_out;
                        if answer.route.method.get().is_none() {
                            left_out.push(reasons::METHOD_NOT_SHOWN);
                        }
                        for lacking in names.lacking {
                            out.differences.push(Difference {
                                other_spelling: lacking.other_spelling,
                                other_level: lacking.other_level,
                                whole_moved: lacking.whole_moved,
                                ..self.difference(lacking.what, Some(answer), lacking.names)
                            });
                        }
                    }
                }
            }
        }
        if left_out.is_empty() {
            out.fields_compared += 1;
        } else {
            out.fields_not_compared
                .push(self.asked.left(left_out.join("; ")));
        }
        Ended::Compared
    }

    /// The server has the address, and none of the `exact` ones takes the method.
    fn other_method(
        &self,
        whole: &Parts,
        method: &str,
        exact: &[&Answer<'_>],
        out: &mut Comparison,
    ) -> Ended {
        if matches!(method, "HEAD" | "OPTIONS") {
            return Ended::NotCompared(reasons::ANSWERED_BY_ITSELF);
        }
        let mut may_mean = self
            .server
            .answers
            .iter()
            .filter(|a| fits(whole, &a.parts, Hole::Anything));
        if may_mean.any(|a| answers_method(a, method)) {
            return Ended::NotCompared(reasons::PARTLY_AT_RUN_TIME);
        }
        if exact.iter().any(|a| a.parts.is_catch_all()) {
            return Ended::NotCompared(reasons::CATCH_ALL);
        }
        if let Some(why) = self
            .may_be_answered_elsewhere(std::slice::from_ref(whole), |a| answers_method(a, method))
        {
            return Ended::NotCompared(why);
        }
        let meant: Vec<&Answer<'_>> = exact
            .iter()
            .filter(|a| shows_it_means(whole, &a.parts))
            .copied()
            .collect();
        // The one the call most likely means, so that the row can name it.
        let near = |a: &&&Answer<'_>| {
            let own = a.route.method.get().map(String::as_str);
            methods::fits(method, own.unwrap_or_default()).unwrap_or(usize::MAX)
        };
        let Some(first) = meant.iter().min_by_key(near) else {
            return Ended::NotCompared(reasons::PARTLY_AT_RUN_TIME);
        };
        let methods: BTreeSet<&String> =
            meant.iter().filter_map(|a| a.route.method.get()).collect();
        out.differences.push(self.difference(
            What::WrongMethod,
            Some(first),
            methods.into_iter().cloned().collect(),
        ));
        Ended::Compared
    }

    /// Why something the lists do not show may answer the call, for an address that seems missing
    /// or a method that seems wrong. `takes` says which address of another server would do.
    fn may_be_answered_elsewhere(
        &self,
        wholes: &[Parts],
        takes: impl Fn(&Answer<'_>) -> bool,
    ) -> Option<&'static str> {
        if let Some(gap) = self.server.gap {
            return Some(gap);
        }
        let through = self.asked.through.map(|rule| &rule.place);
        if self.asked.may_be_sent_on || wholes.iter().any(|w| self.server.hands_on(w, through)) {
            return Some(reasons::REWRITTEN);
        }
        let own = &self.asked.parts;
        let mut others = self.servers.iter().filter(|s| s.repo != self.server.repo);
        let has_it = |other: &Server<'_>| {
            other.answers.iter().filter(|a| takes(a)).any(|a| {
                let fits_it = |whole: &Parts| fits(whole, &a.parts, Hole::OneValue);
                a.parts.shows_a_word() && (fits_it(own) || wholes.iter().any(fits_it))
            }) || other.prefixes.iter().any(|p| {
                let whole = own.below(p);
                other.knows(&whole)
                    && other
                        .answers
                        .iter()
                        .any(|a| takes(a) && fits(&whole, &a.parts, Hole::OneValue))
            })
        };
        if others.clone().any(has_it) {
            return Some(reasons::AT_ANOTHER_SERVER);
        }
        others
            .any(|s| s.gap.is_some())
            .then_some(reasons::GAP_ELSEWHERE)
    }

    /// The server has no such address. It is reported only when the address lies in a part this
    /// server owns and nothing else in the lists may answer it.
    fn missing(&self, prefixes: &[Parts], out: &mut Comparison) -> Ended {
        let wholes: Vec<Parts> = prefixes.iter().map(|p| self.asked.parts.below(p)).collect();
        if let Some(why) = self.may_be_answered_elsewhere(&wholes, |_| true) {
            return Ended::NotCompared(why);
        }
        if self.asked.parts.names_a_file() {
            return Ended::NotCompared(reasons::NAMES_A_FILE);
        }
        if self.server.knows_behind_a_prefix(&self.asked.parts) {
            return Ended::NotCompared(reasons::OTHER_PREFIX);
        }
        let owned = |begins: fn(&Parts, &Parts) -> bool| {
            let answers = &self.server.answers;
            wholes
                .iter()
                .all(|whole| answers.iter().any(|a| begins(whole, &a.parts)))
        };
        if !owned(Parts::begins_like) {
            return Ended::NotCompared(reasons::NOT_ITS_PART);
        }
        // `/api` alone does not make the app's own server the owner. When the other calls show it,
        // the doubt stays, as for any server that was only worked out.
        let sure = self.worked_out_from.is_none() && owned(Parts::begins_with_the_same_word);
        let worked_out_from = self.worked_out_from.or(self.shown_too_by);
        if !sure && worked_out_from.is_none() {
            return Ended::NotCompared(reasons::NOT_ITS_PART);
        }
        let closest = wholes.first().and_then(|w| closest(w, self.server));
        out.differences.push(Difference {
            worked_out_from: worked_out_from.filter(|_| !sure),
            ..self.difference(What::MissingAddress, closest, Vec::new())
        });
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
            other_spelling: Vec::new(),
            other_level: Vec::new(),
            whole_moved: false,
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
