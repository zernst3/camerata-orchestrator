//! The changes of learnings that were sent and that the list on the page does not show: with what
//! text an entry opens while its change is on its way, once it is stored and after a refusal.

/// What an entry says and which kind it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Learning {
    pub text: String,
    pub kind: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    OnItsWay,
    /// The server took it. The next list has it.
    Stored,
    /// It stays until it was seen: the form may have been closed before the refusal came.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Sent {
    number: u64,
    entry: String,
    what: Learning,
    state: State,
}

/// The changes of one project's learnings, the oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SentLearnings {
    all: Vec<Sent>,
    next: u64,
}

impl SentLearnings {
    /// `what` goes to the server for `entry`. The number is for [`Self::answered`].
    pub fn send(&mut self, entry: &str, what: Learning) -> u64 {
        self.forget_refused(entry);
        let number = self.next;
        self.next += 1;
        self.all.push(Sent {
            number,
            entry: entry.to_string(),
            what,
            state: State::OnItsWay,
        });
        number
    }

    /// The server took the change `number` or refused it. A refusal counts only when nothing newer
    /// was sent for the entry.
    pub fn answered(&mut self, number: u64, is_stored: bool) {
        let Some(at) = self.all.iter().position(|sent| sent.number == number) else {
            return;
        };
        let entry = self.all[at].entry.clone();
        if is_stored {
            self.all[at].state = State::Stored;
        } else if self.all[at + 1..].iter().any(|sent| sent.entry == entry) {
            self.all.remove(at);
        } else {
            self.all[at].state = State::Refused;
        }
    }

    /// The list was read again, so it has everything that is stored.
    pub fn listed(&mut self) {
        self.all.retain(|sent| sent.state != State::Stored);
    }

    /// The form of `entry` was closed. Whoever closes it on a refused text has seen that.
    pub fn closed(&mut self, entry: &str) {
        self.forget_refused(entry);
    }

    /// What the form of `entry` opens with. `None`: with what the list says.
    pub fn opens_with(&self, entry: &str) -> Option<&Learning> {
        let newest = self.all.iter().rfind(|sent| sent.entry == entry);
        newest.map(|sent| &sent.what)
    }

    /// Whether the last change of `entry` was refused, so its form holds something that is not saved.
    pub fn is_refused(&self, entry: &str) -> bool {
        let newest = self.all.iter().rfind(|sent| sent.entry == entry);
        newest.is_some_and(|sent| sent.state == State::Refused)
    }

    fn forget_refused(&mut self, entry: &str) {
        self.all
            .retain(|sent| sent.entry != entry || sent.state != State::Refused);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(text: &str) -> Learning {
        Learning {
            text: text.to_string(),
            kind: "decision".to_string(),
        }
    }

    fn opens(sent: &SentLearnings, entry: &str) -> Option<String> {
        sent.opens_with(entry).map(|what| what.text.clone())
    }

    #[test]
    fn a_stored_change_stands_in_for_the_list_until_that_was_read_again() {
        let mut sent = SentLearnings::default();
        assert_eq!(opens(&sent, "a"), None);
        let first = sent.send("a", says("new"));
        assert_eq!(opens(&sent, "a").as_deref(), Some("new"));
        assert_eq!(opens(&sent, "b"), None, "another entry has its own text");
        sent.listed();
        assert_eq!(opens(&sent, "a").as_deref(), Some("new"), "on its way");
        sent.answered(first, true);
        assert_eq!(opens(&sent, "a").as_deref(), Some("new"));
        sent.listed();
        assert_eq!(opens(&sent, "a"), None);
    }

    #[test]
    fn a_refused_change_stays_until_it_was_seen_or_sent_again() {
        let mut sent = SentLearnings::default();
        let first = sent.send("a", says("new"));
        sent.closed("a");
        sent.answered(first, false);
        sent.listed();
        assert!(sent.is_refused("a") && !sent.is_refused("b"));
        assert_eq!(opens(&sent, "a").as_deref(), Some("new"));
        sent.closed("b");
        assert!(sent.is_refused("a"), "another form was closed");

        let again = sent.send("a", says("new"));
        assert!(!sent.is_refused("a"), "it is on its way");
        sent.answered(again, false);
        assert!(sent.is_refused("a"));
        sent.closed("a");
        assert_eq!(sent.opens_with("a"), None);
        assert!(!sent.is_refused("a"));
    }

    /// Two saves of one entry, and their answers in either order.
    #[test]
    fn an_older_change_never_comes_back_over_a_newer_one() {
        for (older_is_stored, newer_first) in
            [(true, true), (true, false), (false, true), (false, false)]
        {
            let mut sent = SentLearnings::default();
            let older = sent.send("a", says("older"));
            let newer = sent.send("a", says("newer"));
            let mut answers = [(older, older_is_stored), (newer, true)];
            if newer_first {
                answers.reverse();
            }
            for (number, is_stored) in answers {
                sent.answered(number, is_stored);
                assert_eq!(opens(&sent, "a").as_deref(), Some("newer"));
                assert!(!sent.is_refused("a"));
            }
            sent.listed();
            assert_eq!(sent.opens_with("a"), None);
        }
    }

    #[test]
    fn a_refused_newer_change_stays_when_the_older_one_was_stored() {
        for newer_first in [false, true] {
            let mut sent = SentLearnings::default();
            let older = sent.send("a", says("older"));
            let newer = sent.send("a", says("newer"));
            let mut answers = [(older, true), (newer, false)];
            if newer_first {
                answers.reverse();
            }
            for (number, is_stored) in answers {
                sent.answered(number, is_stored);
            }
            sent.listed();
            assert!(sent.is_refused("a"));
            assert_eq!(opens(&sent, "a").as_deref(), Some("newer"));
            sent.answered(99, true);
            assert!(sent.is_refused("a"), "an unknown number changes nothing");
        }
    }
}
