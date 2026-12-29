//! What the chat asks of the prompt cache, at the registry's prices.

use super::*;

const SONNET: &str = "claude-sonnet-5-5";
const FIVE: PromptCache = PromptCache::Keep(CacheTtl::FiveMinutes);
const HOUR: PromptCache = PromptCache::Keep(CacheTtl::OneHour);

fn text(name: &str, tokens: usize) -> String {
    format!("{name} ").repeat(tokens * 4 / (name.len() + 1))
}

fn router() -> Layout {
    Layout {
        stable: text("directory", 29_000),
        ..Layout::default()
    }
}

/// A question about a row: `pieces` sent with it, `own` for this question alone.
fn row(pieces: usize, own: usize) -> Layout {
    Layout {
        stable: text("names", 3_500),
        shared: text("row", 5_000 + pieces),
        own: text("new", own),
    }
}

struct Chat {
    memory: ChatCacheMemory,
    now: Instant,
    carrier: Carrier,
}

impl Chat {
    fn new(carrier: Carrier) -> Self {
        Self {
            memory: ChatCacheMemory::default(),
            now: Instant::now(),
            carrier,
        }
    }
    fn wait(&mut self, minutes: u64) {
        self.now += Duration::from_secs(60 * minutes);
    }
    fn plan(&self, fresh: &Layout, continued: Option<&Layout>, once: bool) -> Plan {
        plan(
            &self.memory,
            self.now,
            self.carrier,
            SONNET,
            fresh,
            continued,
            "why is this held?",
            once,
        )
    }
    /// Ask, and remember what was sent.
    fn ask(&self, fresh: &Layout, continued: Option<&Layout>) -> Plan {
        let p = self.plan(fresh, continued, false);
        let sent = match continued {
            Some(c) if p.continued => c,
            _ => fresh,
        };
        self.memory
            .note(self.carrier, SONNET, sent, p.cache, self.now);
        p
    }
}

#[test]
fn a_first_question_is_kept_for_five_minutes_on_both_backends() {
    for carrier in [Carrier::Api, Carrier::Cli] {
        let chat = Chat::new(carrier);
        assert_eq!(chat.plan(&router(), None, false).cache, FIVE, "{carrier:?}");
        assert_eq!(chat.plan(&row(4_000, 0), None, false).cache, FIVE);
    }
}

#[test]
fn text_that_is_sent_once_is_never_written() {
    for carrier in [Carrier::Api, Carrier::Cli] {
        let summary = Layout {
            stable: text("summarize", 2_000),
            ..Layout::default()
        };
        let p = Chat::new(carrier).plan(&summary, None, true);
        assert_eq!(p.cache, PromptCache::Off, "{carrier:?}");
    }
}

#[test]
fn the_command_line_writes_nothing_when_most_of_the_request_changes() {
    // It would write the changing part too, which nobody reads again. The API writes only the
    // part that is marked.
    let no_row = Layout {
        stable: text("names", 3_500),
        shared: String::new(),
        own: text("pieces", 12_000),
    };
    assert_eq!(
        Chat::new(Carrier::Cli).plan(&no_row, None, false).cache,
        PromptCache::Off
    );
    assert_eq!(
        Chat::new(Carrier::Api).plan(&no_row, None, false).cache,
        FIVE
    );
}

#[test]
fn a_reader_who_takes_ten_minutes_is_not_charged_for_entries_that_die_unread() {
    let mut chat = Chat::new(Carrier::Api);
    assert_eq!(
        chat.ask(&router(), None).cache,
        FIVE,
        "nothing is known yet"
    );
    chat.wait(10);
    chat.ask(&router(), None);
    chat.wait(10);
    // The pace is known now and five minutes never holds: no cache, or the hour, never five.
    let third = chat.ask(&router(), None).cache;
    assert_eq!(
        third, HOUR,
        "two questions were asked, two more are expected"
    );
    chat.wait(10);
    assert_eq!(chat.ask(&router(), None).cache, HOUR, "and it is read back");
}

#[test]
fn a_further_question_on_the_row_builds_on_what_was_sent_while_the_cache_holds_it() {
    for carrier in [Carrier::Api, Carrier::Cli] {
        let mut chat = Chat::new(carrier);
        chat.ask(&row(4_000, 0), None);
        chat.wait(2);
        // Other pieces are picked now: 3,000 tokens of them.
        let fresh = Layout {
            shared: text("other", 8_000),
            ..row(0, 0)
        };
        let continued = row(4_000, 3_000);
        let p = chat.ask(&fresh, Some(&continued));
        assert!(p.continued, "{carrier:?}");
        assert_eq!(p.cache, FIVE);
        // Once the entry is gone the shorter form is the cheaper one again.
        chat.wait(9);
        assert!(!chat.plan(&fresh, Some(&continued), false).continued);
    }
}

#[test]
fn a_changed_directory_or_row_is_not_taken_for_the_one_the_cache_holds() {
    let chat = Chat::new(Carrier::Api);
    chat.ask(&row(4_000, 0), None);
    let mut other = row(4_000, 0);
    other.stable.push('x');
    let key = |l: &Layout| l.shared_digest(Carrier::Api, SONNET);
    assert!(chat.memory.get(key(&row(4_000, 0)), chat.now).is_some());
    assert!(chat.memory.get(key(&other), chat.now).is_none());
    // The same text moved across the two parts is the same prefix; another model's is not.
    assert_ne!(
        row(4_000, 0).shared_digest(Carrier::Api, SONNET),
        row(4_000, 0).shared_digest(Carrier::Api, "claude-haiku-5-5")
    );
}

#[test]
fn a_model_without_a_price_or_of_another_provider_is_left_as_it_was() {
    let memory = ChatCacheMemory::default();
    for (carrier, model) in [(Carrier::Other, SONNET), (Carrier::Api, "some/model")] {
        let p = plan(
            &memory,
            Instant::now(),
            carrier,
            model,
            &router(),
            None,
            "q",
            false,
        );
        assert_eq!(p.cache, PromptCache::Transport);
        assert!(!p.continued);
    }
}
