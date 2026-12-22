//! Ordering for reads that are asked again while an earlier one is still out.
//!
//! A review screen reads its counts, its gate and its rows again after every decision. Nothing
//! orders the answers: with two reads out, the older one can land last and put the screen back to
//! how it was before the newer decision. [`LatestReads`] numbers the reads of each view, so a
//! caller shows an answer only when no newer read of that view has been asked for since.
//!
//! Pure: it only counts; the caller does the reading.

use std::collections::HashMap;

/// How many reads of each view have been asked for, by the view's name.
#[derive(Debug, Default)]
pub struct LatestReads {
    asked: HashMap<String, u64>,
}

/// One read that was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadTicket {
    view: String,
    number: u64,
}

impl LatestReads {
    /// A read of `view` is about to go out: every earlier read of it is now out of date.
    pub fn ask(&mut self, view: &str) -> ReadTicket {
        let number = self.asked.entry(view.to_string()).or_default();
        *number += 1;
        ReadTicket {
            view: view.to_string(),
            number: *number,
        }
    }

    /// Whether the answer to `ticket` may be shown: no newer read of its view was asked for.
    pub fn is_latest(&self, ticket: &ReadTicket) -> bool {
        self.asked.get(&ticket.view) == Some(&ticket.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_read_of_the_same_view_is_out_of_date_once_a_newer_one_is_asked() {
        let mut reads = LatestReads::default();
        let first = reads.ask("tree");
        assert!(reads.is_latest(&first));
        let second = reads.ask("tree");
        assert!(!reads.is_latest(&first), "the older answer is not shown");
        assert!(reads.is_latest(&second));
    }

    #[test]
    fn a_read_of_one_view_does_not_date_another() {
        let mut reads = LatestReads::default();
        let one = reads.ask("rule:A");
        let _ = reads.ask("rule:B");
        assert!(reads.is_latest(&one));
    }
}
