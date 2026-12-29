//! The result as lines for the operator: names and places, never a value.

use super::form::{Comparison, OtherName};
use crate::ends_notes::listed;
use crate::ends_shared::spot;

impl Comparison {
    /// What the operator reads: the numbers, each pair of names, and what nobody can tell. Empty
    /// when the code reads no setting.
    pub fn lines(&self) -> Vec<String> {
        let notes = self.notes();
        if self.names == 0 && notes.is_empty() {
            return Vec::new();
        }
        let numbers = format!(
            "Names the code reads: {}. Agree: {}, set by a tool: {}, not needed: {}, \
             another spelling: {}, missing: {}, nobody can tell: {}, left out of the example \
             file: {}, without an example file: {}.",
            self.names,
            self.agree,
            self.given,
            self.not_needed,
            self.other_names.len(),
            self.missing.len(),
            self.not_compared.len(),
            self.left_out.len(),
            self.not_stated,
        );
        let pairs = self.other_names.iter().map(sentence);
        let missing = self.missing.iter().map(|missing| {
            let at = listed(missing.at.iter().map(spot));
            let name = missing.name.as_str();
            format!("The code needs `{name}` in {at}: {}.", missing.words())
        });
        let pairs = pairs.chain(missing);
        let notes = notes.iter().map(crate::ends_notes::Note::line);
        std::iter::once(numbers).chain(pairs).chain(notes).collect()
    }
}

fn sentence(pair: &OtherName) -> String {
    let line = format!(
        "The code reads `{}` in {}, and `{}` stands in {}: {}.",
        pair.read.as_str(),
        listed(pair.at.iter().map(spot)),
        pair.set.as_str(),
        spot(&pair.set_at),
        pair.words()
    );
    match pair.is_held() {
        true => format!("For a person to decide: {line}"),
        false => line,
    }
}
