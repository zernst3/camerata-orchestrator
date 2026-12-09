//! Framework mappings on a rule (#479), epic #386.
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
//! The registry that checks every mapping (`crates/rules/FRAMEWORKS.toml`) is #480.

use serde::{Deserialize, Serialize};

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
/// strict: `rules_with_invalid_framework_refs` (#480) names a rule whose mapping leaves one out, so a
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
    /// Inside the corpus freshness window (see `rules_with_stale_framework_refs` (#480)). Left out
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
