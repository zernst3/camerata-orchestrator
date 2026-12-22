//! The matching, case by case. Each planted fault has a twin that is the same code without it.

mod bounds;
mod not_compared;
mod pairs;
mod proofs;
mod whole_app;

use super::{Comparison, Outcome, Proof};
use crate::arch_checker::RepoView;
use crate::client_server::compare;

pub(super) fn held(files: &[(&str, &str)]) -> Comparison {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    let found = compare(
        &RepoView {
            spec: "acme/shop",
            files: &files,
        },
        true,
    );
    assert!(found.counts.adds_up(), "{:?}", found.counts);
    assert_eq!(found.results.len(), found.app.side.calls.len());
    found
}

pub(super) fn shown(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Fits { only_address, .. } => match only_address {
            Some(why) => format!("fits, {why}"),
            None => "fits".to_string(),
        },
        Outcome::Missing { .. } => "missing".to_string(),
        Outcome::WrongMethod { .. } => "wrong method".to_string(),
        Outcome::Outside => "outside".to_string(),
        Outcome::NotCompared(why) => why.to_string(),
    }
}

/// The outcome of each call, by place.
pub(super) fn outcomes(files: &[(&str, &str)]) -> Vec<String> {
    let found = held(files);
    found.results.iter().map(|r| shown(&r.outcome)).collect()
}

/// The proof of the first call.
pub(super) fn proof(files: &[(&str, &str)]) -> Option<Proof> {
    match held(files).results.first()?.outcome {
        Outcome::Fits { proof, .. }
        | Outcome::Missing { proof, .. }
        | Outcome::WrongMethod { proof, .. } => Some(proof),
        _ => None,
    }
}

/// The field names that are off for sure: needed and not sent, read and not given.
pub(super) fn fields_off(found: &Comparison) -> Vec<String> {
    let mut off = Vec::new();
    for result in &found.results {
        let Outcome::Fits {
            server,
            routes,
            only_address: None,
            ..
        } = &result.outcome
        else {
            continue;
        };
        let [route] = routes.as_slice() else {
            continue;
        };
        let call = &found.app.side.calls[result.call];
        let service = found.servers.services.iter().find(|s| s.id == *server);
        let route = &service.expect("a server of the map").routes[*route];
        if call.sent.complete && call.query.complete {
            let sent = |n: &&String| call.sent.names.contains(*n) || call.query.names.contains(*n);
            let left_out = route.needs.names.iter().filter(|n| !sent(n));
            off.extend(left_out.map(|n| format!("needs {n}")));
        }
        if route.gives.complete {
            let never = call.read.names.difference(&route.gives.names);
            off.extend(never.map(|n| format!("reads {n}")));
        }
    }
    off
}
