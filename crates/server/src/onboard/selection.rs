//! The rule selection a headless inspection audits, and the directive each selected rule is
//! audited under when nobody chose one of its options.
//!
//! `camerata inspect` audits the curated selection ([`curated_rule_selection`]) of the rules it
//! proposes, each under its default directive ([`default_directive`]). The run's record keeps the
//! fingerprint of that selection ([`crate::scan_cache::directives_fingerprint`]); the run import
//! (#858) recomputes it from the saved report's audited rule ids and the run's rule library
//! ([`library_selection_fingerprint`]). Both sides go through the functions here, so the two
//! fingerprints are made the same way and compare like with like.

use super::{ProposedRule, SelectedRule};

/// The directive a rule is audited under when nobody chose one of its options: the default
/// option's text when the rule has options, else its title (a rule with no alternatives carries no
/// directive text of its own). Falls back to the title when `default_option` names no option or
/// names one with blank text, so the directive is never empty.
pub fn default_directive<'a>(
    title: &str,
    default_option: Option<&str>,
    options: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> String {
    default_option
        .and_then(|wanted| {
            options
                .into_iter()
                .find(|(id, _)| *id == wanted)
                .map(|(_, directive)| directive)
        })
        .filter(|d| !d.is_empty())
        .map_or_else(|| title.to_string(), str::to_string)
}

/// [`default_directive`] of a proposed rule.
pub fn proposed_default_directive(rule: &ProposedRule) -> String {
    default_directive(
        &rule.title,
        rule.default_option.as_deref(),
        rule.options
            .iter()
            .map(|o| (o.id.as_str(), o.directive.as_str())),
    )
}

/// [`default_directive`] of a rule of the library. A corpus rule is proposed with its own title,
/// options and default option ([`super::propose::propose_rules_from_library`]), so this is the
/// directive its proposal is audited under.
pub fn library_default_directive(rule: &camerata_rules::Rule) -> String {
    default_directive(
        &rule.title,
        rule.default_option.as_deref(),
        rule.options
            .iter()
            .map(|o| (o.id.as_str(), o.directive.as_str())),
    )
}

/// The rules a headless inspection audits: every proposed rule that is auto-recommended, under
/// its default directive. No project-level option override exists on the command line, so this
/// is the curation-default state.
pub fn curated_rule_selection(proposed: &[ProposedRule]) -> Vec<SelectedRule> {
    proposed
        .iter()
        .filter(|r| r.is_auto_recommended)
        .map(|r| SelectedRule {
            id: r.id.clone(),
            directive: proposed_default_directive(r),
            repos: r.repos.clone(),
        })
        .collect()
}

/// The selection fingerprint of `rule_ids` audited each under its default directive in `rules`:
/// what [`crate::scan_cache::directives_fingerprint`] gave for the selection those ids came from
/// when it was [`curated_rule_selection`]. `Err` names the first id the library does not hold, for
/// which no directive can be known.
pub fn library_selection_fingerprint(
    rule_ids: &[String],
    rules: &camerata_rules::RuleSet,
) -> Result<String, String> {
    let mut pairs: Vec<(&str, String)> = Vec::with_capacity(rule_ids.len());
    for id in rule_ids {
        let rule = rules.get_by_id(id).ok_or_else(|| id.clone())?;
        pairs.push((id.as_str(), library_default_directive(rule)));
    }
    Ok(crate::scan_cache::directives_fingerprint(
        pairs.iter().map(|(id, d)| (*id, d.as_str())),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule_with_options(id: &str, default: Option<&str>) -> camerata_rules::Rule {
        let mut rule = camerata_rules::bare_rule(id, "universal");
        rule.options = ["a", "b"]
            .into_iter()
            .map(|o| camerata_rules::RuleOption {
                id: o.to_string(),
                label: o.to_uppercase(),
                directive: format!("Do it the {o} way"),
                why: String::new(),
                remediation: None,
                finding_headline: None,
                finding_detail: None,
                escalation: None,
                effort: None,
                violates: false,
            })
            .collect();
        rule.default_option = default.map(str::to_string);
        rule
    }

    #[test]
    fn a_library_rule_is_audited_under_its_default_options_directive() {
        let rule = rule_with_options("ACME-SEL-1", Some("b"));
        assert_eq!(library_default_directive(&rule), "Do it the b way");
    }

    #[test]
    fn a_library_rule_with_no_usable_default_is_audited_under_its_title() {
        assert_eq!(
            library_default_directive(&rule_with_options("ACME-SEL-1", None)),
            "Test-fixture rule ACME-SEL-1"
        );
        assert_eq!(
            library_default_directive(&rule_with_options("ACME-SEL-1", Some("zz"))),
            "Test-fixture rule ACME-SEL-1"
        );
        assert_eq!(
            library_default_directive(&camerata_rules::bare_rule("ACME-SEL-2", "universal")),
            "Test-fixture rule ACME-SEL-2"
        );
    }

    #[test]
    fn the_library_fingerprint_of_a_curated_selection_is_its_scan_key_fingerprint() {
        let mut set = camerata_rules::RuleSet::default();
        set.push(rule_with_options("ACME-SEL-1", Some("a")));
        set.push(camerata_rules::bare_rule("ACME-SEL-2", "universal"));
        let selected: Vec<SelectedRule> = ["ACME-SEL-2", "ACME-SEL-1"]
            .into_iter()
            .map(|id| SelectedRule {
                id: id.to_string(),
                directive: library_default_directive(set.get_by_id(id).unwrap()),
                repos: vec!["acme/app".to_string()],
            })
            .collect();
        let key = crate::scan_cache::AiScanKey::new("m", None, &selected);
        let ids: Vec<String> = selected.iter().map(|r| r.id.clone()).collect();
        assert_eq!(
            library_selection_fingerprint(&ids, &set),
            Ok(key.directives_fingerprint)
        );
        assert_eq!(
            library_selection_fingerprint(&["ACME-SEL-9".to_string()], &set),
            Err("ACME-SEL-9".to_string())
        );
    }
}
