//! The severities that a rule's own text names.
//!
//! The rules rate their faults in prose: "It is high when anyone can send the value, and medium
//! otherwise." The agent finder reads that and picks the case that fits. The engine cannot, so its
//! own row at a place of a way that is always wrong starts at the highest severity of the text and
//! waits for a person ([`wrong_way_severity`]). In doubt a severity is rather too high than too low
//! (owner's decision of December 27, 2026). The row that speaks for the whole app waits for a person too
//! when the text names more than one severity ([`names_several`]).

use camerata_rules::Rule;

/// The severities, most serious first.
pub(crate) const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];

/// Phrases in which one of the four words rates nothing.
const NO_RATING: &[&str] = &[
    "[high]-volume",
    "[critical] items",
    "feels [high]",
    "sets it so [high] that",
    "[critical] section",
    "less [critical] areas",
];

/// The most serious severity that `text` names, as its place in [`SEVERITIES`]. The words of `text`
/// stand one space apart.
pub(crate) fn highest_in(text: &str) -> Option<usize> {
    SEVERITIES.iter().position(|s| names(text, s))
}

/// Whether `text` names `severity` as a rating.
pub(crate) fn names(text: &str, severity: &str) -> bool {
    text.match_indices(severity).any(|(i, _)| {
        let j = i + severity.len();
        let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if letter(text[..i].chars().next_back()) || letter(text[j..].chars().next()) {
            return false;
        }
        let marked = format!("{}[{severity}]{}", &text[..i], &text[j..]);
        !NO_RATING.iter().any(|p| marked.contains(p))
    })
}

/// The severity of the engine's own row at a place of `rule` that uses a way which is always wrong:
/// the highest one that the text of any way names, as far as the rule's maximum allows. The case
/// that is rated often stands beside an accepted way, so all of them are read. `None` when no way is
/// always wrong or no text names a severity.
pub(crate) fn wrong_way_severity(rule: &Rule) -> Option<String> {
    let has_wrong_way = rule
        .options
        .iter()
        .any(|o| crate::choice_rules::is_fault(rule.id_str(), &o.id, o.violates));
    if !has_wrong_way {
        return None;
    }
    let highest = rule
        .options
        .iter()
        .filter_map(|o| {
            let words: Vec<&str> = o.directive.split_whitespace().collect();
            highest_in(&words.join(" "))
        })
        .min()?;
    Some(camerata_rules::severity_bounds::clamp_to_max_severity(
        SEVERITIES[highest].to_string(),
        Some(rule),
    ))
}

/// Whether the texts of a rule's ways name more than one severity, so that somebody has to look at a
/// place to say how serious it is there.
pub(crate) fn names_several<'a>(texts: impl Iterator<Item = &'a str>) -> bool {
    let words: Vec<&str> = texts.flat_map(str::split_whitespace).collect();
    let text = words.join(" ");
    SEVERITIES.iter().filter(|s| names(&text, s)).count() > 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(ways: &[(&str, bool)], max: Option<&str>) -> Rule {
        let mut r = camerata_rules::bare_rule("ACME-ONE-1", "universal");
        r.max_severity = max.map(str::to_string);
        for (i, (text, violates)) in ways.iter().enumerate() {
            r.options.push(camerata_rules::RuleOption {
                id: format!("way-{i}"),
                label: format!("Way {i}"),
                directive: (*text).to_string(),
                why: String::new(),
                remediation: None,
                finding_headline: None,
                finding_detail: None,
                escalation: None,
                effort: None,
                violates: *violates,
            });
        }
        r
    }

    #[test]
    fn it_is_the_highest_severity_of_all_ways_up_to_the_rules_maximum() {
        let rated = "Check the login. It is\ncritical when anyone gets in, and low otherwise.";
        for (ways, max, expect) in [
            (
                vec![(rated, false), ("None.", true)],
                None,
                Some("critical"),
            ),
            (
                vec![(rated, false), ("None.", true)],
                Some("medium"),
                Some("medium"),
            ),
            (
                vec![("Check it.", false), ("It is low.", true)],
                None,
                Some("low"),
            ),
            // No text names a severity, or no way is always wrong.
            (vec![("Check it.", false), ("None.", true)], None, None),
            (vec![(rated, false), ("The other way.", false)], None, None),
        ] {
            let got = wrong_way_severity(&rule(&ways, max));
            assert_eq!(got.as_deref(), expect, "{ways:?}, {max:?}");
        }
    }

    #[test]
    fn several_severities_are_counted_over_all_ways() {
        for (texts, expect) in [
            (
                &["It is high for anyone.", "It is\nlow otherwise."][..],
                true,
            ),
            (&["It is high for anyone.", "It is high here too."], false),
            (&["Medium work in a critical section, which is low."], false),
            (&["Check it.", "None."], false),
        ] {
            assert_eq!(names_several(texts.iter().copied()), expect, "{texts:?}");
        }
    }

    #[test]
    fn a_word_that_rates_nothing_does_not_count() {
        assert_eq!(highest_in("a high-volume table, which is medium"), Some(2));
        assert_eq!(highest_in("it runs in a critical section"), None);
        assert_eq!(highest_in("highly slow, and it follows"), None);
    }
}
