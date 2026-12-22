//! Rule fit (#616). Synthetic data only: acme repositories, made-up rules, a scripted model.

use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use camerata_rules::RuleSet;

use super::judge::{fit_invented_rules, FitSummary, IDS_PER_CALL};
use super::*;
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::onboard::{ScanReport, SelectedRule};

const REPO: &str = "acme/portal";

/// A library of made-up rules: `(id, domain, title)`.
fn library(rules: &[(&str, &str, &str)]) -> RuleSet {
    let mut set = RuleSet::default();
    for (id, domain, title) in rules {
        let mut rule = camerata_rules::bare_rule(id, domain);
        rule.title = (*title).to_string();
        rule.summary = format!("{title}.");
        set.push(rule);
    }
    set
}

fn standard_library() -> RuleSet {
    library(&[
        (
            "SEC-NO-RAW-SQL-CONCAT-1",
            "universal",
            "No SQL built by string concatenation",
        ),
        (
            "ARCH-UNBOUNDED-QUERY-1",
            "api-layer",
            "Every list query has a limit",
        ),
        (
            "RUST-ERROR-HANDLING-1",
            "rust",
            "Errors are returned, not panicked",
        ),
    ])
}

fn row(rule_id: &str, path: &str, line: usize, headline: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: "medium".to_string(),
        snippet: format!("code at {path}:{line}"),
        detail: format!(
            "{headline}{}The explanation of {headline}.",
            crate::ai_audit::HEADLINE_SEP
        ),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

fn report_of(findings: Vec<Finding>) -> ScanReport {
    let mut report = crate::release_gate::test_scan_report();
    report.findings = findings;
    report.assign_site_keys();
    report
}

fn selected(ids: &[&str]) -> Vec<SelectedRule> {
    ids.iter()
        .map(|id| SelectedRule {
            id: (*id).to_string(),
            directive: String::new(),
            repos: Vec::new(),
        })
        .collect()
}

/// A model that answers with `reply` and counts how often it is asked.
struct Scripted {
    calls: AtomicUsize,
    reply: Box<dyn Fn(&LlmRequest) -> String + Send + Sync>,
}

impl Scripted {
    fn with(reply: impl Fn(&LlmRequest) -> String + Send + Sync + 'static) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            reply: Box::new(reply),
        }
    }

    /// Answers every item with `rule` when the item lists it, else null.
    fn fitting(rule: &'static str) -> Self {
        Self::with(move |req| {
            let mut items = Vec::new();
            let mut current: Option<(usize, bool)> = None;
            for line in req.prompt.lines() {
                if let Some(n) = line.strip_prefix("Item ").and_then(|n| n.parse().ok()) {
                    if let Some((n, listed)) = current.take() {
                        items.push((n, listed));
                    }
                    current = Some((n, false));
                } else if line.trim_start().starts_with(&format!("{rule}:")) {
                    if let Some(c) = current.as_mut() {
                        c.1 = true;
                    }
                }
            }
            items.extend(current);
            let items: Vec<serde_json::Value> = items
                .into_iter()
                .map(|(n, listed)| {
                    if listed {
                        serde_json::json!({"n": n, "rule": rule, "reason": "the findings are what the rule is about"})
                    } else {
                        serde_json::json!({"n": n, "rule": null, "reason": "no listed rule is about this"})
                    }
                })
                .collect();
            serde_json::json!({ "items": items }).to_string()
        })
    }

    fn garbage() -> Self {
        Self::with(|_| "I cannot sort these.".to_string())
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LlmPort for Scripted {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: (self.reply)(&req),
            model: req.model.clone(),
            backend: "stub".to_string(),
            cost_usd: Some(0.001),
            input_tokens: Some(100),
            output_tokens: Some(10),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }

    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

async fn judge(
    report: &mut ScanReport,
    llm: &Scripted,
    corpus: &RuleSet,
    selected: &[SelectedRule],
) -> FitSummary {
    fit_invented_rules(
        report,
        llm,
        &crate::cost_cap::RunControls::default(),
        Some(corpus),
        selected,
        true,
        false,
        None,
        None,
    )
    .await
}

fn decision<'a>(report: &'a ScanReport, id: &str) -> &'a RuleFitDecision {
    report
        .ledger
        .rule_fit()
        .of(id)
        .unwrap_or_else(|| panic!("a decision for {id}: {:?}", report.ledger.rule_fit()))
}

// ── Step 1: the engine's own match ─────────────────────────────────────────────────────────

/// Done-when 1: a fitting invented id maps, with its recorded reason, and no model is asked.
#[tokio::test]
async fn an_invented_id_that_names_a_library_rule_is_fitted_with_its_reason_and_no_call() {
    let mut report = report_of(vec![
        row("AI-RAW-SQL-CONCAT", "src/a.rs", 3, "SQL built from input"),
        row("AI-RAW-SQL-CONCAT", "src/b.rs", 9, "SQL built from input"),
    ]);
    let llm = Scripted::garbage();
    let summary = judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 0, "the engine settled it");
    let d = decision(&report, "AI-RAW-SQL-CONCAT");
    assert_eq!(
        (d.outcome, d.by, d.rule_id.as_str()),
        (FitOutcome::Fit, FitBy::Engine, "SEC-NO-RAW-SQL-CONCAT-1")
    );
    assert_eq!(
        d.reason,
        "invented id AI-RAW-SQL-CONCAT matches library rule SEC-NO-RAW-SQL-CONCAT-1: id words \
         {raw, sql, concat}, same category (injection)"
    );
    for f in &report.findings {
        // The row keeps its own id; the fit and its reason are recorded on it.
        assert_eq!(f.rule_id, "AI-RAW-SQL-CONCAT");
        assert_eq!(fitted_rule(f), Some("SEC-NO-RAW-SQL-CONCAT-1"));
        assert_eq!(f.captures[RULE_FIT_REASON_CAPTURE], d.reason);
        assert_eq!(f.group_path[1], "rule:SEC-NO-RAW-SQL-CONCAT-1", "{f:?}");
    }
    assert_eq!((summary.fitted_ids, summary.fitted_rows), (1, 2));
}

#[test]
fn the_engine_match_is_exact_words_only() {
    let corpus = standard_library();
    let fit = |id: &str| {
        let rows = [row(id, "src/a.rs", 1, "A finding")];
        engine_fit(&invented_ids(&rows)[0], &corpus, &[], None).map(|(rule, _)| rule)
    };
    // A problem named plainly fits the rule that forbids it, and the first word of a rule that
    // is not a stack's own may be left out. A made-up id with a forbid word goes to the judge.
    assert_eq!(
        fit("AI-RAW-SQL-CONCAT").as_deref(),
        Some("SEC-NO-RAW-SQL-CONCAT-1")
    );
    assert_eq!(fit("AI-NO-RAW-SQL-CONCAT"), None);
    assert_eq!(
        fit("AI-SEC-RAW-SQL-CONCAT").as_deref(),
        Some("SEC-NO-RAW-SQL-CONCAT-1")
    );
    assert_eq!(
        fit("AI-UNBOUNDED-QUERY").as_deref(),
        Some("ARCH-UNBOUNDED-QUERY-1")
    );
    // A polarity word on one side only can turn the meaning round: left to the judge.
    assert_eq!(fit("AI-MISSING-UNBOUNDED-QUERY"), None);
    // A subset of the words, another order, or an extra word is not a match.
    assert_eq!(fit("AI-SQL-CONCAT"), None);
    assert_eq!(fit("AI-CONCAT-SQL-RAW"), None);
    assert_eq!(fit("AI-RAW-SQL-CONCAT-IN-REPORTS"), None);
    // One word names a topic, not a rule.
    assert_eq!(fit("AI-QUERY"), None);
    // A stack's own rule keeps its first word: an error-handling finding in any language is not
    // the Rust rule.
    assert_eq!(fit("AI-ERROR-HANDLING"), None);
    assert_eq!(
        fit("AI-RUST-ERROR-HANDLING").as_deref(),
        Some("RUST-ERROR-HANDLING-1")
    );
}

/// Round 2 of #616: the engine's match never reads past polarity words that can mean the
/// opposite. `MISSING-X` is not `NO-X`; a problem named with no polarity word fits a rule that
/// forbids it, `MISSING` fits a rule that requires the thing, and anything else is the judge's.
#[test]
fn opposite_polarity_words_are_never_matched_by_name() {
    let corpus = library(&[
        (
            "ARCH-NO-RETRY-LOOP-1",
            "api-layer",
            "No unbounded retry loop",
        ),
        (
            "ARCH-REQUIRE-REQUEST-TIMEOUT-1",
            "api-layer",
            "Every outbound request has a timeout",
        ),
    ]);
    let fit = |id: &str| {
        let rows = [row(id, "src/a.rs", 1, "A finding")];
        engine_fit(&invented_ids(&rows)[0], &corpus, &[], None).map(|(rule, _)| rule)
    };
    // A problem named plainly under a rule that forbids it.
    assert_eq!(
        fit("AI-RETRY-LOOP").as_deref(),
        Some("ARCH-NO-RETRY-LOOP-1")
    );
    // A made-up id that carries a forbid word names "there is no X", which can be the opposite.
    assert_eq!(fit("AI-NO-RETRY-LOOP"), None);
    // The opposite meaning: a retry loop that is missing is not one the rule forbids.
    assert_eq!(fit("AI-MISSING-RETRY-LOOP"), None);
    assert_eq!(fit("AI-REQUIRE-RETRY-LOOP"), None);
    // A missing timeout is what the rule that requires one is about.
    assert_eq!(
        fit("AI-MISSING-REQUEST-TIMEOUT").as_deref(),
        Some("ARCH-REQUIRE-REQUEST-TIMEOUT-1")
    );
    // A timeout named plainly, or forbidden, can be the opposite of requiring one.
    assert_eq!(fit("AI-REQUEST-TIMEOUT"), None);
    assert_eq!(fit("AI-NO-REQUEST-TIMEOUT"), None);
}

/// Round 2 of #616: a stack's own rule is never matched by name from another stack, or from no
/// stack: its first word says which stack it is for.
#[test]
fn a_rule_of_another_stack_is_never_matched_by_name() {
    let corpus = library(&[
        (
            "RUST-NO-UNWRAP-IN-HANDLER-1",
            "rust",
            "No unwrap in a request handler",
        ),
        (
            "SUPABASE-NO-SERVICE-KEY-IN-BROWSER-1",
            "supabase",
            "The service key never reaches the browser",
        ),
    ]);
    let fit = |id: &str| {
        let rows = [row(id, "src/a.ts", 1, "A finding")];
        engine_fit(&invented_ids(&rows)[0], &corpus, &[], None).map(|(rule, _)| rule)
    };
    assert_eq!(fit("AI-UNWRAP-IN-HANDLER"), None, "no stack named");
    assert_eq!(fit("AI-GO-UNWRAP-IN-HANDLER"), None, "another stack");
    assert_eq!(fit("AI-SERVICE-KEY-IN-BROWSER"), None);
    assert_eq!(fit("AI-FIREBASE-SERVICE-KEY-IN-BROWSER"), None);
    assert_eq!(
        fit("AI-RUST-UNWRAP-IN-HANDLER").as_deref(),
        Some("RUST-NO-UNWRAP-IN-HANDLER-1")
    );
    assert_eq!(
        fit("AI-SUPABASE-SERVICE-KEY-IN-BROWSER").as_deref(),
        Some("SUPABASE-NO-SERVICE-KEY-IN-BROWSER-1")
    );
}

/// Round 2 of #616: the checklist is not only the selection. A rule the inspection ran in the
/// repository whatever was selected (a floor rule, on the rule ledger) is excluded from the
/// engine's match the same way, and is still offered to the judge.
#[tokio::test]
async fn a_rule_the_repository_was_checked_for_outside_the_selection_is_not_matched_by_name() {
    let mut report = report_of(vec![row(
        "AI-RAW-SQL-CONCAT",
        "src/a.rs",
        3,
        "SQL built from input",
    )]);
    report.ledger.record_rule(
        REPO,
        "SEC-NO-RAW-SQL-CONCAT-1",
        crate::scan_ledger::RuleTier::Semantic,
        true,
        None,
        4,
        0,
    );
    let corpus = standard_library();
    let id = &invented_ids(&report.findings)[0];
    assert_eq!(
        engine_fit(id, &corpus, &[], None)
            .map(|(rule, _)| rule)
            .as_deref(),
        Some("SEC-NO-RAW-SQL-CONCAT-1"),
        "the name matches"
    );
    assert_eq!(
        engine_fit(id, &corpus, &[], Some(&report.ledger)),
        None,
        "the rule ran in the repository, so the name alone does not move the finding"
    );
    let llm = Scripted::fitting("SEC-NO-RAW-SQL-CONCAT-1");
    judge(&mut report, &llm, &corpus, &[]).await;
    assert_eq!(llm.calls(), 1, "the judge was asked");
    let d = decision(&report, "AI-RAW-SQL-CONCAT");
    assert_eq!((d.outcome, d.by), (FitOutcome::Fit, FitBy::Model));
}

#[test]
fn two_library_rules_that_match_are_no_match() {
    let corpus = library(&[
        ("SEC-RAW-SQL-CONCAT-1", "universal", "One"),
        ("ARCH-RAW-SQL-CONCAT-1", "api-layer", "Two"),
    ]);
    let rows = [row("AI-RAW-SQL-CONCAT", "src/a.rs", 1, "A finding")];
    assert_eq!(
        engine_fit(&invented_ids(&rows)[0], &corpus, &[], None),
        None
    );
}

/// PO ruling on #695: a rule on the repository's checklist is offered to the judge too. The
/// engine's own match never lands on it (the finder had it in front of it), but the judge may
/// fit it, and then the rule ledger counts the finding under that rule, so the rule is never
/// "verified clean" beside a finding fitted under it.
#[tokio::test]
async fn a_checklist_rule_is_offered_to_the_judge_and_a_fit_joins_its_found_count() {
    let mut report = report_of(vec![row(
        "AI-RAW-SQL-CONCAT",
        "src/a.rs",
        3,
        "SQL built from input",
    )]);
    // The inspection checked the repository for the rule and found nothing under it.
    report.ledger.record_rule(
        REPO,
        "SEC-NO-RAW-SQL-CONCAT-1",
        crate::scan_ledger::RuleTier::Semantic,
        true,
        None,
        4,
        0,
    );
    assert_eq!(
        report.ledger.healthy_rule_ids(),
        ["SEC-NO-RAW-SQL-CONCAT-1"],
        "before the fit the rule reads clean"
    );
    let corpus = library(&[(
        "SEC-NO-RAW-SQL-CONCAT-1",
        "universal",
        "No SQL built by string concatenation",
    )]);
    let checklist = selected(&["SEC-NO-RAW-SQL-CONCAT-1"]);
    // The engine's own match does not land on a checklist rule, however exact the name.
    assert_eq!(
        engine_fit(
            &invented_ids(&report.findings)[0],
            &corpus,
            &checklist,
            None
        ),
        None
    );
    let llm = Scripted::fitting("SEC-NO-RAW-SQL-CONCAT-1");
    judge(&mut report, &llm, &corpus, &checklist).await;
    assert_eq!(llm.calls(), 1, "the checklist rule was shown to the judge");
    let d = decision(&report, "AI-RAW-SQL-CONCAT");
    assert_eq!(
        (d.outcome, d.by, d.rule_id.as_str()),
        (FitOutcome::Fit, FitBy::Model, "SEC-NO-RAW-SQL-CONCAT-1")
    );
    let entry = report
        .ledger
        .rule_in_repo("SEC-NO-RAW-SQL-CONCAT-1", REPO)
        .unwrap();
    assert_eq!(entry.findings_emitted, 1, "the rule's found count has it");
    assert!(!entry.verified_clean());
    assert!(report.ledger.healthy_rule_ids().is_empty());
    // Applying the same decisions again (a recheck) does not count the finding twice.
    let llm = Scripted::garbage();
    judge(&mut report, &llm, &corpus, &checklist).await;
    assert_eq!(llm.calls(), 0);
    assert_eq!(
        report
            .ledger
            .rule_in_repo("SEC-NO-RAW-SQL-CONCAT-1", REPO)
            .unwrap()
            .findings_emitted,
        1
    );
}

/// A fit on a rule the repository was not checked for adds no entry to the rule ledger: the
/// inspection makes no claim about that rule there.
#[tokio::test]
async fn a_fit_on_a_rule_the_repository_was_not_checked_for_adds_no_ledger_entry() {
    let mut report = report_of(vec![row(
        "AI-RAW-SQL-CONCAT",
        "src/a.rs",
        3,
        "SQL built from input",
    )]);
    let llm = Scripted::garbage();
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(
        fitted_rule(&report.findings[0]),
        Some("SEC-NO-RAW-SQL-CONCAT-1")
    );
    assert!(report
        .ledger
        .rule_in_repo("SEC-NO-RAW-SQL-CONCAT-1", REPO)
        .is_none());
}

#[test]
fn a_rule_of_another_category_a_rule_a_row_left_and_an_unassessable_rule_are_not_fitted() {
    let corpus = standard_library();
    // The rows' calibration category disagrees with the rule's.
    let mut other = row("AI-RAW-SQL-CONCAT", "src/a.rs", 1, "A finding");
    other.category = Some("secret-exposure".to_string());
    assert_eq!(
        engine_fit(&invented_ids(&[other])[0], &corpus, &[], None),
        None
    );
    // A row was cited to the rule and moved off it.
    let mut left = row("AI-RAW-SQL-CONCAT", "src/a.rs", 1, "A finding");
    left.captures.insert(
        crate::ai_audit::agent_finder::reply::FINDER_RULES_CAPTURE.to_string(),
        "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
    );
    assert_eq!(
        engine_fit(&invented_ids(&[left])[0], &corpus, &[], None),
        None
    );
    // A rule the scan cannot assess.
    let mut set = RuleSet::default();
    let mut rule = camerata_rules::bare_rule("PROC-COMMIT-MESSAGE-STYLE-1", "process");
    rule.inspectable = Some(false);
    set.push(rule);
    let rows = [row("AI-COMMIT-MESSAGE-STYLE", "src/a.rs", 1, "A finding")];
    assert_eq!(engine_fit(&invented_ids(&rows)[0], &set, &[], None), None);
}

#[test]
fn an_id_the_engine_writes_itself_is_neither_fitted_nor_a_candidate() {
    assert!(!is_invented_id("AI-OPEN-QUESTION"));
    assert!(!is_invented_id("SEC-NO-RAW-SQL-CONCAT-1"));
    assert!(is_invented_id("AI-RAW-SQL-CONCAT"));
    let report = report_of(vec![row("AI-OPEN-QUESTION", "src/a.rs", 1, "A question")]);
    assert!(RuleCandidateList::of(&report).candidates.is_empty());
}

/// The list is what the engine knows of the library where the library isn't at hand: every library
/// rule with an `AI-` id is on it, and nothing else is.
#[tokio::test]
async fn the_list_of_ai_ids_is_the_library_s() {
    let corpus = camerata_rules::load_corpus(&camerata_rules::corpus_path())
        .await
        .expect("the shipped library loads");
    let mut library: Vec<&str> = corpus
        .iter()
        .map(|r| r.id_str())
        .filter(|id| id.starts_with("AI-"))
        .collect();
    library.sort_unstable();
    let mut listed = LIBRARY_AI_IDS.to_vec();
    listed.sort_unstable();
    assert_eq!(listed, library);
    for rule in corpus.iter() {
        assert!(!names_no_library_rule(rule.id_str()), "{}", rule.id_str());
        assert_eq!(unmarked_rule_id(rule.id_str()), rule.id_str());
        // The mark before a library rule comes off, and only the mark.
        let marked = format!("AI-{}", rule.id_str());
        assert!(names_no_library_rule(&marked), "{marked}");
        assert_eq!(unmarked_rule_id(&marked), rule.id_str());
    }
}

#[test]
fn the_mark_comes_off_a_made_up_name_and_the_engine_s_own_id() {
    assert!(names_no_library_rule("AI-OPEN-QUESTION"));
    assert!(names_no_library_rule("AI-APP-SEARCH-SCOPED-2"));
    assert_eq!(unmarked_rule_id("AI-OPEN-QUESTION"), "OPEN-QUESTION");
    assert_eq!(unmarked_rule_id("AI-RETRY-STORM"), "RETRY-STORM");
    assert_eq!(unmarked_rule_id("AI-AI-RETRY-STORM"), "RETRY-STORM");
    assert_eq!(unmarked_rule_id("AI-"), "");
}

// ── No fit stays separate ──────────────────────────────────────────────────────────────────

/// Done-when 2 and 3: an unmatched id stays exactly where it was and is on the candidate list,
/// and two look-alike invented ids are never merged with each other.
#[tokio::test]
async fn unmatched_ids_stay_as_found_are_listed_as_candidates_and_never_merge() {
    let rows = vec![
        row("AI-TENANT-LEAK", "src/a.rs", 3, "Tenant id is not checked"),
        row("AI-TENANT-LEAKS", "src/b.rs", 9, "Tenant id is not checked"),
        row("AI-TENANT-LEAK", "src/c.rs", 5, "Tenant id is not checked"),
    ];
    let before = report_of(rows.clone());
    let mut report = report_of(rows);
    let llm = Scripted::fitting("SEC-NO-RAW-SQL-CONCAT-1");
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 0, "no library rule shares a word with them");
    // Every row is where it was: same place in the tree, same Fixes, no fit recorded.
    for (was, now) in before.findings.iter().zip(&report.findings) {
        assert_eq!(was.group_path, now.group_path);
        assert_eq!(was.site_key, now.site_key);
        assert_eq!(fitted_rule(now), None);
    }
    assert_eq!(
        before.tree.as_ref().unwrap().fixes,
        report.tree.as_ref().unwrap().fixes
    );
    // The two look-alike ids are two families and two candidates.
    let tools = crate::review_tree::ToolMap::builtin();
    assert_ne!(
        crate::review_tree::family_of(&report.findings[0], &tools),
        crate::review_tree::family_of(&report.findings[1], &tools)
    );
    let list = RuleCandidateList::of(&report);
    let listed: Vec<(&str, usize, &str)> = list
        .candidates
        .iter()
        .map(|c| (c.invented_id.as_str(), c.rows, c.status.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("AI-TENANT-LEAK", 2, STATUS_NO_FIT),
            ("AI-TENANT-LEAKS", 1, STATUS_NO_FIT)
        ]
    );
    assert_eq!(list.candidates[0].repos, [REPO]);
    assert_eq!(list.candidates[0].description, "Tenant id is not checked");
    assert!(list.fitted.is_empty());
}

/// Done-when 3, stated on the tree: after rule fit, a row shares a rule node or a Fix rule with a
/// row of another id only through a library rule.
#[tokio::test]
async fn no_row_is_grouped_with_another_id_without_a_library_rule() {
    let mut report = report_of(vec![
        row("AI-RAW-SQL-CONCAT", "src/a.rs", 3, "SQL built from input"),
        row("AI-TENANT-LEAK", "src/b.rs", 9, "Tenant id is not checked"),
        row("AI-TENANT-LEAKS", "src/c.rs", 5, "Tenant id is not checked"),
        row(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "src/d.rs",
            7,
            "SQL built from input",
        ),
    ]);
    let llm = Scripted::garbage();
    judge(&mut report, &llm, &standard_library(), &[]).await;
    let tools = crate::review_tree::ToolMap::builtin();
    let family = |i: usize| crate::review_tree::family_of(&report.findings[i], &tools);
    assert_eq!(
        family(0),
        family(3),
        "the fitted row joins its library rule"
    );
    assert_eq!(family(0), "SEC-NO-RAW-SQL-CONCAT-1");
    assert_eq!(family(1), "ai:AI-TENANT-LEAK");
    assert_eq!(family(2), "ai:AI-TENANT-LEAKS");
    // A Fix lists the library rule for the fitted row, never its invented id.
    let tree = report.tree.as_ref().unwrap();
    let fix_of_fitted = tree
        .fixes
        .iter()
        .find(|fx| fx.places.iter().any(|p| p.path == "src/a.rs"))
        .expect("the fitted row is in a Fix");
    assert_eq!(fix_of_fitted.rules, ["SEC-NO-RAW-SQL-CONCAT-1"]);
    assert!(
        fix_of_fitted.places.iter().any(|p| p.path == "src/d.rs"),
        "it groups with the library rule's own row: {fix_of_fitted:?}"
    );
    assert!(tree.fix_merge_block().is_integral());
    assert_eq!(report.findings.len(), 4, "no row was merged away");
}

// ── Step 2: the judge ──────────────────────────────────────────────────────────────────────

fn judged_rows() -> Vec<Finding> {
    vec![
        row(
            "AI-PAGINATION-ABSENT",
            "src/list.rs",
            12,
            "The list query returns every row",
        ),
        row(
            "AI-QUERY-LOGGING-NOISE",
            "src/log.rs",
            4,
            "Each query is logged twice",
        ),
    ]
}

/// The judge's fit is recorded with its reason, model and effort; its no fit is a rule candidate.
#[tokio::test]
async fn the_judge_fits_what_the_engine_could_not_and_records_reason_model_and_effort() {
    let mut report = report_of(judged_rows());
    let llm = Scripted::with(|req| {
        assert!(super::judge::is_judge_request(req));
        assert_eq!(req.effort.as_deref(), Some("medium"));
        // Item 1 is AI-PAGINATION-ABSENT (ids are asked in order); item 2 the logging one.
        serde_json::json!({"items": [
            {"n": 1, "rule": "ARCH-UNBOUNDED-QUERY-1", "reason": "a list query with no limit is what the rule describes"},
            {"n": 2, "rule": null, "reason": "the rule is about limits, not logging"},
        ]})
        .to_string()
    });
    let summary = judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 1, "two ids, one call");
    assert_eq!(summary.calls, 1);
    let fit = decision(&report, "AI-PAGINATION-ABSENT");
    assert_eq!(
        (fit.outcome, fit.by, fit.rule_id.as_str()),
        (FitOutcome::Fit, FitBy::Model, "ARCH-UNBOUNDED-QUERY-1")
    );
    assert_eq!(
        fit.reason,
        "a list query with no limit is what the rule describes"
    );
    assert_eq!(fit.model, "claude-sonnet-5-5");
    assert_eq!(fit.effort, "medium");
    let none = decision(&report, "AI-QUERY-LOGGING-NOISE");
    assert_eq!((none.outcome, none.by), (FitOutcome::NoFit, FitBy::Model));
    let block = report.ledger.rule_fit();
    assert_eq!(
        (block.calls, block.model.as_str(), block.effort.as_str()),
        (1, "claude-sonnet-5-5", "medium")
    );
    let moved = report
        .findings
        .iter()
        .find(|f| f.rule_id == "AI-PAGINATION-ABSENT")
        .unwrap();
    assert_eq!(moved.group_path[1], "rule:ARCH-UNBOUNDED-QUERY-1");
    assert_eq!(moved.captures[RULE_FIT_REASON_CAPTURE], fit.reason);
    let list = RuleCandidateList::of(&report);
    assert_eq!(list.candidates.len(), 1);
    assert_eq!(list.candidates[0].invented_id, "AI-QUERY-LOGGING-NOISE");
    assert_eq!(list.candidates[0].status, STATUS_NO_FIT);
    assert_eq!(list.fitted[0].decided_by, "claude-sonnet-5-5");
    // The stage's spend is on the run, under its own stage, and failed no part of it.
    assert!(report.ledger.stage_telemetry().is_some_and(|t| t
        .stages
        .iter()
        .any(|s| s.stage == crate::stage_telemetry::Stage::RuleFit)));
    assert!(report.failed_passes.is_empty());
}

/// #584: the judge's calls join the run's record of model stages, the one the client list reads,
/// beside the scan's own stages.
#[tokio::test]
async fn the_judge_adds_its_model_to_the_runs_model_stages() {
    let mut report = report_of(judged_rows());
    let scan = crate::stage_models::RecordedStageModels::from_telemetry(&{
        let meter = crate::stage_telemetry::StageMeter::default();
        meter.record(
            crate::stage_telemetry::Stage::ScanPass,
            &LlmResponse {
                reported_model: None,
                cli_cost_usd: None,
                elapsed_ms: Some(10),
                text: String::new(),
                model: "claude-opus-5-5".to_string(),
                backend: "api".to_string(),
                cost_usd: Some(0.01),
                input_tokens: Some(100),
                output_tokens: Some(10),
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                or_cache_discount: None,
                truncated: false,
            },
        );
        meter.snapshot(400)
    });
    report.ledger.record_model_stages(scan);
    let llm = Scripted::fitting("ARCH-UNBOUNDED-QUERY-1");
    judge(&mut report, &llm, &standard_library(), &[]).await;
    let recorded = report.ledger.model_stages().expect("the run's record");
    assert!(!recorded.partial);
    let fit = recorded
        .stage(crate::stage_telemetry::Stage::RuleFit)
        .expect("the rule fit judge is recorded");
    assert_eq!(fit.models.get("claude-sonnet-5-5").copied(), Some(1));
    assert!(recorded
        .stage(crate::stage_telemetry::Stage::ScanPass)
        .is_some());
}

/// A run saved before the record existed gets a partial one, holding the judge's stage.
#[tokio::test]
async fn the_judge_on_an_older_run_starts_a_partial_record() {
    let mut report = report_of(judged_rows());
    assert!(report.ledger.model_stages().is_none());
    let llm = Scripted::fitting("ARCH-UNBOUNDED-QUERY-1");
    judge(&mut report, &llm, &standard_library(), &[]).await;
    let recorded = report.ledger.model_stages().expect("a partial record");
    assert!(recorded.partial);
    assert_eq!(
        recorded
            .stage(crate::stage_telemetry::Stage::RuleFit)
            .map(|s| s.models.get("claude-sonnet-5-5").copied()),
        Some(Some(1))
    );
}

/// Recorded decisions, a no fit included, are reused: a second run asks nothing.
#[tokio::test]
async fn recorded_decisions_are_reused_with_zero_calls() {
    let mut report = report_of(judged_rows());
    let llm = Scripted::fitting("ARCH-UNBOUNDED-QUERY-1");
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 1);
    let recorded = report.ledger.rule_fit().clone();
    // The run is saved and read back, as a recheck reads it.
    let mut again: ScanReport =
        serde_json::from_value(serde_json::to_value(&report).unwrap()).unwrap();
    let llm = Scripted::garbage();
    let summary = judge(&mut again, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 0, "every id already has a decision");
    assert_eq!(summary.calls, 0);
    assert_eq!(again.ledger.rule_fit(), &recorded);
    assert!(again
        .findings
        .iter()
        .any(|f| fitted_rule(f) == Some("ARCH-UNBOUNDED-QUERY-1")));
}

/// The failure path: an unreadable reply leaves the ids not judged (never guessed), the run is
/// not failed, the candidate list says so, and a later run asks again.
#[tokio::test]
async fn a_failed_judge_call_leaves_its_ids_not_judged_and_a_later_run_retries() {
    let mut report = report_of(judged_rows());
    let before: Vec<Vec<String>> = report
        .findings
        .iter()
        .map(|f| f.group_path.clone())
        .collect();
    let llm = Scripted::garbage();
    let summary = judge(&mut report, &llm, &standard_library(), &[]).await;
    assert!(llm.calls() >= 1, "it was asked");
    assert_eq!(summary.not_judged_ids, 2);
    for id in ["AI-PAGINATION-ABSENT", "AI-QUERY-LOGGING-NOISE"] {
        let d = decision(&report, id);
        assert_eq!(d.outcome, FitOutcome::NotJudged, "{d:?}");
        assert!(!d.is_settled());
        assert!(d.rule_id.is_empty(), "never guessed: {d:?}");
    }
    let after: Vec<Vec<String>> = report
        .findings
        .iter()
        .map(|f| f.group_path.clone())
        .collect();
    assert_eq!(before, after, "the rows stay as found");
    assert!(report.findings.iter().all(|f| fitted_rule(f).is_none()));
    // PO ruling on #695: the failed call is a failed part, so the run is incomplete and a client
    // export is refused, like any other failed part. One operator note says what happened.
    let failed: Vec<_> = report
        .failed_passes
        .iter()
        .filter(|f| super::judge::is_failed_pass(f))
        .collect();
    assert_eq!(failed.len(), 1, "{:?}", report.failed_passes);
    assert!(
        failed[0]
            .reason
            .starts_with("2 finder-named id(s) were not judged against the rule library"),
        "{:?}",
        failed[0]
    );
    assert!(!report.incomplete_reasons().is_empty(), "the run is held");
    assert!(report
        .ledger
        .runner_notes()
        .iter()
        .any(|n| n.contains("2 finder-named id(s) not judged")));
    let list = RuleCandidateList::of(&report);
    assert!(list
        .candidates
        .iter()
        .all(|c| c.status == STATUS_NOT_JUDGED));
    assert_eq!(list.candidates.len(), 2);
    // A later run asks again, about those ids only, and this time the judge answers: the failed
    // part is gone and the run is whole.
    let llm = Scripted::fitting("ARCH-UNBOUNDED-QUERY-1");
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 1);
    assert_eq!(
        decision(&report, "AI-PAGINATION-ABSENT").outcome,
        FitOutcome::Fit
    );
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
    assert!(report.incomplete_reasons().is_empty());
}

/// #712: the hold names the way on that fits the kind of run. A command line run is rechecked
/// with `--recheck-saved`, which refuses an app run; an app run is resumed from the app, which asks
/// the judge again and shows its estimate first.
#[tokio::test]
async fn the_hold_names_the_remedy_of_its_kind_of_run() {
    let held = |app: bool| async move {
        let mut report = report_of(judged_rows());
        judge(&mut report, &Scripted::garbage(), &standard_library(), &[]).await;
        if app {
            mark_app_run(&mut report);
        }
        let reasons = report.incomplete_reasons();
        reasons
            .into_iter()
            .find(|r| r.contains(HOLD_REASON_WORDS))
            .expect("the ids not judged hold the run")
    };
    let cli = held(false).await;
    assert!(
        cli.contains("camerata inspect --recheck-saved <RUN> --judge-rule-fits"),
        "{cli}"
    );
    assert!(!cli.contains("Run what remains"), "{cli}");
    let app = held(true).await;
    assert!(
        app.contains("resume this inspection from the app (Run what remains)"),
        "{app}"
    );
    assert!(app.contains("asks the judge again for them"), "{app}");
    assert!(app.contains("shows its estimate before it runs"), "{app}");
    assert!(
        !app.contains("--recheck-saved") && !app.contains("camerata inspect"),
        "{app}"
    );
    assert_eq!(
        hold_reason(1),
        hold_reason_for(1, false),
        "the plain function is the command line's"
    );
}

/// #712, at the stage: an app run with ids not judged is resumed (the stage asks again), and ends
/// with the hold cleared and every id judged.
#[tokio::test]
async fn a_resumed_app_run_ends_with_the_hold_cleared_and_every_id_judged() {
    let mut report = report_of(judged_rows());
    judge(&mut report, &Scripted::garbage(), &standard_library(), &[]).await;
    mark_app_run(&mut report);
    assert_eq!(report.ledger.rule_fit().tally().2, 2);
    assert!(report
        .incomplete_reasons()
        .iter()
        .any(|r| r.contains("Run what remains")));
    let llm = Scripted::fitting("ARCH-UNBOUNDED-QUERY-1");
    judge(&mut report, &llm, &standard_library(), &[]).await;
    mark_app_run(&mut report);
    assert_eq!(llm.calls(), 1, "the resume asks the judge again");
    assert!(not_judged_ids(&report).is_empty());
    assert_eq!(report.ledger.rule_fit().tally().2, 0);
    assert!(
        report.incomplete_reasons().is_empty(),
        "{:?}",
        report.incomplete_reasons()
    );
}

/// Only the ids a failed call left are asked again: an id with an answer is never re-asked.
#[tokio::test]
async fn a_retry_asks_only_about_the_ids_left_not_judged() {
    // Twelve ids are two calls. The first call is answered, the second is not.
    let rows: Vec<Finding> = (0..12)
        .map(|n| {
            row(
                &format!("AI-QUERY-SHAPE-{}", (b'A' + n as u8) as char),
                &format!("src/q{n}.rs"),
                1,
                "A query problem",
            )
        })
        .collect();
    let mut report = report_of(rows);
    let none = Scripted::fitting("NO-SUCH-RULE-1");
    let llm = Scripted::with(move |req| {
        if req.prompt.contains("AI-QUERY-SHAPE-K") {
            "I cannot sort these.".to_string()
        } else {
            (none.reply)(req)
        }
    });
    let summary = judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!((summary.no_fit_ids, summary.not_judged_ids), (10, 2));
    assert_eq!(
        report
            .failed_passes
            .iter()
            .filter(|f| super::judge::is_failed_pass(f))
            .count(),
        1
    );
    let asked = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let seen = asked.clone();
    let none = Scripted::fitting("NO-SUCH-RULE-1");
    let llm = Scripted::with(move |req| {
        seen.lock().unwrap().push_str(&req.prompt);
        (none.reply)(req)
    });
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 1, "one call for the two ids left");
    let asked = asked.lock().unwrap();
    assert!(asked.contains("AI-QUERY-SHAPE-K") && asked.contains("AI-QUERY-SHAPE-L"));
    assert!(
        !asked.contains("AI-QUERY-SHAPE-A"),
        "an answered id is not re-asked"
    );
    assert_eq!(report.ledger.rule_fit().tally(), (0, 12, 0));
    assert!(report.failed_passes.is_empty());
}

/// A reply naming a rule the item was not shown is turned down, not used.
#[tokio::test]
async fn a_rule_the_item_was_not_shown_is_never_accepted() {
    let mut report = report_of(judged_rows());
    let llm = Scripted::with(|_| {
        serde_json::json!({"items": [
            {"n": 1, "rule": "SEC-SOMETHING-ELSE-1", "reason": "close enough"},
            {"n": 2, "rule": null, "reason": "none"},
        ]})
        .to_string()
    });
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 2, "asked once more, naming the reason");
    assert_eq!(
        decision(&report, "AI-PAGINATION-ABSENT").outcome,
        FitOutcome::NotJudged
    );
    assert!(report.findings.iter().all(|f| fitted_rule(f).is_none()));
}

/// Ten ids a call: 23 undecided ids are three calls, and 1,000 are 100.
#[tokio::test]
async fn ids_are_asked_ten_to_a_call() {
    assert_eq!(IDS_PER_CALL, 10);
    assert_eq!(expected_calls(0), 0);
    assert_eq!(expected_calls(23), 3);
    assert_eq!(expected_calls(1_000), 100);
    let rows: Vec<Finding> = (0..23)
        .map(|n| {
            row(
                &format!("AI-QUERY-SHAPE-{}", (b'A' + n as u8) as char),
                &format!("src/q{n}.rs"),
                1,
                "A query problem",
            )
        })
        .collect();
    let mut report = report_of(rows);
    let llm = Scripted::fitting("NO-SUCH-RULE-1");
    let summary = judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(llm.calls(), 3);
    assert_eq!((summary.calls, summary.no_fit_ids), (3, 23));
}

/// A rerun never asks a model: with no stored reply the ids are not judged and nothing is sent.
#[tokio::test]
async fn a_rerun_sends_nothing_and_leaves_the_ids_not_judged() {
    let mut report = report_of(judged_rows());
    let llm = Scripted::fitting("ARCH-UNBOUNDED-QUERY-1");
    crate::checkpoint::with_rerun_scope(true, judge(&mut report, &llm, &standard_library(), &[]))
        .await;
    assert_eq!(llm.calls(), 0);
    assert_eq!(
        decision(&report, "AI-PAGINATION-ABSENT").outcome,
        FitOutcome::NotJudged
    );
    // Nothing was asked, so no call failed and there is no failed part.
    assert!(report.failed_passes.is_empty());
    // The ids left not judged still hold the run (round 2 of #616, PO ruling 1 on #695), and the
    // reason names the way on.
    let reasons = report.incomplete_reasons();
    assert!(
        reasons
            .iter()
            .any(|r| r.contains(HOLD_REASON_WORDS) && r.contains("--judge-rule-fits")),
        "{reasons:?}"
    );
}

/// A spend limit already reached stops the stage before any call; the ids are not judged.
#[tokio::test]
async fn a_spend_limit_already_reached_asks_nothing() {
    let mut report = report_of(judged_rows());
    let llm = Scripted::fitting("ARCH-UNBOUNDED-QUERY-1");
    let controls = crate::cost_cap::RunControls {
        max_cost_usd: Some(1.0),
        stored_spend_usd: 5.0,
        ..crate::cost_cap::RunControls::default()
    };
    fit_invented_rules(
        &mut report,
        &llm,
        &controls,
        Some(&standard_library()),
        &[],
        true,
        false,
        None,
        None,
    )
    .await;
    assert_eq!(llm.calls(), 0);
    let d = decision(&report, "AI-PAGINATION-ABSENT");
    assert_eq!(d.outcome, FitOutcome::NotJudged);
    assert!(d.reason.contains("did not run"), "{d:?}");
    // The stage did not run: a part of the run the limit stopped, like any other.
    let failed = &report.failed_passes;
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].class, crate::ai_audit::FailureClass::SpendLimit);
    assert!(!report.incomplete_reasons().is_empty());
}

// ── Older runs, and the model setting ──────────────────────────────────────────────────────

/// A report saved before rule fit existed reads as it was: no block, no capture, and the engine
/// step with no library changes nothing. Its invented ids are candidates marked not judged.
#[test]
fn a_report_saved_before_rule_fit_loads_and_is_unchanged_without_a_library() {
    let saved = report_of(vec![row(
        "AI-RAW-SQL-CONCAT",
        "src/a.rs",
        3,
        "SQL built from input",
    )]);
    let json = serde_json::to_value(&saved).unwrap();
    assert!(
        json["ledger"].get("rule_fit").is_none(),
        "a ledger with no decisions is written as it always was"
    );
    let mut loaded: ScanReport = serde_json::from_value(json.clone()).unwrap();
    let left = fit_without_judge(&mut loaded, None, &[], "not asked");
    assert!(left.is_empty());
    assert_eq!(serde_json::to_value(&loaded).unwrap(), json);
    let list = RuleCandidateList::of(&loaded);
    assert_eq!(list.candidates[0].status, STATUS_NOT_JUDGED);
}

/// The engine step alone (a recheck without the judge flag): fits what it can, records the rest
/// as not judged, and says how many the judge would be asked about.
#[test]
fn without_the_judge_the_engine_step_and_recorded_decisions_are_applied() {
    let mut rows = judged_rows();
    rows.push(row(
        "AI-RAW-SQL-CONCAT",
        "src/a.rs",
        3,
        "SQL built from input",
    ));
    let mut report = report_of(rows);
    let left = fit_without_judge(&mut report, Some(&standard_library()), &[], "not asked");
    assert_eq!(left.len(), 2);
    assert_eq!(report.ledger.rule_fit().tally(), (1, 0, 2));
    assert_eq!(
        decision(&report, "AI-PAGINATION-ABSENT").reason,
        "not asked"
    );
    // Not asked is not a failed call: nothing holds the run.
    assert!(report.failed_passes.is_empty());
    assert!(report
        .findings
        .iter()
        .any(|f| fitted_rule(f) == Some("SEC-NO-RAW-SQL-CONCAT-1")));
}

#[test]
fn the_model_is_the_project_setting_or_the_flag_else_sonnet_5_5() {
    use camerata_api_types::project::{ReviewSettings, RULE_FIT_DEFAULT_MODEL};
    assert_eq!(RULE_FIT_DEFAULT_MODEL, "claude-sonnet-5-5");
    let mut controls = crate::cost_cap::RunControls::default();
    assert_eq!(controls.rule_fit_model_for(), "claude-sonnet-5-5");
    // The project's setting fills a run that names none; a flag wins over the project.
    let project = ReviewSettings {
        rule_fit_model: "claude-opus-5-5".to_string(),
        ..ReviewSettings::default()
    };
    controls.fill_models_from_project(&project);
    assert_eq!(controls.rule_fit_model_for(), "claude-opus-5-5");
    let mut flagged = crate::cost_cap::RunControls::default();
    flagged.review.rule_fit_model = "claude-haiku-5-5".to_string();
    flagged.fill_models_from_project(&project);
    assert_eq!(flagged.rule_fit_model_for(), "claude-haiku-5-5");
    // A project file written before the setting existed loads it empty.
    let old: ReviewSettings = serde_json::from_str("{}").unwrap();
    assert!(old.rule_fit_model.is_empty());
    // The run's models, as priced and printed, name the judge.
    let models = crate::cost_cap::models_the_run_will_use(None, None, false, &[], &flagged);
    assert!(models
        .iter()
        .any(|(roles, model)| roles.contains("the rule fit judge") && model == "claude-haiku-5-5"));
}

/// The candidate file is written beside the saved report, from the same report.
#[test]
fn saving_the_report_writes_the_rule_candidate_list_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let report = report_of(vec![row(
        "AI-TENANT-LEAK",
        "src/a.rs",
        3,
        "Tenant id is not checked",
    )]);
    let path = dir.path().join(crate::run_store::REPORT_FILE);
    crate::run_store::write_report(&path, &report.seal()).unwrap();
    let list: RuleCandidateList =
        serde_json::from_slice(&std::fs::read(dir.path().join(CANDIDATES_FILE)).unwrap()).unwrap();
    assert_eq!(list.kind, CANDIDATES_KIND);
    assert_eq!(list.candidates[0].invented_id, "AI-TENANT-LEAK");
    let text = list.render();
    assert!(text.contains("AI-TENANT-LEAK  [not judged]  1 finding(s) in acme/portal"));
    assert!(text.contains("Tenant id is not checked"));
}

/// PO ruling on #695: the rule fit model is pinned at the start of the run, like the clone
/// judge's, and a resume or a recheck asks on the pinned model whatever is named now.
#[test]
fn the_rule_fit_model_is_pinned_at_the_start_and_held_on_a_resume() {
    use crate::run_store::engine_pin::EnginePin;
    let mut started = crate::cost_cap::RunControls::default();
    started.review.rule_fit_model = "claude-opus-5-5".to_string();
    let pin = EnginePin::for_run(None, &started);
    assert_eq!(pin.rule_fit_model, "claude-opus-5-5");
    // The project now names another model: the run stays on the one it started with.
    let mut now = crate::cost_cap::RunControls::default();
    now.review.rule_fit_model = "claude-haiku-5-5".to_string();
    let note = pin.hold_rule_fit_model(&mut now).expect("a note");
    assert_eq!(now.rule_fit_model_for(), "claude-opus-5-5");
    assert!(
        note.contains("stays on claude-opus-5-5") && note.contains("not claude-haiku-5-5"),
        "{note}"
    );
    // The same model: nothing to say.
    let mut same = started;
    assert_eq!(pin.hold_rule_fit_model(&mut same), None);
    // A run that named none started on the default, and holds it against a later setting.
    let default_pin = EnginePin::for_run(None, &crate::cost_cap::RunControls::default());
    assert_eq!(default_pin.rule_fit_model, "claude-sonnet-5-5");
    let mut unset = crate::cost_cap::RunControls::default();
    assert_eq!(default_pin.hold_rule_fit_model(&mut unset), None);
    assert_eq!(unset.rule_fit_model_for(), "claude-sonnet-5-5");
    // A pin saved before rule fit existed reads with no model and holds nothing.
    let mut old = serde_json::to_value(&pin).unwrap();
    old.as_object_mut().unwrap().remove("rule_fit_model");
    let old: EnginePin = serde_json::from_value(old).unwrap();
    assert!(old.rule_fit_model.is_empty());
    let mut later = crate::cost_cap::RunControls::default();
    later.review.rule_fit_model = "claude-haiku-5-5".to_string();
    assert_eq!(old.hold_rule_fit_model(&mut later), None);
    assert_eq!(later.rule_fit_model_for(), "claude-haiku-5-5");
}

/// A made-up id with a forbid or require word names a problem, so `NO-X` or `USE-X` can be the
/// opposite of the library rule with the same words: it always goes to the judge by name match.
#[test]
fn a_made_up_id_with_a_forbid_or_require_word_goes_to_the_judge_even_with_identical_words() {
    let corpus = library(&[
        (
            "ARCH-NO-RETRY-LOOP-1",
            "api-layer",
            "No unbounded retry loop",
        ),
        (
            "ARCH-USE-CONNECTION-POOL-1",
            "api-layer",
            "Use a connection pool",
        ),
    ]);
    let fit = |id: &str| {
        let rows = [row(id, "src/a.rs", 1, "A finding")];
        engine_fit(&invented_ids(&rows)[0], &corpus, &[], None).map(|(rule, _)| rule)
    };
    assert_eq!(fit("AI-NO-RETRY-LOOP"), None);
    assert_eq!(fit("AI-USE-CONNECTION-POOL"), None);
}
