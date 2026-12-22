//! What becomes of each call.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::fit::{as_pattern, Hole};
use super::groups::fits_well;
use super::proof::{Goes, Map};
use super::rewrites::{self, Sent};
use super::{unused, Outcome, Proof, Reason};
use crate::client_server::address::{Address, Segment};
use crate::client_server::app::AppCall;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::{BasePath, Framework, Methods, OpenReason, ServerSide, Service};
use crate::client_server::syntax::Program;

/// The fewest calls the brake looks at.
const BRAKE_FROM: usize = 4;

struct Judge<'a> {
    map: Map<'a>,
    /// The whole repository was given.
    whole: bool,
}

/// The routes an address fits.
struct Found<'p> {
    path: &'p [Segment],
    /// With each value as one segment.
    routes: BTreeSet<usize>,
    /// With each value as anything.
    may_answer: BTreeSet<usize>,
}

/// One outcome for each call.
pub(super) fn all(
    program: &Program<'_>,
    files: &[(String, String)],
    calls: &[AppCall],
    servers: &ServerSide,
    whole: bool,
    steps: &mut u64,
) -> Vec<Outcome> {
    let judge = Judge {
        map: Map::new(program, files, servers, calls, steps),
        whole,
    };
    let mut outcomes: Vec<Outcome> = calls.iter().map(|call| judge.call(call, steps)).collect();
    let unused: OnceCell<HashSet<String>> = OnceCell::new();
    for (call, outcome) in calls.iter().zip(&mut outcomes) {
        let is_problem = matches!(
            outcome,
            Outcome::Missing { .. } | Outcome::WrongMethod { .. }
        );
        if is_problem
            && unused
                .get_or_init(|| unused::files(program, files))
                .contains(&call.place.file)
        {
            *outcome = Outcome::NotCompared(Reason::NotUsed);
        }
    }
    judge.functions(calls, &mut outcomes);
    judge.brake(calls, &mut outcomes);
    outcomes
}

impl Judge<'_> {
    fn call(&self, call: &AppCall, steps: &mut u64) -> Outcome {
        let mut all: Vec<Outcome> = call
            .addresses
            .iter()
            .map(|address| self.address(call, address, steps))
            .collect();
        all.dedup();
        if all.len() <= 1 {
            return all
                .pop()
                .unwrap_or(Outcome::NotCompared(Reason::AddressAtRunTime));
        }
        // The code chooses between addresses. A problem has to hold for each of them.
        let all_missing = all.iter().all(|o| matches!(o, Outcome::Missing { .. }));
        if all_missing {
            return all.swap_remove(0);
        }
        let first_reason = all.iter().find_map(|o| match o {
            Outcome::NotCompared(why) => Some(*why),
            _ => None,
        });
        if let Some(why) = first_reason {
            return Outcome::NotCompared(why);
        }
        let fits = all.into_iter().find(|o| matches!(o, Outcome::Fits { .. }));
        match fits {
            Some(Outcome::Fits {
                server,
                routes,
                proof,
                ..
            }) => Outcome::Fits {
                server,
                routes,
                proof,
                only_address: Some(Reason::SeveralAddresses),
            },
            _ => Outcome::NotCompared(Reason::SeveralAddresses),
        }
    }

    fn address(&self, call: &AppCall, address: &Address, steps: &mut u64) -> Outcome {
        match self.map.follow(address, &call.place.file) {
            Goes::Outside => Outcome::Outside,
            Goes::To {
                service,
                path,
                proof,
            } => {
                let outcome = self.on_server(service, &path, proof, call, true, steps);
                self.with_slash(address, outcome)
            }
            Goes::Unknown(why) => Outcome::NotCompared(why),
            Goes::Base(_) => {
                self.only_fit(call, &address.path, steps)
                    .unwrap_or(Outcome::NotCompared(
                        self.map.no_server(Reason::BaseNotProven),
                    ))
            }
        }
    }

    /// Hono and Fastify tell `/orders` and `/orders/` apart, and the server in front of them often
    /// does not.
    fn with_slash(&self, address: &Address, outcome: Outcome) -> Outcome {
        let services = &self.map.servers.services;
        let tells_apart = |id| {
            let service = services.iter().find(|s| s.id == id);
            let known = [Framework::Hono, Framework::Fastify];
            service.is_some_and(|s| known.iter().any(|f| s.frameworks.contains(f)))
        };
        match outcome {
            Outcome::Fits {
                server,
                routes,
                proof,
                only_address: None,
            } if address.trailing_slash && tells_apart(server) => Outcome::Fits {
                server,
                routes,
                proof,
                only_address: Some(Reason::TrailingSlash),
            },
            outcome => outcome,
        }
    }

    /// A call whose base is not proven, when its path and method fit one server only.
    fn only_fit(&self, call: &AppCall, path: &[Segment], steps: &mut u64) -> Option<Outcome> {
        call.methods.as_ref()?;
        let mut found = Vec::new();
        for (i, service) in self.map.servers.services.iter().enumerate() {
            let is_functions = service.frameworks.contains(&Framework::Supabase);
            if is_functions || !fits_well(service, &self.map.trees[i], &[], path, steps) {
                continue;
            }
            let outcome = self.on_server(i, path, Proof::OnlyFit, call, false, steps);
            if matches!(outcome, Outcome::Fits { .. }) {
                found.push(outcome);
            }
        }
        match found.len() {
            0 => None,
            1 => found.pop(),
            _ => Some(Outcome::NotCompared(Reason::WhichServer)),
        }
    }

    fn on_server(
        &self,
        index: usize,
        path: &[Segment],
        proof: Proof,
        call: &AppCall,
        may_be_sent: bool,
        steps: &mut u64,
    ) -> Outcome {
        let service = &self.map.servers.services[index];
        let tree = &self.map.trees[index];
        let not = Outcome::NotCompared;
        let is_next = service.frameworks.contains(&Framework::NextJs);
        let (path, below_base) = match &service.base_path {
            _ if !is_next => (path, true),
            BasePath::None => (path, true),
            BasePath::NotShown => (path, false),
            BasePath::Known(base) => match without_base(path, base) {
                Some(rest) => (rest, true),
                None => (path, false),
            },
        };
        let Ok(may_answer) = tree.routes(path, Hole::AnyNumber, false, steps) else {
            return not(Reason::TooManySteps);
        };
        let sent = || {
            // The rules of the app, then those of its host.
            let own = rewrites::of_next(&service.rewrites, path);
            own.or_else(|| {
                let same_origin = proof == Proof::SameOrigin;
                let hosts = &self.map.hosts;
                same_origin.then(|| hosts.sends(&service.folder, path))?
            })
        };
        let opening = opening(service, path);
        if !may_answer.is_empty() {
            if !below_base {
                return not(Reason::BasePath);
            }
            let Ok(exact) = tree.routes(path, Hole::One, false, steps) else {
                return not(Reason::TooManySteps);
            };
            if exact.is_empty() {
                // It fits only when the value stands for several segments or for none.
                return Outcome::Fits {
                    server: service.id,
                    routes: may_answer.into_iter().collect(),
                    proof,
                    only_address: Some(Reason::SeveralAddresses),
                };
            }
            let found = Found {
                path,
                routes: exact,
                may_answer,
            };
            return self.fits(service, &found, proof, call, || {
                opening.or_else(|| sent().map(|_| Reason::Rewritten))
            });
        }
        match sent() {
            Some(Sent::Outside) => return Outcome::Outside,
            Some(Sent::To(to)) if may_be_sent => {
                return match self.on_server(index, &to, proof, call, false, steps) {
                    // A page for every other address is no answer to a call.
                    Outcome::Missing { .. } => not(Reason::Rewritten),
                    outcome => outcome,
                };
            }
            Some(_) => return not(Reason::Rewritten),
            None => {}
        }
        match tree.routes(path, Hole::AnyNumber, true, steps) {
            Err(_) => return not(Reason::TooManySteps),
            Ok(found) if !found.is_empty() => return not(Reason::OnlyLetterCase),
            Ok(_) => {}
        }
        if let Some(why) = opening {
            return not(why);
        }
        if !below_base {
            return not(Reason::BasePath);
        }
        let is_function = matches!(proof, Proof::Functions { .. });
        if !is_function && !owns_start(service, path) || is_function && !starts_with_text(path) {
            return not(Reason::OtherPart);
        }
        if may_be_a_file(path) {
            return not(Reason::MayBeAFile);
        }
        if !self.whole || service.over_limit > 0 {
            return not(Reason::NotWholeRepository);
        }
        Outcome::Missing {
            server: service.id,
            proof,
        }
    }

    /// The address is there: compare the method.
    fn fits(
        &self,
        service: &Service,
        at: &Found<'_>,
        proof: Proof,
        call: &AppCall,
        hidden: impl Fn() -> Option<Reason>,
    ) -> Outcome {
        // What follows the name of a Supabase function is a matter of the function.
        let Found {
            path,
            routes: found,
            may_answer,
        } = at;
        let is_functions = service.frameworks.contains(&Framework::Supabase);
        let is_catch_all = |i: &usize| !is_functions && service.routes[*i].pattern.is_catch_all();
        let mut routes: Vec<usize> = found.iter().copied().filter(|i| !is_catch_all(i)).collect();
        let fits = |routes: Vec<usize>, only_address| Outcome::Fits {
            server: service.id,
            routes,
            proof,
            only_address,
        };
        if routes.is_empty() {
            return fits(found.iter().copied().collect(), Some(Reason::CatchAll));
        }
        let pattern = |i: &usize| &service.routes[*i].pattern;
        // Next.js and Fastify take the address that is written out before one with a value. That
        // decides only for a call that is written out itself: `/orders/${id}` may be any of them.
        let is_text = |i: &usize| pattern(i).0.iter().all(|p| matches!(p, Part::Text(_)));
        let is_written = path.iter().all(|s| matches!(s, Segment::Text(_)));
        let written_first = |framework: Framework, routes: &mut Vec<usize>| {
            let only = service.frameworks.len() == 1 && service.frameworks.contains(&framework);
            if only && is_written && routes.iter().any(is_text) {
                routes.retain(is_text);
            }
        };
        // Next.js chooses the file first and the method after that.
        written_first(Framework::NextJs, &mut routes);
        let Some(methods) = &call.methods else {
            return fits(routes, Some(Reason::MethodAtRunTime));
        };
        let methods: Vec<String> = methods.iter().map(|m| m.to_ascii_uppercase()).collect();
        let answers = |i: &usize| match &service.routes[*i].methods {
            Methods::Any => true,
            Methods::Of(names) => methods
                .iter()
                .any(|m| names.contains(m) || matches!(m.as_str(), "HEAD" | "OPTIONS")),
            Methods::NotShown => false,
        };
        let is_not_shown = |i: &usize| service.routes[*i].methods == Methods::NotShown;
        let mut answering: Vec<usize> = routes.iter().copied().filter(answers).collect();
        if !answering.is_empty() {
            written_first(Framework::Fastify, &mut answering);
            let patterns: BTreeSet<&Pattern> = answering.iter().map(pattern).collect();
            let several = patterns.len() > 1 || routes.iter().any(is_not_shown);
            return fits(answering, several.then_some(Reason::SeveralAddresses));
        }
        if routes.iter().any(is_not_shown) {
            return fits(routes, Some(Reason::MethodsNotShown));
        }
        // Another part of the server may answer the method.
        if let Some(why) = hidden() {
            return fits(routes, Some(why));
        }
        if may_answer.iter().any(is_catch_all) {
            return fits(routes, Some(Reason::CatchAll));
        }
        // The value may be empty or hold several segments, and then another address answers.
        if may_answer
            .iter()
            .any(|i| !found.contains(i) && (answers(i) || is_not_shown(i)))
        {
            return fits(routes, Some(Reason::SeveralAddresses));
        }
        if !self.whole || service.over_limit > 0 {
            return fits(routes, Some(Reason::NotWholeRepository));
        }
        if proof == Proof::OnlyFit {
            return Outcome::NotCompared(self.map.no_server(Reason::BaseNotProven));
        }
        Outcome::WrongMethod {
            server: service.id,
            routes,
            proof,
        }
    }

    /// A function that is not in the folder may have been made in the dashboard. It counts as
    /// missing only when at least two others are there and they outnumber the missing ones.
    fn functions(&self, calls: &[AppCall], outcomes: &mut [Outcome]) {
        let name = |call: &AppCall| {
            let path = &call.addresses.first()?.path;
            let from = usize::from(path.first() == Some(&Segment::Text("functions".into()))) * 2;
            path.get(from).cloned()
        };
        let mut there = BTreeSet::new();
        let mut missing = BTreeSet::new();
        for (call, outcome) in calls.iter().zip(outcomes.iter()) {
            match outcome {
                Outcome::Fits {
                    proof: Proof::Functions { .. },
                    ..
                } => there.insert(name(call)),
                Outcome::Missing {
                    proof: Proof::Functions { .. },
                    ..
                } => missing.insert(name(call)),
                _ => continue,
            };
        }
        for outcome in outcomes {
            let is_missing = matches!(outcome, Outcome::Missing { .. });
            if let Outcome::Missing { proof, .. }
            | Outcome::Fits { proof, .. }
            | Outcome::WrongMethod { proof, .. } = outcome
            {
                if !matches!(proof, Proof::Functions { .. }) {
                    continue;
                }
                *proof = Proof::Functions {
                    others: there.len(),
                };
                if is_missing && (there.len() < 2 || there.len() <= missing.len()) {
                    *outcome = Outcome::NotCompared(Reason::FewFunctions);
                }
            }
        }
    }

    /// When most calls of an app fit nothing on a server that is not its own, the server was
    /// read wrongly and not the calls.
    fn brake(&self, calls: &[AppCall], outcomes: &mut [Outcome]) {
        let mut groups: BTreeMap<(usize, &str), (usize, usize)> = BTreeMap::new();
        let group = |call: &AppCall, outcome: &Outcome| {
            let (server, proof, is_missing) = match outcome {
                Outcome::Missing { server, proof } => (server, proof, true),
                Outcome::Fits { server, proof, .. }
                | Outcome::WrongMethod { server, proof, .. } => (server, proof, false),
                _ => return None,
            };
            let is_own = matches!(
                proof,
                Proof::SameOrigin | Proof::OnlyFit | Proof::Functions { .. }
            );
            let folder = self.map.packages.folder_of(&call.place.file);
            (!is_own).then_some(((server.0, folder), is_missing))
        };
        for (call, outcome) in calls.iter().zip(outcomes.iter()) {
            if let Some((key, is_missing)) = group(call, outcome) {
                let (all, missing) = groups.entry(key).or_default();
                *all += 1;
                *missing += usize::from(is_missing);
            }
        }
        for (call, outcome) in calls.iter().zip(outcomes.iter_mut()) {
            let Some((key, true)) = group(call, outcome) else {
                continue;
            };
            let (all, missing) = groups[&key];
            if all >= BRAKE_FROM && missing * 2 > all {
                *outcome = Outcome::NotCompared(Reason::MostDoNotFit);
            }
        }
    }
}

/// Why the server may answer more at this path than the map lists.
fn opening(service: &Service, path: &[Segment]) -> Option<Reason> {
    let asked = as_pattern(path);
    let first = match path.first() {
        Some(Segment::Text(text)) => Some(text),
        _ => None,
    };
    service
        .opens
        .iter()
        .filter(|open| {
            let is_left_out = first.is_some_and(|f| open.except.contains(f));
            !is_left_out && asked.may_lie_below(&open.below)
        })
        .map(|open| match open.why {
            OpenReason::NotRead => Reason::ServerNotRead,
            OpenReason::Rewrites => Reason::Rewritten,
        })
        .min()
}

fn without_base<'p>(path: &'p [Segment], base: &str) -> Option<&'p [Segment]> {
    let mut rest = path;
    for part in base.split('/').filter(|p| !p.is_empty()) {
        match rest.split_first() {
            Some((Segment::Text(text), more)) if text == part => rest = more,
            _ => return None,
        }
    }
    Some(rest)
}

/// Whether the server has an address with the same first word.
fn owns_start(service: &Service, path: &[Segment]) -> bool {
    let Some(Segment::Text(first)) = path.first() else {
        return false;
    };
    service.routes.iter().any(
        |route| matches!(route.pattern.0.first(), Some(Part::Text(t)) if t.eq_ignore_ascii_case(first)),
    )
}

fn starts_with_text(path: &[Segment]) -> bool {
    matches!(path.first(), Some(Segment::Text(_)))
}

/// `/data/list.json` may be a file of the app.
fn may_be_a_file(path: &[Segment]) -> bool {
    let last = match path.last() {
        Some(Segment::Text(text)) => text,
        Some(Segment::Hole { before }) => before,
        None => return false,
    };
    last.rsplit_once('.').is_some_and(|(_, ending)| {
        !ending.is_empty() && ending.len() <= 5 && ending.chars().all(|c| c.is_ascii_alphanumeric())
    })
}
