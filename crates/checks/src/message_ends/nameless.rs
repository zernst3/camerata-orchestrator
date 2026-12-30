//! Web sockets without a library whose messages don't say what they are: `ws.send(JSON.stringify({
//! user, text }))`. Nothing tells one from another, so they are only held against what the other
//! side reads when the code shows one connection at each end and every message on it.

use std::collections::BTreeSet;

use super::compare::hides;
use super::fields::{Body, Path, Taken};
use super::form::{End, Gap, Lists, OtherEnd, Road, Side};
use super::pattern::Pattern;
use super::readers::web_socket::{
    received_out_of_sight, COMMON, ELSEWHERE, NO_NAME, TO_APP, TO_SERVER,
};
use crate::client_server::Place;

/// What stands in a line for the name.
pub(super) const NAMELESS: &str = "a message without a type";

/// Compares them where that is possible. Of all others the gap in the list tells.
pub(super) fn add(lists: &mut Lists) {
    // Nothing is left to compare where a message only goes out again.
    for (repo, place) in std::mem::take(&mut lists.sent_on) {
        are_at(lists, &repo, std::slice::from_ref(&place));
        lists.sent_on.push((repo, place));
    }
    let repos: BTreeSet<String> = lists.nameless.iter().map(|end| end.repo.clone()).collect();
    for repo in repos {
        // One end at the app, and one at the server.
        let of = |is_app: bool| {
            let all = lists.sockets.iter();
            all.filter(|one| one.repo == repo && one.is_app == is_app)
                .count()
        };
        if (of(true), of(false)) != (1, 1) {
            continue;
        }
        for (road, back) in [(TO_APP, TO_SERVER), (TO_SERVER, TO_APP)] {
            if fits(lists, &repo, road) {
                compare(lists, &repo, road);
                if is_only_sent_on(lists, &repo, back) {
                    are_read(lists, &repo, back);
                }
            }
        }
    }
}

fn is_on(end: &End, repo: &str, road: Road, side: Side) -> bool {
    end.repo == repo && end.road == road && end.side == side
}

/// Whether the code shows all senders and receivers of a road, and one field that both have.
fn fits(lists: &Lists, repo: &str, road: Road) -> bool {
    let ends = |side| {
        lists
            .ends
            .iter()
            .filter(move |end| is_on(end, repo, road, side))
    };
    let mut senders = lists.nameless.iter();
    let is_shown = senders.all(|end| {
        !is_on(end, repo, road, Side::Sends)
            || end.proven && matches!(end.body, Body::Given(_)) && !is_elsewhere(end)
    });
    let is_every = |end: &End| {
        end.proven
            && end.name == Pattern::any()
            && matches!(end.body, Body::Taken(_))
            && !is_elsewhere(end)
    };
    if !is_shown || ends(Side::Sends).next().is_some() || !ends(Side::Receives).all(is_every) {
        return false;
    }
    let Some(receiver) = ends(Side::Receives).next() else {
        return false;
    };
    let is_hidden = hides(&lists.gaps, receiver, false).is_some()
        || lists
            .gaps
            .iter()
            .any(|gap| gap.repo == repo && received_out_of_sight(gap).is_some());
    !is_hidden
        && ends(Side::Receives).any(|end| match &end.body {
            Body::Taken(taken) => {
                let mut senders = lists.nameless.iter();
                senders.any(|sender| is_on(sender, repo, road, Side::Sends) && share(sender, taken))
            }
            _ => false,
        })
}

fn is_elsewhere(end: &End) -> bool {
    end.other_end == OtherEnd::Outside(ELSEWHERE)
}

/// Whether a sender gives a field that the receiver reads, and that not every program has.
fn share(sender: &End, taken: &Taken) -> bool {
    const PLAIN: &[&str] = &["id", "name", "time", "timestamp", "value"];
    let Body::Given(given) = &sender.body else {
        return false;
    };
    let is_own = |path: &Path| {
        let last = path.fields.last().map_or("", String::as_str);
        !last.is_empty() && !COMMON.contains(&last) && !PLAIN.contains(&last)
    };
    let mut all = given.fields().filter(is_own);
    all.any(|path| taken.reads.iter().any(|read| read.path == path))
}

fn compare(lists: &mut Lists, repo: &str, road: Road) {
    let mut places = Vec::new();
    let is_it = |end: &End| is_on(end, repo, road, Side::Sends);
    for end in lists.nameless.iter().filter(|end| is_it(end)) {
        places.push(end.place.clone());
        lists.ends.push(end.clone());
    }
    for end in &mut lists.ends {
        if is_on(end, repo, road, Side::Receives) {
            end.name = Pattern::text(NAMELESS);
            end.channel = Pattern::text("");
            places.push(end.place.clone());
        }
    }
    are_at(lists, repo, &places);
}

/// Whether what comes in on a road only goes out again, and is compared there.
fn is_only_sent_on(lists: &Lists, repo: &str, road: Road) -> bool {
    let all = lists.ends.iter();
    let mut all = all
        .filter(|end| is_on(end, repo, road, Side::Receives))
        .peekable();
    all.peek().is_some()
        && all.all(|end| {
            lists
                .sent_on
                .contains(&(end.repo.clone(), end.place.clone()))
        })
}

/// The senders of a road need no line that says that they aren't read.
fn are_read(lists: &mut Lists, repo: &str, road: Road) {
    let all = lists.nameless.iter();
    let all = all.filter(|end| is_on(end, repo, road, Side::Sends));
    let places: Vec<Place> = all.map(|end| end.place.clone()).collect();
    are_at(lists, repo, &places);
}

fn are_at(lists: &mut Lists, repo: &str, places: &[Place]) {
    let is_said =
        |gap: &Gap| gap.repo == repo && gap.road == Some(NO_NAME) && places.contains(&gap.place);
    lists.gaps.retain(|gap| !is_said(gap));
}
