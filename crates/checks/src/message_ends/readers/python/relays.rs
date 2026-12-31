//! A connection whose text is only sent on: `data = await ws.receive_text()` and then
//! `await manager.broadcast(data)`. It takes whatever comes.

use super::callers::In;
use super::web_sockets::At;
use super::{Arguments, Walk};
use crate::message_ends::form::{OtherEnd, Side};
use crate::message_ends::pattern::Pattern;
use crate::message_ends::readers::web_socket::{TO_APP, TO_SERVER};

/// Functions between the two ends.
const MAX_DEPTH: usize = 4;

impl<'t> Walk<'t> {
    /// Adds a receiver of every message where a text at `call` is only sent on.
    pub(super) fn relays(&mut self, (at, call): In<'t>) {
        let Some(object) = self.takes_text((at, call)) else {
            return;
        };
        let file = &self.files[at];
        let mut node = call;
        while let Some(up) = file.up(node).filter(|up| up.kind() == "await") {
            node = up;
        }
        let Some(up) = file.up(node) else {
            return;
        };
        let name = match up.kind() {
            "assignment" => up.child_by_field_name("left"),
            "for_statement" => up.child_by_field_name("left"),
            _ => None,
        };
        let mut is_sent = false;
        let is_only = match name {
            Some(name) if name.kind() == "identifier" => {
                self.is_only_sent((at, name), MAX_DEPTH, &mut is_sent)
            }
            Some(_) => false,
            None => self.goes_out((at, node), MAX_DEPTH, &mut is_sent),
        };
        if !is_only || !is_sent {
            return;
        }
        let (end, proven) = self.end_of(at, object);
        let road = match end {
            At::App => TO_APP,
            At::Server => TO_SERVER,
        };
        let (channel, name) = (Pattern::any(), Pattern::any());
        self.add((Side::Receives, road), channel, name, (at, call), proven);
        if let Some(end) = self.ends.last_mut() {
            end.other_end = OtherEnd::NotNeeded;
        }
    }

    /// Whether each other place of a name in its function sends it.
    fn is_only_sent(&self, (at, name): In<'t>, left: usize, is_sent: &mut bool) -> bool {
        let file = &self.files[at];
        let Some(function) = file.above(name, &["function_definition"]) else {
            return false;
        };
        let all = file.names.get(file.text(name)).into_iter().flatten();
        let mut inside = all.filter(|place| {
            **place != name
                && function.start_byte() <= place.start_byte()
                && place.end_byte() <= function.end_byte()
                && !self.is_a_key((at, **place))
        });
        inside.all(|place| self.goes_out((at, *place), left, is_sent))
    }

    /// `text` of `message.text` and of `say(text=1)` is no use of the name.
    fn is_a_key(&self, (at, place): In<'t>) -> bool {
        self.files[at].up(place).is_some_and(|up| {
            let is = |field: &str| up.child_by_field_name(field) == Some(place);
            up.kind() == "attribute" && is("attribute")
                || up.kind() == "keyword_argument" && is("name")
        })
    }

    fn goes_out(&self, (at, node): In<'t>, left: usize, is_sent: &mut bool) -> bool {
        let file = &self.files[at];
        let list = file.up(node).filter(|up| up.kind() == "argument_list");
        let Some(call) = list.and_then(|list| file.up(list)) else {
            return false;
        };
        let Some(called) = call.child_by_field_name("function") else {
            return false;
        };
        let text = file.text(called);
        let name = text.rsplit('.').next().unwrap_or(text);
        if matches!(name, "print" | "debug" | "info" | "warning") {
            return true;
        }
        let functions = self.functions_named(name);
        if functions.is_empty() {
            let sends = [
                "send",
                "send_text",
                "send_str",
                "send_bytes",
                "write_message",
            ];
            let is_it = called.kind() == "attribute" && sends.contains(&name);
            *is_sent |= is_it;
            return is_it;
        }
        let plain = Arguments::of(file, call).plain;
        let index = plain.iter().position(|given| *given == node);
        let (Some(index), Some(left)) = (index, left.checked_sub(1)) else {
            return false;
        };
        functions.into_iter().all(|(of, function)| {
            let file = &self.files[of];
            let mut cursor = function.walk();
            let parameters = function.child_by_field_name("parameters");
            let parameters = parameters.map(|all| all.named_children(&mut cursor));
            let mut all = parameters.into_iter().flatten().filter_map(|parameter| {
                let is_plain = parameter.kind() == "identifier";
                let name = match is_plain {
                    true => Some(parameter),
                    false => parameter.named_child(0),
                };
                name.filter(|name| name.kind() == "identifier")
            });
            let is_of_object = called.kind() == "attribute";
            let skip = usize::from(is_of_object);
            let first = all.next();
            let is_own = first.is_some_and(|first| matches!(file.text(first), "self" | "cls"));
            let parameter = match (index, is_own && is_of_object) {
                (0, false) => first,
                (_, false) => all.nth(index - 1),
                (_, true) => all.nth(index + skip - 1),
            };
            parameter.is_some_and(|name| self.is_only_sent((of, name), left, is_sent))
        })
    }

    pub(super) fn functions_named(&self, name: &str) -> Vec<In<'t>> {
        let files = self.files.iter().enumerate();
        let all = files.flat_map(|(at, file)| {
            let places = file.names.get(name).into_iter().flatten();
            places.filter_map(move |place| {
                let up = file.up(*place)?;
                let is_it = up.kind() == "function_definition"
                    && up.child_by_field_name("name") == Some(*place);
                is_it.then_some((at, up))
            })
        });
        all.collect()
    }
}
