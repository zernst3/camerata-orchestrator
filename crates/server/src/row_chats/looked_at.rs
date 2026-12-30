//! What is kept of the list below an answer: which look-ups ran and which places they showed. The
//! code they brought back is not kept, and every other text goes through the redaction.

use camerata_api_types::chat_look_up::{LookUp, LookedAt, LookedUp, NamedPlace, Place};

use crate::onboard::redact::redact_visible;

fn clean(text: &str) -> String {
    redact_visible(text).into_owned()
}

fn place(p: Place) -> Place {
    Place {
        path: clean(&p.path),
        ..p
    }
}

fn looked_up(l: LookedUp) -> LookedUp {
    LookedUp {
        look_up: match l.look_up {
            LookUp::Find { name } => LookUp::Find { name: clean(&name) },
            LookUp::Open { path, from, to } => LookUp::Open {
                path: clean(&path),
                from,
                to,
            },
        },
        refused: l.refused.as_deref().map(clean),
        places: l.places.into_iter().map(place).collect(),
        more: l.more,
        text: String::new(),
    }
}

pub(super) fn kept(at: LookedAt) -> LookedAt {
    LookedAt {
        look_ups: at
            .look_ups
            .into_iter()
            .map(|(l, whole)| (looked_up(l), whole))
            .collect(),
        named: at
            .named
            .into_iter()
            .map(|n| NamedPlace {
                place: place(n.place),
                shown: n.shown,
            })
            .collect(),
        ..at
    }
}
