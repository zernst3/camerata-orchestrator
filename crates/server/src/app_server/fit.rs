//! Whether the address of a call fits an address the server answers (#1776, the rules of
//! `docs/design/2026-12-22_client-server-contract.md`, 3.1). Every rule errs towards "it fits": an
//! address reported as missing must be missing under each reading.

use super::address::{MAYBE, ONE, REST};

/// One segment of an address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Segment {
    /// Lower case: a difference in letter case alone is never reported.
    Text(String),
    /// One part only known while the app runs.
    One,
    /// Text around such a part: what stands before the first and behind the last one.
    Mixed { before: String, behind: String },
    /// A segment that may be left out.
    Maybe,
    /// Everything below.
    Rest,
}

/// An address split into its segments.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Parts(Vec<Segment>);

impl Parts {
    /// Split an address in the one spelling ([`super::address::normal`]).
    pub fn of(address: &str) -> Self {
        Parts(
            address
                .split('/')
                .filter(|s| !s.is_empty())
                .map(|s| match s {
                    ONE => Segment::One,
                    MAYBE => Segment::Maybe,
                    REST => Segment::Rest,
                    _ => match (s.find(ONE), s.rfind(ONE)) {
                        (Some(first), Some(last)) => Segment::Mixed {
                            before: s[..first].to_lowercase(),
                            behind: s[last + ONE.len()..].to_lowercase(),
                        },
                        _ => Segment::Text(s.to_lowercase()),
                    },
                })
                .collect(),
        )
    }

    /// Whether the code shows any word of it.
    pub fn shows_a_word(&self) -> bool {
        self.0.iter().any(|s| match s {
            Segment::Text(_) => true,
            Segment::Mixed { before, behind } => !before.is_empty() || !behind.is_empty(),
            _ => false,
        })
    }

    /// Whether it answers everything below a place.
    pub fn is_catch_all(&self) -> bool {
        self.0.contains(&Segment::Rest)
    }

    /// This address behind `prefix`.
    pub fn below(&self, prefix: &Parts) -> Parts {
        Parts(prefix.0.iter().chain(&self.0).cloned().collect())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The first `n` segments, when each of them is plain text.
    pub fn text_prefix(&self, n: usize) -> Option<Parts> {
        let first = self.0.get(..n)?;
        first
            .iter()
            .all(|s| matches!(s, Segment::Text(_)))
            .then(|| Parts(first.to_vec()))
    }

    /// How close two addresses are: the words both have, then how many segments fit from the
    /// start. A word every address of a server may begin with (`api`, `v1`) is not counted.
    pub fn nearness(&self, other: &Parts) -> (usize, usize) {
        let says_nothing = |word: &str| {
            let version = word.strip_prefix('v').unwrap_or_default();
            matches!(word, "api" | "rest")
                || (!version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()))
        };
        let words = self
            .0
            .iter()
            .filter(|s| matches!(s, Segment::Text(t) if !says_nothing(t)) && other.0.contains(s))
            .count();
        let start = self
            .0
            .iter()
            .zip(&other.0)
            .take_while(|(a, b)| one_fits(a, b))
            .count();
        (words, start)
    }

    fn first_text(&self) -> Option<&str> {
        match self.0.first() {
            Some(Segment::Text(t)) => Some(t),
            _ => None,
        }
    }
}

/// How a hole in the call is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hole {
    /// As one value: `/orders/{}` is one order.
    OneValue,
    /// As anything: one segment or more, and no segment at the start or the end of the address. For
    /// the question whether an address is missing. Between two slashes it is never empty:
    /// `/orders//close` is not `/orders/close` for any server.
    Anything,
}

/// Whether the call's address fits the route's.
pub fn fits(call: &Parts, route: &Parts, hole: Hole) -> bool {
    // The most common answer is no, and two first words decide it.
    if let (Some(a), Some(b)) = (call.first_text(), route.first_text()) {
        if a != b {
            return false;
        }
    }
    let (call, route) = (&call.0, &route.0);
    // `reach[r]`: the call's segments so far fit the route's first `r` segments.
    let mut reach = vec![false; route.len() + 1];
    reach[0] = true;
    skip_route(&mut reach, route);
    for (at, segment) in call.iter().enumerate() {
        let mut next = vec![false; route.len() + 1];
        for r in 0..=route.len() {
            if !reach[r] {
                continue;
            }
            if let Some(wanted) = route.get(r) {
                if one_fits(segment, wanted) {
                    next[r + 1] = true;
                    if *wanted == Segment::Rest {
                        next[r] = true;
                    }
                }
            }
        }
        if hole == Hole::Anything {
            let may_be_empty = at == 0 || at + 1 == call.len();
            open_hole(segment, may_be_empty, &reach, &mut next);
        }
        skip_route(&mut next, route);
        reach = next;
    }
    reach[route.len()]
}

/// A segment of the route that may be left out needs no segment of the call.
fn skip_route(reach: &mut [bool], route: &[Segment]) {
    for (r, segment) in route.iter().enumerate() {
        if reach[r] && matches!(segment, Segment::Maybe | Segment::Rest) {
            reach[r + 1] = true;
        }
    }
}

/// A hole read as anything: any number of segments, and none where it `may_be_empty`. One that ends
/// a word (`/orders{}`) may add segments behind that word.
fn open_hole(segment: &Segment, may_be_empty: bool, reach: &[bool], next: &mut [bool]) {
    let from = match segment {
        Segment::One | Segment::Maybe | Segment::Rest => reach
            .iter()
            .position(|r| *r)
            .map(|r| r + usize::from(!may_be_empty)),
        Segment::Mixed { behind, .. } if behind.is_empty() => next.iter().position(|r| *r),
        _ => None,
    };
    if let Some(from) = from {
        next.iter_mut().skip(from).for_each(|slot| *slot = true);
    }
}

/// Whether the call shows that it means this route, of the routes it fits: none of its holes
/// stands where the route has a word. `/{}` may be `/orders`, and nothing says that it is.
pub fn shows_it_means(call: &Parts, route: &Parts) -> bool {
    call.0.iter().zip(&route.0).all(|pair| match pair {
        (Segment::One | Segment::Maybe | Segment::Rest, Segment::Text(_)) => false,
        // The start of a query that was put behind the word (`/orders{}`).
        (Segment::Mixed { before, behind }, Segment::Text(word)) => {
            before == word && behind.is_empty()
        }
        _ => true,
    })
}

/// Whether one segment of the call fits one of the route.
fn one_fits(call: &Segment, route: &Segment) -> bool {
    match (call, route) {
        (_, Segment::One | Segment::Maybe | Segment::Rest) => true,
        (Segment::One | Segment::Maybe | Segment::Rest, _) => true,
        (Segment::Text(a), Segment::Text(b)) => a == b,
        (Segment::Text(text), Segment::Mixed { before, behind })
        | (Segment::Mixed { before, behind }, Segment::Text(text)) => {
            text.len() >= before.len() + behind.len()
                && text.starts_with(before)
                && text.ends_with(behind)
        }
        (
            Segment::Mixed { before, behind },
            Segment::Mixed {
                before: other_before,
                behind: other_behind,
            },
        ) => {
            (before.starts_with(other_before) || other_before.starts_with(before.as_str()))
                && (behind.ends_with(other_behind) || other_behind.ends_with(behind.as_str()))
        }
    }
}

/// Whether a word of the call itself, behind the first `prefix` segments, is a word of the route.
/// A parameter of a route takes any word, so fitting one says nothing about which server it is.
pub fn shares_a_word(call: &Parts, route: &Parts, prefix: usize) -> bool {
    call.0
        .iter()
        .zip(&route.0)
        .skip(prefix)
        .any(|(a, b)| !matches!(b, Segment::One | Segment::Maybe | Segment::Rest) && a == b)
}

/// Which of the `routes` that fit the call answers it: the more exact one at the first segment
/// where the call shows a word. `None` when the code does not settle it, as when a hole of the
/// call stands where one route has a word and another a parameter.
pub fn most_exact<'r, T>(call: &Parts, routes: &'r [(Parts, T)]) -> Option<&'r T> {
    let [first, rest @ ..] = routes else {
        return None;
    };
    let mut best = first;
    for route in rest {
        if beats(call, &route.0, &best.0) {
            best = route;
        }
    }
    let settled = routes
        .iter()
        .all(|route| std::ptr::eq(route, best) || beats(call, &best.0, &route.0));
    settled.then_some(&best.1)
}

/// Whether route `a` answers the call before route `b` does.
fn beats(call: &Parts, a: &Parts, b: &Parts) -> bool {
    for (at, segment) in call.0.iter().enumerate() {
        let (a, b) = (a.0.get(at), b.0.get(at));
        let rank = |s: Option<&Segment>| match s {
            Some(Segment::Text(_)) => 4,
            Some(Segment::Mixed { .. }) => 3,
            Some(Segment::One) => 2,
            Some(Segment::Maybe) => 1,
            Some(Segment::Rest) | None => 0,
        };
        if rank(a) == rank(b) {
            continue;
        }
        // At a hole of the call a word and a parameter are both possible.
        let both_possible = !matches!(segment, Segment::Text(_)) && rank(a) >= 1 && rank(b) >= 1;
        return !both_possible && rank(a) > rank(b);
    }
    // Both fit up to the end of the call: the one that ends there answers first.
    let end = |route: &Parts| match route.0.get(call.0.len()) {
        None => 2,
        Some(Segment::Rest) => 0,
        Some(_) => 1,
    };
    end(a) > end(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fit(call: &str, route: &str, hole: Hole) -> bool {
        fits(&Parts::of(call), &Parts::of(route), hole)
    }

    #[test]
    fn an_address_fits_where_the_server_would_answer_it() {
        for (call, route) in [
            ("/", "/"),
            ("/orders", "/orders"),
            ("/Orders", "/orders"),
            ("/orders/mine", "/orders/{}"),
            ("/orders/{}", "/orders/{}"),
            ("/orders/{}", "/orders/mine"),
            ("/orders", "/orders/{?}"),
            ("/orders/7", "/orders/{?}"),
            ("/files", "/files/{*}"),
            ("/files/a/b", "/files/{*}"),
            ("/files/a/b/raw", "/files/{*}/raw"),
            ("/report-{}.pdf", "/report-{}.pdf"),
            ("/report-7.pdf", "/report-{}.pdf"),
            ("/report-{}", "/report-{}.pdf"),
            ("/report-{}.pdf", "/{}"),
        ] {
            assert!(fit(call, route, Hole::OneValue), "{call} {route}");
            assert!(fit(call, route, Hole::Anything), "{call} {route}");
        }
    }

    #[test]
    fn an_address_nobody_answers_fits_nothing() {
        for (call, route) in [
            ("/orders/list", "/orders"),
            ("/orders", "/orders/{}"),
            ("/orders", "/invoices"),
            ("/api/orders", "/orders"),
            ("/orders/{}/close", "/orders/{}/cancel"),
            ("/orders/{}/close", "/orders/{}"),
            ("/orders/{}/close", "/orders/close"),
            ("/orders/7/8", "/orders/{?}"),
            ("/report-7.csv", "/report-{}.pdf"),
            ("/", "/orders"),
            ("/orders", "/"),
        ] {
            assert!(!fit(call, route, Hole::OneValue), "{call} {route}");
            assert!(!fit(call, route, Hole::Anything), "{call} {route}");
        }
    }

    #[test]
    fn a_hole_read_as_anything_stands_for_no_segment_or_for_many() {
        for (call, route) in [
            ("/orders/{}", "/orders"),
            ("/orders/{}", "/orders/{}/lines"),
            ("/orders/{}/close", "/orders/a/b/close"),
            ("/orders{}", "/orders"),
            ("/orders{}", "/orders/{}/lines"),
            ("/{}/orders", "/orders"),
        ] {
            assert!(fit(call, route, Hole::Anything), "{call} {route}");
        }
        assert!(!fit("/orders/{}", "/orders", Hole::OneValue));
        assert!(!fit("/orders{}", "/orders/{}/lines", Hole::OneValue));
        assert!(!fit("/orders{}", "/invoices", Hole::Anything));
    }

    #[test]
    fn a_hole_where_the_route_has_a_word_does_not_show_that_it_means_it() {
        let shows = |call: &str, route: &str| shows_it_means(&Parts::of(call), &Parts::of(route));
        for (call, route) in [
            ("/orders/{}", "/orders/{}"),
            ("/orders{}", "/orders"),
            ("/report-{}.pdf", "/{}"),
        ] {
            assert!(shows(call, route), "{call} {route}");
        }
        for (call, route) in [
            ("/{}", "/orders"),
            ("/orders/{}", "/orders/mine"),
            ("/report-{}.pdf", "/report-7.pdf"),
        ] {
            assert!(!shows(call, route), "{call} {route}");
        }
    }

    fn picked<'r>(call: &str, routes: &'r [(Parts, &'static str)]) -> Option<&'r &'static str> {
        most_exact(&Parts::of(call), routes)
    }

    #[test]
    fn the_more_exact_address_answers() {
        let of = |a: &'static str| (Parts::of(a), a);
        let routes = [
            of("/orders/{}"),
            of("/orders/mine"),
            of("/orders/{*}"),
            of("/{*}"),
        ];
        assert_eq!(picked("/orders/mine", &routes), Some(&"/orders/mine"));
        assert_eq!(picked("/orders/{}", &routes[2..]), Some(&"/orders/{*}"));
        // Here the value of the hole decides, and the code does not show it.
        assert_eq!(picked("/orders/{}", &routes), None);
        assert_eq!(picked("/orders/{}", &routes[..1]), Some(&"/orders/{}"));
        let ends = [of("/orders"), of("/orders/{?}"), of("/orders/{*}")];
        assert_eq!(picked("/orders", &ends), Some(&"/orders"));
        assert_eq!(picked("/orders", &ends[1..]), Some(&"/orders/{?}"));
        // Two that are written alike: the code does not say which one answers.
        assert_eq!(
            picked("/orders/7", &[of("/orders/{}"), of("/orders/{}")]),
            None
        );
        assert_eq!(picked("/orders/7", &[]), None);
    }
}
