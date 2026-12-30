//! What the comparison says to the operator.

use super::compare::{Compared, Difference};
use super::count::Side;
use super::form::Store;
use crate::ends_notes::listed;
use crate::ends_shared::spot;

fn name_of(store: Store) -> &'static str {
    match store {
        Store::Cookie => "a cookie",
        Store::Local => "local storage",
        Store::Session => "session storage",
    }
}

fn quoted(texts: &[String]) -> String {
    let texts: Vec<String> = texts.iter().map(|text| format!("`{text}`")).collect();
    texts.join(", ")
}

impl Difference {
    /// The difference as a sentence for the operator, with both places.
    pub fn line(&self) -> String {
        match self {
            Difference::Name {
                other,
                written,
                is_lost,
            } => {
                let done = match other.side {
                    Side::Removed => "removed from",
                    _ => "read from",
                };
                let start = format!(
                    "`{}` is {done} {} in {}, and nothing writes it",
                    other.key,
                    name_of(other.store),
                    spot(&other.place)
                );
                let there = format!(
                    "`{}` is written to {} in {}",
                    written.key,
                    name_of(written.store),
                    spot(&written.place)
                );
                match (is_lost, other.side) {
                    (true, Side::Removed) => format!("{start}. {there}, and nothing removes it."),
                    (true, _) => format!("{start}. {there}, and nothing reads it."),
                    (false, Side::Removed) => {
                        format!("{start}. {there}, and removed elsewhere.")
                    }
                    (false, _) => format!("{start}. {there}."),
                }
            }
            Difference::Field {
                store,
                key,
                field,
                read,
                written,
                instead,
            } => {
                let start = format!(
                    "`{key}` in {}: the code in {} reads `{field}` from it, and nothing writes that",
                    name_of(*store),
                    spot(read)
                );
                match instead {
                    Some(name) => format!(
                        "{start}. `{name}` is written in {}, and nothing reads it.",
                        spot(written)
                    ),
                    None => format!("{start}. The value is written in {}.", spot(written)),
                }
            }
            Difference::Text {
                store,
                key,
                compared,
                read,
                writes,
                written,
            } => format!(
                "`{key}` in {}: the code in {} compares it with {}, and only {} is written, in {}.",
                name_of(*store),
                spot(read),
                quoted(compared),
                quoted(writes),
                spot(written)
            ),
        }
    }
}

impl Compared {
    /// The lines for the operator: the numbers and what was not looked at, each difference, what
    /// nobody can tell, and each key with one end.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.keys > 0 {
            lines.push(self.coverage());
        }
        lines.extend(self.differences.iter().map(Difference::line));
        let held = self.held.iter();
        lines.extend(
            held.map(|one| format!("Likely a fault, for a person to check: {}", one.line())),
        );
        for one in &self.not_compared {
            lines.push(format!(
                "Can't tell whether both ends of `{}` ({}) say the same: {}.",
                one.key,
                spot(&one.place),
                one.reason
            ));
        }
        for one in &self.without {
            lines.push(format!("Worth knowing: {}", one.line()));
        }
        for end in &self.loose {
            let (key, store, place) = (&end.key, name_of(end.store), spot(&end.place));
            lines.push(match end.side {
                Side::Written => format!(
                    "`{key}` is written to {store} in {place}, and no file we read reads it."
                ),
                Side::Read => format!(
                    "`{key}` is read from {store} in {place}, and no file we read writes it."
                ),
                Side::Removed => format!(
                    "`{key}` is removed from {store} in {place}, and no file we read writes it."
                ),
            });
        }
        let mut reasons: Vec<(&str, Vec<String>)> = Vec::new();
        for one in &self.not_counted {
            let place = spot(&one.place);
            match reasons.iter_mut().find(|(reason, _)| *reason == one.reason) {
                Some((_, places)) => places.push(place),
                None => reasons.push((&one.reason, vec![place])),
            }
        }
        for (reason, places) in reasons {
            lines.push(format!("Not counted: {reason}, in {}.", listed(places)));
        }
        lines
    }

    /// The first line: how much was compared, and what was not.
    fn coverage(&self) -> String {
        let word = if self.keys == 1 { "key" } else { "keys" };
        let mut line = format!(
            "Stored data: {} {word}, {} with both ends.",
            self.keys, self.both_ends
        );
        if !self.by_a_gap.is_empty() {
            let names = self.by_a_gap.iter();
            let names = names.map(|(key, gap)| format!("`{key}` (`{gap}`)"));
            line.push_str(&format!(
                " Their other end is only a key with a part that the code does not show: {}.",
                listed(names)
            ));
        }
        let shown = self.with_fields - self.fields_not_shown.len();
        if self.with_fields > 0 {
            line.push_str(&format!(
                " The fields inside a value were compared for {shown} of the {} whose fields the code reads.",
                self.with_fields
            ));
        }
        if !self.fields_not_shown.is_empty() {
            let names = self.fields_not_shown.iter().map(|key| format!("`{key}`"));
            line.push_str(&format!(
                " Not compared, because the code does not show what is written: {}.",
                listed(names)
            ));
        }
        line
    }
}
