//! What the chat asks of the prompt cache, decided by price before each call.
//!
//! A cache write costs more than plain input (1.25 times for five minutes, twice for an hour) and
//! a read costs a tenth or less, so a write pays only when a later request starts with the same
//! text while the entry lives. The chat's requests lead with the text the next one repeats: the
//! instructions and the directory, then the row asked about with the pieces sent with it
//! ([`Layout`]). [`plan`] compares, at the registry's prices, what this question and the ones
//! likely to follow cost with no cache, with a five minute entry and with a one hour entry, and
//! takes the cheapest. For a further question on the same row the app offers two forms: only the
//! pieces picked now, or the pieces already sent with the new ones after them. The second is taken
//! when the cache still holds the text it starts with and it costs less.
//!
//! How many questions follow is not known. The rule: as many as were already asked with the same
//! text, and at least one; and at the pace of the last two. So a first question is written for
//! five minutes, a person who reads for ten minutes between questions is not charged for entries
//! that die unread, and a long slow conversation gets the hour.
//!
//! The backends differ. On the API the changing part is never written. The command line program
//! places its own marks and writes the changing part too, each time, whenever caching is on; so a
//! large changing part there makes no caching the cheaper choice, and [`plan`] counts that.
//!
//! Only digests, times and counts are kept, in memory: no text of a project.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use camerata_ui_core::chat_router::estimate_tokens;

use crate::llm::{CacheTtl, PromptCache};
use crate::model_registry::ModelRates;

/// Taken off an entry's life, so a request that starts just before the end is not priced as a
/// read it may miss.
const MARGIN: Duration = Duration::from_secs(15);
/// What the command line program itself adds after the system prompt (its environment note).
const CLI_OWN_TOKENS: u64 = 400;
/// No entry lives longer, so nothing older is remembered.
const FORGET_AFTER: Duration = Duration::from_secs(60 * 60);

/// The way a request reaches the model, which decides what can be marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Carrier {
    /// The Messages API: each part is a block of its own and only what is marked is written.
    Api,
    /// The `claude` program: the system prompt is one block; the prompt after it is written too.
    Cli,
    /// Another provider: nothing is marked.
    Other,
}

/// One request in its parts, stable text first.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Layout {
    /// The same for every question: the instructions and the directory or the list of names.
    pub stable: String,
    /// What a further question about the same row repeats. Empty when no row is asked about.
    pub shared: String,
    /// The rest of the context: this question's own.
    pub own: String,
}

/// What to send and what to ask of the cache.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plan {
    /// Send the form built on what the last answer was given.
    pub continued: bool,
    pub cache: PromptCache,
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    last: Instant,
    sends: u32,
    /// The time between the last two sends.
    pace: Option<Duration>,
    /// When the entry was last written or read, and for how long that keeps it.
    entry: Option<(Instant, CacheTtl)>,
}

/// What was sent lately, by digest.
#[derive(Clone, Debug, Default)]
pub(crate) struct ChatCacheMemory(Arc<Mutex<HashMap<u64, Seen>>>);

fn life(ttl: CacheTtl) -> Duration {
    match ttl {
        CacheTtl::FiveMinutes => Duration::from_secs(5 * 60),
        CacheTtl::OneHour => Duration::from_secs(60 * 60),
    }
}

/// The digest a prefix is remembered by. A cache entry belongs to one model.
fn digest(carrier: Carrier, model: &str, parts: &[&str]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (carrier, model).hash(&mut h);
    let mut length = 0;
    for p in parts {
        h.write(p.as_bytes());
        length += p.len();
    }
    length.hash(&mut h);
    h.finish()
}

impl Layout {
    fn stable_digest(&self, carrier: Carrier, model: &str) -> u64 {
        digest(carrier, model, &[&self.stable])
    }
    fn shared_digest(&self, carrier: Carrier, model: &str) -> u64 {
        digest(carrier, model, &[&self.stable, &self.shared])
    }
}

impl ChatCacheMemory {
    fn get(&self, key: u64, now: Instant) -> Option<Seen> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&key)
            .copied()
            .filter(|s| now.saturating_duration_since(s.last) < FORGET_AFTER)
    }

    /// Remember a request that was answered. `started` is when it was sent: an entry's life
    /// counts from there.
    pub(crate) fn note(
        &self,
        carrier: Carrier,
        model: &str,
        sent: &Layout,
        cache: PromptCache,
        started: Instant,
    ) {
        let stable = sent.stable_digest(carrier, model);
        let shared = sent.shared_digest(carrier, model);
        let mut seen = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        seen.retain(|_, s| started.saturating_duration_since(s.last) < FORGET_AFTER);
        let mut keep = |key: u64, marked: bool| {
            let before = seen.get(&key).copied();
            let entry = match cache {
                PromptCache::Keep(ttl) if marked => Some((started, ttl)),
                _ => before.and_then(|b| b.entry),
            };
            seen.insert(
                key,
                Seen {
                    last: started,
                    sends: before.map_or(0, |b| b.sends).saturating_add(1),
                    pace: before.map(|b| started.saturating_duration_since(b.last)),
                    entry,
                },
            );
        };
        if stable != shared {
            // The command line has one block for both parts, so the first alone is no entry there.
            keep(stable, carrier == Carrier::Api);
        }
        keep(shared, true);
    }
}

/// The parts of one form of the request in tokens, and what the cache holds of them.
struct Priced {
    stable: u64,
    shared: u64,
    /// This question's pieces, the earlier messages and the question.
    changing: u64,
    stable_entry: Option<CacheTtl>,
    shared_entry: Option<CacheTtl>,
    /// How many further questions to expect, and how far apart.
    further: u32,
    pace: Option<Duration>,
}

impl Priced {
    /// What a call costs when the entries it could read are there (`stable`, `shared`).
    fn call(
        &self,
        carrier: Carrier,
        rates: &ModelRates,
        cache: PromptCache,
        stable: bool,
        shared: bool,
    ) -> f64 {
        let cost = |tokens: u64, rate: f64| tokens as f64 * rate;
        let PromptCache::Keep(ttl) = cache else {
            return cost(self.stable + self.shared + self.changing, rates.input);
        };
        let write = match ttl {
            CacheTtl::FiveMinutes => rates.cache_write_5m,
            CacheTtl::OneHour => rates.cache_write_1h,
        };
        let part = |held: bool| if held { rates.cache_read } else { write };
        let changing = if carrier == Carrier::Cli {
            write
        } else {
            rates.input
        };
        cost(self.stable, part(stable))
            + cost(self.shared, part(shared))
            + cost(self.changing, changing)
    }

    /// This call, with what the cache holds now.
    fn now(&self, carrier: Carrier, rates: &ModelRates, cache: PromptCache) -> f64 {
        let shared = self.shared_entry.is_some();
        // The command line reads its one block whole or not at all.
        let stable = shared || (carrier == Carrier::Api && self.stable_entry.is_some());
        self.call(carrier, rates, cache, stable, shared)
    }

    /// This call and the further ones.
    fn with_further(&self, carrier: Carrier, rates: &ModelRates, cache: PromptCache) -> f64 {
        let held = match cache {
            PromptCache::Keep(ttl) => self.pace.is_none_or(|p| p + MARGIN < life(ttl)),
            _ => false,
        };
        self.now(carrier, rates, cache)
            + f64::from(self.further) * self.call(carrier, rates, cache, held, held)
    }

    /// The cheapest of no cache, five minutes and an hour. An entry that is there keeps its own
    /// time: a request that asks for another may not be given it.
    fn cheapest(&self, carrier: Carrier, rates: &ModelRates) -> PromptCache {
        let there = self.shared_entry.or(self.stable_entry);
        let mut best = PromptCache::Off;
        for ttl in [CacheTtl::FiveMinutes, CacheTtl::OneHour] {
            let cache = PromptCache::Keep(ttl);
            if there.is_none_or(|t| t == ttl)
                && self.with_further(carrier, rates, cache)
                    < self.with_further(carrier, rates, best)
            {
                best = cache;
            }
        }
        best
    }
}

/// Decide what to send and what to ask of the cache. `continued` is the same question built on
/// what the last answer was given; `rest` is the earlier messages and the question; `once` says
/// that nothing will ask with this text again.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    memory: &ChatCacheMemory,
    now: Instant,
    carrier: Carrier,
    model: &str,
    fresh: &Layout,
    continued: Option<&Layout>,
    rest: &str,
    once: bool,
) -> Plan {
    let nothing = Plan {
        continued: false,
        cache: PromptCache::Transport,
    };
    if carrier == Carrier::Other {
        return nothing;
    }
    // The price, what to ask of the cache, and whether the cache holds the whole shared part.
    let price = |l: &Layout| -> Option<(f64, PromptCache, bool)> {
        let stable = memory.get(l.stable_digest(carrier, model), now);
        let shared = memory.get(l.shared_digest(carrier, model), now);
        let entry = |s: Option<Seen>| {
            let (at, ttl) = s?.entry?;
            (now.saturating_duration_since(at) + MARGIN < life(ttl)).then_some(ttl)
        };
        let own = if carrier == Carrier::Cli {
            CLI_OWN_TOKENS
        } else {
            0
        };
        let p = Priced {
            stable: estimate_tokens(&l.stable),
            shared: estimate_tokens(&l.shared),
            changing: estimate_tokens(&l.own) + estimate_tokens(rest) + own,
            stable_entry: entry(stable),
            shared_entry: entry(shared),
            further: if once {
                0
            } else {
                shared.map_or(1, |s| s.sends.max(1))
            },
            pace: shared.or(stable).and_then(|s| s.pace),
        };
        let rates = crate::model_registry::rates_for(model, p.stable + p.shared + p.changing)?;
        let cache = p.cheapest(carrier, &rates);
        let held = p.shared_entry.is_some();
        Some((p.now(carrier, &rates, cache), cache, held))
    };
    // A model with no price: nothing to decide by, so everything stays as the transport does it.
    let Some((fresh_cost, fresh_cache, _)) = price(fresh) else {
        return nothing;
    };
    // The longer form is only for what the cache still holds. After a pause, or for another row, it
    // could cost less for this one call and still carry pieces nobody picked for it.
    match continued.and_then(price) {
        Some((cost, cache, true)) if cost < fresh_cost => Plan {
            continued: true,
            cache,
        },
        _ => Plan {
            continued: false,
            cache: fresh_cache,
        },
    }
}

#[cfg(test)]
#[path = "chat_cache_tests.rs"]
mod tests;
