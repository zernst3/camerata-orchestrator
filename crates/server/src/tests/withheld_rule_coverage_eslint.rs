//! #1099, PR 1150 review: an eslint gap note about one rule's missing plugin never reads as
//! another eslint rule not running.
//!
//! eslint withholds a selector whose plugin package is missing (handing it over would abort the
//! whole run) and notes that one selector; every other selected eslint rule still runs. The
//! reconciliation applies such a note only to a rule whose own selectors it names. A rule whose
//! plugin loaded reads as run, with its findings, and never "came from another check", which
//! would be false: its findings came from eslint. A note about the whole eslint run (eslint
//! failed, or parsed no file) still reads for every eslint rule.

use std::collections::{HashMap, HashSet};

use crate::scan_ledger::RuleTier;

const REPO: &str = "acme/web";
/// An eslint rule driven by a core eslint rule: it needs no plugin package.
const CORE_RULE: &str = "JS-EQEQEQ-1";
/// An eslint rule driven by a plugin rule whose package is missing.
const PLUGIN_RULE: &str = "JS-HOOKS-DEPS-1";
const PLUGIN_SELECTOR: &str = "react-hooks/exhaustive-deps";
const PLUGIN_PACKAGE: &str = "eslint-plugin-react-hooks";

fn eslint_rule(id: &str, linter: &str) -> camerata_rules::Rule {
    let mut rule = camerata_rules::bare_rule(id, "universal");
    rule.enforcement = camerata_rules::EnforcementKind::Mechanical;
    rule.verification = camerata_rules::Verification::Grounded;
    rule.sources = vec![camerata_rules::RuleSource {
        url: "https://example.com".to_string(),
        title: "src".to_string(),
        linter: Some(linter.to_string()),
        relevance: None,
    }];
    rule
}

fn corpus() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    set.push(eslint_rule(CORE_RULE, "eslint: eqeqeq"));
    set.push(eslint_rule(PLUGIN_RULE, "react-hooks: exhaustive-deps"));
    set
}

fn finding(rule: &str, line: usize) -> crate::onboard::Finding {
    crate::onboard::Finding {
        repo: REPO.to_string(),
        path: format!("src/app{line}.js"),
        line,
        rule_id: rule.to_string(),
        severity: "medium".to_string(),
        snippet: "if (a == b) {}".to_string(),
        detail: "A finding under the rule's id.".to_string(),
        ..crate::onboard::Finding::default()
    }
}

/// The gap note exactly as the preview pass stores it: built by its one producer, then stamped
/// with the repository it is about.
fn gap_note() -> crate::onboard::CoverageNote {
    let mut note = crate::scan_tools::eslint_unresolvable_note(PLUGIN_SELECTOR, PLUGIN_PACKAGE);
    note.repo = Some(REPO.to_string());
    note
}

/// Both rules recorded as "ran, 0 findings" before the preview pass, `core` findings under the
/// core rule's id, `plugin` findings under the plugin rule's id, `notes` kept for eslint, and
/// eslint counted as attempted on the repository.
async fn reconciled(
    core: usize,
    plugin: usize,
    notes: Vec<crate::onboard::CoverageNote>,
) -> crate::onboard::ScanReport {
    let corpus = corpus();
    assert_eq!(
        crate::external_tool_name_for_ledger_rule(PLUGIN_RULE, Some(&corpus)),
        "eslint",
        "precondition: the plugin rule is an eslint rule"
    );
    assert_eq!(
        crate::external_tool_name_for_ledger_rule(CORE_RULE, Some(&corpus)),
        "eslint",
        "precondition: the core rule is an eslint rule"
    );
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    for rule in [CORE_RULE, PLUGIN_RULE] {
        report
            .ledger
            .record_rule(REPO, rule, RuleTier::ExternalTool, true, None, 1, 0);
    }
    for line in 1..=core {
        report.findings.push(finding(CORE_RULE, line));
    }
    for line in 1..=plugin {
        report.findings.push(finding(PLUGIN_RULE, 100 + line));
    }
    report.coverage_notes.extend(notes);
    let mut attempted: HashMap<String, HashSet<&'static str>> = HashMap::new();
    attempted
        .entry(REPO.to_string())
        .or_default()
        .insert("eslint");
    crate::reconcile_external_tool_ledger(&mut report, &attempted, Some(&corpus));
    report
}

fn row(report: &crate::onboard::ScanReport, rule: &str) -> crate::scan_ledger::RuleLedgerEntry {
    report
        .ledger
        .rules()
        .find(|r| r.rule_id == rule && r.repo == REPO)
        .unwrap_or_else(|| panic!("{rule} has a row"))
        .clone()
}

fn not_checked(report: &crate::onboard::ScanReport, rule: &str) -> Option<String> {
    report
        .ledger
        .excluded_rules()
        .into_iter()
        .find(|(id, _)| *id == rule)
        .map(|(_, reason)| reason.to_string())
}

/// Red first: the core rule's plugin is eslint itself, which loaded, and eslint filed findings
/// under it. Another rule's plugin is missing. The core rule reads as run with its findings, and
/// no text says its findings came from another check.
#[tokio::test]
async fn an_eslint_rule_whose_plugin_loaded_reads_as_run_when_another_rules_plugin_is_missing() {
    let report = reconciled(2, 0, vec![gap_note()]).await;

    let core = row(&report, CORE_RULE);
    assert!(core.ran, "{core:?}");
    assert_eq!(core.findings_emitted, 2, "{core:?}");
    assert!(core.pass_not_run.is_none(), "{core:?}");
    assert_eq!(not_checked(&report, CORE_RULE), None);
    assert!(
        !report
            .failed_passes
            .iter()
            .any(|f| f.reason.contains(CORE_RULE) || f.reason.contains("another check")),
        "{:?}",
        report.failed_passes
    );

    // The rule whose plugin is missing did not run, and says its tool could not run.
    let plugin = row(&report, PLUGIN_RULE);
    assert!(!plugin.ran, "{plugin:?}");
    assert_eq!(
        plugin.pass_not_run.as_ref().map(|p| p.why),
        Some(camerata_api_types::not_checked::PassNotRunWhy::ToolCouldNotRun),
        "{plugin:?}"
    );
    assert!(not_checked(&report, PLUGIN_RULE).is_some());
}

/// Red first: the same with no finding. A core rule eslint ran cleanly is credited as run, not
/// "did not run" because another rule's plugin is missing.
#[tokio::test]
async fn an_eslint_rule_whose_plugin_loaded_and_found_nothing_reads_as_run() {
    let report = reconciled(0, 0, vec![gap_note()]).await;
    let core = row(&report, CORE_RULE);
    assert!(core.ran, "{core:?}");
    assert_eq!(not_checked(&report, CORE_RULE), None);
}

/// The rule whose plugin is missing, with a finding another check filed under its id, reads not
/// run with the "came from another check" text, which is true for it: eslint never ran it.
#[tokio::test]
async fn the_rule_whose_plugin_is_missing_reads_not_run_with_a_finding_from_another_check() {
    let report = reconciled(0, 1, vec![gap_note()]).await;
    let plugin = row(&report, PLUGIN_RULE);
    assert!(!plugin.ran, "{plugin:?}");
    let listed = not_checked(&report, PLUGIN_RULE).expect("on the Not checked list");
    assert!(listed.contains("came from another check"), "{listed}");
    assert!(row(&report, CORE_RULE).ran);
}

/// A note about the whole eslint run still reads for every eslint rule: eslint parsed no file,
/// so no rule of it was evaluated, findings or not.
#[tokio::test]
async fn a_note_about_the_whole_eslint_run_reads_for_every_eslint_rule() {
    let whole_run = crate::onboard::CoverageNote {
        tool: "eslint".to_string(),
        message: "eslint could not PARSE any of the 3 file(s) it read (fixture).".to_string(),
        repo: Some(REPO.to_string()),
        tool_failed: false,
    };
    let report = reconciled(2, 0, vec![whole_run]).await;
    assert!(!row(&report, CORE_RULE).ran);
    assert!(!row(&report, PLUGIN_RULE).ran);
}

/// The reader gives back exactly the selector the producer wrote, and nothing for another note.
#[test]
fn the_gap_note_names_its_selector() {
    let note = crate::scan_tools::eslint_unresolvable_note(PLUGIN_SELECTOR, PLUGIN_PACKAGE);
    assert_eq!(
        crate::scan_tools::eslint_unresolvable_selector(&note),
        Some(PLUGIN_SELECTOR)
    );
    let mut other_tool = note.clone();
    other_tool.tool = "ruff".to_string();
    assert_eq!(
        crate::scan_tools::eslint_unresolvable_selector(&other_tool),
        None
    );
    let whole_run = crate::onboard::CoverageNote {
        message: "eslint exited 2".to_string(),
        ..note
    };
    assert_eq!(
        crate::scan_tools::eslint_unresolvable_selector(&whole_run),
        None
    );
}

/// A gap note names one selector, and eslint withholds a selector only when its plugin package is
/// missing. The per-rule reading is exact only while every eslint rule's selectors share one
/// plugin package (or all are core rules): a rule that mixed a loaded package with a missing one
/// would be partly run, and no sentence today says "partly". This pins that no corpus rule does.
#[tokio::test]
async fn no_corpus_eslint_rule_mixes_plugin_packages() {
    let (corpus, _errs) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let mut eslint_rules = 0;
    for rule in corpus.iter() {
        if crate::scan_tools::tool_for_rule(rule) != Some(crate::scan_tools::ScanTool::Eslint) {
            continue;
        }
        eslint_rules += 1;
        let packages: HashSet<Option<String>> = crate::scan_tools::rule_tool_selectors(rule)
            .iter()
            .map(|s| crate::scan_tools::eslint_plugin_package_for_selector(s))
            .collect();
        assert!(
            packages.len() <= 1,
            "{} mixes eslint plugin packages {packages:?}: a missing one would leave it partly \
             run, which the Not checked text cannot say",
            rule.id.0
        );
    }
    assert!(
        eslint_rules > 0,
        "precondition: the corpus has eslint rules"
    );
}
