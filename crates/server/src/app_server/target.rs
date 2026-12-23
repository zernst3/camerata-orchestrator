//! Which server a call goes to (#1776).
//!
//! The app's own server is known when the call goes to the place the page came from and that
//! repository answers addresses. Every other base inside the app (a setting, a host of the
//! developer's machine) says nothing about which repository answers there, so the calls decide:
//! at least [`OTHERS`] other addresses on the same base fit one server, and they outnumber the
//! ones that don't.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_server::Base;

use super::fit::{fits, shares_a_word, Hole, Parts};
use super::pair::{reasons, Asked};
use super::servers::Server;

/// How many other addresses on a base must fit a server.
const OTHERS: usize = 3;

/// How deep a prefix that belongs to the base is looked for (`/api`, `/api/v1`).
const PREFIX_DEPTH: usize = 2;

/// Where a call goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// An address outside the app.
    Outside,
    /// The code does not show it, with the reason.
    NotKnown(&'static str),
    Server {
        /// Its place among the servers.
        server: usize,
        /// What the base may add in front of the address. More than one when the calls fit
        /// equally well with each.
        prefixes: Vec<Parts>,
        /// How many other addresses showed that it is this server. `None` when the code shows it.
        worked_out_from: Option<usize>,
    },
}

/// The server of each call, in the order of the calls.
pub fn targets(calls: &[Asked<'_>], servers: &[Server<'_>]) -> Vec<Target> {
    let mut on_base: BTreeMap<(&str, &Base), BTreeSet<&str>> = BTreeMap::new();
    for asked in calls {
        if let Some(address) = asked.call.address.get() {
            let shown = asked.parts.shows_a_word();
            let all = on_base.entry((asked.repo, &asked.call.base)).or_default();
            if shown {
                all.insert(address);
            }
        }
    }
    let mut worked_out = BTreeMap::new();
    calls
        .iter()
        .map(|asked| {
            let base = &asked.call.base;
            if matches!(base, Base::Host(host) if !inside(host)) {
                return Target::Outside;
            }
            if servers.is_empty() {
                return Target::NotKnown(reasons::NO_SERVER);
            }
            if matches!(base, Base::NotShown(_)) {
                return Target::NotKnown(reasons::BASE_AT_RUN_TIME);
            }
            let Some(address) = asked.call.address.get() else {
                return Target::NotKnown(reasons::ADDRESS_AT_RUN_TIME);
            };
            if address != "/" && !asked.parts.shows_a_word() {
                return Target::NotKnown(reasons::ADDRESS_AT_RUN_TIME);
            }
            let own = servers
                .iter()
                .position(|s| s.repo == asked.repo && !s.answers.is_empty());
            if let (Base::SameOrigin, Some(server)) = (base, own) {
                return Target::Server {
                    server,
                    prefixes: vec![Parts::of("")],
                    worked_out_from: None,
                };
            }
            let key = (asked.repo, base);
            let addresses = &on_base[&key];
            let sides = worked_out
                .entry(key)
                .or_insert_with(|| sides(addresses, servers));
            pick(address, addresses, sides)
        })
        .collect()
}

/// One server, behind one prefix, with the addresses of a base that fit it and that don't.
struct Side<'a> {
    server: usize,
    prefix: Parts,
    fit: BTreeSet<&'a str>,
    miss: BTreeSet<&'a str>,
}

fn sides<'a>(addresses: &BTreeSet<&'a str>, servers: &[Server<'_>]) -> Vec<Side<'a>> {
    let calls: Vec<(&str, Parts)> = addresses.iter().map(|a| (*a, Parts::of(a))).collect();
    let mut out = Vec::new();
    for (server, side) in servers.iter().enumerate() {
        for prefix in prefixes(side) {
            let (mut fit, mut miss) = (BTreeSet::new(), BTreeSet::new());
            for (address, parts) in &calls {
                let whole = parts.below(&prefix);
                // An address that fits only what answers everything, or only where the server
                // takes any word, says nothing either way.
                if side.answers.iter().any(|a| {
                    !a.parts.is_catch_all()
                        && shares_a_word(&whole, &a.parts, prefix.len())
                        && fits(&whole, &a.parts, Hole::OneValue)
                }) {
                    fit.insert(*address);
                } else if !side.finds(&whole) {
                    miss.insert(*address);
                }
            }
            out.push(Side {
                server,
                prefix,
                fit,
                miss,
            });
        }
    }
    out
}

/// What the base may add: nothing, or the first words that at least [`OTHERS`] addresses of the
/// server share. The shortest first.
fn prefixes(server: &Server<'_>) -> Vec<Parts> {
    let mut counts: BTreeMap<(usize, Parts), usize> = BTreeMap::new();
    for depth in 1..=PREFIX_DEPTH {
        for prefix in server
            .answers
            .iter()
            .filter_map(|a| a.parts.text_prefix(depth))
        {
            *counts.entry((depth, prefix)).or_default() += 1;
        }
    }
    let shared = counts.into_iter().filter(|(_, n)| *n >= OTHERS);
    std::iter::once(Parts::of(""))
        .chain(shared.map(|((_, prefix), _)| prefix))
        .collect()
}

/// The server the other addresses on the base point to. The call itself has no say: an address
/// that is wrong must not choose the server it is compared with.
fn pick(address: &str, addresses: &BTreeSet<&str>, sides: &[Side<'_>]) -> Target {
    let others = |set: &BTreeSet<&str>| set.len() - usize::from(set.contains(address));
    if others(addresses) < OTHERS {
        return Target::NotKnown(reasons::TOO_FEW_CALLS);
    }
    let fitting: Vec<(usize, &Side<'_>)> = sides
        .iter()
        .map(|side| (others(&side.fit), side))
        .filter(|(fit, side)| *fit >= OTHERS && *fit > others(&side.miss))
        .collect();
    let Some(most) = fitting.iter().map(|(fit, _)| *fit).max() else {
        return Target::NotKnown(reasons::CALLS_DO_NOT_SHOW_IT);
    };
    let best: Vec<&Side<'_>> = fitting
        .iter()
        .filter(|(fit, _)| *fit == most)
        .map(|(_, side)| *side)
        .collect();
    if best.iter().any(|side| side.server != best[0].server) {
        return Target::NotKnown(reasons::TWO_SERVERS);
    }
    Target::Server {
        server: best[0].server,
        prefixes: best.iter().map(|side| side.prefix.clone()).collect(),
        worked_out_from: Some(most),
    }
}

/// Whether a host the code names may be a server of this app: the developer's own machine, or a
/// name without a dot, which only a private network knows.
fn inside(host: &str) -> bool {
    let rest = host.split_once("://").map_or(host, |(_, rest)| rest);
    let name = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if name.starts_with("[::1]") {
        return true;
    }
    let name = name.split(':').next().unwrap_or_default().to_lowercase();
    matches!(
        name.as_str(),
        "127.0.0.1" | "0.0.0.0" | "10.0.2.2" | "host.docker.internal"
    ) || !name.contains('.')
}

#[cfg(test)]
mod tests {
    use super::inside;

    #[test]
    fn only_a_machine_of_the_team_is_inside() {
        for host in [
            "http://localhost:4000",
            "http://LOCALHOST",
            "http://127.0.0.1:8080/api",
            "http://[::1]:3000",
            "http://10.0.2.2:4000",
            "http://api:4000",
        ] {
            assert!(inside(host), "{host}");
        }
        for host in [
            "https://api.example.com",
            "https://example.com/api",
            "//cdn.example.com",
        ] {
            assert!(!inside(host.trim_start_matches('/')), "{host}");
        }
    }
}
