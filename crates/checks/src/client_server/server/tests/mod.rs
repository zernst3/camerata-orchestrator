//! The server side, framework by framework. Every shape that registers an address has a twin
//! that registers none, and every shape that is not read must open the server there.

mod bounds;
mod cases;
mod every_step;
mod express;
mod fastify;
mod fields;
mod hono;
mod methods;
mod next;
mod on_the_way;
mod ports;
mod services;

use crate::arch_checker::RepoView;
use crate::client_server::server::{Methods, Route, ServerSide, Service};
use crate::client_server::server_routes;

pub(super) fn side(files: &[(&str, &str)]) -> ServerSide {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    server_routes(&RepoView {
        spec: "acme/shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

pub(super) fn line(route: &Route) -> String {
    let methods = match &route.methods {
        Methods::Any => "ANY".to_string(),
        Methods::Of(names) => names.iter().cloned().collect::<Vec<_>>().join("|"),
        Methods::NotShown => "?".to_string(),
    };
    format!("{methods} {}", route.pattern.shown())
}

/// The routes and the openings of a service, sorted.
pub(super) fn lines(service: &Service) -> Vec<String> {
    let mut all: Vec<String> = service
        .routes
        .iter()
        .map(line)
        .chain(
            service
                .opens
                .iter()
                .map(|o| format!("open {}", o.below.shown())),
        )
        .collect();
    all.sort();
    all.dedup();
    all
}

/// The lines of the only service.
pub(super) fn only(files: &[(&str, &str)]) -> Vec<String> {
    let side = side(files);
    assert_eq!(side.services.len(), 1, "{side:#?}");
    lines(&side.services[0])
}

/// The lines of a server in one file.
pub(super) fn one(source: &str) -> Vec<String> {
    only(&[("server.ts", source)])
}

/// The only route of a server in one file.
pub(super) fn route(files: &[(&str, &str)]) -> Route {
    let side = side(files);
    let routes: Vec<&Route> = side.services.iter().flat_map(|s| &s.routes).collect();
    assert_eq!(routes.len(), 1, "{side:#?}");
    routes[0].clone()
}
