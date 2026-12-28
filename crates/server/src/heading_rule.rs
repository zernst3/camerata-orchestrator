//! Which rule a problem's heading was written for (#1772).
//!
//! The finder can cite several rules for one problem, and a merge can leave a heading on a row of
//! another rule. The fix text is written for the row's rule, so a heading about a missing
//! authorization check could stand over a fix that adds an audit record. This reads the words the
//! heading shares with a rule's title and id. It is deterministic and asks no model.
//!
//! Words in common are a hint and no proof: a heading in other words than its rule's title is as
//! right as one that repeats it. So both users need a margin ([`CLEARLY`]) and neither lets the
//! count overrule anything: the finder uses it to choose among cited rules that are equally strict
//! (`ai_audit::agent_finder::reply::citation_map`), and the export to print a second fix beside
//! the row's own, never before it (`report_export::heading_fix`).

use std::collections::BTreeSet;

/// How many more words a rule must share with a heading than another rule before the count says
/// anything. One shared word is chance: "role" is in many titles.
pub(crate) const CLEARLY: usize = 2;

/// Words that say nothing about which rule a text is on.
const COMMON: &[&str] = &[
    "the", "and", "not", "has", "have", "are", "for", "with", "without", "from", "that", "this",
    "its", "can", "must", "should", "any", "all", "every", "before", "after", "when", "into",
    "just", "only", "which", "who", "whose", "does", "did", "missing", "lack", "never", "use",
    "but", "one", "than", "then", "there", "where", "was", "were", "per", "via",
];

/// `word` in the form two spellings of it share: `authz`, `authorisation` and `authorization`,
/// `func` and `functions`, `checks` and `checking`.
fn stem(word: &str) -> String {
    if word == "authz" || word.starts_with("authoriz") || word.starts_with("authoris") {
        return "authoriz".to_string();
    }
    if word == "authn" || word.starts_with("authentic") {
        return "authentic".to_string();
    }
    if word == "func" {
        return "function".to_string();
    }
    if let Some(root) = word.strip_suffix("ies").filter(|r| r.len() > 2) {
        return format!("{root}y");
    }
    let root = ["ing", "ed", "s"]
        .iter()
        .find_map(|end| word.strip_suffix(end).filter(|r| r.len() > 2))
        .unwrap_or(word);
    root.strip_suffix('e')
        .filter(|r| r.len() > 2)
        .unwrap_or(root)
        .to_string()
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|w| w.len() > 2 && !w.chars().all(|c| c.is_ascii_digit()))
        .filter(|w| !COMMON.contains(&w.as_str()))
        .map(|w| stem(&w))
        .collect()
}

/// How many words two texts share.
pub(crate) fn common_words(a: &str, b: &str) -> usize {
    words(a).intersection(&words(b)).count()
}

/// The words of a title that say what it is about, each in the form its spellings share.
pub(crate) fn title_words(title: &str) -> BTreeSet<String> {
    words(title)
}

/// How many words `text` shares with the title and the id of a rule.
pub(crate) fn shared_words(text: &str, rule_id: &str, rule_title: &str) -> usize {
    let mut rule = words(rule_title);
    rule.extend(words(rule_id));
    words(text).intersection(&rule).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spellings_of_a_word_are_one_word() {
        for (a, b) in [
            ("authz", "authorization"),
            ("authorisation", "authorized"),
            ("FUNC", "functions"),
            ("checks", "checking"),
            ("entries", "entry"),
            ("writes", "write"),
        ] {
            assert_eq!(words(a), words(b), "{a} and {b}");
        }
        assert!(words("the one with no 12 of it").is_empty());
    }

    #[test]
    fn a_heading_shares_more_words_with_the_rule_it_is_about() {
        let heading = "The database function confirm_booking has no authorization check";
        let audit = shared_words(
            heading,
            "SQL-PRIVILEGED-WRITE-AUDIT-1",
            "A privileged write leaves an append-only audit-log entry, not just the mutated row",
        );
        let authz = shared_words(
            heading,
            "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1",
            "A SECURITY DEFINER function must check caller identity before writing",
        );
        assert_eq!(audit, 0);
        assert!(authz >= CLEARLY, "{authz}");
    }
}
