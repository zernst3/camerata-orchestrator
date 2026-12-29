//! Connections behind functions of the app's own: `this.tell("PAID", order)` on one side, and on
//! the other a function that somebody signed up, with `if (name === "PAID")` in it.
//!
//! Nobody can follow each way an app may take from one to the other. But all its names take the
//! same way. When nearly every name that is sent also stands somewhere else in the code, that is
//! where they are taken. Then a name that stands nowhere else has no other end, and neither has a
//! name that is asked for beside them and that nothing sends.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::{Kind, Other};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::client_server::Place;
use crate::message_ends::code::Code;
use crate::message_ends::fields::Body;
use crate::message_ends::form::{End, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::Pattern;

pub(in crate::message_ends) const ROAD: Road = Road {
    name: "Messages through functions of the app",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &[],
};

/// With fewer names than this somewhere else it may be a coincidence.
const FEWEST: usize = 4;

/// What the code of all repositories does with names.
#[derive(Debug, Default)]
pub(in crate::message_ends) struct Names {
    asked: Vec<Asked>,
    /// What the function is called that a line gives a name to, by repository, file and line.
    called: HashMap<(String, String, u32), String>,
}

/// One place that asks for several names: a `switch`, or the comparisons of a function.
#[derive(Debug, Clone)]
struct Asked {
    repo: String,
    names: Vec<(String, Place)>,
}

/// Every place of the code that compares one thing with several texts, and every call.
pub(in crate::message_ends) fn asked(code: &Code<'_, '_>, repo: &str, found: &mut Names) {
    for (file, module) in code.program.files() {
        let at_file = file;
        let tree = &module.tree;
        let mut of: BTreeMap<(NodeId, &str), Vec<NodeId>> = BTreeMap::new();
        for node in tree.subtree(tree.root()) {
            match tree.kind(node) {
                "call_expression" => {
                    let called = tree.child(node, "function").and_then(|f| {
                        let name = tree.child(f, "property").unwrap_or(f);
                        let is_name = tree.is(f, "identifier") || name != f;
                        is_name.then(|| tree.text(name))
                    });
                    if let Some(called) = called.filter(|_| !module.arguments(node).is_empty()) {
                        let file = code.program.path(file).to_string();
                        let line = Place::of(
                            code.program,
                            At {
                                file: at_file,
                                node,
                            },
                        )
                        .line;
                        let of = (repo.to_string(), file, line);
                        found.called.entry(of).or_insert_with(|| called.to_string());
                    }
                }
                "switch_case" => {
                    let value = tree.child(node, "value").filter(|v| tree.is(*v, "string"));
                    let whole = tree.parent(tree.parent(node));
                    if let Some(value) = value.filter(|_| does_something(tree, node)) {
                        of.entry((whole, "")).or_default().push(value);
                    }
                }
                "binary_expression" => {
                    let sides = tree.child(node, "left").zip(tree.child(node, "right"));
                    let Some((left, right)) = sides else {
                        continue;
                    };
                    let (from, to) = (tree.span(left).1, tree.span(right).0);
                    if !matches!(tree.between(from, to).trim(), "===" | "==") {
                        continue;
                    }
                    let (what, text) = match (tree.kind(left), tree.kind(right)) {
                        ("string", "string") => continue,
                        (_, "string") => (left, right),
                        ("string", _) => (right, left),
                        _ => continue,
                    };
                    let mut function = node;
                    while function != tree.root() && !is_function(tree.kind(function)) {
                        function = tree.parent(function);
                    }
                    of.entry((function, tree.text(what)))
                        .or_default()
                        .push(text);
                }
                _ => {}
            }
        }
        for texts in of.into_values() {
            let read = |node: NodeId| {
                let text = tree.text(node);
                let inside = text.get(1..text.len().saturating_sub(1))?;
                let place = Place::of(code.program, At { file, node });
                Some((inside.to_string(), place))
            };
            found.asked.push(Asked {
                repo: repo.to_string(),
                names: texts.into_iter().filter_map(read).collect(),
            });
        }
    }
}

/// `case "ignore": return;` waits for nothing.
fn does_something(tree: &Syntax<'_>, case: NodeId) -> bool {
    let value = tree.child(case, "value");
    let mut inside = tree.children(case).filter(|node| Some(*node) != value);
    inside.any(|node| {
        let text = tree.text(node).trim_end_matches(';').trim();
        !matches!(text, "" | "case" | ":" | "break" | "return" | "{}")
    })
}

/// Move the ends that only a function of the app connects to a road of their own.
pub(in crate::message_ends) fn add(lists: &mut Lists, others: &mut Vec<Other<'_>>, names: &Names) {
    // Where something takes each name, no name is without its other end.
    let every = Pattern::any();
    let takes_all = lists.ends.iter().filter_map(|end| {
        (end.side == Side::Receives && end.name == every).then_some(end.road.name)
    });
    let hidden = lists.gaps.iter().filter_map(|gap| {
        let is_it = gap.side != Some(Side::Sends) && gap.name == every;
        gap.road.filter(|_| is_it)
    });
    let sees_all: HashSet<&str> = takes_all.chain(hidden).collect();
    let is_loose = |end: &End| {
        // Whose web socket it is, only its names say.
        let is_open = match end.road.name.starts_with("Socket.IO") {
            true => {
                let is_open = !end.proven || sees_all.contains(end.road.name);
                is_open && !end.road.is_type_of_an_event()
            }
            false => end.road.name.starts_with("Web sockets"),
        };
        end.side == Side::Sends && is_open
    };
    let taken: HashSet<&str> = lists
        .ends
        .iter()
        .filter(|end| end.side == Side::Receives)
        .filter_map(|end| end.name.plain())
        .collect();
    let asked = &names.asked;
    let of_asked = asked.iter().flat_map(|a| {
        let names = a.names.iter();
        names.map(|(name, place)| (name.as_str(), (a.repo.as_str(), place)))
    });
    let of_asked: HashMap<&str, (&str, &Place)> = of_asked.collect();
    // Each function that sends has names of its own. One may talk to the plugins of the app.
    let mut by_function: BTreeMap<&str, (BTreeSet<&str>, BTreeSet<&str>)> = BTreeMap::new();
    for end in lists.ends.iter().filter(|end| is_loose(end)) {
        let name = end
            .name
            .plain()
            .filter(|n| !taken.contains(n) && is_a_name(n));
        let Some(name) = name else {
            continue;
        };
        let place = (end.repo.clone(), end.place.file.clone(), end.place.line);
        let called = names.called.get(&place).map_or("", String::as_str);
        let (there, nowhere) = by_function.entry(called).or_default();
        match of_asked.contains_key(name) {
            true => there.insert(name),
            false => nowhere.insert(name),
        };
    }
    // Nearly all of them, or nothing is known.
    by_function.retain(|_, (there, nowhere)| {
        !there.is_empty() && nowhere.len() <= (there.len() / 4).max(1)
    });
    let there: BTreeSet<&str> = by_function.values().flat_map(|(t, _)| t).copied().collect();
    let nowhere: BTreeSet<&str> = by_function.values().flat_map(|(_, n)| n).copied().collect();
    if there.len() < FEWEST || nowhere.len() * 4 > there.len() {
        return;
    }
    let sent: BTreeSet<&str> = there.union(&nowhere).copied().collect();
    let is_said = |name: &str, but: Option<&Place>| {
        others.iter().any(|other| {
            let is_it = but.is_some_and(|at| at.file == other.path && at.line == other.line);
            other.kind != Kind::Prose && !is_it && says(other, name)
        })
    };
    let nowhere: BTreeSet<&str> = nowhere.into_iter().filter(|n| !is_said(n, None)).collect();
    let mut added: Vec<End> = Vec::new();
    let mut read: HashSet<(String, u32)> = HashSet::new();
    let mut takes = |name: &str, repo: &str, place: &Place| {
        read.insert((place.file.clone(), place.line));
        added.push(End {
            side: Side::Receives,
            road: ROAD,
            channel: Pattern::any(),
            name: Pattern::text(name),
            other_end: OtherEnd::InTheCode,
            handler: None,
            proven: true,
            not_shown: None,
            body: Body::NotShown,
            repo: repo.to_string(),
            place: place.clone(),
        });
    };
    for name in &there {
        let (repo, place) = of_asked[name];
        takes(name, repo, place);
    }
    for one in asked {
        let known = one.names.iter().filter(|(n, _)| sent.contains(n.as_str()));
        if known.count() * 3 < one.names.len() * 2 {
            continue;
        }
        for (name, place) in &one.names {
            let name = name.as_str();
            if !sent.contains(name) && !taken.contains(name) && !is_said(name, Some(place)) {
                takes(name, &one.repo, place);
            }
        }
    }
    let moved: HashSet<String> = there
        .iter()
        .chain(&nowhere)
        .map(ToString::to_string)
        .collect();
    for end in &mut lists.ends {
        if is_loose(end) && end.name.plain().is_some_and(|name| moved.contains(name)) {
            end.road = ROAD;
            end.channel = Pattern::any();
            end.other_end = OtherEnd::InTheCode;
            end.proven = true;
            end.body = Body::NotShown;
        }
    }
    lists.ends.extend(added);
    // A socket whose side isn't shown was read once for each side.
    let mut seen: Vec<End> = Vec::with_capacity(lists.ends.len());
    for end in lists.ends.drain(..) {
        if end.road != ROAD || !seen.contains(&end) {
            seen.push(end);
        }
    }
    lists.ends = seen;
    others.retain(|other| !read.contains(&(other.path.to_string(), other.line)));
}

/// `error` and `close` say nothing of whose they are.
fn is_a_name(name: &str) -> bool {
    const OF_ALL: &[&str] = &[
        "close",
        "connect",
        "data",
        "disconnect",
        "end",
        "error",
        "message",
        "open",
        "ping",
        "pong",
        "ready",
    ];
    name.len() > 1 && !OF_ALL.contains(&name)
}

/// Whether a text that is no end holds the name as a whole.
fn says(other: &Other<'_>, name: &str) -> bool {
    match other.kind {
        Kind::File => {
            let text = other.text;
            let quotes = [('"', '"'), ('\'', '\''), ('`', '`')];
            quotes
                .iter()
                .any(|(from, to)| text.contains(&format!("{from}{name}{to}")))
        }
        _ => other.text == name,
    }
}
