//! The rule selection a headless inspection starts with, and the directive each selected rule is
//! audited under when nobody chose one of its options.
//!
//! `camerata inspect` starts with the curated selection ([`curated_rule_selection`]) of the rules
//! it proposes, each under its default directive ([`default_directive`]). The run's record keeps
//! the fingerprint of that whole STARTED selection ([`crate::scan_cache::directives_fingerprint`]).
//! The scan then drops every rule the library marks as one a scan cannot assess
//! (`inspectable = false`, [`super::inspectable_rules_for_scan`]), and the report's
//! `audited_rule_ids` lists only the SCANNED part. So the run import (#858) rebuilds the started
//! selection from the report ([`started_selection_matches`]): the scanned ids exactly, plus the
//! never-scanned rules the curated selection held for the report's stacks, all under their default
//! directives in the rules the run ran with. Both sides go through the functions here.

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

/// The most rules a scan never assesses that [`started_selection_matches`] tries in every
/// combination when the report's stacks do not reproduce them. They are counted in the run's own
/// rules (the bundled library holds 2 today); over the limit the import refuses with that reason.
const MAX_STACK_DEPENDENT_TRIED: usize = 8;

/// Whether `recorded`, a run record's rule selection fingerprint, is the fingerprint of the
/// selection a command line run started with, rebuilt from its report: `audited_rule_ids` (the
/// scanned part, exactly) plus the rules a scan never assesses that [`curated_rule_selection`]
/// picks for `stacks` (each repo's detected stack, through the same `domains_for_stack` and
/// proposal the scan used), every rule under its default directive in `rules`, the rules the run
/// ran with.
///
/// When the stacks do not reproduce the never-scanned part (a stack read differently on the
/// scan's second pass), each combination of the never-scanned rules that depend on a stack is
/// tried beside the ones every stack selects (universal and agentic), up to
/// [`MAX_STACK_DEPENDENT_TRIED`] of them. Only never-scanned rules are ever added: the scanned
/// part is the report's own, so a rule more or less that the scan assessed, or another directive,
/// is never accepted.
///
/// `Err` (a refusal) names a scanned id the rules do not hold, one they mark as never scanned, or
/// more stack-dependent never-scanned rules than the limit when a combination is needed.
pub fn started_selection_matches(
    audited_rule_ids: &[String],
    stacks: &[super::RepoStack],
    rules: &camerata_rules::RuleSet,
    recorded: &str,
) -> Result<bool, String> {
    let mut scanned: Vec<(String, String)> = Vec::with_capacity(audited_rule_ids.len());
    for id in audited_rule_ids {
        let rule = rules.get_by_id(id).ok_or_else(|| {
            format!("the report names rule {id}, which the rules the run ran with do not hold")
        })?;
        if !rule.is_inspectable() {
            return Err(format!(
                "the report says it scanned rule {id}, which the rules the run ran with mark as \
                 one a scan cannot assess"
            ));
        }
        scanned.push((id.clone(), library_default_directive(rule)));
    }
    let never_scanned = |r: &camerata_rules::Rule| !r.is_inspectable();
    let fingerprint = |extra: &[(String, String)]| {
        crate::scan_cache::directives_fingerprint(
            scanned
                .iter()
                .chain(extra)
                .map(|(id, d)| (id.as_str(), d.as_str())),
        )
    };
    // The never-scanned part as the scan's own proposal picks it for these stacks.
    let repo_domains: Vec<(String, Vec<String>)> = stacks
        .iter()
        .map(|s| (s.repo.clone(), super::propose::domains_for_stack(s)))
        .collect();
    let from_stacks: Vec<(String, String)> =
        curated_rule_selection(&super::propose_rules_from_library(rules, &repo_domains))
            .into_iter()
            .filter(|r| rules.get_by_id(&r.id).is_some_and(never_scanned))
            .map(|r| (r.id, r.directive))
            .collect();
    if fingerprint(&from_stacks) == recorded {
        return Ok(true);
    }
    // Every combination of the stack-dependent never-scanned rules beside the ones every stack
    // selects.
    let selectable = |r: &&camerata_rules::Rule| {
        never_scanned(r) && r.is_auto_recommended() && !r.is_opt_in_only()
    };
    let every_stack = |r: &camerata_rules::Rule| r.domain == "universal" || r.domain == "agentic";
    let always: Vec<(String, String)> = rules
        .iter()
        .filter(selectable)
        .filter(|r| every_stack(r))
        .map(|r| (r.id.0.clone(), library_default_directive(r)))
        .collect();
    let optional: Vec<(String, String)> = rules
        .iter()
        .filter(selectable)
        .filter(|r| !every_stack(r))
        .map(|r| (r.id.0.clone(), library_default_directive(r)))
        .collect();
    if optional.len() > MAX_STACK_DEPENDENT_TRIED {
        return Err(format!(
            "the report's stacks do not reproduce the rules the run started with that a scan \
             never assesses, and the rules the run ran with hold {} rules a scan never assesses \
             that depend on the stack, more than the {MAX_STACK_DEPENDENT_TRIED} this check tries \
             in every combination",
            optional.len()
        ));
    }
    for mask in 0u32..(1u32 << optional.len()) {
        let mut extra = always.clone();
        extra.extend(
            optional
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, r)| r.clone()),
        );
        if fingerprint(&extra) == recorded {
            return Ok(true);
        }
    }
    Ok(false)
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

    fn never_scanned(id: &str, domain: &str) -> camerata_rules::Rule {
        let mut rule = camerata_rules::bare_rule(id, domain);
        rule.verification = camerata_rules::Verification::Grounded;
        rule.inspectable = Some(false);
        rule
    }

    fn scanned(id: &str) -> camerata_rules::Rule {
        let mut rule = rule_with_options(id, Some("a"));
        rule.verification = camerata_rules::Verification::Grounded;
        rule
    }

    fn stack(repo: &str) -> super::super::RepoStack {
        super::super::RepoStack {
            repo: repo.to_string(),
            languages: vec!["Rust".to_string()],
            frameworks: Vec::new(),
            ai_signals: Vec::new(),
            chain_libraries: Vec::new(),
            ai_signals_checked: Vec::new(),
            ai_map: None,
            ai_files_not_read: Vec::new(),
        }
    }

    /// A library with a scanned rule, two never-scanned rules every stack selects and one a Rust
    /// stack selects; the record fingerprints the whole curated selection, the scan drops the
    /// never-scanned ones.
    fn library() -> camerata_rules::RuleSet {
        let mut set = camerata_rules::RuleSet::default();
        set.push(scanned("ACME-SEL-1"));
        set.push(never_scanned("ACME-SEL-AGENTIC-1", "agentic"));
        set.push(never_scanned("ACME-SEL-UNIVERSAL-1", "universal"));
        set.push(never_scanned("ACME-SEL-RUST-1", "rust"));
        set
    }

    fn started(set: &camerata_rules::RuleSet, stacks: &[super::super::RepoStack]) -> String {
        let domains: Vec<(String, Vec<String>)> = stacks
            .iter()
            .map(|s| (s.repo.clone(), super::super::propose::domains_for_stack(s)))
            .collect();
        let selected =
            curated_rule_selection(&super::super::propose_rules_from_library(set, &domains));
        crate::scan_cache::AiScanKey::new("m", None, &selected).directives_fingerprint
    }

    fn audited(set: &camerata_rules::RuleSet, stacks: &[super::super::RepoStack]) -> Vec<String> {
        let domains: Vec<(String, Vec<String>)> = stacks
            .iter()
            .map(|s| (s.repo.clone(), super::super::propose::domains_for_stack(s)))
            .collect();
        let selected =
            curated_rule_selection(&super::super::propose_rules_from_library(set, &domains));
        super::super::inspectable_rules_for_scan(&selected, Some(set))
            .into_iter()
            .map(|r| r.id)
            .collect()
    }

    #[test]
    fn the_started_selection_is_rebuilt_from_the_scanned_ids_and_the_stacks() {
        let set = library();
        let stacks = [stack("acme/app")];
        let ids = audited(&set, &stacks);
        assert_eq!(
            ids,
            vec!["ACME-SEL-1".to_string()],
            "the scan drops the never-scanned"
        );
        assert_eq!(
            started_selection_matches(&ids, &stacks, &set, &started(&set, &stacks)),
            Ok(true)
        );
    }

    #[test]
    fn a_stack_read_differently_is_still_matched_by_the_never_scanned_combinations() {
        let set = library();
        let stacks = [stack("acme/app")];
        let ids = audited(&set, &stacks);
        // The report lost its stacks: the stack-dependent rule is found among the combinations.
        assert_eq!(
            started_selection_matches(&ids, &[], &set, &started(&set, &stacks)),
            Ok(true)
        );
    }

    #[test]
    fn a_scanned_rule_more_or_less_is_never_matched() {
        let mut set = library();
        set.push(scanned("ACME-SEL-2"));
        let stacks = [stack("acme/app")];
        let recorded = started(&set, &stacks);
        let ids = audited(&set, &stacks);
        assert_eq!(ids.len(), 2);
        assert_eq!(
            started_selection_matches(&ids[..1], &stacks, &set, &recorded),
            Ok(false)
        );
        let mut more = ids.clone();
        more.push("ACME-SEL-1".to_string());
        more.dedup();
        let mut set_plus = set.clone();
        set_plus.push(scanned("ACME-SEL-3"));
        more.push("ACME-SEL-3".to_string());
        assert_eq!(
            started_selection_matches(&more, &stacks, &set_plus, &recorded),
            Ok(false)
        );
    }

    #[test]
    fn more_stack_dependent_never_scanned_rules_than_the_limit_refuse_with_the_reason() {
        let mut set = library();
        for i in 0..8 {
            set.push(never_scanned(&format!("ACME-SEL-RUST-EXTRA-{i}"), "rust"));
        }
        let stacks = [stack("acme/app")];
        let ids = audited(&set, &stacks);
        let recorded = started(&set, &stacks);
        // The report's stacks reproduce the selection: no combination is needed.
        assert_eq!(
            started_selection_matches(&ids, &stacks, &set, &recorded),
            Ok(true)
        );
        // They do not, and 9 stack-dependent never-scanned rules are more than the limit.
        let err = started_selection_matches(&ids, &[], &set, &recorded).unwrap_err();
        assert!(err.contains("9 rules a scan never assesses"), "{err}");
        assert!(err.contains("more than the 8"), "{err}");
    }

    #[test]
    fn a_scanned_id_the_rules_lack_or_mark_never_scanned_is_refused() {
        let set = library();
        let err = started_selection_matches(&["ACME-SEL-9".to_string()], &[], &set, "x");
        assert!(err.unwrap_err().contains("ACME-SEL-9"));
        let err = started_selection_matches(&["ACME-SEL-AGENTIC-1".to_string()], &[], &set, "x");
        assert!(err.unwrap_err().contains("cannot assess"));
    }
}
