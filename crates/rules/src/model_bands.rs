//! The reviewed capability band table of client models (#469, epic #385 AI spend review).
//!
//! A spend rule such as "the strongest model is doing a simple job" has to know which model ids
//! are in the strongest band. That knowledge changes every few months, so it lives in one reviewed
//! data file, `crates/rules/MODEL_BANDS.toml`, never in rule logic. Each entry maps the base model
//! ids a provider's own model documentation page lists to a capability band ([`ModelBand`]) and a
//! `family`, with that page as its `source` and the day it was checked as `confirmed`.
//!
//! A capability band is how capable a model the inspected app calls is, relative to its
//! provider's lineup. It is not the engine's own "model tier" (`camerata_api_types::ModelTier`,
//! the models Camerata itself runs); the band words are the vendor-neutral ones of
//! `camerata_fleet::CapabilityBand` (strongest, balanced, fast).
//!
//! The file is NOT under `principles/`: the corpus loader reads every `.toml` there as a rule,
//! so the table sits beside `CORPUS_FRESHNESS.toml` and `CORPUS_LOCK.toml` instead. It is compiled
//! into the binary ([`bundled_model_bands`]), so a shipped app never depends on the source tree.
//!
//! [`ModelBands::lookup`] turns a model id as code writes it into [`BandLookup::Known`] or
//! [`BandLookup::Unknown`]. Unknown is the answer for anything the table does not list (a new
//! release, a fine tune, a local model, an alias the table has not confirmed): a spend rule never
//! guesses a band, so it stays silent on an unknown id.
//!
//! [`ModelBands::stale`] reports entries whose `confirmed` date is older than the table's window,
//! the same way [`crate::CorpusFreshness::overdue`] reports rule domains. Like that module, it
//! takes TODAY as a `(year, month, day)` argument and never reads a clock.

use crate::freshness::{days_from_civil, parse_ymd};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use thiserror::Error;

/// The table as it ships, compiled in from `crates/rules/MODEL_BANDS.toml`.
const BUNDLED_TABLE: &str = include_str!("../MODEL_BANDS.toml");

/// The default freshness window in days: monthly, the product owner's re-confirmation cadence.
const DEFAULT_WARN_AFTER_DAYS: u64 = 31;

/// The capability band of a client app's model: how capable it is, relative to the other models
/// its provider offers today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelBand {
    /// The provider's most capable models.
    Strongest,
    /// The provider's models that balance capability against speed.
    Balanced,
    /// The provider's fastest and most efficient models.
    Fast,
}

impl fmt::Display for ModelBand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ModelBand::Strongest => "strongest",
            ModelBand::Balanced => "balanced",
            ModelBand::Fast => "fast",
        })
    }
}

/// One reviewed row of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelBandEntry {
    /// The base model ids, lowercase, as the provider's page lists them (the API id and any
    /// platform id). A dated or routed form of one resolves to it (see [`ModelBands::lookup`]).
    pub ids: Vec<String>,
    pub band: ModelBand,
    /// The provider's model family (`claude`), so a rule can suggest a faster band of the same
    /// family.
    pub family: String,
    /// The https page the band was confirmed on.
    pub source: String,
    /// The day the entry was last confirmed against `source`, `YYYY-MM-DD`.
    pub confirmed: String,
}

/// The loaded table. Built only by [`ModelBands::parse`], which refuses an entry it cannot vouch
/// for, so every entry here has an https source, a real confirmed date and ids no other entry
/// claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelBands {
    warn_after_days: u64,
    entries: Vec<ModelBandEntry>,
}

/// What the table says about one model id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandLookup<'a> {
    /// The id is a listed base id, or a dated or routed form of one.
    Known {
        entry: &'a ModelBandEntry,
        /// The listed base id the model id resolved to.
        base_id: &'a str,
    },
    /// The table does not list the id. No spend rule may fire on it.
    Unknown,
}

impl<'a> BandLookup<'a> {
    /// The band, or `None` for an unknown id.
    pub fn band(&self) -> Option<ModelBand> {
        match self {
            BandLookup::Known { entry, .. } => Some(entry.band),
            BandLookup::Unknown => None,
        }
    }

    /// The page the band was confirmed on, or `None` for an unknown id.
    pub fn source(&self) -> Option<&'a str> {
        match self {
            BandLookup::Known { entry, .. } => Some(entry.source.as_str()),
            BandLookup::Unknown => None,
        }
    }
}

/// An entry whose confirmation is older than the table's window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleModelBand {
    /// The entry's first id, which names it.
    pub id: String,
    /// The recorded confirmed date, verbatim.
    pub confirmed: String,
    /// Whole days from `confirmed` to the `today` passed in.
    pub days_since: i64,
    /// The window that was exceeded.
    pub threshold_days: u64,
}

/// Why the table was refused. Each message names the entry (its position and first id) and the
/// problem in a plain sentence.
#[derive(Debug, Error, PartialEq)]
pub enum ModelBandsError {
    #[error("the model band table is not valid TOML or has an unknown key: {0}")]
    Toml(String),
    #[error("the model band table's warn_after_days must be at least 1")]
    ZeroWindow,
    #[error("model band entry {entry} has no ids")]
    NoIds { entry: String },
    #[error("model band entry {entry} has the id {id:?}, which is not a lowercase model id")]
    BadId { entry: String, id: String },
    #[error("model band entry {entry} has no family")]
    NoFamily { entry: String },
    #[error("model band entry {entry} has no source; every band needs the provider page it was confirmed on")]
    NoSource { entry: String },
    #[error("model band entry {entry} has the source {source_url:?}, which is not an https URL")]
    SourceNotHttps { entry: String, source_url: String },
    #[error(
        "model band entry {entry} has no confirmed date; every band needs the day it was checked"
    )]
    NoConfirmed { entry: String },
    #[error("model band entry {entry} has the confirmed date {confirmed:?}, which is not a YYYY-MM-DD date")]
    ConfirmedNotADate { entry: String, confirmed: String },
    #[error("the model id {id:?} is listed by entry {first} and again by entry {second}")]
    DuplicateId {
        id: String,
        first: String,
        second: String,
    },
    #[error("the model id {id:?} of entry {entry} is a dated or routed form of {base:?} in entry {other}, so the two entries overlap")]
    OverlappingId {
        id: String,
        entry: String,
        base: String,
        other: String,
    },
}

/// The file as written, before the loader checks it. Unknown keys are refused, so a typo
/// (`confimed`) or a field the table must never hold (a price) fails the load.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTable {
    #[serde(default = "default_warn_after_days")]
    warn_after_days: u64,
    #[serde(default)]
    model: Vec<RawEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    #[serde(default)]
    ids: Vec<String>,
    band: ModelBand,
    #[serde(default)]
    family: String,
    source: Option<String>,
    confirmed: Option<String>,
}

fn default_warn_after_days() -> u64 {
    DEFAULT_WARN_AFTER_DAYS
}

/// The shipped table, parsed. An error here is a broken release, so callers fail closed on it.
pub fn bundled_model_bands() -> Result<ModelBands, ModelBandsError> {
    ModelBands::parse(BUNDLED_TABLE)
}

impl ModelBands {
    /// Parse and check table text. This is the one loader: it refuses the whole table if any
    /// entry lacks an https source or a confirmed date, has no ids or a malformed id or claims
    /// an id another entry already resolves. A partly trusted table is worse than none: a spend
    /// rule would fire on a band nobody confirmed.
    pub fn parse(text: &str) -> Result<Self, ModelBandsError> {
        let raw: RawTable =
            toml::from_str(text).map_err(|e| ModelBandsError::Toml(e.to_string()))?;
        if raw.warn_after_days == 0 {
            return Err(ModelBandsError::ZeroWindow);
        }
        let mut entries = Vec::with_capacity(raw.model.len());
        for (index, raw_entry) in raw.model.into_iter().enumerate() {
            entries.push(check_entry(index + 1, raw_entry)?);
        }
        check_ids_are_unique(&entries)?;
        Ok(ModelBands {
            warn_after_days: raw.warn_after_days,
            entries,
        })
    }

    /// The freshness window in days.
    pub fn warn_after_days(&self) -> u64 {
        self.warn_after_days
    }

    /// Every entry, in file order.
    pub fn entries(&self) -> &[ModelBandEntry] {
        &self.entries
    }

    /// The capability band of `model_id` as code writes it.
    ///
    /// The id is trimmed and lowercased, then it is known when it is a listed base id, optionally
    /// followed by a version suffix: a snapshot date
    /// (`-20251001`, `@20251001` or `-2025-10-01`, a day that exists) and then, optionally, a
    /// platform revision (`-v1` or `-v1:0`). A single routing label of letters before a
    /// namespaced id (`global.` or `us.` before `anthropic.claude-...`) is also accepted, as the
    /// inference profile form of that id. Anything else is [`BandLookup::Unknown`]: a longer
    /// sibling id (`-5` after `claude-opus-5`), a `-latest` alias, a fine tune and a local model
    /// are never matched by prefix alone. Formats: the provider pages each entry cites, and
    /// Anthropic's "Model IDs and versioning" page
    /// (<https://platform.claude.com/docs/en/about-claude/models/model-ids-and-versions>).
    pub fn lookup(&self, model_id: &str) -> BandLookup<'_> {
        let id = model_id.trim().to_ascii_lowercase();
        match resolve(&self.entries, &id, None) {
            Some((index, base_id)) => BandLookup::Known {
                entry: &self.entries[index],
                base_id,
            },
            None => BandLookup::Unknown,
        }
    }

    /// Entries confirmed more than `warn_after_days` before `today`, most stale first. A
    /// confirmation dated after `today` is not stale. Pure: TODAY is an argument.
    pub fn stale(&self, today: (i64, u32, u32)) -> Vec<StaleModelBand> {
        let today_days = days_from_civil(today.0, today.1, today.2);
        let mut out: Vec<StaleModelBand> = self
            .entries
            .iter()
            .filter_map(|entry| {
                // The loader refused any entry whose date does not parse.
                let (y, m, d) = parse_ymd(&entry.confirmed)?;
                let days_since = today_days - days_from_civil(y, m, d);
                (days_since > self.warn_after_days as i64).then(|| StaleModelBand {
                    id: entry.ids[0].clone(),
                    confirmed: entry.confirmed.clone(),
                    days_since,
                    threshold_days: self.warn_after_days,
                })
            })
            .collect();
        out.sort_by(|a, b| b.days_since.cmp(&a.days_since).then(a.id.cmp(&b.id)));
        out
    }
}

/// How an entry is named in an error: its 1-based position and its first id.
fn entry_name(index: usize, ids: &[String]) -> String {
    match ids.first() {
        Some(id) => format!("{index} ({id})"),
        None => index.to_string(),
    }
}

/// Check one entry as written, or say what is wrong with it.
fn check_entry(index: usize, raw: RawEntry) -> Result<ModelBandEntry, ModelBandsError> {
    let entry = entry_name(index, &raw.ids);
    if raw.ids.is_empty() {
        return Err(ModelBandsError::NoIds { entry });
    }
    if let Some(bad) = raw.ids.iter().find(|id| !is_model_id(id)) {
        return Err(ModelBandsError::BadId {
            entry,
            id: bad.clone(),
        });
    }
    if raw.family.trim().is_empty() {
        return Err(ModelBandsError::NoFamily { entry });
    }
    let source = match raw.source {
        Some(s) if !s.trim().is_empty() => s,
        _ => return Err(ModelBandsError::NoSource { entry }),
    };
    if !is_https_url(&source) {
        return Err(ModelBandsError::SourceNotHttps {
            entry,
            source_url: source,
        });
    }
    let confirmed = match raw.confirmed {
        Some(c) if !c.trim().is_empty() => c,
        _ => return Err(ModelBandsError::NoConfirmed { entry }),
    };
    if parse_ymd(&confirmed).is_none() || confirmed.trim() != confirmed {
        return Err(ModelBandsError::ConfirmedNotADate { entry, confirmed });
    }
    Ok(ModelBandEntry {
        ids: raw.ids,
        band: raw.band,
        family: raw.family,
        source,
        confirmed,
    })
}

/// A model id as the table must spell it: not empty, and only lowercase ASCII letters, digits
/// and the punctuation provider ids use (`-`, `.`, `_`, `:`, `@`, `/`). Lowercase, because
/// [`ModelBands::lookup`] lowercases what it is given.
fn is_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().all(|c| {
            c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || matches!(c, '-' | '.' | '_' | ':' | '@' | '/')
        })
}

/// `https://` followed by at least a host.
fn is_https_url(source: &str) -> bool {
    source
        .strip_prefix("https://")
        .is_some_and(|rest| !rest.trim().is_empty())
}

/// Refuse an id listed twice, and an id that is a dated or routed form of another entry's id:
/// either would make the answer depend on the order of the file.
fn check_ids_are_unique(entries: &[ModelBandEntry]) -> Result<(), ModelBandsError> {
    let mut owner: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, entry) in entries.iter().enumerate() {
        for id in &entry.ids {
            if let Some(first) = owner.insert(id.as_str(), index) {
                return Err(ModelBandsError::DuplicateId {
                    id: id.clone(),
                    first: entry_name(first + 1, &entries[first].ids),
                    second: entry_name(index + 1, &entry.ids),
                });
            }
        }
    }
    for (index, entry) in entries.iter().enumerate() {
        for id in &entry.ids {
            if let Some((other, base)) = resolve(entries, id, Some(index)) {
                return Err(ModelBandsError::OverlappingId {
                    id: id.clone(),
                    entry: entry_name(index + 1, &entry.ids),
                    base: base.to_string(),
                    other: entry_name(other + 1, &entries[other].ids),
                });
            }
        }
    }
    Ok(())
}

/// The position of the entry `id` (already trimmed and lowercased) resolves to, and the base id
/// it matched, skipping the entry at `skip`. The id is tried as written, then without one
/// routing label.
fn resolve<'a>(
    entries: &'a [ModelBandEntry],
    id: &str,
    skip: Option<usize>,
) -> Option<(usize, &'a str)> {
    let candidates = std::iter::once(id).chain(without_routing_label(id));
    candidates.into_iter().find_map(|candidate| {
        entries
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != skip)
            .find_map(|(index, entry)| {
                entry.ids.iter().find_map(|base| {
                    let rest = candidate.strip_prefix(base.as_str())?;
                    version_suffix_is_valid(rest).then_some((index, base.as_str()))
                })
            })
    })
}

/// The id without one leading routing label, when it has one: `us.anthropic.claude-x` gives
/// `anthropic.claude-x`. The label is ASCII letters only, and what follows must itself be a
/// namespaced platform id: its first dot segment is also a label of letters (`anthropic.`). So a
/// dotted version is never taken for a namespace: `local.gpt-4.1` does not give `gpt-4.1`,
/// because `gpt-4` is not a label.
fn without_routing_label(id: &str) -> Option<&str> {
    let (label, rest) = id.split_once('.')?;
    let namespaced = rest
        .split_once('.')
        .is_some_and(|(namespace, _)| is_label(namespace));
    (is_label(label) && namespaced).then_some(rest)
}

/// A routing label or a platform namespace: one or more ASCII lowercase letters.
fn is_label(segment: &str) -> bool {
    !segment.is_empty() && segment.chars().all(|c| c.is_ascii_lowercase())
}

/// Whether `rest`, what follows a listed base id, is a version suffix: nothing, a snapshot date,
/// a platform revision or a date then a revision.
fn version_suffix_is_valid(rest: &str) -> bool {
    let after_date = without_snapshot_date(rest).unwrap_or(rest);
    after_date.is_empty() || is_platform_revision(after_date)
}

/// `rest` without a leading snapshot date (`-YYYYMMDD`, `@YYYYMMDD`, `-YYYY-MM-DD` or
/// `@YYYY-MM-DD`, a day that exists), or `None` when it does not start with one.
fn without_snapshot_date(rest: &str) -> Option<&str> {
    let body = rest.strip_prefix('-').or_else(|| rest.strip_prefix('@'))?;
    let compact = body
        .get(..8)
        .filter(|d| d.bytes().all(|b| b.is_ascii_digit()));
    if let Some(d) = compact {
        let iso = format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..8]);
        return parse_ymd(&iso).map(|_| &body[8..]);
    }
    let iso = body.get(..10)?;
    parse_ymd(iso).map(|_| &body[10..])
}

/// A platform revision, the whole of `rest`: `-v` and digits, optionally `:` and digits.
fn is_platform_revision(rest: &str) -> bool {
    let Some(revision) = rest.strip_prefix("-v") else {
        return false;
    };
    let (major, minor) = match revision.split_once(':') {
        Some((major, minor)) => (major, Some(minor)),
        None => (revision, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(major) && minor.is_none_or(digits)
}
