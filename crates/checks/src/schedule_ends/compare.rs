//! The comparison. It sees the form and nothing else.

use super::form::{
    takes, Address, Again, App, Call, Comparison, Difference, Does, Ending, Ends, Kind,
    NotCompared, Route, Rule, Target, Why,
};
use super::starts::Time;
use super::times::{self, Form};
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::{BasePath, Methods};
use crate::client_server::Place;

/// What comes out for one call.
enum Outcome {
    Agree,
    /// It agrees, and a person should know what else may answer.
    AgreeBeside(Vec<(Why, Place)>),
    Differ(Kind, Option<Place>),
    Not(Why, Option<Place>),
}

/// Hold every call against the app it goes to. `files_whole` is false when the list of files was
/// cut off.
pub fn compare(ends: &Ends, files_whole: bool) -> Comparison {
    let mut found = Comparison {
        calls: ends.calls.len(),
        not_read: ends.not_read.clone(),
        starts: super::starts::compare(&ends.starts, &times(ends), files_whole),
        ..Comparison::default()
    };
    for (i, call) in ends.calls.iter().enumerate() {
        let outcome = match judge(call, &ends.apps, files_whole) {
            Outcome::Differ(Kind::Redirected(_), at) if call.follows_redirects != Some(false) => {
                Outcome::Not(Why::RedirectMayBeFollowed, at)
            }
            agrees @ (Outcome::Agree | Outcome::AgreeBeside(_)) => {
                match twin(call, &ends.calls[..i]) {
                    Some(other) => Outcome::Not(Why::CalledTwice, Some(other.place.clone())),
                    None => agrees,
                }
            }
            outcome => outcome,
        };
        match outcome {
            Outcome::Agree => found.agree += 1,
            Outcome::AgreeBeside(others) => {
                found.agree += 1;
                let beside = others.into_iter().map(|(why, other)| NotCompared {
                    address: call.address.as_ref().map(Address::shown),
                    why,
                    at: call.place.clone(),
                    because_of: Some(other),
                });
                found.beside.extend(beside);
            }
            Outcome::Differ(kind, other) => found.differences.push(Difference {
                kind,
                address: call
                    .address
                    .as_ref()
                    .map(Address::shown)
                    .unwrap_or_default(),
                method: call.method.clone(),
                at: call.place.clone(),
                other,
            }),
            Outcome::Not(why, because_of) => found.not_compared.push(NotCompared {
                address: call.address.as_ref().map(Address::shown),
                why,
                at: call.place.clone(),
                because_of,
            }),
        }
    }
    found
}

/// The times that the readers judged, and those that stand beside an address.
fn times(ends: &Ends) -> Vec<Time> {
    let of_calls = ends.calls.iter().filter_map(|call| {
        let line = usize::try_from(call.place.line).unwrap_or(1);
        times::time(call.when.as_ref()?, Form::Five, &call.place.file, line)
    });
    ends.times.iter().cloned().chain(of_calls).collect()
}

/// An earlier entry that calls the same address at the same time: the work is done twice.
fn twin<'c>(call: &Call, earlier: &'c [Call]) -> Option<&'c Call> {
    earlier.iter().find(|other| {
        call.when.is_some()
            && other.when == call.when
            && other.address == call.address
            && other.target == call.target
    })
}

fn judge(call: &Call, apps: &[App], files_whole: bool) -> Outcome {
    let folder = match (&call.target, apps) {
        (Target::App(folder), _) => folder,
        // Nothing but the address ties it to the app, so it has to look like one of its own.
        (Target::Perhaps { .. }, [app]) if is_like_a_route(call, app) => &app.folder,
        _ => return Outcome::Not(Why::TargetNotProven, None),
    };
    let Some(address) = &call.address else {
        return Outcome::Not(Why::AddressNotShown, None);
    };
    let Some(app) = apps.iter().find(|a| a.folder == *folder) else {
        return Outcome::Not(Why::NoServer, None);
    };
    let inner = match &app.prefix {
        BasePath::None => address.segments.as_slice(),
        BasePath::NotShown => return whatever_the_prefix(call, app, address, files_whole),
        BasePath::Known(prefix) => {
            let own: Vec<&str> = prefix.split('/').filter(|s| !s.is_empty()).collect();
            let starts = address.segments.len() >= own.len()
                && own.iter().zip(&address.segments).all(|(a, b)| a == b);
            if !starts {
                return match app.routes.iter().find(|r| fits(app, r, &address.segments)) {
                    Some(route) => Outcome::Differ(
                        Kind::PrefixLeftOut {
                            prefix: prefix.clone(),
                        },
                        Some(route.place.clone()),
                    ),
                    None => Outcome::Not(Why::OutsidePrefix, None),
                };
            }
            &address.segments[own.len()..]
        }
    };
    judge_inner(call, app, address, (inner, Cut::Whole), files_whole)
}

/// The app may be given any prefix, or none, so the route may have any end of the address. An address
/// that is wrong for each of them is wrong whatever the prefix is.
fn whatever_the_prefix(call: &Call, app: &App, address: &Address, files_whole: bool) -> Outcome {
    let mut found = Vec::new();
    let mut open = None;
    // Only an address of one word may be the prefix alone, and ask for the first page.
    let is_one = address.segments.len() <= 1;
    let last = address.segments.len() - usize::from(!is_one);
    for left_out in 0..=last {
        let inner = &address.segments[left_out..];
        let at = match left_out {
            0 => Cut::Whole,
            _ => Cut::Short,
        };
        match judge_inner(call, app, address, (inner, at), files_whole) {
            Outcome::Differ(Kind::Method { .. }, _) if inner.is_empty() => {}
            Outcome::Differ(kind @ (Kind::NoRoute | Kind::Method { .. } | Kind::OnlyPage), at) => {
                found.push((kind, at));
            }
            // Something else than the prefix hides the end of the call as well.
            Outcome::Not(why, at) if left_out == 0 => open = Some(Outcome::Not(why, at)),
            Outcome::Not(..) if open.is_some() => {}
            _ => return Outcome::Not(Why::PrefixNotShown, None),
        }
    }
    if let Some(open) = open {
        return open;
    }
    // The route that has the address tells more than that one is missing.
    let is_method = |(kind, _): &(Kind, _)| matches!(kind, Kind::Method { .. });
    let best = found.iter().position(is_method).unwrap_or(0);
    let (kind, at) = found.swap_remove(best);
    Outcome::Differ(kind, at)
}

/// Whether the start of an address was taken off for a prefix that is only thought of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cut {
    Whole,
    Short,
}

/// Whether the route may be meant by what is left of an address. One that takes any word, as the
/// page of an article does, fits the end of every address.
fn is_meant(route: &Route, cut: Cut) -> bool {
    let parts = &route.pattern.0;
    let has_text = parts.iter().any(|part| matches!(part, Part::Text(_)));
    cut == Cut::Whole || parts.is_empty() || has_text || route.pattern.is_catch_all()
}

/// Hold the call against the app. `inner` is the address without the prefix of the app.
fn judge_inner(
    call: &Call,
    app: &App,
    address: &Address,
    (inner, cut): (&[String], Cut),
    files_whole: bool,
) -> Outcome {
    let own = judge_as_it_is(call, app, address, (inner, cut), files_whole);
    if !matches!(own, Outcome::Not(Why::MayBeRewritten, _)) || cut == Cut::Short {
        return own;
    }
    let Some(target) = sent_to(app, inner) else {
        return own;
    };
    // Only what is right there is sure: the rule may be written for other calls.
    let there = judge_as_it_is(call, app, address, (&target, cut), files_whole);
    match there {
        Outcome::Agree | Outcome::AgreeBeside(_) => there,
        _ => own,
    }
}

/// The address that the only rule in front of the routes makes of this one.
fn sent_to(app: &App, segments: &[String]) -> Option<Vec<String>> {
    let mut all = app.rules.iter().filter(|r| takes(&r.from, segments, true));
    let rule = all.next()?;
    // The same rule may be read twice, by the host and by the framework.
    if all.any(|other| other.place != rule.place || other.way != rule.way) {
        return None;
    }
    let is_plain = rule.does == Does::HandOn && !rule.conditional && app.prefix == BasePath::None;
    let (from, to) = rule.way.as_ref().filter(|_| is_plain)?;
    let target = super::sent_on::target(from, to, segments)?;
    // Another rule, or the same one again, may take it from there.
    let goes_on = app.rules.iter().any(|r| takes(&r.from, &target, true));
    (!goes_on).then_some(target)
}

fn judge_as_it_is(
    call: &Call,
    app: &App,
    address: &Address,
    (inner, cut): (&[String], Cut),
    files_whole: bool,
) -> Outcome {
    let doubt = match rules(app, inner) {
        Taken::Redirected(place) => {
            return Outcome::Differ(Kind::Redirected(Again::Rule), Some(place));
        }
        Taken::MaybeRedirected(place) => {
            return Outcome::Not(Why::MayBeRewritten, Some(place));
        }
        Taken::HandedOn(place) => Some((Why::MayBeRewritten, Some(place))),
        Taken::No => None,
    };
    let doubt = doubt
        .or_else(|| open(app, inner))
        .or((!files_whole).then_some((Why::ListCutOff, None)));
    let not = |(why, place)| Outcome::Not(why, place);

    let (whole, rest): (Vec<&Route>, Vec<&Route>) = app
        .routes
        .iter()
        .filter(|r| fits(app, r, inner) && is_meant(r, cut))
        .partition(|r| !r.pattern.is_catch_all());
    if whole.is_empty() {
        return if let Some(route) = rest.first() {
            Outcome::Not(Why::OnlyCatchAll, Some(route.place.clone()))
        } else if let Some(doubt) = doubt {
            not(doubt)
        } else if address.names_a_file() {
            Outcome::Not(Why::MayBeAFile, None)
        } else if app.routes.is_empty() {
            Outcome::Not(Why::NoRoute, None)
        } else {
            Outcome::Differ(Kind::NoRoute, nearest(app, inner))
        };
    }
    let Some(method) = &call.method else {
        return Outcome::Not(Why::CallMethodNotShown, None);
    };
    let answers = |r: &Route| match &r.methods {
        Methods::Any => true,
        Methods::Of(names) => names.contains(method),
        Methods::NotShown => false,
    };
    let page = whole.iter().find(|r| r.only_html && answers(r));
    if !whole.iter().any(|r| !r.only_html && answers(r)) {
        let hidden = |r: &&&Route| !r.only_html && r.methods == Methods::NotShown;
        if let Some(route) = whole.iter().find(hidden) {
            return Outcome::Not(Why::MethodNotShown, Some(route.place.clone()));
        }
        if let Some(page) = page {
            let server = whole.iter().find(|r| !r.only_html).unwrap_or(page);
            let only_page = || Outcome::Differ(Kind::OnlyPage, Some(server.place.clone()));
            return doubt.map_or_else(only_page, not);
        }
        // The app may hand the method on to the route that takes everything.
        if let Some(route) = rest.iter().find(|r| answers(r) || hidden(r)) {
            return Outcome::Not(Why::OnlyCatchAll, Some(route.place.clone()));
        }
        return doubt.map_or_else(|| wrong_method(&whole), not);
    }
    // Where the files decide, one route gets the request, whatever its method, and the very address
    // goes first. Which of two with variable parts it is, is not followed.
    if !app.any_case {
        let is_exact = |r: &&&Route| r.pattern.0.iter().all(|p| matches!(p, Part::Text(_)));
        let exact: Vec<&&Route> = whole.iter().filter(is_exact).collect();
        let first = if exact.is_empty() {
            whole.iter().collect()
        } else {
            exact
        };
        let refuses = |r: &&&Route| {
            let mut same = first.iter().filter(|other| other.pattern == r.pattern);
            !same.any(|other| answers(other))
        };
        if let Some(route) = first.iter().copied().find(|r| refuses(r)) {
            return Outcome::Not(Why::MoreThanOneFits, Some(route.place.clone()));
        }
    }
    if let Some(other) = ending(app, address) {
        return other;
    }
    let front = in_front(app, inner).map(|place| (Why::MayAnswerFirst, place));
    let page = page.map(|page| (Why::PageAnswersToo, page.place.clone()));
    let beside: Vec<(Why, Place)> = front.into_iter().chain(page).collect();
    if beside.is_empty() {
        Outcome::Agree
    } else {
        Outcome::AgreeBeside(beside)
    }
}

/// Whether the address is one of the app's, or differs from one in a single part.
pub(super) fn is_like_a_route(call: &Call, app: &App) -> bool {
    let Some(address) = &call.address else {
        return false;
    };
    let is_api = |s: &String| s == "api";
    app.routes.iter().any(|route| {
        if route.pattern.is_catch_all() {
            return false;
        }
        if fits(app, route, &address.segments) {
            return !address.segments.is_empty();
        }
        let parts = &route.pattern.0;
        if parts.len() != address.segments.len() {
            return false;
        }
        let is_text = |part: &Part, own: &String| matches!(part, Part::Text(t) if t == own);
        let pairs = || parts.iter().zip(&address.segments);
        let same = pairs().filter(|(p, s)| is_text(p, s) && !is_api(s)).count();
        let other: Vec<_> = pairs().filter(|(p, s)| !is_text(p, s)).collect();
        match other.as_slice() {
            [(Part::Text(part), own)] => same > 0 || super::starts::is_near(part, own),
            _ => false,
        }
    })
}

fn fits(app: &App, route: &Route, segments: &[String]) -> bool {
    crate::ends_stop::look();
    takes(&route.pattern, segments, app.any_case)
}

fn wrong_method(routes: &[&Route]) -> Outcome {
    let mut taken: Vec<String> = Vec::new();
    for route in routes {
        if let Methods::Of(names) = &route.methods {
            taken.extend(names.iter().cloned());
        }
    }
    taken.sort_unstable();
    taken.dedup();
    let place = routes.first().map(|r| r.place.clone());
    Outcome::Differ(Kind::Method { taken }, place)
}

/// What the end of the address does. An app that wants the slash adds none to a file, and what it
/// does with one that is there is not known; an app that wants none takes it from a file as well.
fn ending(app: &App, address: &Address) -> Option<Outcome> {
    if address.segments.is_empty() {
        return None;
    }
    if address.names_a_file() && matches!(app.ending, Ending::WithSlash(_)) {
        return address
            .trailing_slash
            .then_some(Outcome::Not(Why::EndingNotShown, None));
    }
    let again =
        |again, at: &Option<Place>| Some(Outcome::Differ(Kind::Redirected(again), at.clone()));
    match &app.ending {
        Ending::WithSlash(at) if !address.trailing_slash => again(Again::SlashMissing, at),
        Ending::WithoutSlash(at) if address.trailing_slash => again(Again::SlashTooMany, at),
        Ending::WithSlashNotShown if address.trailing_slash => {
            Some(Outcome::Not(Why::EndingNotShown, None))
        }
        Ending::NotShown => Some(Outcome::Not(Why::EndingNotShown, None)),
        _ => None,
    }
}

/// Code that may answer the address before the route does.
fn in_front(app: &App, segments: &[String]) -> Option<Place> {
    let path = segments.join("/");
    let front = app.fronts.iter().find(|front| {
        front.gates.iter().any(|gate| {
            takes(&gate.from, segments, true)
                && !gate.except.iter().any(|e| path.starts_with(e.as_str()))
        })
    })?;
    Some(front.place.clone())
}

enum Taken {
    No,
    HandedOn(Place),
    MaybeRedirected(Place),
    Redirected(Place),
}

/// What the rules in front of the routes do with the address. Redirects come first: the host and
/// the framework both ask them before anything else.
fn rules(app: &App, segments: &[String]) -> Taken {
    let all = || app.rules.iter().filter(|r| takes(&r.from, segments, true));
    // A rule may be written to stand outside the prefix, which the form does not say.
    let is_sure = |r: &&Rule| {
        r.does == Does::Redirect
            && r.exact
            && !r.conditional
            && app.prefix == BasePath::None
            && takes(&r.from, segments, app.any_case)
    };
    if let Some(rule) = all().find(is_sure) {
        return Taken::Redirected(rule.place.clone());
    }
    if let Some(rule) = all().find(|r| r.does != Does::HandOn) {
        return Taken::MaybeRedirected(rule.place.clone());
    }
    all()
        .find(|rule| !leads_nowhere(app, rule, segments))
        .map_or(Taken::No, |rule| Taken::HandedOn(rule.place.clone()))
}

/// Whether the rule sends the address to one that the app surely has no answer for.
fn leads_nowhere(app: &App, rule: &Rule, segments: &[String]) -> bool {
    let way = rule.way.as_ref().filter(|_| app.prefix == BasePath::None);
    let Some(target) = way.and_then(|(from, to)| super::sent_on::target(from, to, segments)) else {
        return false;
    };
    // `/index.html` may be a file, and `/` a page.
    let is_file = target.last().is_none_or(|last| last.contains('.'));
    let is_known = |r: &Route| fits(app, r, &target);
    // Another rule may send it on from there.
    let is_other = |r: &&Rule| r.place != rule.place || r.way != rule.way;
    let mut others = app.rules.iter().filter(is_other);
    let goes_on = others.any(|r| takes(&r.from, &target, true));
    !is_file && !goes_on && !app.routes.iter().any(is_known) && open(app, &target).is_none()
}

/// The part of the app that may answer the address without a route saying so.
fn open(app: &App, segments: &[String]) -> Option<(Why, Option<Place>)> {
    let written = Pattern(segments.iter().cloned().map(Part::Text).collect());
    let path = segments.join("/");
    app.opens
        .iter()
        .find(|o| {
            let left_out = o.except.iter().any(|e| path.starts_with(e.as_str()));
            !left_out && written.may_lie_below(&o.below)
        })
        .map(|o| (o.why, o.place.clone()))
}

/// The route that shares most with the address: a reader sees there what it was renamed to.
fn nearest(app: &App, segments: &[String]) -> Option<Place> {
    let words = |s: &str| -> Vec<String> {
        s.split(['-', '_', '.'])
            .map(str::to_ascii_lowercase)
            .collect()
    };
    let score = |route: &Route| {
        let start = route
            .pattern
            .0
            .iter()
            .zip(segments)
            .take_while(|(part, segment)| matches!(part, Part::Text(t) if t == *segment))
            .count();
        let last = match (route.pattern.0.last(), segments.last()) {
            (Some(Part::Text(a)), Some(b)) => {
                let b = words(b);
                words(a).iter().filter(|w| b.contains(w)).count()
            }
            _ => 0,
        };
        (start, last)
    };
    let mut best: Option<((usize, usize), &Route)> = None;
    for route in &app.routes {
        let now = score(route);
        if now != (0, 0) && best.is_none_or(|(so_far, _)| now > so_far) {
            best = Some((now, route));
        }
    }
    best.map(|(_, route)| route.place.clone())
}
