//! Where a web socket leads to. A page whose address names the path or the port of the one server
//! in the repository talks to that server, also when not a single name of theirs is the same.

use std::collections::BTreeSet;

use super::{NO_NAME, TO_APP, TO_SERVER};
use crate::message_ends::form::{End, Lists, Side};
use crate::message_ends::pattern::Pattern;

/// One connection without a library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::message_ends) struct Socket {
    pub(in crate::message_ends) repo: String,
    /// Whether it is the end of the app.
    pub(in crate::message_ends) is_app: bool,
    pub(in crate::message_ends) address: Address,
}

/// The parts of an address that the code shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::message_ends) struct Address {
    port: Option<String>,
    /// `None` for a part that is only known when it runs.
    path: Vec<Option<String>>,
}

impl Address {
    /// `ws://{}:8080/live/{}?token={}`, where `{}` is a hole.
    pub(in crate::message_ends) fn of_page(text: &str) -> Self {
        let text = text.split(['?', '#']).next().unwrap_or_default();
        let (host, path) = match text.split_once("//") {
            Some((_, rest)) => rest.split_once('/').unwrap_or((rest, "")),
            // `/live` alone, or something in front of it that isn't known.
            None => text.split_once('/').unwrap_or((text, "")),
        };
        Address {
            port: host.rsplit_once(':').and_then(|(_, port)| number(port)),
            path: parts(path),
        }
    }

    pub(in crate::message_ends) fn of_server(port: Option<&str>, path: Option<&str>) -> Self {
        Address {
            port: port.and_then(number),
            path: parts(path.unwrap_or_default()),
        }
    }

    /// Whether a page with this address reaches `server`.
    fn leads_to(&self, server: &Address) -> bool {
        if self.port.is_some() && server.port.is_some() {
            return self.port == server.port && (server.path.is_empty() || self.ends_in(server));
        }
        self.ends_in(server)
    }

    /// The path of a server may stand under another one: `/api` and `/live`.
    fn ends_in(&self, server: &Address) -> bool {
        let Some(before) = self.path.len().checked_sub(server.path.len()) else {
            return false;
        };
        let mut pairs = self.path[before..].iter().zip(&server.path);
        let is_named = pairs.clone().any(|(a, b)| a.is_some() && a == b);
        is_named && pairs.all(|(a, b)| a.is_none() || b.is_none() || a == b)
    }
}

fn number(text: &str) -> Option<String> {
    let is_one = !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
    is_one.then(|| text.to_string())
}

fn parts(path: &str) -> Vec<Option<String>> {
    let all = path.split('/').filter(|part| !part.is_empty());
    all.map(|part| {
        let is_open = part.contains(['{', ':', '*', '<']);
        (!is_open).then(|| part.to_string())
    })
    .collect()
}

/// The repositories in which the one page and the one server talk to each other for sure.
pub(in crate::message_ends) fn own_pairs(lists: &Lists) -> BTreeSet<String> {
    let repos: BTreeSet<&String> = lists.sockets.iter().map(|socket| &socket.repo).collect();
    let is_pair = |repo: &&String| {
        let of = |is_app: bool| {
            let all = lists.sockets.iter();
            let mut all = all.filter(|one| one.repo == **repo && one.is_app == is_app);
            let (first, None) = (all.next()?, all.next()) else {
                return None;
            };
            Some(&first.address)
        };
        matches!((of(true), of(false)), (Some(page), Some(server)) if page.leads_to(server))
    };
    // One that takes a message and asks for no type says nothing of the types.
    let asks_nothing = |repo: &&String| {
        let mut all = lists.gaps.iter();
        all.any(|gap| {
            let is_it = |end: &End| {
                end.side == Side::Receives && end.repo == gap.repo && end.place == gap.place
            };
            gap.repo == **repo && gap.road == Some(NO_NAME) && lists.ends.iter().any(is_it)
        })
    };
    let all = repos.into_iter().filter(is_pair);
    let all = all.filter(|repo| !asks_nothing(repo));
    all.filter(|repo| have_one_key(lists, repo))
        .cloned()
        .collect()
}

/// Whether both sides of each road have the type in the same field. A class may give that field
/// another name: `kind: str = Field(alias="type")`.
fn have_one_key(lists: &Lists, repo: &str) -> bool {
    [TO_APP, TO_SERVER].into_iter().all(|road| {
        let keys = |side: Side| -> BTreeSet<&str> {
            let all = lists.ends.iter().filter(|end| end.repo == repo);
            let all = all.filter(|end| end.road == road && end.side == side);
            let all = all.filter(|end| end.name != Pattern::any());
            all.filter_map(|end| end.channel.plain()).collect()
        };
        let (sent, taken) = (keys(Side::Sends), keys(Side::Receives));
        sent.is_empty() || taken.is_empty() || !sent.is_disjoint(&taken)
    })
}
