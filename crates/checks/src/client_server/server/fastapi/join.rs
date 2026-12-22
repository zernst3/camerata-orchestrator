//! The routers of FastAPI joined from the app downwards, with what is changed on the way.

use std::collections::{BTreeMap, HashSet};

use super::audit::Set;
use super::python::{Found, PyAt};
use super::{FastApp, Key, Reading, Registration, What, VERBS};
use crate::client_server::limits::{MAX_CHANGED_PATHS, MAX_MOUNTS, MAX_ROUTES, MAX_VISITS};
use crate::client_server::server::middleware::Changes;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::{OpenReason, Opening};
use crate::client_server::Place;

impl<'s> Reading<'_, 's> {
    /// Join everything below `root` into `app`.
    pub(super) fn walk(&self, root: PyAt, app: &mut FastApp, reached: &mut HashSet<Key>) {
        let mut open = vec![((root, None), Pattern::default(), 0usize)];
        let mut visits = 0;
        while let Some((key, above, depth)) = open.pop() {
            reached.insert(key);
            visits += 1;
            if visits > MAX_VISITS || depth > MAX_MOUNTS {
                app.open(above, None);
                continue;
            }
            let mut starts = vec![above.clone()];
            if key.1.is_none() {
                starts = self.start(key.0, &above, app);
            }
            for above in starts {
                for registration in self.calls.get(&key).into_iter().flatten() {
                    self.effect(registration, &above, depth, app, &mut open, reached);
                }
            }
        }
    }

    /// Every router below `key` belongs to the app that is read.
    pub(super) fn reach(&self, key: Key, reached: &mut HashSet<Key>) {
        let mut open = vec![key];
        while let Some(key) = open.pop() {
            if !reached.insert(key) {
                continue;
            }
            for registration in self.calls.get(&key).into_iter().flatten() {
                match &registration.what {
                    What::Hands(child) => open.push(*child),
                    What::Member("include_router") => {
                        let child = self.argument(registration.call, 0, "router");
                        open.extend(child.and_then(|r| self.view(r)));
                    }
                    _ => {}
                }
            }
        }
    }

    /// The prefixes a router or an app stands at by itself, with the pages an app adds.
    pub(super) fn start(&self, made: PyAt, above: &Pattern, app: &mut FastApp) -> Vec<Pattern> {
        let place = || Some(self.place(made));
        let Some(module) = self.python.module(made.file) else {
            return Vec::new();
        };
        let below = if self.made.get(&made) == Some(&false) {
            above.join(&self.prefix(made).pattern)
        } else {
            above.clone()
        };
        app.set(&below, self.set(made), place());
        if self.is_own_class(made) {
            app.lost(&below, place());
        }
        if self.made.get(&made) == Some(&false) {
            let own = self.prefix(made);
            let all = above.join(&own.pattern);
            if own.whole {
                return vec![all];
            }
            app.open(all, place());
            return Vec::new();
        }
        let page = |name: &str| {
            module.keyword(made.node, name).map(|node| PyAt {
                file: made.file,
                node,
            })
        };
        let is_none = |at: &PyAt| self.python.kind(*at) == "none";
        let has_description = !page("openapi_url").is_some_and(|p| is_none(&p));
        for (name, standard) in [
            ("openapi_url", "openapi.json"),
            ("docs_url", "docs"),
            ("redoc_url", "redoc"),
        ] {
            let given = page(name);
            if !has_description || given.is_some_and(|p| is_none(&p)) {
                continue;
            }
            // One whose address is not shown is taken at its usual one: it is a page for people.
            let own = given.map(|p| self.shown(Some(p))).filter(|s| s.whole);
            let own = own.map_or_else(|| text(standard), |s| s.pattern);
            app.open(above.join(&own), place());
        }
        // Behind a proxy an app answers below its root path as well (read 2026-12-22 on
        // https://fastapi.tiangolo.com/advanced/behind-a-proxy/).
        let mut starts = vec![above.clone()];
        if let Some(root) = page("root_path") {
            let root = self.shown(Some(root));
            if root.whole && !root.pattern.0.is_empty() {
                starts.push(above.join(&root.pattern));
            } else if !root.whole {
                app.open(above.clone(), place());
            }
        }
        starts
    }

    pub(super) fn effect(
        &self,
        registration: &Registration<'s>,
        above: &Pattern,
        depth: usize,
        app: &mut FastApp,
        open: &mut Vec<(Key, Pattern, usize)>,
        reached: &mut HashSet<Key>,
    ) {
        let call = registration.call;
        let place = || Some(self.place(call));
        let name = match &registration.what {
            What::Hands(key) => return open.push((*key, above.clone(), depth + 1)),
            What::Lost => return app.lost(above, place()),
            What::Metrics => {
                let given = self.python.module(call.file).and_then(|m| {
                    m.keyword(call.node, "endpoint").map(|node| PyAt {
                        file: call.file,
                        node,
                    })
                });
                let own = given.map_or_else(|| text("metrics"), |g| self.shown(Some(g)).pattern);
                return app.open(above.join(&own), place());
            }
            What::Member(name) => *name,
        };
        match name {
            "include_router" => {
                let prefix = self.prefix(call);
                let below = above.join(&prefix.pattern);
                app.set(&below, self.set(call), place());
                let child = self.argument(call, 0, "router").and_then(|r| self.view(r));
                match child {
                    Some(child) if prefix.whole => open.push((child, below, depth + 1)),
                    child => {
                        app.open(below, place());
                        // Its addresses are not known, but where they belong is.
                        if let Some(child) = child {
                            self.reach(child, reached);
                        }
                    }
                }
            }
            "mount" => {
                let path = self.shown(self.argument(call, 0, "path"));
                let below = above.join(&path.pattern);
                let mounted = self.argument(call, 1, "app");
                if mounted.is_some_and(|m| self.serves_files(m)) {
                    return;
                }
                match mounted.and_then(|a| self.view(a)) {
                    Some(child @ (_, None)) if path.whole => open.push((child, below, depth + 1)),
                    _ => app.open(below, place()),
                }
            }
            "middleware" | "add_middleware" => match self.in_front(call, name) {
                Some(changes) => app.changes.push((above.clone(), changes, false)),
                None => app.lost(above, place()),
            },
            // `app.frontend("/", directory="dist")` serves files after every route (read
            // 2026-12-22 on https://github.com/fastapi/fastapi/blob/master/fastapi/applications.py).
            "frontend"
            | "websocket"
            | "websocket_route"
            | "add_api_websocket_route"
            | "add_websocket_route"
            | "on_event"
            | "add_event_handler"
            | "exception_handler"
            | "add_exception_handler"
            | "openapi"
            | "setup"
            | "url_path_for" => {}
            name if VERBS.contains(&name)
                || matches!(name, "api_route" | "route" | "add_api_route" | "add_route") =>
            {
                self.route(call, name, above, app);
            }
            _ => app.lost(above, place()),
        }
    }

    /// `StaticFiles(directory="static")` serves files and answers no other address, as
    /// `express.static` does.
    pub(super) fn serves_files(&self, mounted: PyAt) -> bool {
        let Found::Code(made) = self.python.value(mounted) else {
            return false;
        };
        let function = self
            .python
            .module(made.file)
            .and_then(|m| m.tree.child(made.node, "function"));
        function.is_some_and(|node| {
            let callee = PyAt {
                file: made.file,
                node,
            };
            matches!(self.python.value(callee), Found::Package(_, path)
                if path.last() == Some(&"StaticFiles"))
        })
    }
}

impl FastApp {
    pub(super) fn open(&mut self, below: Pattern, place: Option<Place>) {
        if self.opens.len() < MAX_ROUTES {
            self.opens
                .push(Opening::new(below, OpenReason::NotRead, place));
        }
    }

    /// Something that is not known happens to what stands at `below`.
    pub(super) fn lost(&mut self, below: &Pattern, place: Option<Place>) {
        self.open(below.clone(), place);
        self.changes.push((below.clone(), Changes::ALL, true));
    }

    pub(super) fn set(&mut self, below: &Pattern, set: Set, place: Option<Place>) {
        if set.opens {
            self.open(below.clone(), place);
        }
        self.changes
            .push((below.clone(), set.changes, set.asks_more));
    }

    /// Change the addresses from the one at `first` on.
    pub(super) fn apply_changes(&mut self, first: usize) {
        // One entry for each path, so the work stays small when many calls change the same one.
        let mut all: BTreeMap<Pattern, (Changes, bool)> = BTreeMap::new();
        for (below, changes, asks_more) in std::mem::take(&mut self.changes) {
            if changes == Changes::default() && !asks_more {
                continue;
            }
            // With too many paths to look at, everything may be changed.
            let (below, changes, asks_more) = if all.len() < MAX_CHANGED_PATHS {
                (below, changes, asks_more)
            } else {
                (Pattern::default(), Changes::ALL, true)
            };
            let known = all.entry(below).or_default();
            known.0 = known.0.and(changes);
            known.1 |= asks_more;
        }
        for route in self.routes.iter_mut().skip(first) {
            for (below, (changes, asks_more)) in &all {
                if route.pattern.may_lie_below(below) {
                    changes.apply(route);
                    route.needs.complete &= !asks_more;
                }
            }
        }
    }
}

fn text(one: &str) -> Pattern {
    Pattern(vec![Part::Text(one.to_string())])
}
