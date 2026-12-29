//! The result as lines for the operator.

use super::form::{Comparison, Difference};
use crate::ends_shared::spot;

impl Comparison {
    /// What the operator reads: the numbers, each difference, and what nobody can tell or a person
    /// should know. Empty when the repository has no schedule.
    pub fn lines(&self) -> Vec<String> {
        let notes = self.notes();
        let of_starts = self.starts.numbers();
        if self.calls == 0 && notes.is_empty() && of_starts.is_empty() {
            return Vec::new();
        }
        let numbers = format!(
            "Schedules that call an address: {}. Agree with a route: {}, differ: {}, nobody can \
             tell: {}.",
            self.calls,
            self.agree,
            self.differences.len(),
            self.not_compared.len(),
        );
        let numbers = numbers + &of_starts;
        let differences = self.differences.iter().map(sentence);
        let notes = notes.iter().map(crate::ends_notes::Note::line);
        std::iter::once(numbers)
            .chain(differences)
            .chain(self.starts.sentences())
            .chain(notes)
            .collect()
    }
}

fn sentence(difference: &Difference) -> String {
    let method = difference.method.as_deref();
    let method = method.map_or_else(String::new, |m| format!("{m} "));
    let other = difference.other.as_ref();
    let other = other.map_or_else(String::new, |o| format!(" See {}.", spot(o)));
    let line = format!(
        "`{method}{}` in {}: {}.{other}",
        difference.address,
        spot(&difference.at),
        difference.words()
    );
    match difference.is_held() {
        true => format!("For a person to decide: {line}"),
        false => line,
    }
}
