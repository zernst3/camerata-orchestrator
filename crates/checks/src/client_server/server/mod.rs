//! The server side: every server of the repository with the addresses it answers.
//!
//! The unit is the service and never the repository (#1665): a server belongs to the package it
//! is in, and a call is later compared with the one service it is proven to go to. A part of a
//! server that is not read makes the service open there, so a missing registration can never look
//! like a missing address.

pub(crate) mod exits;
pub(crate) mod fastapi;
pub(crate) mod guard;
pub(crate) mod handler;
mod in_front;
pub(crate) mod middleware;
pub(crate) mod nest;
pub(crate) mod next;
pub mod others;
pub(crate) mod packages;
pub mod pattern;
mod ports;
mod refusals;
pub(crate) mod reply;
pub(crate) mod routers;
pub(crate) mod supabase;

#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashSet};

use self::middleware::Changes;
use self::others::OtherServer;
use self::packages::Packages;
use self::pattern::Pattern;
use self::routers::Routers;
use super::address::Base;
use super::fields::Fields;
use super::syntax::{Program, Unread};
use super::Place;

/// The framework a service is written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Framework {
    NextJs,
    Express,
    Fastify,
    Hono,
    Nest,
    FastApi,
    Supabase,
}

impl Framework {
    /// Whether any JavaScript file of the package may add an address, whatever its name.
    fn registers_by_calls(self) -> bool {
        matches!(
            self,
            Framework::Express | Framework::Fastify | Framework::Hono | Framework::Nest
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Framework::NextJs => "Next.js",
            Framework::Express => "Express",
            Framework::Fastify => "Fastify",
            Framework::Hono => "Hono",
            Framework::Nest => "Nest",
            Framework::FastApi => "FastAPI",
            Framework::Supabase => "Supabase functions",
        }
    }
}

/// The methods an address answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Methods {
    /// One function gets every method.
    Any,
    Of(BTreeSet<String>),
    /// The code does not show them.
    NotShown,
}

impl Methods {
    pub(crate) fn of<'m>(names: impl IntoIterator<Item = &'m str>) -> Self {
        Methods::Of(names.into_iter().map(str::to_string).collect())
    }
}

/// One address a service answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub pattern: Pattern,
    pub methods: Methods,
    pub place: Place,
    /// The fields the handler refuses a request without. For FastAPI these are the names of the
    /// body and of the query together.
    pub needs: Fields,
    /// The fields in the answer.
    pub gives: Fields,
}

impl Route {
    /// An address that exists though its handler is not read.
    pub(crate) fn unread_handler(pattern: Pattern, methods: Methods, place: Place) -> Self {
        Route {
            pattern,
            methods,
            place,
            needs: Fields::not_shown(),
            gives: Fields::not_shown(),
        }
    }
}

/// Why a service may answer more than the map lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OpenReason {
    /// A registration, a mount or a middleware the map does not read.
    NotRead,
    /// Addresses are rewritten while the app runs.
    Rewrites,
}

/// A part of a service that may answer more than the map lists: everything at and below a
/// pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub below: Pattern,
    /// First segments that are known to be left out: `/((?!api|_next).*)`.
    pub except: Vec<String>,
    pub why: OpenReason,
    /// The code that is not read.
    pub place: Option<Place>,
}

impl Opening {
    pub(crate) fn new(below: Pattern, why: OpenReason, place: Option<Place>) -> Self {
        Opening {
            below,
            except: Vec::new(),
            why,
            place,
        }
    }
}

/// Where a rewrite sends a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    /// A path of the same app, in the signs of the settings file.
    Inside(String),
    Outside,
    NotShown,
}

impl Destination {
    fn of(base: &Base) -> Option<Self> {
        match base {
            Base::SameOrigin => Some(Destination::Inside(String::new())),
            Base::Host(_) => Some(Destination::Outside),
            // A server of this repository or a setting: which one is not shown.
            _ => None,
        }
    }
}

/// `{ source, destination }` of the settings: a rewrite or a redirect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewrite {
    pub source: String,
    pub destination: Destination,
    /// It holds only for some requests (`has`, `missing`).
    pub conditional: bool,
    pub place: Place,
}

/// The folder an app runs below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BasePath {
    None,
    Known(String),
    NotShown,
}

/// Names one service of a map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServiceId(pub(crate) usize);

/// One server of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub id: ServiceId,
    /// More than one when a package mixes them, such as Next.js behind an Express server.
    pub frameworks: BTreeSet<Framework>,
    /// The folder of its package, empty for the top of the repository.
    pub folder: String,
    pub routes: Vec<Route>,
    pub opens: Vec<Opening>,
    pub rewrites: Vec<Rewrite>,
    pub base_path: BasePath,
    /// The ports the code or its scripts name.
    pub ports: BTreeSet<u16>,
    /// Routes past the limit.
    pub over_limit: usize,
}

/// Every server of the repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerSide {
    pub services: Vec<Service>,
    pub others: Vec<OtherServer>,
}

impl ServerSide {
    /// The service of `folder`, made when there is none yet.
    fn service(&mut self, folder: &str, framework: Framework) -> &mut Service {
        // A Python server and a JavaScript server are two servers, also in one folder.
        let is_python = framework == Framework::FastApi;
        let i = match self.services.iter().position(|s| {
            s.folder == folder && s.frameworks.contains(&Framework::FastApi) == is_python
        }) {
            Some(i) => i,
            None => {
                self.services.push(Service {
                    id: ServiceId(self.services.len()),
                    frameworks: BTreeSet::new(),
                    folder: folder.to_string(),
                    routes: Vec::new(),
                    opens: Vec::new(),
                    rewrites: Vec::new(),
                    base_path: BasePath::None,
                    ports: BTreeSet::new(),
                    over_limit: 0,
                });
                self.services.len() - 1
            }
        };
        let service = &mut self.services[i];
        service.frameworks.insert(framework);
        service
    }
}

/// Read the server side.
pub(crate) fn read(
    program: &Program<'_>,
    files: &[(String, String)],
    unread: &Unread,
    skipped: impl Fn(&str) -> bool,
) -> ServerSide {
    let packages = Packages::read(files);
    let mut side = ServerSide {
        services: Vec::new(),
        others: others::read(files, &packages, &skipped),
    };
    let routers = Routers::read(program);
    let mut used = HashSet::new();
    for app in next::read(program, unread, &packages, &routers, &mut used) {
        let service = side.service(&app.folder, Framework::NextJs);
        service.routes.extend(app.routes);
        service.opens.extend(app.opens);
        service.rewrites.extend(app.rewrites);
        service.base_path = app.base_path;
        service.over_limit += app.over_limit;
    }
    for functions in supabase::read(program, files, &skipped, &routers, &mut used) {
        let service = side.service(&functions.folder, Framework::Supabase);
        service.routes.extend(functions.routes);
        service.opens.extend(functions.opens);
        service.over_limit += functions.over_limit;
    }
    for server in routers.servers(&packages, &used) {
        let framework = match server.kind {
            routers::Kind::Express => Framework::Express,
            routers::Kind::Fastify => Framework::Fastify,
            routers::Kind::Hono => Framework::Hono,
        };
        let service = side.service(&server.folder, framework);
        service.routes.extend(server.routes);
        service.opens.extend(server.opens);
        service.over_limit += server.over_limit;
    }
    for app in nest::read(program, &packages) {
        let service = side.service(&app.folder, Framework::Nest);
        service.routes.extend(app.routes);
        service.opens.extend(app.opens);
        service.over_limit += app.over_limit;
    }
    // What gets each request before the server does may answer it or send it elsewhere.
    for function in routers.raw_servers() {
        let folder = packages.folder_of(program.path(function.file));
        let Some(service) = side.services.iter_mut().find(|s| s.folder == folder) else {
            continue;
        };
        service.opens.push(Opening::new(
            Pattern::default(),
            OpenReason::NotRead,
            Some(Place::of(program, function)),
        ));
        for route in &mut service.routes {
            Changes::ALL.apply(route);
        }
    }
    ports::read(program, &packages, &mut side);
    for app in fastapi::read(files, &skipped) {
        let service = side.service(&app.folder, Framework::FastApi);
        service.routes.extend(app.routes);
        service.opens.extend(app.opens);
        service.ports.extend(app.ports);
        service.over_limit += app.over_limit;
    }
    // A file that is not read, or only in part, may hold a registration.
    for (path, text) in files {
        if !unread.contains_key(path) {
            continue;
        }
        // The files of Next.js that matter have names of their own.
        let of_next = next::stands_in_front(path) || next::is_named(path, "next.config");
        if !of_next && !may_register(text) {
            continue;
        }
        let folder = packages.folder_of(path).to_string();
        let service = side.services.iter_mut().find(|s| {
            let has_router = s.frameworks.iter().any(|f| f.registers_by_calls());
            s.folder == folder && (of_next || has_router)
        });
        if let Some(service) = service {
            service.opens.push(Opening::new(
                Pattern::default(),
                OpenReason::NotRead,
                Some(Place::top(path)),
            ));
        }
    }
    side
}

/// Whether a file that could not be read whole may hold a part of a server made by calls.
fn may_register(text: &str) -> bool {
    [
        "express",
        "fastify",
        "hono",
        "@nestjs/",
        "Router",
        "router",
        ".use(",
        ".register(",
    ]
    .iter()
    .any(|word| text.contains(word))
}
