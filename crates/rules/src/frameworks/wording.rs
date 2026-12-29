//! The framework wording contract (#487, epic #386): the client package never says a client is
//! compliant or certified with a framework.
//!
//! A package that implies it would create legal exposure for the client and for whoever prepared
//! it, and would mislead the buyer who reads it. So the words are kept out by construction, in one
//! place, and two gates hold every client-read text to them:
//!
//! - **The corpus test** (`crates/rules/tests/framework_wording.rs`, through
//!   [`rules_with_framework_claim_words`]): every text field of every `[[frameworks]]` mapping.
//!   A bad mapping title fails the build, naming the rule and the field. The same test holds the
//!   rule text a package prints ([`rule_text_with_framework_claim_words`]): title, the decision,
//!   each option's label, directive, why and remediation, and each source's title.
//! - **The release gate** (`framework_claim_words` in the server's text style family): the PDF's
//!   text, every workbook cell, every `json/` and CSV dataset and the README of a client package.
//!   A hit is a warning beside the package, naming the file, the place and the word.
//!
//! The contract has two lists:
//!
//! 1. [`FRAMEWORK_CLAIM_WORDS`] are refused everywhere: whole words, case ignored, every form of
//!    each word listed.
//! 2. [`FRAMEWORK_CLAIM_PHRASES`] are refused only in a sentence that names a framework of the
//!    registry (`FRAMEWORKS.toml`): its id, its name or a reference in one of its forms. Outside
//!    such a sentence they stay allowed, because the package says "approved" of a Fix and
//!    "passes" of a check. A sentence ends at `.`, `!` or `?` followed by white space, or at a
//!    blank line. A single line break does not end one, so a sentence the PDF wraps over two
//!    lines is still one sentence.
//!
//! A published name that holds one of the words (a framework item's own title, a standard's
//! title) goes on [`FRAMEWORK_CLAIM_ALLOWLIST`], each entry the exact text plus a one line reason.
//! Nothing goes on it to make a test pass.
//!
//! The two fixed sentences every surface uses, [`FRAMEWORK_REFERENCES_DISCLAIMER`] and
//! [`FRAMEWORK_LIMITS_NOTE`], are held to the same contract with no exemption.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::{Rule, RuleSet};

use super::{FrameworkEntry, FrameworkRegistry};

/// One word of a contract list, with every form of it that is refused. `word` is the word as the
/// contract lists it; `forms` are lower case and may be more than one word (`"aligned with"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimWord {
    /// The word as the contract names it, e.g. `"certified"`.
    pub word: &'static str,
    /// Every refused form, lower case, e.g. `"certified"`, `"uncertified"`.
    pub forms: &'static [&'static str],
}

/// List 1 of the contract: refused everywhere in client-read text, whole words with case ignored,
/// in every form. Derived negatives (`noncompliant`, `uncertified`) are forms too: a package
/// that says a client is not certified is still speaking about certification.
pub const FRAMEWORK_CLAIM_WORDS: &[ClaimWord] = &[
    ClaimWord {
        word: "compliant",
        forms: &[
            "compliant",
            "compliantly",
            "comply",
            "complies",
            "complied",
            "complying",
        ],
    },
    ClaimWord {
        word: "compliance",
        forms: &["compliance", "compliances", "compliancy"],
    },
    ClaimWord {
        word: "noncompliant",
        forms: &[
            "noncompliant",
            "noncompliance",
            "noncompliances",
            "noncomplying",
        ],
    },
    ClaimWord {
        word: "certified",
        forms: &["certified", "uncertified"],
    },
    ClaimWord {
        word: "certification",
        forms: &["certification", "certifications"],
    },
    ClaimWord {
        word: "certify",
        forms: &["certify", "certifies", "certifying"],
    },
    ClaimWord {
        word: "conformity",
        forms: &[
            "conformity",
            "conformities",
            "nonconformity",
            "nonconformities",
        ],
    },
    ClaimWord {
        word: "conforms",
        forms: &[
            "conforms",
            "conform",
            "conformed",
            "conforming",
            "nonconforming",
        ],
    },
    ClaimWord {
        word: "conformant",
        forms: &["conformant", "nonconformant", "conformance", "conformances"],
    },
    ClaimWord {
        word: "accredited",
        forms: &[
            "accredited",
            "unaccredited",
            "accredit",
            "accredits",
            "accrediting",
            "accreditation",
            "accreditations",
        ],
    },
];

/// List 2 of the contract: refused only in a sentence that names a framework from the registry,
/// in every form. A form of more than one word matches words separated by white space alone.
/// "fulfil" and "fulfilment" are the British spellings; they are refused too, since a quoted
/// text may carry them.
pub const FRAMEWORK_CLAIM_PHRASES: &[ClaimWord] = &[
    ClaimWord {
        word: "meets",
        forms: &["meets", "meet", "met", "meeting"],
    },
    ClaimWord {
        word: "satisfies",
        forms: &["satisfies", "satisfy", "satisfied", "satisfying"],
    },
    ClaimWord {
        word: "fulfills",
        forms: &[
            "fulfills",
            "fulfill",
            "fulfilled",
            "fulfilling",
            "fulfillment",
            "fulfil",
            "fulfils",
            "fulfilment",
        ],
    },
    ClaimWord {
        word: "passes",
        forms: &["passes", "pass", "passed", "passing"],
    },
    ClaimWord {
        word: "approved",
        forms: &[
            "approved",
            "approve",
            "approves",
            "approving",
            "approval",
            "approvals",
        ],
    },
    ClaimWord {
        word: "audited",
        forms: &["audited", "audit", "audits", "auditing"],
    },
    ClaimWord {
        word: "adheres",
        forms: &[
            "adheres",
            "adhere",
            "adhered",
            "adhering",
            "adherence",
            "adherent",
        ],
    },
    ClaimWord {
        word: "aligned with",
        forms: &[
            "aligned with",
            "align with",
            "aligns with",
            "aligning with",
            "alignment with",
        ],
    },
];

/// A published name that holds a contract word, allowed as exactly this text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowedName {
    /// The exact text, as the publisher writes it. Matched case sensitive.
    pub text: &'static str,
    /// Why it is allowed: whose published name it is.
    pub reason: &'static str,
}

/// The published names allowed to hold a contract word. A hit inside an occurrence of one of
/// these exact texts is not a hit. Short on purpose: an entry is a publisher's own name, never a
/// sentence of ours.
pub const FRAMEWORK_CLAIM_ALLOWLIST: &[AllowedName] = &[
    AllowedName {
        text: "Casing conforms to RFC 430",
        reason: "the published title of the Rust API Guidelines item C-CASE, cited as a source of \
                 RUST-TESTING-3",
    },
    AllowedName {
        text: "DORA: Capabilities: Streamlining change approval",
        reason: "the published title of a DORA capability, cited as a source of ORCH-PREREVIEW-1 \
                 beside an OWASP item",
    },
];

/// The disclaimer used wherever framework references appear (#487, PO ruling 2026-12-11). Held in
/// this one place; every surface that shows references prints it as it is.
pub const FRAMEWORK_REFERENCES_DISCLAIMER: &str =
    "These references name the published framework items each finding relates to. They are \
     material for your own review and say nothing about whether your product or organization \
     follows any framework.";

/// The limits note for any view organized by framework (#487, #490, PO ruling 2026-12-11). Held
/// in this one place.
pub const FRAMEWORK_LIMITS_NOTE: &str =
    "An inspection of code shows part of the picture. Many framework items depend on documents, \
     processes and decisions that a code inspection does not see.";

/// What kind of contract hit a [`ClaimHit`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimKind {
    /// A word of [`FRAMEWORK_CLAIM_WORDS`].
    Word,
    /// A word of [`FRAMEWORK_CLAIM_PHRASES`] in a sentence that names `framework` (its display
    /// name from the registry).
    NearFramework {
        /// The display name of the framework the sentence names.
        framework: String,
    },
}

/// One place a text breaks the contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimHit {
    /// Byte offset of the hit in the text.
    pub start: usize,
    /// Byte offset just past the hit.
    pub end: usize,
    /// The hit as the text writes it, e.g. `"Certified"`.
    pub found: String,
    /// The contract word it is a form of, e.g. `"certified"`.
    pub listed: &'static str,
    /// Which list it is on.
    pub kind: ClaimKind,
}

impl ClaimHit {
    /// The hit in a sentence for a refusal: `the word "Certified" (a form of "certified")`, or
    /// `"fulfills" (a form of "fulfills") in a sentence that names EU AI Act`.
    pub fn describe(&self) -> String {
        match &self.kind {
            ClaimKind::Word => format!("the word {:?} (a form of {:?})", self.found, self.listed),
            ClaimKind::NearFramework { framework } => format!(
                "{:?} (a form of {:?}) in a sentence that names {framework}",
                self.found, self.listed
            ),
        }
    }
}

/// One word of a text: a run of letters, digits and `_` (so an identifier is one word).
struct Word {
    start: usize,
    end: usize,
    lower: String,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn words_of(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (at, c) in text.char_indices() {
        match (is_word_char(c), start) {
            (true, None) => start = Some(at),
            (false, Some(s)) => {
                out.push(Word {
                    start: s,
                    end: at,
                    lower: text[s..at].to_lowercase(),
                });
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(Word {
            start: s,
            end: text.len(),
            lower: text[s..].to_lowercase(),
        });
    }
    out
}

/// One form of a contract word: its words, and the contract word it is a form of.
struct Form {
    parts: Vec<&'static str>,
    listed: &'static str,
}

/// A contract list by the first word of each form. A package is millions of words and almost none
/// of them starts a form, so a word is looked up and not held to every form in turn (#1715).
struct FormsByFirstWord(HashMap<&'static str, Vec<Form>>);

impl FormsByFirstWord {
    /// The forms that start with one word stay in the list's order: the first that matches wins.
    fn of(list: &'static [ClaimWord]) -> Self {
        let mut by_first: HashMap<&'static str, Vec<Form>> = HashMap::new();
        for claim in list {
            for form in claim.forms {
                let parts: Vec<&'static str> = form.split(' ').collect();
                by_first.entry(parts[0]).or_default().push(Form {
                    parts,
                    listed: claim.word,
                });
            }
        }
        Self(by_first)
    }
}

static WORD_FORMS: LazyLock<FormsByFirstWord> =
    LazyLock::new(|| FormsByFirstWord::of(FRAMEWORK_CLAIM_WORDS));
static PHRASE_FORMS: LazyLock<FormsByFirstWord> =
    LazyLock::new(|| FormsByFirstWord::of(FRAMEWORK_CLAIM_PHRASES));

/// The `(start, end)` of every form of `list` in `text`, with the contract word it is a form of.
/// A form of several words matches words that only white space separates.
fn list_hits(
    text: &str,
    words: &[Word],
    list: &FormsByFirstWord,
) -> Vec<(usize, usize, &'static str)> {
    let mut out = Vec::new();
    for (i, word) in words.iter().enumerate() {
        for form in list.0.get(word.lower.as_str()).into_iter().flatten() {
            #[cfg(test)]
            tests::FORMS_TRIED.set(tests::FORMS_TRIED.get() + 1);
            let Some(run) = words.get(i..i + form.parts.len()) else {
                continue;
            };
            let same = run.iter().zip(&form.parts).all(|(w, p)| w.lower == *p);
            let joined_by_space = run.windows(2).all(|pair| {
                text[pair[0].end..pair[1].start]
                    .chars()
                    .all(char::is_whitespace)
            });
            if same && joined_by_space {
                out.push((run[0].start, run[run.len() - 1].end, form.listed));
                break;
            }
        }
    }
    out
}

/// The `(start, end)` of every sentence of `text`. A sentence ends after `.`, `!` or `?` followed
/// by white space (or the end), or at a blank line. A single line break does not end one.
fn sentences_of(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (k, &(at, c)) in chars.iter().enumerate() {
        let next = chars.get(k + 1).map(|&(_, n)| n);
        let after = at + c.len_utf8();
        let ends_sentence = matches!(c, '.' | '!' | '?') && next.is_none_or(char::is_whitespace);
        let blank_line = c == '\n'
            && chars[k + 1..]
                .iter()
                .map(|&(_, n)| n)
                .find(|&n| n == '\n' || !n.is_whitespace())
                == Some('\n');
        if ends_sentence || blank_line {
            out.push((start, after));
            start = after;
        }
    }
    if start < text.len() {
        out.push((start, text.len()));
    }
    out
}

/// Whether `text` holds `phrase` as whole words, ASCII case blind.
fn holds_phrase(text: &str, phrase: &str) -> bool {
    if phrase.is_empty() {
        return false;
    }
    let lower_text = text.to_ascii_lowercase();
    let lower_phrase = phrase.to_ascii_lowercase();
    lower_text.match_indices(&lower_phrase).any(|(at, m)| {
        let clean_before = !lower_text[..at]
            .chars()
            .next_back()
            .is_some_and(is_word_char);
        let clean_after = !lower_text[at + m.len()..]
            .chars()
            .next()
            .is_some_and(is_word_char);
        clean_before && clean_after
    })
}

/// The first framework of `registry` that `sentence` names: by its id, its name or a reference in
/// one of its forms.
fn framework_named_in<'r>(
    sentence: &str,
    registry: &'r FrameworkRegistry,
) -> Option<&'r FrameworkEntry> {
    registry
        .ids()
        .filter_map(|id| registry.get(id))
        .find(|entry| {
            holds_phrase(sentence, &entry.id)
                || holds_phrase(sentence, &entry.name)
                || entry.forms.iter().any(|form| form.occurs_in(sentence))
        })
}

/// The byte ranges of every occurrence of an allowlisted name in `text`.
fn allowed_ranges(text: &str) -> Vec<(usize, usize)> {
    FRAMEWORK_CLAIM_ALLOWLIST
        .iter()
        .filter(|name| !name.text.is_empty())
        .flat_map(|name| {
            text.match_indices(name.text)
                .map(|(at, m)| (at, at + m.len()))
        })
        .collect()
}

fn claim_hits(text: &str, registry: &FrameworkRegistry, about: Option<&str>) -> Vec<ClaimHit> {
    let words = words_of(text);
    let mut hits: Vec<ClaimHit> = list_hits(text, &words, &WORD_FORMS)
        .into_iter()
        .map(|(start, end, listed)| ClaimHit {
            start,
            end,
            found: text[start..end].to_string(),
            listed,
            kind: ClaimKind::Word,
        })
        .collect();
    let phrase_hits = list_hits(text, &words, &PHRASE_FORMS);
    if !phrase_hits.is_empty() {
        for (s_start, s_end) in sentences_of(text) {
            let in_sentence: Vec<_> = phrase_hits
                .iter()
                .filter(|(start, _, _)| (s_start..s_end).contains(start))
                .collect();
            if in_sentence.is_empty() {
                continue;
            }
            let framework = match about {
                Some(name) => Some(name.to_string()),
                None => framework_named_in(&text[s_start..s_end], registry)
                    .map(|entry| entry.name.clone()),
            };
            let Some(framework) = framework else {
                continue;
            };
            hits.extend(
                in_sentence
                    .into_iter()
                    .map(|&(start, end, listed)| ClaimHit {
                        start,
                        end,
                        found: text[start..end].to_string(),
                        listed,
                        kind: ClaimKind::NearFramework {
                            framework: framework.clone(),
                        },
                    }),
            );
        }
    }
    let allowed = allowed_ranges(text);
    hits.retain(|h| !allowed.iter().any(|&(a, b)| a <= h.start && h.end <= b));
    hits.sort_by_key(|h| (h.start, h.end));
    hits
}

/// Every place `text` breaks the contract, in order: a word of [`FRAMEWORK_CLAIM_WORDS`]
/// anywhere, and a word of [`FRAMEWORK_CLAIM_PHRASES`] in a sentence that names a framework of
/// `registry`. A hit inside an occurrence of an [`FRAMEWORK_CLAIM_ALLOWLIST`] name is left out.
pub fn framework_claim_hits(text: &str, registry: &FrameworkRegistry) -> Vec<ClaimHit> {
    claim_hits(text, registry, None)
}

/// [`framework_claim_hits`] over text that speaks of a framework as a whole (a mapping's own
/// fields, the disclaimer, the limits note): every sentence of it is read as naming `framework`,
/// so a word of [`FRAMEWORK_CLAIM_PHRASES`] is refused anywhere in it.
pub fn framework_claim_hits_about(
    text: &str,
    registry: &FrameworkRegistry,
    framework: &str,
) -> Vec<ClaimHit> {
    claim_hits(text, registry, Some(framework))
}

/// CORPUS GATE (#487). Every contract hit in every text field of every `[[frameworks]]` mapping
/// in `set`, as `"<rule id>: [[frameworks]][<i>].<field> holds <hit>"`, sorted. A mapping speaks
/// of its own framework item, so each of its fields is read as a sentence that names its
/// framework (its registry name, or its id when the registry does not list it).
pub fn rules_with_framework_claim_words(
    set: &RuleSet,
    registry: &FrameworkRegistry,
) -> Vec<String> {
    let mut found = Vec::new();
    for rule in set.iter() {
        for (i, m) in rule.frameworks.iter().enumerate() {
            let about = registry
                .get(&m.framework)
                .map_or(m.framework.as_str(), |entry| entry.name.as_str());
            for (field, text) in [
                ("framework", &m.framework),
                ("reference", &m.reference),
                ("title", &m.title),
                ("url", &m.url),
                ("relation", &m.relation),
                ("confirmed", &m.confirmed),
            ] {
                for hit in framework_claim_hits_about(text, registry, about) {
                    found.push(format!(
                        "{}: [[frameworks]][{i}].{field} holds {}",
                        rule.id.0,
                        hit.describe()
                    ));
                }
            }
        }
    }
    found.sort();
    found
}

/// The byte ranges of `text` that are whole occurrences of one of `rule_ids`: matched exactly,
/// and neither preceded nor followed by a letter, a digit, `-` or `_`. A rule id is an
/// identifier, not wording, so a contract word inside one (`ORCH-CONFORMANCE-1`) is not a claim;
/// a longer token that only contains an id (`ORCH-CONFORMANCE-12`) is not that id (PO ruling on
/// #487: whole occurrences on word boundaries, nothing looser).
pub fn rule_id_ranges(text: &str, rule_ids: &[&str]) -> Vec<(usize, usize)> {
    let id_char = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let mut ranges = Vec::new();
    for id in rule_ids.iter().filter(|id| !id.is_empty()) {
        for (at, found) in text.match_indices(id) {
            let end = at + found.len();
            let open = text[..at].chars().next_back().is_none_or(|c| !id_char(c));
            let close = text[end..].chars().next().is_none_or(|c| !id_char(c));
            if open && close {
                ranges.push((at, end));
            }
        }
    }
    ranges
}

/// The byte ranges of `text` written in code form: the text between a pair of backticks on one
/// line (`` `compliance` ``), backticks excluded. Backticks pair up in order along each line; an
/// empty pair and an unpaired backtick give no range. The release gate excuses the client's own
/// name written this way (PO ruling on #487); the parse-time check of model prose (#1111) reuses it
/// for inline code.
pub fn inline_code_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut line_start = 0;
    for line in text.split('\n') {
        let ticks: Vec<usize> = line.match_indices('`').map(|(at, _)| at).collect();
        for pair in ticks.chunks_exact(2) {
            let (open, close) = (pair[0] + 1, pair[1]);
            if open < close {
                ranges.push((line_start + open, line_start + close));
            }
        }
        line_start += line.len() + 1;
    }
    ranges
}

/// [`framework_claim_hits`] less the hits that sit inside a whole occurrence of one of
/// `rule_ids` ([`rule_id_ranges`]).
pub fn framework_claim_hits_outside_rule_ids(
    text: &str,
    registry: &FrameworkRegistry,
    rule_ids: &[&str],
) -> Vec<ClaimHit> {
    let hits = framework_claim_hits(text, registry);
    if hits.is_empty() {
        return hits;
    }
    let ids = rule_id_ranges(text, rule_ids);
    hits.into_iter()
        .filter(|h| !ids.iter().any(|&(a, b)| a <= h.start && h.end <= b))
        .collect()
}

/// The rule text a client package can print, as `(field, text)`: the fields of the rule record a
/// report carries (the server's `ProposedRule`), which are the title, the decision's question and
/// why, each option's label, directive, why and remediation, and each source's title. Ids, URLs,
/// the summary (and the `qualifies` it comes from) and comments are not in that record, so they
/// are not printed and not listed.
pub fn printed_rule_text(rule: &Rule) -> Vec<(String, &str)> {
    let mut fields: Vec<(String, &str)> = vec![("title".to_string(), rule.title.as_str())];
    if let Some(question) = &rule.decision_question {
        fields.push(("decision.question".to_string(), question.as_str()));
    }
    if let Some(why) = &rule.decision_why {
        fields.push(("decision.why".to_string(), why.as_str()));
    }
    for (i, option) in rule.options.iter().enumerate() {
        fields.push((format!("options[{i}].label"), option.label.as_str()));
        fields.push((format!("options[{i}].directive"), option.directive.as_str()));
        fields.push((format!("options[{i}].why"), option.why.as_str()));
        if let Some(remediation) = &option.remediation {
            fields.push((format!("options[{i}].remediation"), remediation.as_str()));
        }
    }
    for (i, source) in rule.sources.iter().enumerate() {
        fields.push((format!("sources[{i}].title"), source.title.as_str()));
    }
    fields
}

/// CORPUS GATE (#487 round 1). Every contract hit in the rule text of `set` a client package can
/// print ([`printed_rule_text`]), as `"<rule id>: <field> holds <hit>"`, sorted. A hit inside a
/// whole occurrence of a rule id of `set` is not a claim ([`rule_id_ranges`]). A bad rule
/// sentence fails the build here, not a client export at the release gate.
///
/// The titles of a rule's sources are read together too, joined with `"; "` as the package prints
/// them in one citation: a word that is harmless in one title is refused when the title beside it
/// names a framework.
pub fn rule_text_with_framework_claim_words(
    set: &RuleSet,
    registry: &FrameworkRegistry,
) -> Vec<String> {
    let ids: Vec<&str> = set.iter().map(|rule| rule.id.0.as_str()).collect();
    let mut found = Vec::new();
    for rule in set.iter() {
        for (field, text) in printed_rule_text(rule) {
            for hit in framework_claim_hits_outside_rule_ids(text, registry, &ids) {
                found.push(format!("{}: {field} holds {}", rule.id.0, hit.describe()));
            }
        }
        let titles: Vec<&str> = rule.sources.iter().map(|s| s.title.as_str()).collect();
        if titles.len() > 1 {
            let citation = titles.join("; ");
            for hit in framework_claim_hits_outside_rule_ids(&citation, registry, &ids) {
                let what = format!("{}: the citation holds {}", rule.id.0, hit.describe());
                found.push(what);
            }
        }
    }
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// How many forms this thread has held a word to.
        pub(super) static FORMS_TRIED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    /// The judge: the lists as they were read before #1715, every word held to every form.
    fn list_hits_trying_every_form(
        text: &str,
        words: &[Word],
        list: &'static [ClaimWord],
    ) -> Vec<(usize, usize, &'static str)> {
        let mut out = Vec::new();
        for (i, _) in words.iter().enumerate() {
            'word: for claim in list {
                for form in claim.forms {
                    let parts: Vec<&str> = form.split(' ').collect();
                    let Some(run) = words.get(i..i + parts.len()) else {
                        continue;
                    };
                    let same = run.iter().zip(&parts).all(|(w, p)| w.lower == *p);
                    let joined_by_space = run.windows(2).all(|pair| {
                        text[pair[0].end..pair[1].start]
                            .chars()
                            .all(char::is_whitespace)
                    });
                    if same && joined_by_space {
                        out.push((run[0].start, run[run.len() - 1].end, claim.word));
                        break 'word;
                    }
                }
            }
        }
        out
    }

    #[tokio::test]
    async fn a_word_looked_up_finds_what_trying_every_form_found() {
        let mut texts: Vec<String> = vec![
            String::new(),
            "aligned".to_string(),
            "It is aligned\n with Article 50, and aligned, with care.".to_string(),
            "Aligned with aligned with align with".to_string(),
        ];
        for claim in FRAMEWORK_CLAIM_WORDS.iter().chain(FRAMEWORK_CLAIM_PHRASES) {
            for form in claim.forms {
                texts.push(form.to_string());
                texts.push(format!(
                    "So {}, {form}; {form}s x{form}",
                    form.to_uppercase()
                ));
                texts.push(format!("{form} {form}"));
                texts.push(form.replace(' ', "\n"));
                texts.push(form.replace(' ', " - "));
            }
        }
        let corpus = crate::load_corpus(std::path::Path::new(crate::DEFAULT_CORPUS_PATH))
            .await
            .expect("the corpus loads");
        for rule in corpus.iter() {
            texts.extend(
                printed_rule_text(rule)
                    .into_iter()
                    .map(|(_, t)| t.to_string()),
            );
        }
        let mut hits = 0;
        for text in &texts {
            let words = words_of(text);
            for (list, by_first) in [
                (FRAMEWORK_CLAIM_WORDS, &*WORD_FORMS),
                (FRAMEWORK_CLAIM_PHRASES, &*PHRASE_FORMS),
            ] {
                let found = list_hits(text, &words, by_first);
                hits += found.len();
                assert_eq!(
                    found,
                    list_hits_trying_every_form(text, &words, list),
                    "{text:?}"
                );
            }
        }
        assert!(
            hits > 300,
            "the texts hold every form several times: {hits}"
        );
    }

    /// The screens check a text while it is typed against their own copy of list 1.
    #[test]
    fn the_words_the_screens_check_are_the_words_of_the_contract() {
        let contract: Vec<&str> = FRAMEWORK_CLAIM_WORDS
            .iter()
            .flat_map(|w| w.forms.iter().copied())
            .collect();
        assert_eq!(
            contract,
            camerata_api_types::certificate_words::CERTIFICATE_WORDS
        );
    }

    /// The bound of the work: a word that starts no form is held to none.
    #[test]
    fn a_word_that_starts_no_form_is_held_to_no_form() {
        let text =
            "The service reads the key from its settings and writes it to the log. ".repeat(50);
        let tried = || {
            let before = FORMS_TRIED.get();
            let registry = FrameworkRegistry::bundled().expect("registry");
            let hits = framework_claim_hits(&text, &registry).len();
            (hits, FORMS_TRIED.get() - before)
        };
        assert_eq!(tried(), (0, 0));
        let before = FORMS_TRIED.get();
        let words = words_of("certified");
        assert_eq!(list_hits("certified", &words, &WORD_FORMS).len(), 1);
        assert_eq!(FORMS_TRIED.get() - before, 1);
    }

    #[test]
    fn the_last_sentence_is_not_followed_by_an_empty_one() {
        assert_eq!(sentences_of("It is. Done."), vec![(0, 6), (6, 12)]);
        assert_eq!(sentences_of("It is. Done"), vec![(0, 6), (6, 11)]);
        assert_eq!(sentences_of(""), Vec::<(usize, usize)>::new());
    }
}
