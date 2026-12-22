//! The servers of a repository: each served app with everything mounted on it.

use std::collections::HashSet;

use super::before::{holds, MAX_IN_FRONT, MAX_LOOKED_AT};
use super::effects::Effect;
use super::forms::is_router_parameter;
use super::served::only_in_development;
use super::{member_of, Key, Kind, Made, Registration, Routers, Server, What, VERBS};
use crate::client_server::limits::{MAX_FOLLOW, MAX_MOUNTS, MAX_ROUTES, MAX_VISITS};
use crate::client_server::server::middleware::front::{front, hands_same_request};
use crate::client_server::server::middleware::Changes;
use crate::client_server::server::packages::Packages;
use crate::client_server::server::pattern::Pattern;
use crate::client_server::server::reply::Style;
use crate::client_server::server::{OpenReason, Opening};
use crate::client_server::syntax::{At, Value};
use crate::client_server::Place;
use crate::extract::resolver::directory_of;

impl<'s> Routers<'_, 's> {
    /// The servers, one for each package that has a served app, with those routers left out that
    /// `used` already serves inside another framework.
    pub(crate) fn servers(&self, packages: &Packages, used: &HashSet<Key<'s>>) -> Vec<Server> {
        let mut servers: Vec<Server> = Vec::new();
        let mut reached: HashSet<Key<'s>> = used.clone();
        let mut children: HashSet<Key<'s>> = HashSet::new();
        for calls in self.calls.values() {
            for call in calls {
                children.extend(self.children_of(call));
            }
        }
        let mut roots: Vec<(&Key<'s>, &Made)> = self
            .made
            .iter()
            .filter(|(key, made)| {
                let is_root = made.is_app || self.served.contains(*key);
                is_root && !children.contains(*key) && !used.contains(*key)
            })
            .collect();
        roots.sort_by_key(|(key, _)| *key);
        for (key, made) in roots {
            let folder = packages
                .folder_of(self.program.path(key.at.file))
                .to_string();
            let i = match servers.iter().position(|s| s.folder == folder) {
                Some(i) => i,
                None => {
                    servers.push(Server::new(made.kind, &folder));
                    servers.len() - 1
                }
            };
            self.walk(key, made.kind, &mut servers[i], &mut reached);
        }
        // What is registered and reaches no served app belongs to a server all the same.
        let mut lost: Vec<At> = self.unread.clone();
        for (key, calls) in &self.calls {
            let registers = calls.iter().any(|c| self.registers(c));
            let hinted = match (&key.param, self.made.get(key)) {
                (None, made) => made.is_some(),
                (Some(_), _) => self.is_router_parameter(key),
            };
            if registers && hinted && !reached.contains(key) {
                lost.push(calls.first().map_or(key.at, |c| c.call));
            }
        }
        lost.sort();
        for at in lost {
            let path = self.program.path(at.file);
            // Create React App gives its own development server to this file.
            if path.ends_with("src/setupProxy.js") || path.ends_with("src/setupProxy.ts") {
                continue;
            }
            let folder = packages.folder_of(path);
            let opening = Opening::new(
                Pattern::default(),
                OpenReason::NotRead,
                Some(Place::of(self.program, at)),
            );
            match servers.iter_mut().find(|s| s.folder == folder) {
                Some(server) => {
                    server.opens.push(opening);
                    // One with an address of its own leaves the other routes alone.
                    let is_route = member_of(self.program, at)
                        .is_some_and(|(_, member)| VERBS.contains(&member));
                    if !is_route {
                        server.changes.push((Pattern::default(), Changes::ALL));
                    }
                }
                None => {
                    // The package names no framework: `cache.get("/x", load)` is no server.
                    let kind = packages.of(path).and_then(|p| {
                        [Kind::Express, Kind::Fastify, Kind::Hono]
                            .into_iter()
                            .find(|k| p.uses.contains(&k.name().to_lowercase()))
                    });
                    let known = self.made.keys().any(|k| k.at.file == at.file);
                    if let Some(kind) = kind.or(known.then_some(Kind::Express)) {
                        let mut server = Server::new(kind, folder);
                        server.opens.push(opening);
                        servers.push(server);
                    }
                }
            }
        }
        for server in &mut servers {
            server.settle();
        }
        servers
    }

    /// The functions that get each request before a server does and that are not shown to hand
    /// it on as it came.
    pub(crate) fn raw_servers(&self) -> Vec<At> {
        let program = self.program;
        let shows_all = |function: &At| {
            let hands_on = |call: At| {
                self.hands_to_server(call) && hands_same_request(program, *function, call)
            };
            let front = front(program, *function, Style::Express, &hands_on);
            front.hidden.is_none() && !front.answers
        };
        self.raw
            .iter()
            .copied()
            .filter(|function| !shows_all(function))
            .chain(self.listened.iter().copied())
            .collect()
    }

    /// `app(req, res)`, and `handle(req, res)` of a Next.js app.
    fn hands_to_server(&self, call: At) -> bool {
        let program = self.program;
        let called = program.module(call.file).and_then(|m| {
            Some(At {
                file: call.file,
                node: m.tree.child(call.node, "function")?,
            })
        });
        called.is_some_and(|called| {
            let of_next = match program.value(called) {
                Value::Code(made) => {
                    member_of(program, made).is_some_and(|(_, m)| m == "getRequestHandler")
                }
                _ => false,
            };
            of_next || self.view(called, MAX_FOLLOW).is_some()
        })
    }

    /// The routes of a Hono app that another server hands its requests to.
    pub(crate) fn inside(&self, app: At, used: &mut HashSet<Key<'s>>) -> Option<Server> {
        let view = self.view(app, MAX_FOLLOW)?;
        let made = self.made.get(&view.key)?;
        let mut server = Server::new(made.kind, directory_of(self.program.path(app.file)));
        self.walk(&view.key, made.kind, &mut server, used);
        server.settle();
        Some(server)
    }

    fn registers(&self, call: &Registration<'s>) -> bool {
        match call.what {
            What::Member(name) => {
                VERBS.contains(&name)
                    || matches!(
                        name,
                        "use" | "route" | "register" | "on" | "openapi" | "mount"
                    )
            }
            What::Hands(_) | What::Lost => false,
        }
    }

    pub(super) fn is_router_parameter(&self, key: &Key<'s>) -> bool {
        is_router_parameter(self.program, key)
    }

    fn children_of(&self, call: &Registration<'s>) -> Vec<Key<'s>> {
        let mut found = Vec::new();
        match &call.what {
            What::Hands(key) => found.push(key.clone()),
            What::Member("use" | "route" | "register") => {
                if let Some(module) = self.program.module(call.call.file) {
                    for node in module.arguments(call.call.node) {
                        let at = At {
                            file: call.call.file,
                            node,
                        };
                        found.extend(self.view(at, MAX_FOLLOW).map(|v| v.key));
                    }
                }
            }
            _ => {}
        }
        found
    }

    /// Join everything below `root` into `server`.
    fn walk(
        &self,
        root: &Key<'s>,
        kind: Kind,
        server: &mut Server,
        reached: &mut HashSet<Key<'s>>,
    ) {
        let start = (root.clone(), kind, Pattern::default(), 0usize, Vec::new());
        let mut open: Vec<(_, _, _, _, Vec<(Pattern, At)>)> = vec![start];
        if kind == Kind::Express && self.changes_express {
            server.changes.push((Pattern::default(), Changes::ALL));
        }
        let mut visits = 0;
        let mut left = MAX_LOOKED_AT;
        while let Some((key, kind, prefix, depth, fronts)) = open.pop() {
            reached.insert(key.clone());
            visits += 1;
            if visits > MAX_VISITS || depth > MAX_MOUNTS {
                server
                    .opens
                    .push(Opening::new(prefix, OpenReason::NotRead, None));
                continue;
            }
            for effect in self.unread_uses(&key, kind) {
                match effect {
                    Effect::Open { below, why, at } => {
                        let place = at.map(|at| Place::of(self.program, at));
                        server
                            .opens
                            .push(Opening::new(prefix.join(&below), why, place));
                    }
                    Effect::Changed { below, changes } => {
                        server.changes.push((prefix.join(&below), changes));
                    }
                    Effect::Route(_) | Effect::Mount { .. } => {}
                }
            }
            let calls = self.calls.get(&key).map_or(&[][..], Vec::as_slice);
            let mut own: Vec<(&Registration<'s>, Pattern, At)> = Vec::new();
            for call in calls {
                let more = self.all_in_front(call, kind, &mut left).into_iter();
                own.extend(more.map(|(below, at)| (call, prefix.join(&below), at)));
                if left == 0 || own.len() + fronts.len() > MAX_IN_FRONT {
                    own.truncate(MAX_IN_FRONT);
                    let place = Some(Place::of(self.program, call.call));
                    let opening = Opening::new(prefix.clone(), OpenReason::NotRead, place);
                    server.opens.push(opening);
                    break;
                }
            }
            for call in calls {
                let prefix = prefix.join(&call.view.prefix);
                let earlier = own.iter().filter(|(f, _, _)| self.precedes(f, call, kind));
                let mut fronts = fronts.clone();
                fronts.extend(earlier.map(|(_, below, at)| (below.clone(), *at)));
                fronts.truncate(MAX_IN_FRONT);
                let for_developers = only_in_development(self.program, call.call);
                for effect in self.effects(call, kind) {
                    match effect {
                        Effect::Changed { .. } | Effect::Open { .. } if for_developers => {}
                        Effect::Changed { below, changes } => {
                            server.changes.push((prefix.join(&below), changes));
                        }
                        Effect::Route(mut route) => {
                            if server.routes.len() >= MAX_ROUTES {
                                server.over_limit += 1;
                                continue;
                            }
                            route.pattern = prefix.join(&route.pattern);
                            let below = |b: &Pattern| route.pattern.may_lie_below(b);
                            let before = fronts.iter().filter(|(b, _)| below(b));
                            route.in_front = before
                                .map(|(_, at)| *at)
                                .filter(|at| !holds(self.program, route.call, *at))
                                .collect();
                            server.routes.push(route);
                        }
                        Effect::Mount { below, child } => {
                            let kind = self.made.get(&child).map_or(kind, |m| m.kind);
                            let below = prefix.join(&below);
                            open.push((child, kind, below, depth + 1, fronts.clone()));
                        }
                        Effect::Open { below, why, .. } => server.opens.push(Opening::new(
                            prefix.join(&below),
                            why,
                            Some(Place::of(self.program, call.call)),
                        )),
                    }
                }
            }
        }
    }
}
