//! The review flags in words a person reads.
//!
//! A flag is stored as a name (`fix_ungrounded`), a name with an argument
//! (`unverified_name:src/a.rs`) or, for a text of a review group, the field, the check and its
//! detail (`summary:methodology_leak:the scanner`). The engine compares the names, so they are
//! stored and sent to other programs as they are; every place that shows a flag to a person puts it
//! through [`flag_words`]. It lives here because the server (the review view, the workbook) and the
//! desktop app both show flags.

/// `flag` in words. A flag this build does not know reads as its name with spaces, never as the
/// raw identifier.
pub fn flag_words(flag: &str) -> String {
    let (name, rest) = split(flag);
    if let Some(text) = field_words(name) {
        let (check, detail) = split(rest);
        return match check {
            "methodology_leak" => {
                with_quote(&format!("{text} says how the problem was found"), detail)
            }
            "junk_text" => with_reason(&format!("{text} cannot be shown to a client"), detail),
            _ => with_reason(&format!("{text}: {}", spaced(check)), detail),
        };
    }
    match name {
        "precondition_added" => {
            "The explanation adds a condition that the finding does not state".to_string()
        }
        "unverified_name" => with_reason(
            "The explanation leaves out a name that the finding states",
            rest,
        ),
        "fix_ungrounded" => "The fix names something that was not found in the code".to_string(),
        "contradiction" => {
            "The fix asks for something that the explanation says is already done".to_string()
        }
        "methodology_leak" => with_quote(
            "The fix says how the problem was found and not what to change",
            rest,
        ),
        "placeholder_wording" => "The text starts with a stand-in word".to_string(),
        "placeholder_finding_phrase" => "The explanation calls the finding a stand-in".to_string(),
        "summary_count_mismatch" => count_mismatch(rest),
        "read_in_part" => read_in_part(rest),
        "summary_omits_member" => with_reason(
            "The summary does not name a place that differs",
            place(rest),
        ),
        _ => with_reason(&capitalised(&spaced(name)), rest),
    }
}

/// Every flag of a list in words.
pub fn flags_in_words<S: AsRef<str>>(flags: impl IntoIterator<Item = S>) -> Vec<String> {
    flags.into_iter().map(|f| flag_words(f.as_ref())).collect()
}

fn split(flag: &str) -> (&str, &str) {
    let (name, rest) = flag.split_once(':').unwrap_or((flag, ""));
    (name.trim(), rest.trim())
}

/// The text of a review group a flag is about.
fn field_words(field: &str) -> Option<&'static str> {
    Some(match field {
        "label" => "The name of the group",
        "cause" => "The cause",
        "summary" => "The summary",
        "why_business" => "The business reason",
        "why_technical" => "The technical reason",
        _ => return None,
    })
}

/// `12 sites (the report has 14 sites)` as two counts. An argument of another shape is kept whole.
fn count_mismatch(rest: &str) -> String {
    match rest.split_once(" (the report has ") {
        Some((claim, has)) => format!(
            "The summary says {claim}, but the inspection has {}",
            has.trim_end_matches(')')
        ),
        None => with_reason(
            "The summary gives a count that the inspection does not have",
            rest,
        ),
    }
}

/// The group review's answer about a rule was read only in part. `rest` is how many places it then
/// says nothing usable about, and after a colon the places the lost remarks were about.
fn read_in_part(rest: &str) -> String {
    let (kept, places) = split(rest);
    let stay = match kept {
        "" | "0" => None,
        "1" => Some("1 place stays as it was grouped before".to_string()),
        n => Some(format!("{n} places stay as they were grouped before")),
    };
    let lost = (!places.is_empty()).then(|| {
        let remarks = if places.contains(", ") || places.contains(" and ") {
            "remarks are"
        } else {
            "a remark is"
        };
        format!("{remarks} missing about {places}")
    });
    let what = match (stay, lost) {
        (Some(stay), Some(lost)) => format!("{stay}, and {lost}"),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => "some of what it said is missing".to_string(),
    };
    format!("The group review of this rule could be read only in part: {what}")
}

/// The file of a site key (`repo NUL path NUL fingerprint NUL ordinal`), else the text itself.
fn place(key: &str) -> &str {
    key.split('\u{0}').nth(1).unwrap_or(key)
}

fn with_reason(text: &str, reason: &str) -> String {
    if reason.is_empty() {
        text.to_string()
    } else {
        format!("{text}: {reason}")
    }
}

fn with_quote(text: &str, quote: &str) -> String {
    if quote.is_empty() {
        text.to_string()
    } else {
        format!("{text}: \"{quote}\"")
    }
}

fn spaced(name: &str) -> String {
    name.replace('_', " ")
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_flag_has_words_and_no_identifier() {
        let cases = [
            (
                "summary_count_mismatch:12 sites (the report has 14 sites)",
                "The summary says 12 sites, but the inspection has 14 sites",
            ),
            (
                "summary_omits_member:acme/app\u{0}src/a.rs\u{0}0123456789abcdef\u{0}0",
                "The summary does not name a place that differs: src/a.rs",
            ),
            (
                "read_in_part:3",
                "The group review of this rule could be read only in part: 3 places stay as they \
                 were grouped before",
            ),
            (
                "read_in_part:1",
                "The group review of this rule could be read only in part: 1 place stays as it was \
                 grouped before",
            ),
            (
                "read_in_part:0:src/a.rs:14, src/b.rs",
                "The group review of this rule could be read only in part: remarks are missing \
                 about src/a.rs:14, src/b.rs",
            ),
            (
                "read_in_part:0:src/a.rs:14 and 3 others",
                "The group review of this rule could be read only in part: remarks are missing \
                 about src/a.rs:14 and 3 others",
            ),
            (
                "read_in_part:3:src/a.rs:14",
                "The group review of this rule could be read only in part: 3 places stay as they \
                 were grouped before, and a remark is missing about src/a.rs:14",
            ),
            (
                "read_in_part:0",
                "The group review of this rule could be read only in part: some of what it said \
                 is missing",
            ),
            (
                "precondition_added",
                "The explanation adds a condition that the finding does not state",
            ),
            (
                "unverified_name:src/config.rs",
                "The explanation leaves out a name that the finding states: src/config.rs",
            ),
            (
                "fix_ungrounded",
                "The fix names something that was not found in the code",
            ),
            (
                "contradiction",
                "The fix asks for something that the explanation says is already done",
            ),
            (
                "methodology_leak",
                "The fix says how the problem was found and not what to change",
            ),
            (
                "placeholder_wording",
                "The text starts with a stand-in word",
            ),
            (
                "placeholder_finding_phrase",
                "The explanation calls the finding a stand-in",
            ),
            (
                "summary:methodology_leak:the scanner",
                "The summary says how the problem was found: \"the scanner\"",
            ),
            (
                "why_business:junk_text:its explanation is empty",
                "The business reason cannot be shown to a client: its explanation is empty",
            ),
        ];
        for (flag, words) in cases {
            assert_eq!(flag_words(flag), words);
        }
    }

    #[test]
    fn an_unknown_flag_never_shows_its_underscores() {
        assert_eq!(flag_words("some_new_check"), "Some new check");
        assert_eq!(
            flag_words("some_new_check:src/a_b.rs"),
            "Some new check: src/a_b.rs"
        );
        assert_eq!(
            flag_words("cause:some_new_check:why"),
            "The cause: some new check: why"
        );
        assert_eq!(flag_words(""), "");
    }

    #[test]
    fn a_count_flag_of_another_shape_keeps_its_argument() {
        assert_eq!(
            flag_words("summary_count_mismatch:12 sites"),
            "The summary gives a count that the inspection does not have: 12 sites"
        );
        assert_eq!(flags_in_words(["fix_ungrounded", "contradiction"]).len(), 2);
    }
}
