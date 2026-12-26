//! A sentence about one of OUR rules, said without a word of the framework wording contract
//! ([`super::wording`]).
//!
//! A model that finds code doing what a rule asks likes to call it a "conformance note" or says
//! that it "conforms to the accepted way". That is a statement about code and a rule of the
//! library, not about a framework, but the contract refuses the words wherever they stand, and a
//! reviewer cannot reach every text they stand in. [`rule_talk_in_plain_words`] says the same thing
//! in plain words.
//!
//! It never turns a claim into something the check lets through:
//! - a text that names a framework of the registry, a law, a regulation, a standard or an audit
//!   ([`AUTHORITY_WORDS`]) is left exactly as it is, all of it;
//! - "compliance" is rewritten only in front of a word such as "note" ([`NOTE_WORDS`]);
//! - "conform" and its forms are rewritten only where the next word settles what is meant: "conforms
//!   to the pattern", "conformance note", "a conforming call". Alone or in front of any other word
//!   ("conformance test", "a conformant server") they stay, since a wrong guess would change what a
//!   finding says;
//! - "compliant" is rewritten only in a sentence that says there is no fault ("compliant rather
//!   than a fault") or as the label that opens a text ("Compliant: tests check ...");
//! - "certified", "accredited" and every negative ("noncompliant") are never rewritten.
//!
//! What is left is listed for the reviewer before an export.

use std::borrow::Cow;

use super::wording::{inline_code_ranges, sentences_of, words_of, Word};
use super::{framework_claim_hits, FrameworkRegistry};

/// Words that name an authority outside the library. A text with one of them may be speaking of
/// that authority, so none of its words is changed. Lower case, whole words.
const AUTHORITY_WORDS: &[&str] = &[
    "accreditation",
    "ada",
    "audit",
    "auditor",
    "auditors",
    "audits",
    "ccpa",
    "certificate",
    "certificates",
    "certification",
    "certified",
    "cis",
    "coppa",
    "fedramp",
    "ferpa",
    "framework",
    "frameworks",
    "gdpr",
    "glba",
    "hipaa",
    "iec",
    "iso",
    "law",
    "lawful",
    "laws",
    "legal",
    "legally",
    "legislation",
    "nist",
    "owasp",
    "pci",
    "policies",
    "policy",
    "privacy",
    "regulated",
    "regulation",
    "regulations",
    "regulator",
    "regulators",
    "regulatory",
    "soc",
    "soc2",
    "sox",
    "standard",
    "standards",
    "statute",
    "statutory",
    "wcag",
];

/// What follows "conformance" or "compliance" when it names a kind of note.
const NOTE_WORDS: &[&str] = &[
    "entry",
    "evidence",
    "note",
    "notes",
    "observation",
    "observations",
    "record",
    "records",
    "statement",
];

/// What follows "compliant" when it describes a piece of code.
const CODE_NOUNS: &[&str] = &[
    "call", "code", "example", "file", "handling", "pattern", "place", "practice", "site", "style",
    "test", "tests", "usage", "use",
];

const FAULT_WORDS: &[&str] = &["defect", "fault", "flaw", "problem", "violation"];

/// Whether `words` say that there is no fault: "no fault", "not a violation", "rather than a
/// defect".
fn says_there_is_no_fault(words: &[Word]) -> bool {
    let at = |i: usize| words.get(i).map_or("", |w| w.lower.as_str());
    (0..words.len()).any(|i| {
        let mut next = match (at(i), at(i + 1)) {
            ("no" | "not", _) => i + 1,
            ("rather", "than") => i + 2,
            _ => return false,
        };
        if matches!(at(next), "a" | "an") {
            next += 1;
        }
        FAULT_WORDS.contains(&at(next))
    })
}

/// What stands in the place of one hit: the plain words, and the byte the text goes on from.
struct Plain {
    words: &'static str,
    resume: usize,
}

/// The plain words for word `i` of `text`, or `None` when the word stays.
fn plain_for(text: &str, words: &[Word], i: usize, sentence: &[Word]) -> Option<Plain> {
    let word = &words[i];
    // The next word, only when white space alone stands between.
    let next = words
        .get(i + 1)
        .filter(|n| text[word.end..n.start].chars().all(char::is_whitespace));
    let next_is = |list: &[&str]| next.is_some_and(|n| list.contains(&n.lower.as_str()));
    let stay = |words| {
        Some(Plain {
            words,
            resume: word.end,
        })
    };
    // The words swallow a "to" or "with" that follows: "conforms to the rule" is "matches the rule".
    let link = next.filter(|n| matches!(n.lower.as_str(), "to" | "with"));
    let linked = |words| {
        link.map(|link| Plain {
            words,
            resume: link.end,
        })
    };
    match word.lower.as_str() {
        "conforms" => linked("matches"),
        "conform" => linked("match"),
        "conformed" => linked("matched"),
        "conforming" | "conformant" if next_is(CODE_NOUNS) || next_is(NOTE_WORDS) => {
            stay("matching")
        }
        "conforming" => linked("matching"),
        "conformance" | "conformances" | "conformity" if next_is(NOTE_WORDS) => stay("agreement"),
        "conformance" | "conformances" | "conformity" if next_is(&["rather"]) => {
            stay("agreement with the rule")
        }
        "conformance" | "conformances" | "conformity" => linked("agreement with"),
        "compliance" if next_is(NOTE_WORDS) => stay("agreement"),
        "compliant" => {
            let opens = text[..word.start].trim().is_empty() && text[word.end..].starts_with(':');
            if !opens && !says_there_is_no_fault(sentence) {
                None
            } else if next_is(CODE_NOUNS) {
                stay("accepted")
            } else if next_is(&["with"]) {
                stay("in line")
            } else {
                stay("in line with the rule")
            }
        }
        _ => None,
    }
}

/// `text` with every contract word that speaks of code and a rule of ours in plain words. Borrows
/// `text` unchanged when there is none, the common case. See the module text for what it leaves.
pub fn rule_talk_in_plain_words<'t>(text: &'t str, registry: &FrameworkRegistry) -> Cow<'t, str> {
    let lower = text.to_lowercase();
    if !(lower.contains("conform") || lower.contains("complian")) {
        return Cow::Borrowed(text);
    }
    let words = words_of(text);
    let names_an_authority = words
        .iter()
        .any(|w| AUTHORITY_WORDS.contains(&w.lower.as_str()))
        || super::wording::framework_named_in(text, registry).is_some();
    if names_an_authority {
        return Cow::Borrowed(text);
    }
    let hits = framework_claim_hits(text, registry);
    let code = inline_code_ranges(text);
    let sentences = sentences_of(text);
    // A word that is a piece of a longer token (`arch-conformance`, `src/conformance/x.ts`) is a
    // name, not wording.
    let glued = |c: char| matches!(c, '-' | '_' | '/' | '\\' | '`' | '@');
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (i, word) in words.iter().enumerate() {
        if word.start < from
            || !hits.iter().any(|h| h.start == word.start)
            || code.iter().any(|&(a, b)| a <= word.start && word.end <= b)
            || text[..word.start].chars().next_back().is_some_and(glued)
            || text[word.end..].chars().next().is_some_and(glued)
            || text[word.start..word.end].chars().all(char::is_uppercase)
        {
            continue;
        }
        let sentence = sentences
            .iter()
            .find(|&&(a, b)| (a..b).contains(&word.start))
            .map_or_else(Vec::new, |&(a, b)| words_of(&text[a..b]));
        let Some(plain) = plain_for(text, &words, i, &sentence) else {
            continue;
        };
        out.push_str(&text[from..word.start]);
        if text[word.start..].starts_with(char::is_uppercase) {
            let mut letters = plain.words.chars();
            out.extend(letters.next().into_iter().flat_map(char::to_uppercase));
            out.push_str(letters.as_str());
        } else {
            // "a conformance note" is "an agreement note".
            if out.ends_with(" a ") || out == "a " || out == "A " || out.ends_with(" A ") {
                if plain.words.starts_with(['a', 'i']) {
                    out.insert(out.len() - 1, 'n');
                }
            }
            out.push_str(plain.words);
        }
        from = plain.resume;
    }
    if from == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[from..]);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> String {
        let registry = FrameworkRegistry::bundled().expect("the registry parses");
        rule_talk_in_plain_words(text, &registry).into_owned()
    }

    #[test]
    fn a_sentence_about_a_rule_of_ours_is_said_in_plain_words() {
        let registry = FrameworkRegistry::bundled().expect("the registry parses");
        for (said, plain_words) in [
            (
                "Conformance note, no violation",
                "Agreement note, no violation",
            ),
            (
                "Conformance note: shared module",
                "Agreement note: shared module",
            ),
            ("Positive conformance note", "Positive agreement note"),
            ("Conforming observation", "Matching observation"),
            (
                "It leaves exact version tags immutable, which conforms to an accepted way.",
                "It leaves exact version tags immutable, which matches an accepted way.",
            ),
            (
                "This entry records conformance rather than a violation.",
                "This entry records agreement with the rule rather than a violation.",
            ),
            (
                "This is a conformance note, not a defect.",
                "This is an agreement note, not a defect.",
            ),
            (
                "It is likely compliant rather than a fault.",
                "It is likely in line with the rule rather than a fault.",
            ),
            ("Compliant pattern, no fault", "Accepted pattern, no fault"),
            (
                "Compliant: tests check visible behavior",
                "In line with the rule: tests check visible behavior",
            ),
            (
                "Compliance note, no violation",
                "Agreement note, no violation",
            ),
            (
                "Every call conforms to it. Conformance to the pattern is complete.",
                "Every call matches it. Agreement with the pattern is complete.",
            ),
            (
                "The reply does not conform with the documented shape.",
                "The reply does not match the documented shape.",
            ),
            ("A conformant call", "A matching call"),
        ] {
            assert_eq!(plain(said), plain_words);
            assert_eq!(
                framework_claim_hits(&plain(said), &registry),
                vec![],
                "{said}"
            );
        }
    }

    /// The check at the export has to go on seeing every one of these.
    #[test]
    fn a_text_that_may_claim_something_is_left_word_for_word() {
        let registry = FrameworkRegistry::bundled().expect("the registry parses");
        for claim in [
            "The app is fully compliant.",
            "The product is compliant and ready to sell.",
            "The app conforms to GDPR.",
            "The login conforms to WCAG 2.2.",
            "The service conforms to the security standard.",
            "The data is kept under HIPAA. Every table conforms to the rule.",
            "That is conformance with ISO 27001, not a fault.",
            "The API conforms to SOC 2.",
            "Details can end up in log tooling, which complicates privacy compliance.",
            "It makes any compliance review much harder.",
            "The product is certified, not a fault.",
            "A noncompliant pattern, no fault.",
            "There is no conformance test for the adapter.",
            "The conformance suite is never run, which is a fault.",
            "Tests for conformance, load and security are missing.",
            "A conformant server would reject it.",
            "The reply does not conform.",
        ] {
            assert_eq!(plain(claim), claim);
            assert!(
                !framework_claim_hits(claim, &registry).is_empty(),
                "{claim}"
            );
        }
    }

    #[test]
    fn every_registered_framework_keeps_its_sentence() {
        let registry = FrameworkRegistry::bundled().expect("the registry parses");
        let mut seen = 0;
        for id in registry.ids() {
            let name = &registry.get(id).expect("a listed id").name;
            let claim = format!("The code conforms to {name}, not a fault.");
            assert_eq!(plain(&claim), claim);
            seen += 1;
        }
        assert!(seen > 3, "the registry lists frameworks: {seen}");
    }

    #[test]
    fn a_name_and_quoted_code_are_not_wording() {
        for text in [
            "The group arch-conformance holds two places.",
            "See ORCH-CONFORMANCE-1.",
            "The folder src/conformance/check.ts is read first.",
            "The field `conforms` is set to true.",
            "Nothing here speaks of it.",
        ] {
            assert_eq!(plain(text), text);
        }
    }
}
