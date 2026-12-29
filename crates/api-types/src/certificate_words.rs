//! The words that would make a client's file read like a certificate, for a form that should say so
//! while the reviewer still types.
//!
//! The contract and its full check live in the rules crate (`FRAMEWORK_CLAIM_WORDS`), which the
//! screens do not link. This is the same list of forms, and a test there holds the two together.
//! The export's own question about these words stays the last word on a text.

/// Every form of a word the package never says of a client's code, in lower case.
pub const CERTIFICATE_WORDS: [&str; 40] = [
    "compliant",
    "compliantly",
    "comply",
    "complies",
    "complied",
    "complying",
    "compliance",
    "compliances",
    "compliancy",
    "noncompliant",
    "noncompliance",
    "noncompliances",
    "noncomplying",
    "certified",
    "uncertified",
    "certification",
    "certifications",
    "certify",
    "certifies",
    "certifying",
    "conformity",
    "conformities",
    "nonconformity",
    "nonconformities",
    "conforms",
    "conform",
    "conformed",
    "conforming",
    "nonconforming",
    "conformant",
    "nonconformant",
    "conformance",
    "conformances",
    "accredited",
    "unaccredited",
    "accredit",
    "accredits",
    "accrediting",
    "accreditation",
    "accreditations",
];

/// The first such word in `text`, as it is written there. A word inside a path or a name of code
/// (`src/compliance/run.ts`, `compliance_flag`) names something of the client's and is no claim.
pub fn first_certificate_word(text: &str) -> Option<&str> {
    let in_code = |c: Option<char>| c.is_some_and(|c| matches!(c, '/' | '\\' | '_' | '`' | '@'));
    let is_letter = |c: char| c.is_alphanumeric();
    let mut from = 0;
    while let Some(start) = text[from..].find(is_letter).map(|i| from + i) {
        let end = text[start..]
            .find(|c| !is_letter(c))
            .map_or(text.len(), |i| start + i);
        from = end;
        let word = &text[start..end];
        if !CERTIFICATE_WORDS.contains(&word.to_ascii_lowercase().as_str()) {
            continue;
        }
        let before = text[..start].chars().next_back();
        let mut after = text[end..].chars();
        let next = after.next();
        // A full stop is part of a file's name only when a letter follows it.
        let file_end = next == Some('.') && after.next().is_some_and(char::is_alphanumeric);
        if !in_code(before) && !in_code(next) && !file_end {
            return Some(word);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_found_whole_and_in_any_case() {
        assert_eq!(
            first_certificate_word("Is this Certified?"),
            Some("Certified")
        );
        assert_eq!(
            first_certificate_word("It must comply."),
            Some("comply"),
            "a full stop after the word is no file's end"
        );
        assert_eq!(
            first_certificate_word("a non-compliant key"),
            Some("compliant")
        );
        assert_eq!(first_certificate_word("the certificate has expired"), None);
        assert_eq!(first_certificate_word(""), None);
    }

    #[test]
    fn a_word_in_a_path_or_a_name_of_code_is_the_clients() {
        for text in [
            "Look at src/compliance/run.ts first.",
            "Look at compliance.ts first.",
            "What sets `compliance` here?",
            "Is compliance_flag ever false?",
        ] {
            assert_eq!(first_certificate_word(text), None, "{text}");
        }
        assert_eq!(
            first_certificate_word("compliance.ts shows compliance"),
            Some("compliance"),
            "a later word outside code is still found"
        );
    }
}
