//! The lists of the agents held against the map of calls and addresses that code reads by itself
//! (`camerata_checks::client_server`), for the operator (#1776).
//!
//! The map reads less than an agent does, and what it reads it reads for sure. So an entry it has
//! and the lists lack is most likely one an agent missed. Nothing of this is a problem of the
//! report, and nothing of it changes what is compared.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_server::{
    Checked, Entry, MapCheck, Place, ReadOnce, ReadTwice, RepoLists, Said, Saved,
};
use camerata_checks::arch_checker::RepoView;
use camerata_checks::client_server::address::{Address, Base, Segment};
use camerata_checks::client_server::app::AppCall;
use camerata_checks::client_server::server::pattern::{Part, Pattern};
use camerata_checks::client_server::server::{Methods, Route};
use camerata_checks::client_server::{self, app_calls, server_routes};
use camerata_checks::extract::highlight_budget::HighlightBudget;

use super::fit::{fits, Hole, Parts};
use super::servers::servers;

/// The endings of the files the map reads.
const READ: [&str; 8] = ["js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts"];

/// One entry as one side has it.
struct One {
    place: Place,
    /// Any of these; none when the side does not say.
    methods: Vec<String>,
    addresses: Vec<String>,
    /// Whether it counts when the other side does not have it.
    counts_alone: bool,
}

/// Hold every list this build can read against the map of its repository's code.
pub fn check<'a>(
    repos: &BTreeMap<String, Saved<RepoLists>>,
    code: impl IntoIterator<Item = (&'a str, &'a [(String, String)])>,
    highlight_budget: HighlightBudget,
) -> MapCheck {
    let mut out = MapCheck::default();
    let known = servers(repos);
    for (repo, files) in code {
        let Some(lists) = repos.get(repo).and_then(Saved::read) else {
            continue;
        };
        let view = RepoView {
            spec: repo,
            files,
            highlight_budget,
        };
        let calls = app_calls(&view);
        let routes = server_routes(&view);
        let reads = |path: &str| {
            let ending = path.rsplit_once('.').map(|(_, e)| e);
            ending.is_some_and(|e| READ.contains(&e)) && !calls.unread.contains_key(path)
        };

        let listed = lists.entries.iter().filter_map(|entry| match entry {
            Entry::Call(call) => Some(One {
                place: call.place.clone(),
                methods: call.method.get().cloned().into_iter().collect(),
                addresses: call.address.get().cloned().into_iter().collect(),
                counts_alone: reads(&call.place.path),
            }),
            _ => None,
        });
        let mapped = calls.side.calls.iter().map(of_call).collect();
        hold(repo, listed.collect(), mapped, &mut out.calls);

        let knows_a_server = !routes.services.is_empty();
        let answers = known.iter().filter(|s| s.repo == repo);
        let mut listed: BTreeMap<&Place, One> = BTreeMap::new();
        for entry in &lists.entries {
            let Entry::Route(route) = entry else { continue };
            let one = listed.entry(&route.place).or_insert_with(|| One {
                place: route.place.clone(),
                methods: Vec::new(),
                addresses: Vec::new(),
                counts_alone: knows_a_server && reads(&route.place.path),
            });
            one.methods.extend(route.method.get().cloned());
        }
        for answer in answers.flat_map(|s| &s.answers) {
            if let Some(one) = listed.get_mut(&answer.route.place) {
                one.addresses.push(answer.address.clone());
            }
        }
        let mapped = routes.services.iter().flat_map(|s| &s.routes);
        let mapped = mapped.map(of_route).collect();
        hold(
            repo,
            listed.into_values().collect(),
            mapped,
            &mut out.routes,
        );
    }
    out
}

fn place(at: &client_server::Place) -> Place {
    Place {
        path: at.file.clone(),
        line: at.line as usize,
        end_line: at.end_line as usize,
    }
}

fn of_call(call: &AppCall) -> One {
    // A call to somebody else's server is no entry an agent is asked for.
    let elsewhere = |a: &Address| {
        matches!(
            a.base,
            Base::Host(_) | Base::SupabaseFunction | Base::NotShown(_)
        )
    };
    let shown = |a: &&Address| !matches!(a.base, Base::NotShown(_));
    let path = |a: &Address| -> String {
        let segments = a.path.iter().map(|s| match s {
            Segment::Text(text) => format!("/{text}"),
            Segment::Hole { before } => format!("/{before}{{}}"),
        });
        whole(segments.collect())
    };
    One {
        place: place(&call.place),
        methods: call.methods.clone().unwrap_or_default(),
        addresses: call.addresses.iter().filter(shown).map(path).collect(),
        counts_alone: !call.addresses.iter().all(elsewhere),
    }
}

fn of_route(route: &Route) -> One {
    One {
        place: place(&route.place),
        methods: match &route.methods {
            Methods::Of(names) => names.iter().cloned().collect(),
            Methods::Any | Methods::NotShown => Vec::new(),
        },
        addresses: vec![of_pattern(&route.pattern)],
        counts_alone: true,
    }
}

fn of_pattern(pattern: &Pattern) -> String {
    let parts = pattern.0.iter().map(|part| match part {
        Part::Text(text) => format!("/{text}"),
        Part::One => "/{}".to_string(),
        Part::Optional => "/{?}".to_string(),
        Part::Many | Part::ManyOrNone => "/{*}".to_string(),
    });
    whole(parts.collect())
}

fn whole(address: String) -> String {
    match address.as_str() {
        "" => "/".to_string(),
        _ => address,
    }
}

/// Whether two sides read one entry in the same way. What one side does not say is no
/// disagreement, except an address the list leaves out and the map reads.
fn agree(list: &One, map: &One) -> bool {
    let every = |methods: &[String]| methods.is_empty() || methods.iter().any(|m| m == "*");
    let method = every(&list.methods)
        || every(&map.methods)
        || (list.methods.iter()).any(|m| map.methods.iter().any(|n| n.eq_ignore_ascii_case(m)));
    let same = |a: &str, b: &str| {
        let (a, b) = (Parts::of(a), Parts::of(b));
        fits(&a, &b, Hole::Anything) || fits(&b, &a, Hole::Anything)
    };
    let address = map.addresses.is_empty()
        || (list.addresses.iter()).any(|a| map.addresses.iter().any(|b| same(a, b)));
    method && address
}

fn overlap(a: &Place, b: &Place) -> bool {
    a.path == b.path && a.line <= b.end_line && b.line <= a.end_line
}

fn hold(repo: &str, listed: Vec<One>, mapped: Vec<One>, out: &mut Checked) {
    let pairs = |a: &One, b: &One| overlap(&a.place, &b.place) && agree(a, b);
    let mut listed_left = Vec::new();
    let mut mapped_left: Vec<&One> = (mapped.iter())
        .filter(|m| !listed.iter().any(|l| pairs(l, m)))
        .collect();
    for list in &listed {
        if mapped.iter().any(|m| pairs(list, m)) {
            out.same += 1;
        } else {
            listed_left.push(list);
        }
    }
    let mut different = BTreeSet::new();
    let mut only_lists = BTreeSet::new();
    for list in listed_left {
        let there = (mapped_left.iter()).position(|m| overlap(&list.place, &m.place));
        match there {
            Some(at) => {
                different.insert(ReadTwice {
                    repo: repo.to_string(),
                    place: list.place.clone(),
                    list: said(list),
                    map: said(mapped_left.remove(at)),
                });
            }
            None if list.counts_alone => {
                only_lists.insert(alone(repo, list));
            }
            None => out.not_read += 1,
        }
    }
    let only_map = mapped_left.into_iter().filter(|m| m.counts_alone);
    let only_map: BTreeSet<ReadOnce> = only_map.map(|m| alone(repo, m)).collect();
    out.different.extend(different);
    out.only_lists.extend(only_lists);
    out.only_map.extend(only_map);
}

fn alone(repo: &str, one: &One) -> ReadOnce {
    ReadOnce {
        repo: repo.to_string(),
        place: one.place.clone(),
        said: said(one),
    }
}

/// What one side says, redacted: an address of the map comes straight from the code.
fn said(one: &One) -> Said {
    let words = |all: &[String]| {
        let mut words = all.join(" or ");
        crate::onboard::redact::redact_string(&mut words);
        (!words.is_empty()).then_some(words)
    };
    Said {
        method: words(&one.methods),
        address: words(&one.addresses),
    }
}

#[cfg(test)]
mod tests;
