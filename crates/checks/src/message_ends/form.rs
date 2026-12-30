//! The one form every reader fills. It knows no library.

use std::collections::BTreeSet;

use super::code::Written;
use super::fields::got::Gets;
use super::fields::Body;
use super::pattern::Pattern;
use crate::client_server::Place;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Sends,
    Receives,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Side::Sends => Side::Receives,
            Side::Receives => Side::Sends,
        }
    }
}

/// Which ends can meet at all. A direction is a road of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Road {
    pub name: &'static str,
    /// The road of the other direction. An end that sends on this road and one that receives on
    /// that one stand on the same side.
    pub back: Option<&'static str>,
    /// Whether the library takes `Paid` and `paid` for one name.
    pub any_case: bool,
    /// Whether a receiver may take everything on a channel, whatever its name.
    pub takes_whole_channels: bool,
    /// Whether the name says enough when the code doesn't show the channel: a namespace of sockets
    /// only parts what the names already tell apart.
    pub names_say_enough: bool,
    /// What a file in another language has in it when it sends or receives here: one of these, or
    /// all words of one. Empty when nobody knows.
    pub signs: &'static [&'static str],
}

/// Where the other end is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OtherEnd {
    InTheCode,
    /// It may have one, and is right without it.
    NotNeeded,
    /// The library sends or receives it itself (`connect`, `disconnect`).
    TheLibrary,
    /// Outside the code, with the reason.
    Outside(&'static str),
    /// Nothing starts this end, with the reason. It is nobody's other end.
    NotStarted(&'static str),
}

/// One place that sends or receives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    pub side: Side,
    pub road: Road,
    /// The queue, room or address. A road without channels has [`Pattern::any`].
    pub channel: Pattern,
    pub name: Pattern,
    pub other_end: OtherEnd,
    /// Where a received message goes. Two receivers with the same handler are one piece of work.
    pub handler: Option<String>,
    /// Whether the code shows that this end is on this road. One that is not proven may be the
    /// other end of another one, and is never a fault itself.
    pub proven: bool,
    /// Why the code doesn't show the name, when it isn't put together at run time.
    pub not_shown: Option<&'static str>,
    /// What it gives with the message, or takes out of it.
    pub body: Body,
    pub repo: String,
    pub place: Place,
}

/// Neither what the object is nor the name is shown.
pub(super) const NOBODY_KNOWS: &str = "the code shows neither the connection nor the name";

impl End {
    /// `x.on(name)` of something nobody knows, with a name nobody knows. It says nothing.
    pub(super) fn is_anything(&self) -> bool {
        self.not_shown == Some(NOBODY_KNOWS)
    }
}

impl Road {
    /// Whether an end without its other end is nothing to wonder about: a library or another page
    /// may be the other one. Only two loose ends that look meant for each other are a difference.
    pub(super) fn may_have_one_end(&self) -> bool {
        self.name == "Events of the page"
    }

    /// Whether its events are those of components.
    pub(super) fn is_of_components(&self) -> bool {
        self.name == "Events of components"
    }

    /// Whether its messages are the answers to others.
    pub(super) fn is_of_answers(&self) -> bool {
        self.name.contains(", answers to ")
    }

    /// Whether the messages of the road `events` are answered on this one.
    fn answers(&self, events: &str) -> bool {
        match self.name {
            "Socket.IO, answers to the app" => events == "Socket.IO, app to server",
            "Socket.IO, answers to the server" => events == "Socket.IO, server to app",
            _ => false,
        }
    }

    /// Whether one receiver gets each message, also when several have its name.
    pub(super) fn has_one_receiver(&self) -> bool {
        self.name == "Celery tasks"
    }

    /// Whether its messages go through a socket, where each receiver gets those of its name only.
    pub(super) fn is_of_sockets(&self) -> bool {
        self.name.starts_with("Web sockets") || self.name.starts_with("Socket.IO")
    }

    /// Whether the readers of this road read the fields of its messages.
    pub(super) fn shows_fields(&self) -> bool {
        [
            "Socket.IO",
            "Web sockets",
            "Celery",
            "Events of the page",
            "BullMQ",
            "Supabase broadcast",
        ]
        .iter()
        .any(|of| self.name.contains(of))
    }

    /// Whether the name of a message is a field of it.
    pub(super) fn is_by_type(&self) -> bool {
        self.name.starts_with("Web sockets") || self.is_type_of_an_event()
    }

    /// Whether its messages are types of an event that is compared as a whole too.
    pub(super) fn is_type_of_an_event(&self) -> bool {
        self.name.contains(" by type")
    }
}

/// Something that was not read, and what it may hide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    pub repo: String,
    pub place: Place,
    pub why: String,
    /// The side it may hide, or both.
    pub side: Option<Side>,
    /// The road it may hide, or all of them.
    pub road: Option<&'static str>,
    pub channel: Pattern,
    pub name: Pattern,
    /// Whether a text holds the channel, and that is all that is known of it.
    pub is_channel_in_text: bool,
    /// Whether a build wrote it. When it was built from the code that is read, it says nothing
    /// new. It only hides an end when that code lacks most of what the build may hold.
    pub is_built: bool,
}

impl Gap {
    /// Whether an end that is the other end of `end` may stand here.
    pub(super) fn may_hide_other_end_of(&self, end: &End) -> bool {
        // Who receives an event is who sends its answers.
        if self.road.is_some_and(|road| end.road.answers(road)) {
            return self.side.is_none_or(|side| side == end.side)
                && self.channel.overlaps(&end.channel)
                && self.name.overlaps(&end.name);
        }
        self.side.is_none_or(|side| side == end.side.other())
            && match self.road {
                Some(road) => road == end.road.name,
                // All that a component sends stands in its own file.
                None => !end.road.is_of_components(),
            }
            && self.channel.overlaps(&end.channel)
            && self.name.overlaps(&end.name)
    }
}

impl Lists {
    /// What is sent on a road where something adds to each message may hold more than it shows.
    pub(super) fn add_on_the_way(&mut self) {
        let way = |name: &'static str| (name.split([' ', ',']).next(), name.rsplit(", ").next());
        let roads: Vec<_> = self.added_to.iter().map(|name| way(name)).collect();
        for end in &mut self.ends {
            if let Body::Given(given) = &mut end.body {
                if roads.contains(&way(end.road.name)) {
                    given.may_have_more();
                }
            }
        }
    }
}

impl Gap {
    /// The same on each of these channels alone.
    pub(super) fn on<'a>(self, channels: &'a [Written]) -> impl Iterator<Item = Gap> + 'a {
        channels.iter().map(move |channel| Gap {
            channel: channel.pattern.clone(),
            ..self.clone()
        })
    }
}

/// What the readers found in all repositories together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lists {
    pub ends: Vec<End>,
    pub gaps: Vec<Gap>,
    /// Comments and documents that name an end. They run nothing, so they hide nothing. A person
    /// who decides about the end should see them.
    pub told: Vec<Gap>,
    /// Texts that hold the start of a channel and do not look as if they send or receive. They
    /// hide nothing either, but nobody can be sure, so a person decides.
    pub beside: Vec<Gap>,
    /// What messages say of themselves, until the ends are made of it.
    pub(super) by_type: Vec<ByType>,
    /// The roads on which code of the app adds to each message on its way.
    pub(super) added_to: BTreeSet<&'static str>,
    /// Web sockets whose messages are made or taken apart in another file than the connection.
    pub(super) apart: BTreeSet<Apart>,
    /// Senders on web sockets whose messages don't say what they are.
    pub(super) nameless: Vec<End>,
    /// Where a message is received that only goes out again.
    pub(super) sent_on: Vec<(String, Place)>,
    /// The connections without a library: the repository, and whether it is the end of the app.
    pub(super) sockets: Vec<(String, bool)>,
    /// The functions that get a message whole, for what they send on.
    pub(super) gets: BTreeSet<Gets>,
}

/// A connection in one file and its messages in another.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Apart {
    pub(super) repo: String,
    pub(super) connection: String,
    pub(super) messages: String,
    /// Whether it is the end of the app.
    pub(super) is_app: bool,
    /// Whether it leads to one program only: its address isn't what a caller gives.
    pub(super) is_one: bool,
}

/// One type of the messages of an event: `paid` of `emit("update", { type: "paid" })`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByType {
    pub(super) event: Pattern,
    /// The repository and the place of the end of the whole event.
    pub(super) of: (String, Place),
    /// Its channel is the field with the type, and its name is the type.
    pub(super) end: End,
}
