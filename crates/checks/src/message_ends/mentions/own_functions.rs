//! Connections behind functions of the app's own: `this.tell("PAID", order)` on one side, and on
//! the other a function that somebody signed up, with `if (name === "PAID")` in it.
//!
//! Nobody can follow each way an app may take from one to the other. But all its names take the
//! same way. When nearly every name that is sent also stands somewhere else in the code, that is
//! where they are taken. Then a name that stands nowhere else has no other end, and neither has a
//! name that is asked for beside them and that nothing sends.
//!
//! The same words alone are no proof: a menu has `copy` and `undo` too. So the place that asks has
//! to run in a program that receives on this very connection. And it must not get its words from
//! somewhere else: from calls that show them, or from a package that runs it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::on_the_way::{added, Added};
use super::own_fields::{self, known, Known, Of};
use super::{Kind, Other};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId, Value};
use crate::client_server::Place;
use crate::message_ends::code::{Code, Run};
use crate::message_ends::fields::switched::Switched;
use crate::message_ends::fields::Body;
use crate::message_ends::form::{End, Lists, OtherEnd, Road, Side};
use crate::message_ends::pattern::Pattern;
use crate::message_ends::readers::web_socket::received_out_of_sight;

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
    /// The fields that some code puts into an object it got.
    pub(super) put_in: HashSet<String>,
    /// What the functions that receive put into the messages of a road.
    pub(super) added: BTreeMap<&'static str, Added>,
}

/// One place that asks for several names: a `switch`, or the comparisons of a function.
#[derive(Debug, Clone)]
pub(super) struct Asked {
    pub(super) repo: String,
    pub(super) names: Vec<(String, Place, Option<Of>)>,
    /// The roads on which its program receives.
    pub(super) roads: BTreeSet<&'static str>,
}

/// Every place of the code that compares one thing with several texts, and every call.
pub(in crate::message_ends) fn asked(
    code: &Code<'_, '_>,
    repo: &str,
    lists: &Lists,
    is_only_one: bool,
    found: &mut Names,
) {
    let receiving = receivers(repo, lists);
    let mut receivers: BTreeMap<&'static str, BTreeSet<FileId>> = BTreeMap::new();
    for (road, places) in &receiving {
        let files = places
            .iter()
            .filter_map(|at| code.program.file_at(&at.file));
        receivers.entry(road).or_default().extend(files);
    }
    // Looking for the callers of every function that asks for something takes long. Where nobody
    // sends one of its names it says nothing. Another repository may still be to come.
    let sent = lists.ends.iter().filter(|end| end.side == Side::Sends);
    let sent: HashSet<&str> = sent.filter_map(|end| end.name.plain()).collect();
    let is_sent = |tree: &Syntax<'_>, node: &NodeId| {
        let text = tree.text(*node);
        let inside = text.get(1..text.len().saturating_sub(1));
        !is_only_one || inside.is_some_and(|name| sent.contains(name))
    };
    let mut has_messages: BTreeSet<&'static str> = BTreeSet::new();
    for (file, module) in code.program.files() {
        let at_file = file;
        let tree = &module.tree;
        let mut of: BTreeMap<(NodeId, &str), (NodeId, Vec<NodeId>)> = BTreeMap::new();
        for node in tree.subtree(tree.root()) {
            own_fields::put_in(module, node, &mut found.put_in);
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
                    let what = tree.child(whole, "value").unwrap_or(whole);
                    if let Some(value) = value.filter(|_| does_something(tree, node)) {
                        let (_, all) = of.entry((whole, "")).or_insert((what, Vec::new()));
                        all.push(value);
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
                    let asks = of.entry((function, tree.text(what)));
                    asks.or_insert((what, Vec::new())).1.push(text);
                }
                _ => {}
            }
        }
        let meet = |other: &FileId| code.program.programs().meet(*other, file);
        let roads = receivers.iter().filter(|(_, all)| all.iter().any(meet));
        let roads: BTreeSet<&'static str> = roads.map(|(road, _)| *road).collect();
        for (what, texts) in of.into_values() {
            let is_open = !roads.is_empty()
                && texts.iter().any(|text| is_sent(tree, text))
                && !has_words_of_its_own(code, At { file, node: what });
            let what = At { file, node: what };
            if is_open {
                has_messages.extend(&roads);
            }
            let message = is_open.then(|| Switched::on(code, what)).flatten();
            let read = |node: NodeId| {
                let text = tree.text(node);
                let inside = text.get(1..text.len().saturating_sub(1))?;
                let place = Place::of(code.program, At { file, node });
                let of = message.as_ref().map(|message| Of {
                    key: message.key().map(ToString::to_string),
                    taken: message.taken(inside),
                });
                Some((inside.to_string(), place, of))
            };
            found.asked.push(Asked {
                repo: repo.to_string(),
                names: texts.into_iter().filter_map(read).collect(),
                roads: match is_open {
                    true => roads.clone(),
                    false => BTreeSet::new(),
                },
            });
        }
    }
    for road in has_messages {
        let more = added(code, &receiving[road]);
        found.added.entry(road).or_default().join(more);
    }
}

/// Whether the code shows where the asking function gets its words, and that is no connection: a
/// menu calls `run("copy")`, and `useReducer(reduce)` or a key runs a function of its own.
fn has_words_of_its_own(code: &Code<'_, '_>, what: At) -> bool {
    let Some(module) = code.program.module(what.file) else {
        return false;
    };
    let mut node = module.bare(what.node);
    let mut fields = Vec::new();
    while let Some(of) = module.tree.child(node, "object") {
        fields.extend(
            module
                .tree
                .child(node, "property")
                .map(|p| module.tree.text(p)),
        );
        node = module.bare(of);
    }
    let file = what.file;
    let Value::Param(file, param) = code.program.value(At { file, node }) else {
        return false;
    };
    fields.extend(param.path.iter().rev());
    let runs = code.runs_of(At {
        file,
        node: param.function,
    });
    let is_own = |run: &Run| match run {
        Run::NotShown => false,
        // `connect(run)` of the app's own code may give it messages.
        Run::Handed(call) => {
            let listens = code.method(*call).is_some_and(|(_, method)| {
                method == "addEventListener" && !says_message(code, *call)
            });
            let maker = code.called_from(*call);
            let is_package =
                maker.is_some_and(|(package, _)| !package.is_empty() && !code.is_hidden(&package));
            listens || is_package
        }
        Run::Called(call) => {
            let given = code.argument(*call, param.index);
            given.is_some_and(|given| match fields.as_slice() {
                [] => code.names(given).iter().all(|n| !n.pattern.is_open()),
                [field] => code.object(given).is_some_and(|object| {
                    let names = code.names_of_member(object, field).unwrap_or_default();
                    !names.is_empty() && names.iter().all(|n| !n.pattern.is_open())
                }),
                _ => false,
            })
        }
    };
    !runs.is_empty() && runs.iter().all(is_own)
}

/// `window.addEventListener("message", f)`
fn says_message(code: &Code<'_, '_>, call: At) -> bool {
    let names = code.argument(call, 0).map(|name| code.names(name));
    names.is_none_or(|names| {
        let mut names = names.iter();
        names.any(|n| n.pattern.plain().is_none_or(|name| name == "message"))
    })
}

/// The places of a repository that receive something, by road.
fn receivers<'l>(repo: &str, lists: &'l Lists) -> BTreeMap<&'static str, Vec<&'l Place>> {
    let ends = lists.ends.iter().filter(|end| end.side == Side::Receives);
    let ends = ends.map(|end| (&end.repo, end.road.name, &end.place));
    let gaps = lists.gaps.iter().filter_map(|gap| {
        let road = match gap.side {
            Some(Side::Receives) => gap.road,
            _ => received_out_of_sight(gap),
        };
        Some((&gap.repo, road?, &gap.place))
    });
    let mut found: BTreeMap<&'static str, Vec<&Place>> = BTreeMap::new();
    for (_, road, place) in ends.chain(gaps).filter(|(of, ..)| *of == repo) {
        found.entry(road).or_default().push(place);
    }
    found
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
        // Somebody else's server takes what is sent there, and no function of the app.
        end.side == Side::Sends && is_open && end.other_end == OtherEnd::InTheCode
    };
    let taken: HashSet<&str> = lists
        .ends
        .iter()
        .filter(|end| end.side == Side::Receives)
        .filter_map(|end| end.name.plain())
        .collect();
    // On the way back the same name is another message.
    let is_taken_there: HashSet<(&str, String)> = lists
        .ends
        .iter()
        .filter(|end| end.side == Side::Receives)
        .filter_map(|end| Some((end.road.name, end.name.plain()?.to_string())))
        .collect();
    let is_taken_there =
        |end: &End, name: &str| is_taken_there.contains(&(end.road.name, name.to_string()));
    let used: HashSet<&str> = lists
        .ends
        .iter()
        .filter(|end| is_loose(end))
        .map(|end| end.road.name)
        .collect();
    let asked: Vec<&Asked> = names
        .asked
        .iter()
        .filter(|asked| asked.roads.iter().any(|road| used.contains(road)))
        .collect();
    let mut of_asked: HashMap<&str, Vec<(&str, &Place)>> = HashMap::new();
    for one in &asked {
        for (name, place, _) in &one.names {
            let of = of_asked.entry(name.as_str()).or_default();
            of.push((one.repo.as_str(), place));
        }
    }
    // Each function that sends has names of its own. One may talk to the plugins of the app.
    let mut by_function: BTreeMap<&str, (BTreeSet<&str>, BTreeSet<&str>)> = BTreeMap::new();
    for end in lists.ends.iter().filter(|end| is_loose(end)) {
        let name = end
            .name
            .plain()
            .filter(|n| !is_taken_there(end, n) && is_a_name(n));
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
    let mut senders: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, end) in lists.ends.iter().enumerate() {
        let name = end.name.plain().and_then(|name| there.get(name));
        if let Some(name) = name.filter(|name| is_loose(end) && !is_taken_there(end, name)) {
            senders.entry(name).or_default().push(at);
        }
    }
    let Known {
        mut given,
        taken: of_taken,
    } = known(&lists.ends, &senders, &asked, names);
    let mut takes = |name: &str, repo: &str, place: &Place, body: Body| {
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
            body,
            repo: repo.to_string(),
            place: place.clone(),
        });
    };
    for name in &there {
        if let Some(all) = of_taken.get(name) {
            for (repo, place, taken) in all {
                takes(name, repo, place, Body::Taken(taken.clone()));
            }
        } else if let Some((repo, place)) = of_asked[name].last() {
            takes(name, repo, place, Body::NotShown);
        }
    }
    for one in &asked {
        let known = one.names.iter().filter(|(n, ..)| sent.contains(n.as_str()));
        if known.count() * 3 < one.names.len() * 2 {
            continue;
        }
        for (name, place, _) in &one.names {
            let name = name.as_str();
            if !sent.contains(name) && !taken.contains(name) && !is_said(name, Some(place)) {
                takes(name, &one.repo, place, Body::NotShown);
            }
        }
    }
    let moved: HashSet<String> = there
        .iter()
        .chain(&nowhere)
        .map(ToString::to_string)
        .collect();
    for (at, end) in lists.ends.iter_mut().enumerate() {
        let mut name = end.name.plain().into_iter();
        let is_moved = name.any(|name| moved.contains(name) && !is_taken_there(end, name));
        if is_loose(end) && is_moved {
            end.road = ROAD;
            end.channel = Pattern::any();
            end.other_end = OtherEnd::InTheCode;
            end.proven = true;
            end.body = given.remove(&at).unwrap_or_default();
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
