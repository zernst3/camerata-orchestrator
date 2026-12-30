//! Web sockets without a library. A message is text, mostly an object that says itself what it is:
//! `socket.send(JSON.stringify({ type: "paid", ... }))`. That field is the name, and which field
//! it is counts as the channel.

pub(in crate::message_ends) mod address;
mod kept;
mod sent_on;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::{Library, Use};
use address::{own_pairs, Address, Socket};

use crate::client_server::app::flow::{Act, Start};
use crate::client_server::syntax::{plain_key, At, FileId, Value};
use crate::message_ends::code::written::Runs;
use crate::message_ends::code::{both, By, Code, Item, Maker, Written};
use crate::message_ends::fields::given::{changed, given};
use crate::message_ends::fields::got::gets_text;
use crate::message_ends::fields::kinds::{kinds, Others, KEYS};
use crate::message_ends::fields::taken::Wire;
use crate::message_ends::fields::{Body, Given, Shape, Taken};
use crate::message_ends::form::{Apart, End, Gap, Lists, OtherEnd, Road, Side};
use crate::message_ends::nameless::NAMELESS;
use crate::message_ends::pattern::{Fit, Pattern};
use kept::Kept;

pub(in crate::message_ends) const TO_APP: Road = Road {
    name: "Web sockets, server to app",
    back: Some("Web sockets, app to server"),
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: true,
    signs: &["send", "socket"],
};
pub(in crate::message_ends) const TO_SERVER: Road = Road {
    name: "Web sockets, app to server",
    back: Some("Web sockets, server to app"),
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: true,
    signs: &["send", "socket"],
};
/// Messages that say nothing of what they are.
pub(in crate::message_ends) const NO_NAME: &str = "Web sockets, messages without a type";
/// Connections that the reader loses sight of.
const HANDED_ON: &str = "Web sockets that are made here and used out of sight";
const SERVER_HANDED_ON: &str = "Web sockets of a server that is made here and used out of sight";
pub(in crate::message_ends) const NOT_COMPARED: &str = "messages of this kind are not read";
pub(in crate::message_ends) const ELSEWHERE: &str =
    "the code does not show the program at the other end of this web socket";
const SEES_EVERY: &str = "a function that sees every message may handle it";
const NOT_FOLLOWED: &str = "what becomes of a message is not followed here";

pub(super) const LIBRARY: Library = Library {
    read,
    settle,
    roads: &[TO_APP, TO_SERVER],
    family: "",
    follows: |_, _| Use::Harmless,
};

/// Packages whose main export is a web socket of the browser's kind.
const LIKE_THE_BROWSERS: &[&str] = &[
    "ws",
    "isomorphic-ws",
    "reconnecting-websocket",
    "partysocket",
    "robust-websocket",
    "websocket",
];

/// Functions of the app that hand a connection on, one to the next.
const MAX_HANDED: usize = 4;

/// Which end of a connection it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Part {
    App,
    Server,
}

impl Part {
    fn sends_on(self) -> Road {
        match self {
            Part::App => TO_SERVER,
            Part::Server => TO_APP,
        }
    }

    fn receives_on(self) -> Road {
        match self {
            Part::App => TO_APP,
            Part::Server => TO_SERVER,
        }
    }
}

struct Walk<'c, 'p, 's> {
    code: &'c Code<'p, 's>,
    lists: &'c mut Lists,
    /// Every call and every handler that was looked at.
    seen: HashSet<(At, Part)>,
    parts: BTreeMap<Part, BTreeSet<At>>,
    kept: Kept<'s>,
    /// The file of the connection that is looked at, and whether it leads to one program.
    connection: Option<(FileId, bool)>,
    /// Whether a caller gives its address.
    is_given: bool,
}

fn read(code: &Code<'_, '_>, lists: &mut Lists) {
    let mut walk = Walk {
        code,
        lists,
        seen: HashSet::new(),
        parts: BTreeMap::new(),
        kept: Kept::default(),
        connection: None,
        is_given: false,
    };
    for call in code.calls() {
        walk.made_by(call);
    }
    walk.by_the_platform();
    if !walk.parts.is_empty() || code.uses_package(|package| package == "ws") {
        for call in code.calls() {
            walk.by_name(call);
        }
    }
}

impl<'s> Walk<'_, '_, 's> {
    fn made_by(&mut self, call: At) {
        let code = self.code;
        let is_new = code.program.kind(call) == "new_expression";
        if let Some((package, path)) = code.called_from(call) {
            let path = match path.as_slice() {
                ["default", rest @ ..] => rest,
                all => all,
            };
            match (package.as_str(), path) {
                ("ws", ["Server" | "WebSocketServer"]) if is_new => {
                    return self.server(call);
                }
                ("", ["WebSocket"] | ["window" | "globalThis" | "self", "WebSocket"]) if is_new => {
                    return self.connection(call);
                }
                (package, [] | ["WebSocket" | "w3cwebsocket"])
                    if is_new && LIKE_THE_BROWSERS.contains(&package) =>
                {
                    return self.connection(call);
                }
                _ => {}
            }
        }
        // `app.ws("/live", (socket) => ...)`, `app.get("/live", { websocket: true }, ...)`
        let Some((_, method)) = code.method(call) else {
            return;
        };
        let has_option = || {
            let option = code.argument(call, 1).and_then(|o| code.object(o));
            option.is_some_and(|o| code.names_of_member(o, "websocket").is_some())
        };
        let index = match method {
            "ws" => 1,
            "get" if has_option() => 2,
            _ => return,
        };
        let handler = code.argument(call, index);
        if let Some(function) = handler.and_then(|h| code.function(h)) {
            let path = code.argument(call, 0).map(|path| code.names(path));
            let path = path.as_deref().and_then(only_text);
            self.count(
                Part::Server,
                function,
                Address::of_server(None, path.as_deref()),
            );
            self.follow(Start::Param(function, 0), function, Part::Server, false);
        }
    }

    /// `new WebSocket(address)`
    fn connection(&mut self, call: At) {
        let names = self.code.argument(call, 0).map(|a| self.code.names(a));
        let is_elsewhere = names.is_some_and(|names| {
            !names.is_empty() && names.iter().all(|name| is_foreign(name.pattern.start()))
        });
        let gaps = [
            (Side::Sends, Part::App.sends_on()),
            (Side::Receives, Part::App.receives_on()),
        ];
        for (side, road) in gaps {
            // `settle` looks at the connection that it is about.
            let place = self.code.gap(Some(side), road, call, "").place;
            let gap = self.code.gap_elsewhere(Some(side), road, call);
            self.lists.gaps.extend(gap.map(|gap| Gap { place, ..gap }));
        }
        if !is_elsewhere {
            let address = self.address_of_page(call);
            self.count(Part::App, call, address);
        }
        let address = self.code.argument(call, 0);
        let is_given = |a: At| matches!(self.code.program.value(a), Value::Param(..));
        self.is_given = address.is_none_or(is_given);
        self.follow(Start::Made(call), call, Part::App, is_elsewhere);
        self.is_given = false;
    }

    /// `new WebSocketServer({ port })`
    fn server(&mut self, call: At) {
        for (path, act) in self.code.uses(Start::Made(call)) {
            let Act::Called(used) = act else {
                continue;
            };
            let handler = match path.as_slice() {
                ["on" | "once" | "addListener"] if self.is_named(used, "connection") => 1,
                ["clients", "forEach"] => 0,
                ["handleUpgrade"] => 3,
                _ => continue,
            };
            let handler = self.code.argument(used, handler);
            match handler.and_then(|h| self.code.function(h)) {
                Some(function) => {
                    if path != ["clients", "forEach"] {
                        let address = self.address_of_server(call);
                        self.count(Part::Server, function, address);
                    }
                    let start = Start::Param(function, 0);
                    self.follow(start, function, Part::Server, false);
                }
                None => self.hide(Part::Server, used),
            }
        }
        let is_used = self.parts.get(&Part::Server).is_some_and(|p| !p.is_empty());
        if !is_used {
            self.out_of_sight(call, Part::Server);
        }
        self.parts.entry(Part::Server).or_default().insert(call);
    }

    fn is_named(&self, call: At, event: &str) -> bool {
        let names = self
            .code
            .argument(call, 0)
            .map(|name| self.code.names(name));
        names.is_some_and(|names| names.iter().any(|n| n.pattern.plain() == Some(event)))
    }

    /// One more connection of the repository, or one more place where a server takes them.
    fn count(&mut self, part: Part, at: At, address: Address) {
        let repo = self.code.gap(None, TO_APP, at, "").repo;
        self.lists.sockets.push(Socket {
            repo,
            is_app: part == Part::App,
            address,
        });
    }

    /// `new WebSocket(url)`: what all texts that it may be have in common.
    fn address_of_page(&self, call: At) -> Address {
        let names = self.code.argument(call, 0).map(|a| self.code.names(a));
        let all = names.unwrap_or_default().into_iter();
        let mut all = all.map(|name| Address::of_page(&name.pattern.to_string()));
        match all.next() {
            Some(first) if all.all(|other| other == first) => first,
            _ => Address::default(),
        }
    }

    /// `new WebSocketServer({ port: 8080, path: "/live" })`
    fn address_of_server(&self, call: At) -> Address {
        let options = self.code.argument(call, 0);
        let Some(options) = options.and_then(|options| self.code.object(options)) else {
            return Address::default();
        };
        let path = self.code.names_of_member(options, "path");
        let port = self.code.member_in(options, "port").and_then(|port| {
            let port = match self.code.program.value(port) {
                Value::Code(made) => made,
                _ => port,
            };
            let module = self.code.program.module(port.file)?;
            // `process.env.PORT || 8080`
            let text = module.tree.text(port.node);
            Some(text.rsplit(['|', '?']).next().unwrap_or(text).trim())
        });
        Address::of_server(port, path.as_deref().and_then(only_text).as_deref())
    }

    fn follow(&mut self, start: Start<'s>, at: At, part: Part, is_elsewhere: bool) {
        self.parts.entry(part).or_default().insert(at);
        self.connection = Some((at.file, !self.is_given));
        if let Start::Param(function, 0) = start {
            self.keep(function, part);
        }
        let before = self.seen.len() + self.lists.gaps.len();
        for (path, act) in self.code.uses(start) {
            let path = match path.as_slice() {
                ["socket", rest @ ..] if !rest.is_empty() => rest,
                all => all,
            };
            match (path, act) {
                (["send"], Act::Called(call)) => self.sends(call, part, is_elsewhere, true),
                (["send"], Act::Written(_)) => {
                    self.lists.added_to.insert(part.sends_on().name);
                }
                (["onmessage"], Act::Written(Some(handler))) => {
                    self.receives(handler, handler, part, "data", is_elsewhere);
                }
                (["addEventListener"], Act::Called(call)) => {
                    self.listens(call, part, "data", is_elsewhere);
                }
                (["on" | "once" | "addListener"], Act::Called(call)) => {
                    self.listens(call, part, "", is_elsewhere);
                }
                ([], Act::Leaves(Some(call))) => {
                    if let Maker::Package(package, _) = self.code.maker(call) {
                        if !package.is_empty() {
                            self.hide(part, call);
                        }
                    }
                }
                _ => {}
            }
        }
        // Nothing of it is read, and somebody has to know.
        let is_made_here = matches!(start, Start::Made(_));
        if is_made_here && before == self.seen.len() + self.lists.gaps.len() {
            self.out_of_sight(at, part);
        }
    }

    /// Anything may be sent and received here.
    fn hide(&mut self, part: Part, at: At) {
        let why = "a connection is handed to code that is not read";
        let sends = self.code.gap(Some(Side::Sends), part.sends_on(), at, why);
        let receives = part.receives_on();
        let receives = self.code.gap(Some(Side::Receives), receives, at, why);
        self.lists.gaps.extend([sends, receives]);
    }

    /// `client.send(JSON.stringify(...))`, where only the name says what `client` is.
    fn by_name(&mut self, call: At) {
        let Some((object, method)) = self.code.method(call) else {
            return;
        };
        if !matches!(method, "send" | "on" | "addEventListener") {
            return;
        }
        self.connection = None;
        let handed = self.is_handed_in(object, MAX_HANDED);
        let is_kept = self.is_kept(object) || handed.is_some();
        // A function that also gets something else sends something else too.
        let proven = handed != Some(false);
        let is_named = self.code.last_name(object).is_some_and(is_called_a_socket)
            && self.code.maker(object).is_open();
        if !(is_named || is_kept) || self.seen.iter().any(|(seen, _)| *seen == call) {
            return;
        }
        if self.is_of_another_table(object) {
            // Nothing says what is in there.
            if let Some(part) = self.part_of(call).filter(|_| method == "send") {
                let why = "a table holds what sends here, and nothing shows a connection in it";
                let gap = self.code.gap(Some(Side::Sends), part.sends_on(), call, why);
                self.lists.gaps.push(gap);
            }
            return;
        }
        let kept = self.kept.part().filter(|_| is_kept);
        let Some(part) = kept.or_else(|| self.part_of(call)) else {
            return;
        };
        match method {
            "send" => {
                let given = self.code.argument(call, 0);
                if given.is_some_and(|given| !messages(self.code, given).is_empty()) {
                    self.sends(call, part, false, proven);
                }
            }
            "on" => self.listens(call, part, "", false),
            "addEventListener" => self.listens(call, part, "data", false),
            _ => {}
        }
    }

    /// The end of the connections whose program a place belongs to.
    fn part_of(&self, at: At) -> Option<Part> {
        let programs = self.code.program.programs();
        let mut near = self.parts.iter().filter(|(_, places)| {
            let mut places = places.iter();
            places.any(|place| programs.meet(place.file, at.file))
        });
        match (near.next(), near.next()) {
            (Some((part, _)), None) => Some(*part),
            _ => None,
        }
    }

    // ── ends ─────────────────────────────────────────────────────────────────

    fn sends(&mut self, call: At, part: Part, is_elsewhere: bool, proven: bool) {
        if !self.seen.insert((call, part)) {
            return;
        }
        let code = self.code;
        let Some(text) = code.argument(call, 0) else {
            return;
        };
        let road = part.sends_on();
        let messages = messages(code, text);
        if messages.is_empty() {
            // Plain text and bytes have no name.
            match self.may_be_an_object(text) {
                true => self.handed_on(call, road, is_elsewhere, (text, true)),
                false => self.no_name(call),
            }
            return;
        }
        // `waiting = localStorage.getItem("waiting")`, beside messages that are known.
        let is_more = |item: &Item| match item {
            Item::Object(..) => false,
            Item::NotShown => true,
            Item::Code(at, _) => !is_text_of(code, *at) && self.may_be_an_object(*at),
        };
        if code.sent(text).iter().any(is_more) {
            self.not_shown(call, road, is_elsewhere);
        }
        for (message, outer) in messages {
            for item in code.sent(message) {
                let (object, by) = match item {
                    Item::Object(object, by) => (object, both(by, outer)),
                    Item::Code(..) | Item::NotShown => {
                        self.handed_on(call, road, is_elsewhere, (message, false));
                        continue;
                    }
                };
                let used = used_by(code, message, object, by);
                code.mark_used(&used);
                let mut names = set_later(code, names_in(code, object, by), &used);
                let is_nameless = names.is_empty();
                if is_nameless {
                    self.no_name(call);
                    names.push((Some(""), Written::of(Pattern::text(NAMELESS))));
                }
                for (key, mut name) in names {
                    name.by = both(name.by, by);
                    let channel = key.map_or_else(Pattern::open, Pattern::text);
                    let mut end = code.end(Side::Sends, road, &channel, &name, call);
                    let by = name.by.map(|by| by.call);
                    let mut body = given(code, &[object], call, by);
                    let mut change = |body: &mut Given| {
                        if let Some(shape) = body.values.first_mut() {
                            used.iter().for_each(|used| changed(code, *used, shape));
                        }
                    };
                    change(&mut body);
                    body.each_way(&mut change);
                    end.body = Body::Given(body);
                    end.proven &= proven;
                    match is_nameless {
                        true => self.add_nameless(end, is_elsewhere),
                        false => self.add(end, is_elsewhere),
                    }
                }
            }
        }
    }

    /// Whether a value that is sent may be the text of an object.
    fn may_be_an_object(&self, text: At) -> bool {
        match self.code.program.value(text) {
            Value::Code(made) => {
                let kind = self.code.program.kind(made);
                !matches!(
                    kind,
                    "string" | "template_string" | "new_expression" | "number" | "array"
                )
            }
            _ => true,
        }
    }

    /// `client.send(data)`: what comes in goes out again. `value` is the message, or its text.
    fn handed_on(
        &mut self,
        call: At,
        road: Road,
        is_elsewhere: bool,
        (value, is_text): (At, bool),
    ) {
        self.not_shown(call, road, is_elsewhere);
        let mut body = given(self.code, &[value], call, None);
        let mut parse =
            |given: &mut Given| given.values.iter_mut().for_each(Shape::is_sent_as_text);
        if is_text {
            parse(&mut body);
            body.each_way(&mut parse);
        }
        if let Some(end) = self
            .lists
            .ends
            .iter_mut()
            .rev()
            .find(|end| end.name.is_open())
        {
            if end.place == self.code.place(call) {
                end.body = Body::Given(body);
            }
        }
    }

    fn not_shown(&mut self, call: At, road: Road, is_elsewhere: bool) {
        let open = Written::open();
        let end = self
            .code
            .end(Side::Sends, road, &Pattern::open(), &open, call);
        self.add(end, is_elsewhere);
    }

    /// A message that doesn't say what it is needs no receiver of its own.
    fn add_nameless(&mut self, mut end: End, is_elsewhere: bool) {
        end.other_end = match is_elsewhere {
            true => OtherEnd::Outside(ELSEWHERE),
            false => OtherEnd::NotNeeded,
        };
        self.lists.nameless.push(end);
    }

    fn add(&mut self, mut end: End, is_elsewhere: bool) {
        if is_elsewhere {
            end.other_end = OtherEnd::Outside(ELSEWHERE);
        }
        if let Some((file, is_one)) = self.connection {
            let connection = self.code.program.path(file).to_string();
            if connection != end.place.file {
                let (repo, messages, is_app) = end_of(&end);
                self.lists.apart.insert(Apart {
                    repo,
                    connection,
                    messages,
                    is_app,
                    is_one,
                });
            }
        }
        if !self.lists.ends.contains(&end) {
            self.lists.ends.push(end);
        }
    }

    fn out_of_sight(&mut self, at: At, part: Part) {
        let gap = self.code.gap(None, TO_APP, at, NOT_COMPARED);
        self.lists.gaps.push(Gap {
            road: Some(match part {
                Part::App => HANDED_ON,
                Part::Server => SERVER_HANDED_ON,
            }),
            ..gap
        });
    }

    fn no_name(&mut self, at: At) {
        let gap = no_name(self.code.gap(None, TO_APP, at, NOT_COMPARED));
        self.lists.gaps.push(gap);
    }

    /// `socket.on("message", f)`
    fn listens(&mut self, call: At, part: Part, text: &str, is_elsewhere: bool) {
        if self.is_named(call, "message") {
            if let Some(handler) = self.code.argument(call, 1) {
                self.receives(call, handler, part, text, is_elsewhere);
            }
        }
    }

    /// `b = null` of `a = b = null`
    fn right_of(&self, at: At) -> Option<At> {
        let tree = &self.code.program.module(at.file)?.tree;
        let is_it = tree.is(at.node, "assignment_expression");
        let node = tree.child(at.node, "right").filter(|_| is_it)?;
        Some(At { node, ..at })
    }

    /// `class Room { webSocketMessage(ws, message) {} }`: the platform calls it.
    fn by_the_platform(&mut self) {
        const CALLED: &str = "webSocketMessage";
        for (file, module) in self.code.program.files() {
            let tree = &module.tree;
            if !tree.text(tree.root()).contains(CALLED) {
                continue;
            }
            for node in tree.subtree(tree.root()) {
                let name = tree.child(node, "name").map(|name| tree.text(name));
                if !tree.is(node, "method_definition") || name != Some(CALLED) {
                    continue;
                }
                let method = At { file, node };
                self.count(Part::Server, method, Address::default());
                self.follow(Start::Param(method, 0), method, Part::Server, false);
                self.receives_as(method, method, Part::Server, ("", 1), false);
            }
        }
    }

    fn receives(&mut self, at: At, handler: At, part: Part, text: &str, is_elsewhere: bool) {
        self.receives_as(at, handler, part, (text, 0), is_elsewhere);
    }

    /// `text` is the field that holds the text of the message, in the value at `index`.
    fn receives_as(
        &mut self,
        at: At,
        handler: At,
        part: Part,
        (text, index): (&str, usize),
        is_elsewhere: bool,
    ) {
        if !self.seen.insert((at, part)) {
            return;
        }
        let code = self.code;
        // `socket.onmessage = null`: it stops to listen.
        let mut given = handler;
        while let Some(right) = self.right_of(given) {
            given = right;
        }
        if matches!(code.program.kind(given), "null" | "undefined") {
            return;
        }
        let road = part.receives_on();
        let place = code.gap(None, road, at, "").place;
        let gets = gets_text(code, handler, index, text, (road, place));
        self.lists.gets.extend(gets);
        let wire = Wire {
            text: Some(text.to_string())
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect(),
            at: index,
        };
        if sent_on::is_only_sent_on(code, handler, (text, index)) {
            // It takes whatever comes, and nothing has to.
            self.every(at, road, None, is_elsewhere);
            if let Some(end) = self.lists.ends.last_mut() {
                if !is_elsewhere {
                    end.other_end = OtherEnd::NotNeeded;
                }
            }
            return;
        }
        let Some(found) = kinds(code, handler, wire) else {
            let gap = code.gap(Some(Side::Receives), road, at, NOT_FOLLOWED);
            self.lists.gaps.push(gap);
            return;
        };
        let Some(key) = found.key else {
            if found.others != Others::Nothing {
                self.no_name(at);
                self.every(at, road, found.of_every, is_elsewhere);
            }
            return;
        };
        for kind in found.all {
            let mut end = code.end(
                Side::Receives,
                road,
                &Pattern::text(&key),
                &kind.name,
                kind.at,
            );
            end.handler = Some(kind.handler);
            end.body = Body::Taken(kind.taken);
            if !kind.needs_a_sender {
                end.other_end = OtherEnd::NotNeeded;
            }
            self.add(end, is_elsewhere);
        }
        match found.others {
            Others::Nothing => {}
            Others::NotKnown => {
                let gap = code.gap(Some(Side::Receives), road, at, SEES_EVERY);
                self.lists.gaps.push(gap);
            }
            Others::Every => self.every(at, road, None, is_elsewhere),
        }
    }

    fn every(&mut self, at: At, road: Road, taken: Option<Taken>, is_elsewhere: bool) {
        let every = Written::of(Pattern::any());
        let mut end = self
            .code
            .end(Side::Receives, road, &Pattern::any(), &every, at);
        if let Some(taken) = taken {
            // Messages without names: that none fits says nothing.
            end.other_end = OtherEnd::NotNeeded;
            end.body = Body::Taken(taken);
        }
        self.add(end, is_elsewhere);
    }
}

/// What a value holds that is sent as text: the arguments of `JSON.stringify`, each with the
/// call of the helper that gives it.
pub(super) fn messages(code: &Code<'_, '_>, at: At) -> Vec<(At, Option<By>)> {
    let items = code.sent(at).into_iter();
    let items = items.filter_map(|item| {
        let Item::Code(call, by) = item else {
            return None;
        };
        let of = code.argument(call, 0).filter(|_| is_text_of(code, call));
        Some((of?, by))
    });
    items.collect()
}

/// The road on which something receives that is made here and used out of sight.
pub(in crate::message_ends) fn received_out_of_sight(gap: &Gap) -> Option<&'static str> {
    match gap.road? {
        HANDED_ON => Some(Part::App.receives_on().name),
        SERVER_HANDED_ON => Some(Part::Server.receives_on().name),
        _ => None,
    }
}

/// `JSON.stringify(message)`
fn is_text_of(code: &Code<'_, '_>, call: At) -> bool {
    let of = code.called_from(call);
    of.is_some_and(|(package, path)| package.is_empty() && path == ["JSON", "stringify"])
}

/// The names by which an object is handed on until it is sent: `data` of `tell(ws, data)`, and
/// `message` of `JSON.stringify(message)` in that function.
fn used_by(code: &Code<'_, '_>, message: At, object: At, by: Option<By>) -> Vec<At> {
    let mut found: Vec<At> = Vec::new();
    let is_it = |at: &At| {
        *at != object && matches!(code.program.value(*at), Value::Code(made) if made == object)
    };
    if let Some(by) = by {
        found.extend(code.arguments(by.call).into_iter().filter(is_it));
    }
    if message != object {
        found.push(message);
    }
    found
}

/// The names of a message after everything that is done to it on the way: `data.type = "paid"`.
fn set_later(
    code: &Code<'_, '_>,
    names: Vec<(Option<&'static str>, Written)>,
    used: &[At],
) -> Vec<(Option<&'static str>, Written)> {
    let mut names = names;
    for change in used.iter().flat_map(|used| code.changes_of(*used)) {
        let key = change.key.as_deref();
        let key = key.and_then(|key| KEYS.iter().find(|known| **known == key));
        let (Some(key), Some(value)) = (key, change.value) else {
            continue;
        };
        let is_known = names.iter().any(|(of, _)| of.is_some_and(|of| of == *key));
        if change.when == Runs::After || change.is_filled && is_known {
            continue;
        }
        if change.when == Runs::Always && !change.is_filled {
            names.retain(|(of, _)| of.is_some_and(|of| of != *key));
        }
        let more = code.names(value).into_iter();
        names.extend(more.map(|name| (Some(*key), name)));
    }
    names
}

/// The names an object may have, each with the field that holds it.
pub(super) fn names_in(
    code: &Code<'_, '_>,
    object: At,
    by: Option<By>,
) -> Vec<(Option<&'static str>, Written)> {
    let mut found = Vec::new();
    let mut is_open = false;
    for key in KEYS {
        // `{ type, ...more }`: nobody gives the name a second time.
        if let Some(at) = code.member_in(object, key) {
            let names = code.names(at).into_iter();
            found.extend(names.map(|name| (Some(*key), name)));
            continue;
        }
        for name in code.names_of_member(object, key).unwrap_or_default() {
            match name.pattern.is_open() {
                true => is_open = true,
                false => found.push((Some(*key), name)),
            }
        }
    }
    // `{ id, ...message }` for a caller that gives the type.
    if let (true, Some(by)) = (found.is_empty(), by) {
        if let Some(more) = code.spread_by(object, by) {
            found = names_in(code, more, None);
            for (_, name) in &mut found {
                name.by = name.by.or(Some(by));
            }
        }
    }
    if found.is_empty() && is_open {
        found.push((None, Written::open()));
    }
    found
}

pub(in crate::message_ends) fn no_name(gap: Gap) -> Gap {
    Gap {
        road: Some(NO_NAME),
        ..gap
    }
}

/// `wss://stream.example.com`: somebody else's server.
fn is_foreign(address: &str) -> bool {
    let host = address.split_once("://").map_or("", |(_, host)| host);
    let host = host.split(['/', ':', '?']).next().unwrap_or(host);
    let is_own = ["localhost", "127.0.0.1", "0.0.0.0", "["];
    host.contains('.') && !is_own.iter().any(|own| host.starts_with(own))
}

/// The one text that a value is.
fn only_text(names: &[Written]) -> Option<String> {
    match names {
        [only] => only.pattern.plain().map(str::to_string),
        _ => None,
    }
}

fn is_called_a_socket(name: &str) -> bool {
    let name = name.to_lowercase();
    let whole = ["ws", "client", "conn", "connection", "peer"];
    whole.contains(&name.as_str()) || name.contains("socket") || name.ends_with("ws")
}

/// A message has one name. Which field holds it only the other end says. And a connection whose
/// other end nobody knows is one where not a single name of its file is known there.
pub(in crate::message_ends) fn settle(lists: &mut Lists) {
    let is_ours = |end: &End| matches!(end.road, TO_APP | TO_SERVER);
    let own = own_pairs(lists);
    let all_apart = std::mem::take(&mut lists.apart);
    let mut taken: BTreeSet<(&'static str, Pattern)> = BTreeSet::new();
    for end in lists.ends.iter().filter(|end| is_ours(end)) {
        if end.side == Side::Receives && end.channel.plain().is_some() {
            taken.insert((end.road.name, end.channel.clone()));
        }
    }
    let mut of_place: BTreeMap<(String, String, u32, &'static str), BTreeSet<Pattern>> =
        BTreeMap::new();
    let place = |end: &End| {
        let place = &end.place;
        (
            end.repo.clone(),
            place.file.clone(),
            place.line,
            end.road.name,
        )
    };
    for end in lists.ends.iter().filter(|end| is_ours(end)) {
        if end.side == Side::Sends {
            let known = of_place.entry(place(end)).or_default();
            known.insert(end.channel.clone());
        }
    }
    let first = |channels: &BTreeSet<Pattern>| {
        let mut keys = KEYS.iter().map(|key| Pattern::text(key));
        keys.find(|key| channels.contains(key))
    };
    lists.ends.retain(|end| {
        if !is_ours(end) || end.side != Side::Sends || end.channel.plain().is_none() {
            return true;
        }
        let channels = &of_place[&place(end)];
        let is_taken = |channel: &Pattern| taken.contains(&(end.road.name, channel.clone()));
        match channels.iter().any(is_taken) {
            true => is_taken(&end.channel),
            false => first(channels).as_ref() == Some(&end.channel),
        }
    });
    let ends: Vec<&End> = lists.ends.iter().filter(|end| is_ours(end)).collect();
    let mut met: BTreeMap<(String, String, bool), BTreeSet<String>> = BTreeMap::new();
    for end in &ends {
        let is_met = ends.iter().any(|other| {
            other.side != end.side
                && other.road == end.road
                && other.name.plain().is_some()
                && other.name.fits(&end.name) == Fit::Yes
                && other.channel.fits(&end.channel) == Fit::Yes
        });
        if let Some(name) = end.name.plain().filter(|_| is_met) {
            met.entry(end_of(end)).or_default().insert(name.to_string());
        }
    }
    // Every other program says "error" too.
    let has_own = |of: &(String, String, bool)| {
        met.get(of).is_some_and(|names| {
            let mut own = names.iter().filter(|n| !COMMON.contains(&n.as_str()));
            own.next().is_some() || names.len() > 2
        })
    };
    let of_connection = |apart: &Apart, file: &str| {
        let file = file.to_string();
        (apart.repo.clone(), file, apart.is_app)
    };
    // What a connection is, all its messages say, wherever they stand.
    let has_met = |of: &(String, String, bool)| {
        let is_met = |apart: &&Apart| has_own(&of_connection(apart, &apart.messages));
        let is_by_its_messages = |connection: &(String, String, bool), only_one: bool| {
            has_own(connection)
                || all_apart.iter().any(|apart| {
                    of_connection(apart, &apart.connection) == *connection
                        && (apart.is_one || !only_one)
                        && is_met(&apart)
                })
        };
        is_by_its_messages(of, false)
            || all_apart.iter().any(|apart| {
                apart.is_one
                    && of_connection(apart, &apart.messages) == *of
                    && is_by_its_messages(&of_connection(apart, &apart.connection), true)
            })
    };
    let has_met = |of: &(String, String, bool)| own.contains(&of.0) || has_met(of);
    let is_known = |end: &End| has_met(&end_of(end));
    let every = Pattern::any();
    // A connection to another program says nothing of the names that ours takes and sends.
    let named: BTreeSet<_> = ends
        .iter()
        .filter(|end| end.name.plain().is_some() && end.name != every)
        .map(|end| end_of(end))
        .collect();
    let is_shown = |end: &End| {
        let is_open = end.name.plain().is_none();
        end.name != every && !(is_open && named.contains(&end_of(end)))
    };
    lists
        .ends
        .retain(|end| !is_ours(end) || is_shown(end) || is_known(end));
    let has_other_end = |gap: &Gap| {
        let road = [TO_APP, TO_SERVER].map(|road| road.name);
        let is_web = gap.road.is_some_and(|name| road.contains(&name));
        let is_whole = gap.name == every && gap.channel == every;
        let is_app = (gap.road == Some(TO_APP.name)) == (gap.side == Some(Side::Receives));
        let of = (gap.repo.clone(), gap.place.file.clone(), is_app);
        !(is_web && is_whole) || has_met(&of) || !named.contains(&of)
    };
    lists.gaps.retain(has_other_end);
    for end in lists.ends.iter_mut().filter(|end| is_ours(end)) {
        if end.other_end == OtherEnd::InTheCode && !is_known(end) {
            end.other_end = OtherEnd::Outside(ELSEWHERE);
        }
    }
}

/// The file of an end, and which end of the connections it is: a file may have both.
fn end_of(end: &End) -> (String, String, bool) {
    let is_app = (end.road == TO_APP) == (end.side == Side::Receives);
    (end.repo.clone(), end.place.file.clone(), is_app)
}

/// Names of messages that many programs have.
pub(in crate::message_ends) const COMMON: &[&str] = &[
    "error",
    "ping",
    "pong",
    "auth",
    "message",
    "connected",
    "connect",
    "close",
    "init",
    "status",
    "ready",
    "subscribe",
    "unsubscribe",
    "ack",
    "data",
    "done",
];
