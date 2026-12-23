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
pub struct Parts {
    segments: Vec<Segment>,
    /// How many of them a base put in front ([`Parts::below`]).
    prefix: usize,
}

impl Parts {
    /// Split an address in the one spelling ([`super::address::normal`]).
    pub fn of(address: &str) -> Self {
        Parts::from(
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

    fn from(segments: Vec<Segment>) -> Self {
        Parts {
            segments,
            prefix: 0,
        }
    }

    /// Whether the code shows any word of it.
    pub fn shows_a_word(&self) -> bool {
        self.segments.iter().any(|s| match s {
            Segment::Text(_) => true,
            Segment::Mixed { before, behind } => !before.is_empty() || !behind.is_empty(),
            _ => false,
        })
    }

    /// Whether it answers everything below a place.
    pub fn is_catch_all(&self) -> bool {
        self.segments.contains(&Segment::Rest)
    }

    /// This address behind `prefix`.
    pub fn below(&self, prefix: &Parts) -> Parts {
        Parts {
            segments: prefix
                .segments
                .iter()
                .chain(&self.segments)
                .cloned()
                .collect(),
            prefix: prefix.segments.len() + self.prefix,
        }
    }

    pub fn len(&self) -> usize {
        self.segments.len()
    }

    /// Whether both are one address, whatever a base put in front.
    pub fn is_the_same(&self, other: &Parts) -> bool {
        self.segments == other.segments
    }

    /// Whether `end` is this address or the end of it.
    pub fn ends_with(&self, end: &Parts) -> bool {
        self.segments.ends_with(&end.segments)
    }

    /// Whether both begin with the same word.
    pub fn begins_like(&self, other: &Parts) -> bool {
        self.first_text().is_some() && self.first_text() == other.first_text()
    }

    /// Whether both also have the same first word that says something: behind `/api`, which every
    /// server may have, `/api/orders` and `/api/health` need not be on one server.
    pub fn begins_with_the_same_word(&self, other: &Parts) -> bool {
        let telling = self.first_telling_text();
        self.begins_like(other) && telling.is_some() && telling == other.first_telling_text()
    }

    /// Whether it ends like the name of a file (`countries.json`, `export-{}.csv`).
    pub fn names_a_file(&self) -> bool {
        let ending = match self.segments.last() {
            Some(Segment::Text(text)) => text.rsplit_once('.').filter(|(name, _)| !name.is_empty()),
            Some(Segment::Mixed { behind, .. }) => behind.rsplit_once('.'),
            _ => None,
        };
        ending.is_some_and(|(_, ending)| {
            (1..=5).contains(&ending.len())
                && ending.bytes().all(|b| b.is_ascii_alphanumeric())
                && ending.bytes().any(|b| b.is_ascii_alphabetic())
        })
    }

    /// Where a rule that takes `self` and sends it to `to` sends `call`: what stood in the holes
    /// of `self` stands in the ones of `to`. `None` when the two do not show which stood where.
    pub fn sent_on(&self, to: &Parts, call: &Parts) -> Option<Parts> {
        let (mut one, mut ones, mut rest) = (None, 0usize, None);
        let mut left = &call.segments[..];
        for (at, segment) in self.segments.iter().enumerate() {
            if *segment == Segment::Rest {
                if at + 1 != self.segments.len() {
                    return None;
                }
                rest = Some(std::mem::take(&mut left));
                break;
            }
            let (first, behind) = left.split_first()?;
            left = behind;
            match segment {
                Segment::Text(_) => {}
                Segment::One => {
                    ones += 1;
                    one = Some(first);
                }
                _ => return None,
            }
        }
        if !left.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        for segment in &to.segments {
            match segment {
                Segment::Text(_) => out.push(segment.clone()),
                Segment::One if ones == 1 => out.push(one?.clone()),
                Segment::Rest => out.extend(rest?.iter().cloned()),
                _ => return None,
            }
        }
        Some(Parts::from(out))
    }

    /// The first `n` segments, when each of them is plain text.
    pub fn text_prefix(&self, n: usize) -> Option<Parts> {
        let first = self.segments.get(..n)?;
        first
            .iter()
            .all(|s| matches!(s, Segment::Text(_)))
            .then(|| Parts::from(first.to_vec()))
    }

    /// How close two addresses are: the words both have, then how many segments fit from the
    /// start. A word every address of a server may begin with (`api`, `v1`) is not counted.
    pub fn nearness(&self, other: &Parts) -> (usize, usize) {
        let words = self
            .segments
            .iter()
            .filter(|s| {
                matches!(s, Segment::Text(t) if !says_nothing(t)) && other.segments.contains(s)
            })
            .count();
        let start = self
            .segments
            .iter()
            .zip(&other.segments)
            .take_while(|(a, b)| one_fits(a, b))
            .count();
        (words, start)
    }

    /// The word at the start, behind the ones that say nothing.
    fn first_telling_text(&self) -> Option<&str> {
        let mut segments = self.segments.iter();
        match segments.find(|s| !matches!(s, Segment::Text(t) if says_nothing(t))) {
            Some(Segment::Text(t)) => Some(t),
            _ => None,
        }
    }

    fn first_text(&self) -> Option<&str> {
        match self.segments.first() {
            Some(Segment::Text(t)) => Some(t),
            _ => None,
        }
    }
}

/// Whether every address of a server may hold the word, so it says nothing about which one it is.
pub fn says_nothing(word: &str) -> bool {
    let version = word.strip_prefix('v').unwrap_or_default();
    matches!(word, "api" | "rest")
        || (!version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()))
}

/// How a hole in the call is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hole {
    /// As one value: `/orders/{}` is one order.
    OneValue,
    /// As anything: one segment or more, and no segment at the start or the end of the call's own
    /// address. For the question whether an address is missing. Between two slashes it is read as
    /// at least one segment: some servers read `/orders//close` as `/orders/close`, but an app that
    /// sends an empty part there has a fault of its own.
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
    let own_start = call.prefix;
    let (call, route) = (&call.segments, &route.segments);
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
        // The code itself says that nothing may stand here.
        let left_out = matches!(segment, Segment::Maybe | Segment::Rest);
        if left_out {
            for (slot, reached) in next.iter_mut().zip(&reach) {
                *slot |= *reached;
            }
        }
        if hole == Hole::Anything {
            let may_be_empty = left_out || at == own_start || at + 1 == call.len();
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
    let mut left = call.segments.len();
    let mut route = &route.segments[..];
    for segment in &call.segments {
        left -= 1;
        // A part that may be left out, where the route has none.
        if *segment == Segment::Maybe && route.len() <= left {
            continue;
        }
        let Some((wanted, behind)) = route.split_first() else {
            return true;
        };
        let means_it = match (segment, wanted) {
            (Segment::One | Segment::Maybe | Segment::Rest, Segment::Text(_)) => false,
            // The start of a query that was put behind the word (`/orders{}`).
            (Segment::Mixed { before, behind }, Segment::Text(word)) => {
                before == word && behind.is_empty()
            }
            _ => true,
        };
        if !means_it {
            return false;
        }
        route = behind;
    }
    true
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

/// Whether a word of the call itself, behind what its base put in front, is a word of the route.
/// A parameter of a route takes any word, and every server may have an `/api`, so neither says
/// which server it is.
pub fn shares_a_word(call: &Parts, route: &Parts) -> bool {
    call.segments
        .iter()
        .zip(&route.segments)
        .skip(call.prefix)
        .any(|(a, b)| {
            a == b
                && match a {
                    Segment::Text(word) => !says_nothing(word),
                    Segment::Mixed { before, behind } => {
                        !behind.is_empty() || !matches!(before.as_str(), "" | "v")
                    }
                    _ => false,
                }
        })
}

/// Whether a word of the call stands where the route takes any. An address of its own may answer
/// it that the list does not hold.
pub fn meets_a_parameter(call: &Parts, route: &Parts) -> bool {
    let mut pairs = call.segments.iter().zip(&route.segments);
    pairs.any(|(a, b)| matches!(a, Segment::Text(_)) && !matches!(b, Segment::Text(_)))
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
    for (at, segment) in call.segments.iter().enumerate() {
        let (a, b) = (a.segments.get(at), b.segments.get(at));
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
    let end = |route: &Parts| match route.segments.get(call.len()) {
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
            ("/members/{?}/export", "/members/export"),
            ("/members/{?}/export", "/members/{}/export"),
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

    #[test]
    fn a_part_that_may_be_left_out_may_be_left_out_anywhere() {
        for hole in [Hole::OneValue, Hole::Anything] {
            assert!(fit("/members/{?}/export", "/members/export", hole));
            assert!(fit("/members/{?}/export", "/members/{}/export", hole));
            assert!(fit("/members/{?}", "/members", hole));
            assert!(!fit("/members/{?}/export", "/members/import", hole));
        }
    }

    #[test]
    fn a_hole_at_the_start_of_the_calls_own_address_may_be_empty_behind_a_prefix() {
        let whole = Parts::of("/{}/orders").below(&Parts::of("/api"));
        assert!(fits(&whole, &Parts::of("/api/orders"), Hole::Anything));
        let hole_inside = Parts::of("/shops/{}/orders").below(&Parts::of("/api"));
        let route = Parts::of("/api/shops/orders");
        assert!(!fits(&hole_inside, &route, Hole::Anything));
    }

    #[test]
    fn a_word_every_server_may_have_says_nothing() {
        let shares = |a: &str, b: &str| shares_a_word(&Parts::of(a), &Parts::of(b));
        assert!(shares("/api/orders", "/api/orders"));
        assert!(!shares("/api/orders", "/api/{}"));
        assert!(!shares("/api/v2/orders", "/api/v2/{}"));
        assert!(!shares("/v{}/x", "/v{}/y"));
    }

    #[test]
    fn only_an_ending_makes_it_a_file() {
        for (address, file) in [
            ("/data/countries.json", true),
            ("/export-{}.csv", true),
            ("/song.mp3", true),
            ("/api/v1.2", false),
            ("/.well-known", false),
            ("/orders/{}", false),
            ("/a.json/b", false),
            ("/", false),
        ] {
            assert_eq!(Parts::of(address).names_a_file(), file, "{address}");
        }
    }

    #[test]
    fn a_rule_sends_a_call_on_with_what_stood_in_its_holes() {
        for (takes, to, call, want) in [
            (
                "/backend/{*}",
                "/api/{*}",
                "/backend/orders/{}",
                Some("/api/orders/{}"),
            ),
            ("/backend/{*}", "/api/{*}", "/backend", Some("/api")),
            (
                "/shop/{}",
                "/api/shops/{}/open",
                "/shop/7",
                Some("/api/shops/7/open"),
            ),
            ("/old", "/new", "/old", Some("/new")),
            ("/{}/{}", "/x/{}", "/a/b", None),
            ("/files/{*}/raw", "/{*}", "/files/a/raw", None),
            ("/a", "/b/{}", "/a", None),
        ] {
            let got = Parts::of(takes).sent_on(&Parts::of(to), &Parts::of(call));
            assert_eq!(got, want.map(Parts::of), "{takes} {call}");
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
