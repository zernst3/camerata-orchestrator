//! Framework mappings on a rule (#479) and the framework registry that checks them (#480), epic
//! #386.
//!
//! A mapping (`[[frameworks]]` in a rule TOML, [`FrameworkRef`] on [`crate::Rule`]) says which
//! published framework item a finding under the rule is evidence for: an EU AI Act article, a
//! NIST AI RMF subcategory, an OWASP Top 10 entry. It is NOT a source. `[[sources]]` says what
//! grounds the rule, and the citation a client reads is built from the sources alone; nothing
//! that renders a citation reads a mapping (the server's `framework_citation_golden_tests` pins
//! that byte for byte, and checks that the citation resolver never names the field).
//!
//! A mapping is a rule fact like any other: it is part of [`crate::Rule::content_hash`], so the
//! lock asks for a version bump when one is added or edited. Its `confirmed` date is not: like
//! `last_reviewed`, confirming a mapping again against the publisher's page is a review, not a
//! revision of the rule.
//!
//! The registry (`crates/rules/FRAMEWORKS.toml`, [`FrameworkRegistry`]) lists every framework a
//! mapping may name, with its display name, edition, publisher hosts and reference forms. Two
//! build gates check every mapping against it and against the corpus freshness window:
//! [`rules_with_invalid_framework_refs`] and [`rules_with_stale_framework_refs`]. Both are pure
//! functions of the corpus, the registry and a `today` the caller passes in, and both report
//! every problem as `"<rule id>: [[frameworks]][<i>] <what is wrong>"`, sorted.
//!
//! The stale gate trips on a calendar day, so [`framework_due_report`] (#921, `frameworks/due.rs`)
//! lists every mapping and registry entry inside its warning lead before it does; `camerata corpus
//! check` prints it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{days_from_civil, parse_ymd, CorpusFreshness, RuleSet};

mod due;
mod rule_talk;
mod wording;
pub use due::{
    format_framework_due, framework_due_report, FrameworkDue, FrameworkDueReport,
    FrameworkDueSubject, FrameworkNotAged,
};
pub use rule_talk::rule_talk_in_plain_words;
pub use wording::{
    framework_claim_hits, framework_claim_hits_about, framework_claim_hits_outside_rule_ids,
    inline_code_ranges, printed_rule_text, rule_id_ranges, rule_text_with_framework_claim_words,
    rules_with_framework_claim_words, AllowedName, ClaimHit, ClaimKind, ClaimWord,
    FRAMEWORK_CLAIM_ALLOWLIST, FRAMEWORK_CLAIM_PHRASES, FRAMEWORK_CLAIM_WORDS,
    FRAMEWORK_LIMITS_NOTE, FRAMEWORK_REFERENCES_DISCLAIMER,
};

/// One framework mapping on a rule: a `[[frameworks]]` block.
///
/// ```toml
/// [[frameworks]]
/// framework = "eu-ai-act"
/// reference = "Article 15(1)"
/// title = "Accuracy, robustness and cybersecurity"
/// url = "https://eur-lex.europa.eu/eli/reg/2024/1689/oj"
/// relation = "evidence for"
/// confirmed = "2026-12-01"
/// ```
///
/// Every field parses leniently (an absent key reads as empty text) and the build gates are
/// strict: [`rules_with_invalid_framework_refs`] names a rule whose mapping leaves one out, so a
/// mapping can never ship half authored, and a corpus load never refuses over one. The same
/// lenient parse, strict gate split `kind`, `inspectable` and `version` use.
///
/// The field names were chosen so they cannot clash with #389 (a source marked as an in-house
/// practice): that story adds to `[[sources]]`, and every name here lives in this table. `title`
/// and `url` mean what they mean on a source, so a reader of the TOML sees one vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameworkRef {
    /// The framework's id in the registry, e.g. `"eu-ai-act"`.
    #[serde(default)]
    pub framework: String,
    /// The item as the framework publishes it, e.g. `"Article 15(1)"` or `"LLM01:2025"`. Must
    /// match one of the registry's forms for the framework.
    #[serde(default)]
    pub reference: String,
    /// The item's published title, e.g. `"Prompt Injection"`.
    #[serde(default)]
    pub title: String,
    /// The https page of the item's published text, on one of the publisher's hosts.
    #[serde(default)]
    pub url: String,
    /// How a finding under the rule bears on the item: one of [`FRAMEWORK_RELATIONS`].
    #[serde(default)]
    pub relation: String,
    /// `"YYYY-MM-DD"`: when a person last checked the mapping against the publisher's page.
    /// Inside the corpus freshness window (see [`rules_with_stale_framework_refs`]). Left out
    /// of the rule's content hash: a confirmation is a review, not a change.
    #[serde(default)]
    pub confirmed: String,
}

/// The fixed vocabulary of [`FrameworkRef::relation`].
///
/// - `evidence for`: a finding under the rule is direct evidence about the item (the rule checks
///   what the item requires).
/// - `relates to`: the rule bears on the item without checking it in full.
pub const FRAMEWORK_RELATIONS: &[&str] = &["evidence for", "relates to"];

/// `[[frameworks]]` keys, for the unknown-key gate. Mirrors [`FrameworkRef`].
pub(crate) const FRAMEWORK_FIELDS: &[&str] = &[
    "framework",
    "reference",
    "title",
    "url",
    "relation",
    "confirmed",
];

/// The bundled registry path, `crates/rules/FRAMEWORKS.toml` (the sibling of `principles/`,
/// outside it so the corpus loader never reads it as a rule).
pub fn frameworks_registry_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("FRAMEWORKS.toml")
}

/// The registry as it ships, compiled in, so a check that runs on the operator's machine (the
/// release gate's wording check) reads the same registry the build gates read.
const BUNDLED_REGISTRY: &str = include_str!("../FRAMEWORKS.toml");

// ────────────────────────────────────────────────────────────────────────────
// Reference forms
// ────────────────────────────────────────────────────────────────────────────

/// One piece of a [`ReferenceForm`].
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    /// Text that must appear exactly.
    Text(String),
    /// A whole number from `min` (at least 1) up to `max` when there is one. With `width` it is
    /// written with exactly that many digits (leading zeros); without it, with no leading zero.
    Number {
        min: u64,
        max: Option<u64>,
        width: Option<usize>,
    },
}

/// A reference form from the registry, e.g. `"Article {1..113}({n})"`: literal text plus number
/// tokens. `{n}` is a whole number from 1 up with no leading zero; `{a..b}` is a number from `a`
/// to `b`, and when `a` is written with a leading zero (`{01..10}`) the number must have exactly
/// that many digits.
///
/// A number reads every digit in front of it, so a form where a number is followed straight away
/// by a digit or by another number would be ambiguous; [`ReferenceForm::parse`] refuses it, and
/// matching is then a single left to right pass with no backtracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceForm {
    text: String,
    pieces: Vec<Piece>,
}

impl ReferenceForm {
    /// Parse a form, or say what is wrong with it.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Err("a form is empty".to_string());
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut literal = String::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                '{' => {
                    let mut token = String::new();
                    let mut closed = false;
                    for t in chars.by_ref() {
                        if t == '}' {
                            closed = true;
                            break;
                        }
                        token.push(t);
                    }
                    if !closed {
                        return Err(format!("form {text:?}: a `{{` is never closed"));
                    }
                    if !literal.is_empty() {
                        pieces.push(Piece::Text(std::mem::take(&mut literal)));
                    }
                    if matches!(pieces.last(), Some(Piece::Number { .. })) {
                        return Err(format!(
                            "form {text:?}: two numbers in a row cannot be told apart"
                        ));
                    }
                    pieces.push(number_token(text, &token)?);
                }
                '}' => return Err(format!("form {text:?}: a `}}` with no `{{`")),
                c => {
                    if literal.is_empty()
                        && c.is_ascii_digit()
                        && matches!(pieces.last(), Some(Piece::Number { .. }))
                    {
                        return Err(format!(
                            "form {text:?}: a digit straight after a number cannot be told apart \
                             from it"
                        ));
                    }
                    literal.push(c);
                }
            }
        }
        if !literal.is_empty() {
            pieces.push(Piece::Text(literal));
        }
        Ok(Self {
            text: text.to_string(),
            pieces,
        })
    }

    /// The form as the registry writes it.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether `reference` is exactly this form.
    pub fn matches(&self, reference: &str) -> bool {
        self.prefix_len(reference, false) == Some(reference.len())
    }

    /// Whether this form occurs in running `text` as a whole reference, letter case ignored: it
    /// starts where no letter or digit is right before it and ends where none is right after it
    /// ("Article 50" in "It meets article 50(1).", not in "Article 500"). For the wording contract
    /// (#487), which asks whether a sentence names a framework by a reference.
    pub fn occurs_in(&self, text: &str) -> bool {
        let is_word = |c: char| c.is_alphanumeric();
        text.char_indices().any(|(at, _)| {
            let starts_clean = !text[..at].chars().next_back().is_some_and(is_word);
            starts_clean
                && self
                    .prefix_len(&text[at..], true)
                    .is_some_and(|len| !text[at + len..].chars().next().is_some_and(is_word))
        })
    }

    /// How many bytes at the start of `text` this form takes, reading each number greedily, or
    /// `None` when `text` does not start with it. `ignore_case` compares the literal text ASCII
    /// case blind.
    fn prefix_len(&self, text: &str, ignore_case: bool) -> Option<usize> {
        let mut rest = text;
        for piece in &self.pieces {
            match piece {
                Piece::Text(literal) => {
                    let head = rest.get(..literal.len())?;
                    let same = if ignore_case {
                        head.eq_ignore_ascii_case(literal)
                    } else {
                        head == literal
                    };
                    if !same {
                        return None;
                    }
                    rest = &rest[literal.len()..];
                }
                Piece::Number { min, max, width } => {
                    let end = rest
                        .find(|c: char| !c.is_ascii_digit())
                        .unwrap_or(rest.len());
                    let digits = &rest[..end];
                    if digits.is_empty() {
                        return None;
                    }
                    let written_right = match width {
                        Some(w) => digits.len() == *w,
                        None => !digits.starts_with('0'),
                    };
                    if !written_right {
                        return None;
                    }
                    let value = digits.parse::<u64>().ok()?;
                    if value < *min || max.is_some_and(|m| value > m) {
                        return None;
                    }
                    rest = &rest[end..];
                }
            }
        }
        Some(text.len() - rest.len())
    }
}

/// The number a `{...}` token stands for.
fn number_token(form: &str, token: &str) -> Result<Piece, String> {
    if token == "n" {
        return Ok(Piece::Number {
            min: 1,
            max: None,
            width: None,
        });
    }
    let bad = || format!("form {form:?}: {{{token}}} is not `{{n}}` or `{{a..b}}`");
    let (low, high) = token.split_once("..").ok_or_else(bad)?;
    let all_digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if !all_digits(low) || !all_digits(high) {
        return Err(bad());
    }
    let padded = low.len() > 1 && low.starts_with('0');
    if padded && low.len() != high.len() {
        return Err(format!(
            "form {form:?}: in {{{token}}} both ends must have the same number of digits"
        ));
    }
    if !padded && high.len() > 1 && high.starts_with('0') {
        return Err(format!(
            "form {form:?}: in {{{token}}} only a padded range may start with zero"
        ));
    }
    let min: u64 = low.parse().map_err(|_| bad())?;
    let max: u64 = high.parse().map_err(|_| bad())?;
    if min == 0 {
        return Err(format!("form {form:?}: {{{token}}} starts at zero"));
    }
    if min > max {
        return Err(format!("form {form:?}: {{{token}}} runs backwards"));
    }
    Ok(Piece::Number {
        min,
        max: Some(max),
        width: padded.then_some(low.len()),
    })
}

// ────────────────────────────────────────────────────────────────────────────
// The registry
// ────────────────────────────────────────────────────────────────────────────

/// Why the registry did not load.
#[derive(Debug, Error)]
pub enum FrameworkRegistryError {
    #[error("cannot read the framework registry at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the framework registry is not valid TOML of the registry's shape: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("the framework registry is wrong: {0}")]
    Invalid(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryToml {
    /// Each entry with its place in the file, so the registry keeps the order it is written in.
    #[serde(default)]
    frameworks: BTreeMap<String, toml::Spanned<EntryToml>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryToml {
    name: String,
    edition: String,
    hosts: Vec<String>,
    forms: Vec<String>,
    #[serde(default)]
    retired_by: Option<String>,
    #[serde(default)]
    confirmed: Option<String>,
}

/// One framework a mapping may name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameworkEntry {
    /// The id a mapping names, e.g. `"eu-ai-act"`.
    pub id: String,
    /// The display name, as the publisher writes it.
    pub name: String,
    /// The edition or version this id stands for.
    pub edition: String,
    /// The publisher's hosts, lower case. A mapping's url must be https on one of them.
    pub hosts: Vec<String>,
    /// The reference forms.
    pub forms: Vec<ReferenceForm>,
    /// For a retired edition, the id of the edition that replaced it.
    pub retired_by: Option<String>,
    /// The day this entry's facts were last checked against the publisher (`YYYY-MM-DD`).
    pub confirmed: Option<String>,
}

impl FrameworkEntry {
    /// Whether `reference` is one of this framework's forms.
    pub fn reference_matches(&self, reference: &str) -> bool {
        self.forms.iter().any(|f| f.matches(reference))
    }

    /// The forms, as the registry writes them, for a message.
    fn forms_text(&self) -> String {
        self.forms
            .iter()
            .map(ReferenceForm::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The framework registry: every framework a `[[frameworks]]` mapping may name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameworkRegistry {
    entries: BTreeMap<String, FrameworkEntry>,
    /// The ids in the order the registry file writes them (#488): the order a package lists the
    /// frameworks of a finding's references in.
    file_order: Vec<String>,
}

impl FrameworkRegistry {
    /// Read and check the registry file at `path`.
    pub fn load(path: &Path) -> Result<Self, FrameworkRegistryError> {
        let text = std::fs::read_to_string(path).map_err(|source| FrameworkRegistryError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&text)
    }

    /// Parse and check registry text: every id is lower case letters, digits and hyphens; every
    /// entry has a name, an edition, at least one lower case host and at least one form that
    /// parses; a `confirmed` day, when given, is a real `YYYY-MM-DD` date; and a retired edition
    /// names a current one other than itself.
    pub fn parse(text: &str) -> Result<Self, FrameworkRegistryError> {
        let raw: RegistryToml = toml::from_str(text)?;
        let invalid = |m: String| Err(FrameworkRegistryError::Invalid(m));
        let mut entries = BTreeMap::new();
        let mut placed: Vec<(usize, String)> = raw
            .frameworks
            .iter()
            .map(|(id, e)| (e.span().start, id.clone()))
            .collect();
        placed.sort();
        let file_order = placed.into_iter().map(|(_, id)| id).collect();
        for (id, e) in raw.frameworks {
            let e = e.into_inner();
            if id.is_empty()
                || !id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            {
                return invalid(format!(
                    "id {id:?} is not lower case letters, digits and hyphens"
                ));
            }
            if e.name.trim().is_empty() || e.edition.trim().is_empty() {
                return invalid(format!("{id}: needs a name and an edition"));
            }
            if e.hosts.is_empty() {
                return invalid(format!("{id}: lists no publisher host"));
            }
            for host in &e.hosts {
                let plain = !host.is_empty()
                    && host.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-'
                    });
                if !plain {
                    return invalid(format!(
                        "{id}: host {host:?} is not a plain lower case host name"
                    ));
                }
            }
            if e.forms.is_empty() {
                return invalid(format!("{id}: lists no reference form"));
            }
            let forms = e
                .forms
                .iter()
                .map(|f| ReferenceForm::parse(f))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|m| FrameworkRegistryError::Invalid(format!("{id}: {m}")))?;
            if let Some(day) = &e.confirmed {
                if parse_ymd(day).is_none() {
                    return invalid(format!(
                        "{id}: confirmed {day:?} is not a real date written YYYY-MM-DD"
                    ));
                }
            }
            entries.insert(
                id.clone(),
                FrameworkEntry {
                    id,
                    name: e.name,
                    edition: e.edition,
                    hosts: e.hosts,
                    forms,
                    retired_by: e.retired_by,
                    confirmed: e.confirmed,
                },
            );
        }
        for entry in entries.values() {
            let Some(current) = &entry.retired_by else {
                continue;
            };
            match entries.get(current) {
                Some(next) if next.id != entry.id && next.retired_by.is_none() => {}
                _ => {
                    return invalid(format!(
                        "{}: retired_by {current:?} must name another framework that is not \
                         itself retired",
                        entry.id
                    ))
                }
            }
        }
        Ok(Self {
            entries,
            file_order,
        })
    }

    /// The registry as it ships (`crates/rules/FRAMEWORKS.toml`, compiled in).
    pub fn bundled() -> Result<Self, FrameworkRegistryError> {
        Self::parse(BUNDLED_REGISTRY)
    }

    /// Every id, in order.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// The entry for `id`.
    pub fn get(&self, id: &str) -> Option<&FrameworkEntry> {
        self.entries.get(id)
    }

    /// Every id in the order the registry file writes them (#488). [`Self::ids`] is alphabetical;
    /// a package lists frameworks in this order, the one the registry's authors chose.
    pub fn ids_in_file_order(&self) -> impl Iterator<Item = &str> {
        self.file_order.iter().map(String::as_str)
    }

    /// Where `id` stands in [`Self::ids_in_file_order`], or `None` when the registry does not
    /// list it.
    pub fn file_position(&self, id: &str) -> Option<usize> {
        self.file_order.iter().position(|listed| listed == id)
    }
}

/// The natural order of two references of one framework (#488, #490): runs of digits compare as
/// numbers, so `Article 9` comes before `Article 10` and `GOVERN 1.2` before `GOVERN 1.10`. Text
/// runs compare letter case blind first and exactly after, so the order is total and the same on
/// every run.
pub fn compare_references(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    /// One run of `text`: digits or anything else.
    fn runs(text: &str) -> Vec<(bool, &str)> {
        let mut out = Vec::new();
        let mut start = 0;
        let mut digits = None;
        for (at, c) in text.char_indices() {
            let is_digit = c.is_ascii_digit();
            if digits.is_some_and(|d| d != is_digit) {
                out.push((digits == Some(true), &text[start..at]));
                start = at;
            }
            digits = Some(is_digit);
        }
        if start < text.len() {
            out.push((digits == Some(true), &text[start..]));
        }
        out
    }
    let (left, right) = (runs(a), runs(b));
    for ((a_digits, a_run), (b_digits, b_run)) in left.iter().zip(&right) {
        let order = match (a_digits, b_digits) {
            (true, true) => {
                let (a_num, b_num) = (a_run.trim_start_matches('0'), b_run.trim_start_matches('0'));
                a_num
                    .len()
                    .cmp(&b_num.len())
                    .then_with(|| a_num.cmp(b_num))
                    .then_with(|| a_run.len().cmp(&b_run.len()))
            }
            _ => a_run
                .to_ascii_lowercase()
                .cmp(&b_run.to_ascii_lowercase())
                .then_with(|| a_run.cmp(b_run)),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

// ────────────────────────────────────────────────────────────────────────────
// The gates
// ────────────────────────────────────────────────────────────────────────────

/// The host of an https url, lower case, or `None` when `url` is not `https://` with a plain
/// host (no user part, an all digit port at most).
fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.contains('@') {
        return None;
    }
    let host = match authority.split_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => host,
        Some(_) => return None,
        None => authority,
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Every problem with one mapping, each a sentence without the rule prefix.
fn mapping_problems(
    m: &crate::FrameworkRef,
    registry: &FrameworkRegistry,
    today: (i64, u32, u32),
) -> Vec<String> {
    let mut out = Vec::new();
    match registry.get(&m.framework) {
        None => out.push(format!(
            "framework {:?} is not in FRAMEWORKS.toml (known: {})",
            m.framework,
            registry.ids().collect::<Vec<_>>().join(", ")
        )),
        Some(entry) => {
            if let Some(current) = entry.retired_by.as_deref().and_then(|c| registry.get(c)) {
                out.push(format!(
                    "framework {:?} is the retired edition {} of {}; map to the current one, \
                     {:?} ({}, edition {})",
                    entry.id, entry.edition, entry.name, current.id, current.name, current.edition
                ));
            }
            if !entry.reference_matches(&m.reference) {
                out.push(format!(
                    "reference {:?} is not a form of {}: {}",
                    m.reference,
                    entry.name,
                    entry.forms_text()
                ));
            }
            let on_host = https_host(&m.url).is_some_and(|h| entry.hosts.contains(&h));
            if !on_host {
                out.push(format!(
                    "url {:?} is not https on a publisher host of {} ({})",
                    m.url,
                    entry.name,
                    entry.hosts.join(", ")
                ));
            }
        }
    }
    if m.title.trim().is_empty() {
        out.push("has no title (the item's published title)".to_string());
    }
    if !FRAMEWORK_RELATIONS.contains(&m.relation.as_str()) {
        out.push(format!(
            "relation {:?} is not one of {}",
            m.relation,
            FRAMEWORK_RELATIONS
                .iter()
                .map(|r| format!("{r:?}"))
                .collect::<Vec<_>>()
                .join(" or ")
        ));
    }
    match parse_ymd(&m.confirmed) {
        None => out.push(format!(
            "confirmed {:?} is not a real YYYY-MM-DD date",
            m.confirmed
        )),
        Some(date) if date > today => out.push(format!(
            "confirmed {:?} is in the future (today is {:04}-{:02}-{:02})",
            m.confirmed, today.0, today.1, today.2
        )),
        Some(_) => {}
    }
    out
}

/// BUILD GATE (#480). Every problem with every `[[frameworks]]` mapping in `set`, checked against
/// `registry`: an unknown or retired framework id, a reference that is not one of the
/// framework's forms, a url that is not https on one of its publisher hosts, a missing title, a
/// relation outside [`FRAMEWORK_RELATIONS`], a `confirmed` that is not a real date or is after
/// `today` and the same reference twice on one rule. Each as `"<rule id>: [[frameworks]][<i>]
/// <problem>"`, sorted; every problem is reported, not only a mapping's first.
///
/// Staleness is the other gate, [`rules_with_stale_framework_refs`], so a mapping that ages out
/// of its window is reported by the freshness test with its own message.
pub fn rules_with_invalid_framework_refs(
    set: &RuleSet,
    registry: &FrameworkRegistry,
    today: (i64, u32, u32),
) -> Vec<String> {
    let mut found = Vec::new();
    for rule in set.iter() {
        let mut first_at: HashMap<(&str, &str), usize> = HashMap::new();
        for (i, m) in rule.frameworks.iter().enumerate() {
            let at = format!("{}: [[frameworks]][{i}]", rule.id.0);
            for problem in mapping_problems(m, registry, today) {
                found.push(format!("{at} {problem}"));
            }
            let key = (m.framework.as_str(), m.reference.as_str());
            if let Some(first) = first_at.get(&key) {
                found.push(format!(
                    "{at} reference {:?} of {:?} is on this rule more than once (first at \
                     [[frameworks]][{first}])",
                    m.reference, m.framework
                ));
            } else {
                first_at.insert(key, i);
            }
        }
    }
    found.sort();
    found
}

/// FRESHNESS GATE (#480). Every `[[frameworks]]` mapping whose `confirmed` date is older than the
/// corpus freshness window for the rule's top level domain (`freshness.threshold_for`, the window
/// `CORPUS_FRESHNESS.toml` sets for domain sweeps), as `"<rule id>: [[frameworks]][<i>] ..."`,
/// sorted. A date that does not parse or is in the future is left to
/// [`rules_with_invalid_framework_refs`], so one defect gets one message.
pub fn rules_with_stale_framework_refs(
    set: &RuleSet,
    freshness: &CorpusFreshness,
    today: (i64, u32, u32),
) -> Vec<String> {
    let today_days = days_from_civil(today.0, today.1, today.2);
    let mut found = Vec::new();
    for rule in set.iter() {
        let domain = rule.domain.split(':').next().unwrap_or(&rule.domain);
        let window = freshness.threshold_for(domain);
        for (i, m) in rule.frameworks.iter().enumerate() {
            let Some((y, mo, d)) = parse_ymd(&m.confirmed) else {
                continue;
            };
            let age = today_days - days_from_civil(y, mo, d);
            if age > window as i64 {
                found.push(format!(
                    "{}: [[frameworks]][{i}] {:?} of {:?} was confirmed {} ({age} days ago), past \
                     the {window} day window for domain {domain}; check it against the \
                     publisher's page again and update confirmed",
                    rule.id.0, m.reference, m.framework, m.confirmed
                ));
            }
        }
    }
    found.sort();
    found
}
