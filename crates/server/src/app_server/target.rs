//! Which server a call goes to (#1776).
//!
//! The app's own server is known when the call goes to the place the page came from and that
//! repository answers addresses. Every other base inside the app (a setting, a host of the
//! developer's machine) says nothing about which repository answers there, so the calls decide:
//! at least [`OTHERS`] other addresses on the same base fit one server, and they outnumber the
//! ones that don't. An address in a full host is outside the app, unless the calls show in the same
//! way that a server in the inspected code answers there.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_server::Base;

use super::fit::Parts;
use super::pair::{reasons, Asked};
use super::servers::Server;

/// How many other addresses on a base must fit a server.
const OTHERS: usize = 3;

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
        /// The same for the app's own server, where the code shows it: how many other addresses
        /// show it too. A proxy outside the code may send a part of the app's calls elsewhere.
        shown_too_by: Option<usize>,
    },
}

/// The server of each call, in the order of the calls.
pub fn targets(calls: &[Asked<'_>], servers: &[Server<'_>]) -> Vec<Target> {
    // Every address that shows a word, by the base it is called on.
    let mut on_base: BTreeMap<(&str, &Base), BTreeSet<&Parts>> = BTreeMap::new();
    for asked in calls {
        let all = on_base.entry((asked.repo, asked.base)).or_default();
        if asked.parts.shows_a_word() {
            all.insert(&asked.parts);
        }
    }
    let mut worked_out = BTreeMap::new();
    calls
        .iter()
        .map(|asked| {
            let away = matches!(asked.base, Base::Host(host) if !inside(host));
            if servers.is_empty() && away {
                return Target::Outside;
            }
            if servers.is_empty() {
                return Target::NotKnown(reasons::NO_SERVER);
            }
            if asked.lost {
                return Target::NotKnown(reasons::REWRITTEN);
            }
            if matches!(asked.base, Base::NotShown(_)) {
                return Target::NotKnown(reasons::BASE_AT_RUN_TIME);
            }
            let shown = asked.call.address.get().is_some()
                && (asked.parts.len() == 0 || asked.parts.shows_a_word());
            let own = servers
                .iter()
                .position(|s| s.repo == asked.repo && !s.answers.is_empty());
            let key = (asked.repo, asked.base);
            let addresses = &on_base[&key];
            let sides = worked_out
                .entry(key)
                .or_insert_with(|| sides(addresses, servers));
            if let (true, Base::SameOrigin, Some(server)) = (shown, asked.base, own) {
                let shown_too_by = match pick(&asked.parts, addresses, sides) {
                    Target::Server {
                        server: picked,
                        worked_out_from,
                        ..
                    } if picked == server => worked_out_from,
                    _ => None,
                };
                return Target::Server {
                    server,
                    prefixes: vec![Parts::of("")],
                    worked_out_from: None,
                    shown_too_by,
                };
            }
            if away && !may_be_inside(&asked.parts, addresses, sides) {
                return Target::Outside;
            }
            if !shown {
                return Target::NotKnown(reasons::ADDRESS_AT_RUN_TIME);
            }
            match pick(&asked.parts, addresses, sides) {
                Target::NotKnown(reasons::TOO_FEW_CALLS | reasons::CALLS_DO_NOT_SHOW_IT)
                    if away =>
                {
                    Target::NotKnown(reasons::HOST_UNCLEAR)
                }
                target => target,
            }
        })
        .collect()
}

/// One server and what the addresses of a base say about it.
struct Side<'a> {
    server: usize,
    /// The addresses it knows, behind any of its beginnings.
    fit: BTreeSet<&'a Parts>,
    /// The same for each beginning, with the addresses it does not find there. The first
    /// beginning is none.
    behind: Vec<Behind<'a>>,
}

struct Behind<'a> {
    prefix: Parts,
    fit: BTreeSet<&'a Parts>,
    miss: BTreeSet<&'a Parts>,
}

fn sides<'a>(addresses: &BTreeSet<&'a Parts>, servers: &[Server<'_>]) -> Vec<Side<'a>> {
    let of = |(at, server): (usize, &Server<'_>)| {
        let behind: Vec<Behind<'a>> = server
            .prefixes
            .iter()
            .map(|prefix| {
                let (mut fit, mut miss) = (BTreeSet::new(), BTreeSet::new());
                for &address in addresses {
                    let whole = address.below(prefix);
                    if server.knows(&whole) {
                        fit.insert(address);
                    } else if !server.finds(&whole) {
                        miss.insert(address);
                    }
                }
                Behind {
                    prefix: prefix.clone(),
                    fit,
                    miss,
                }
            })
            .collect();
        Side {
            server: at,
            fit: behind.iter().flat_map(|b| b.fit.iter().copied()).collect(),
            behind,
        }
    };
    servers.iter().enumerate().map(of).collect()
}

/// The server the other addresses on the base point to. The call itself has no say: an address
/// that is wrong must not choose the server it is compared with.
///
/// An address counts for a server behind any of its beginnings: one helper may add `/api` while
/// another call is written with it.
fn pick(address: &Parts, addresses: &BTreeSet<&Parts>, sides: &[Side<'_>]) -> Target {
    let others = |set: &BTreeSet<&Parts>| set.len() - usize::from(set.contains(address));
    if others(addresses) < OTHERS {
        return Target::NotKnown(reasons::TOO_FEW_CALLS);
    }
    let mut fitting: Vec<(usize, &Side<'_>, Vec<&Behind<'_>>)> = Vec::new();
    for side in sides {
        let Some(most) = side.behind.iter().map(|b| others(&b.fit)).max() else {
            continue;
        };
        let best: Vec<&Behind<'_>> = side
            .behind
            .iter()
            .filter(|b| others(&b.fit) == most)
            .collect();
        let fit = others(&side.fit);
        let miss = best
            .iter()
            .map(|b| others(&b.miss.difference(&side.fit).copied().collect()))
            .min()
            .unwrap_or(0);
        if fit >= OTHERS && fit > miss {
            fitting.push((fit, side, best));
        }
    }
    let Some(most) = fitting.iter().map(|(fit, ..)| *fit).max() else {
        return Target::NotKnown(reasons::CALLS_DO_NOT_SHOW_IT);
    };
    fitting.retain(|(fit, ..)| *fit == most);
    let [(_, side, best)] = &fitting[..] else {
        return Target::NotKnown(reasons::TWO_SERVERS);
    };
    Target::Server {
        server: side.server,
        prefixes: best.iter().map(|b| b.prefix.clone()).collect(),
        worked_out_from: Some(most),
        shown_too_by: None,
    }
}

/// Whether a server in the inspected code may answer at a full host: it knows this address as it
/// is written, or most of at least two addresses there.
fn may_be_inside(address: &Parts, addresses: &BTreeSet<&Parts>, sides: &[Side<'_>]) -> bool {
    sides.iter().any(|side| {
        side.behind.first().is_some_and(|b| b.fit.contains(address))
            || (side.fit.len() >= 2 && side.fit.len() * 2 > addresses.len())
    })
}

/// Whether a host the code names may be a server of this app: the developer's own machine, or a
/// name without a dot, which only a private network knows.
pub fn inside(host: &str) -> bool {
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
