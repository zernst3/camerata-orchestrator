//! What messages of Socket.IO say of themselves in Python: `{"type": "paid", ...}`.

use super::callers::In;
use super::fields::MAX_DEPTH;
use super::kinds::Told;
use super::look::{From, Look};
use super::web_sockets::Message;
use super::*;
use crate::message_ends::fields::kinds::{Others, HOLDERS};
use crate::message_ends::fields::{Given, Shape};
use crate::message_ends::form::ByType;

/// How far a message is followed through helpers.
const MAX_HELPERS: usize = 5;

impl<'t> Walk<'t> {
    /// The types of an end.
    pub(super) fn types_of(&mut self, of: &End, about: Option<About<'t>>) {
        match (about, of.side) {
            (Some(About::Handler(at, function, skip)), Side::Receives) => {
                self.types_taken(of, (at, function), skip);
            }
            (Some(About::Message(message, by)), Side::Sends) => {
                self.types_given(of, message, by);
            }
            // The function or the message isn't shown.
            (_, Side::Receives) if of.other_end == OtherEnd::InTheCode => {
                self.add_type(of, (Pattern::any(), Pattern::any()), None, Body::NotShown);
            }
            _ => {}
        }
    }

    fn add_type(
        &mut self,
        of: &End,
        (channel, name): (Pattern, Pattern),
        at: Option<In<'t>>,
        body: Body,
    ) {
        let place = at.map(|(at, node)| self.place(at, node));
        self.by_type.push(ByType {
            event: of.name.clone(),
            of: (of.repo.clone(), of.place.clone()),
            end: End {
                channel,
                name,
                body,
                handler: None,
                other_end: OtherEnd::InTheCode,
                place: place.unwrap_or_else(|| of.place.clone()),
                ..of.clone()
            },
        });
    }

    fn types_taken(&mut self, of: &End, (at, function): In<'t>, index: usize) {
        let list = function.child_by_field_name("parameters");
        let list = list.map(named_children).unwrap_or_default();
        let file = &self.files[at];
        let message = list.get(index).and_then(|p| file.name_of_parameter(*p));
        let Some(message) = message else {
            return;
        };
        let mut look = Look::new(self);
        look.name(at, function, message, &From::start());
        let told = Told::of(look, None);
        let mut all = vec![self.kinds(&told, false), self.kinds(&told, true)];
        if all.iter().any(|found| found.key.is_some()) {
            all.retain(|found| found.key.is_some());
        }
        all.dedup_by(|a, b| a.key == b.key);
        for found in all {
            let key = found
                .key
                .map_or_else(Pattern::any, |key| Pattern::text(&key));
            for kind in found.all {
                let name = kind.pattern();
                let body = Body::Taken(kind.taken);
                self.add_type(of, (key.clone(), name), Some(kind.at), body);
            }
            let others = match found.others {
                Others::Nothing => continue,
                Others::NotKnown => Pattern::open(),
                Others::Every => Pattern::any(),
            };
            self.add_type(of, (key, others), None, Body::NotShown);
        }
    }

    /// The names in an object of the message: `{"id": 1, "data": {"type": "paid"}}`.
    fn names_inside(
        &mut self,
        message: &Message<'t>,
        (at, object): In<'t>,
    ) -> Vec<(Option<String>, Pattern, Option<In<'t>>)> {
        let mut found = Vec::new();
        for pair in named_children(object) {
            let file = &self.files[at];
            let key = pair.child_by_field_name("key");
            let key = key.and_then(|key| file.plain_text(key));
            let key = key.filter(|key| HOLDERS.contains(&key.as_str()));
            let (Some(holder), Some(value)) = (key, pair.child_by_field_name("value")) else {
                continue;
            };
            let mut inner = Vec::new();
            self.messages((at, value), message.by, MAX_HELPERS, &mut inner);
            for inner in inner {
                let Some(object) = inner.object else {
                    if !self.is_text(inner.whole) {
                        let channel = format!("{holder}.type");
                        found.push((Some(channel), Pattern::open(), inner.by));
                    }
                    continue;
                };
                for (key, name, by) in self.names_in_message(&inner, object) {
                    let key = key.unwrap_or("type");
                    found.push((Some(format!("{holder}.{key}")), name, by.or(inner.by)));
                }
            }
        }
        found
    }

    fn types_given(&mut self, of: &End, message: In<'t>, by: Option<In<'t>>) {
        let mut messages = Vec::new();
        self.messages(message, None, MAX_HELPERS, &mut messages);
        // Another call of the helper gives another name.
        let is_other = |walk: &Self, one: Option<In<'t>>| match (by, one) {
            (Some(by), Some(one)) => !walk.is_on_the_way(one, by) && !walk.is_on_the_way(by, one),
            _ => false,
        };
        for message in messages {
            if is_other(self, message.by) {
                continue;
            }
            let Some(object) = message.object else {
                if !self.is_text(message.whole) {
                    let open = (Pattern::open(), Pattern::open());
                    self.add_type(of, open, None, Body::NotShown);
                }
                continue;
            };
            let own = self.names_in_message(&message, object).into_iter();
            let mut all: Vec<_> = own
                .map(|(key, name, by)| (key.map(ToString::to_string), name, by))
                .collect();
            all.extend(self.names_inside(&message, object));
            for (key, name, of_name) in all {
                if is_other(self, of_name) {
                    continue;
                }
                let by = of_name.or(message.by).or(by);
                let shape = match self.shape(message.whole, by, MAX_DEPTH) {
                    Shape::Unknown => self.shape(object, by, MAX_DEPTH),
                    shape => shape,
                };
                let body = Body::Given(Given {
                    values: vec![shape],
                    ..Given::default()
                });
                let channel = key.map_or_else(Pattern::open, |key| Pattern::text(&key));
                self.add_type(of, (channel, name), None, body);
            }
        }
    }
}
