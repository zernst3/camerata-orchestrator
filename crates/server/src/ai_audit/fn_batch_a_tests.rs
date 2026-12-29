//! False-negative audit, batch A (the AI tier): every place a real finding could be dropped,
//! downgraded or hidden now reports it with a disclosed note. One section per item (H1, H2, H5,
//! H7, M1, M2, M3, M4, M5, M6, M7). No network: every model is a scripted stub.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::*;
use crate::llm::{LlmPort, LlmRequest, LlmResponse};

const REPO: &str = "acme/widgets";
const REPO_MAP: &str = "REPO MAP:\na.rs: fn a()\n";

/// One complete finding followed by one that the output limit cut off mid-object.
const CUT_OFF: &str = r#"{"findings":[{"path":"a.rs","line":3,"severity":"high","rule":"RULE-0","title":"Complete one","code":"let a = 1;","detail":"d { with \"braces\" }"},{"path":"b.rs","li"#;
/// A cut-off reply with no complete finding at all.
const CUT_OFF_EMPTY: &str = r#"{"findings":[{"path":"a.rs","line":3,"sever"#;
const TWO_COMPLETE_ONE_CUT: &str = r#"```json
{"findings":[
 {"path":"a.rs","line":1,"severity":"low","rule":"RULE-0","title":"One","code":"x = 1","detail":"first"},
 {"path":"a.rs","line":2,"severity":"critical","rule":"RULE-0","title":"Two","code":"y = {2}","detail":"second \" quote"},
 {"path":"a.rs","line":3,"severity":"high","rule":"RULE-0","title":"Thr"#;

/// Answers each call with the next scripted reply; the last reply repeats once the script runs
/// out.
struct ScriptedLlm {
    replies: Mutex<Vec<(String, bool)>>,
    calls: AtomicUsize,
    /// The `max_tokens` of every request, in order.
    caps: Mutex<Vec<u32>>,
}

impl ScriptedLlm {
    fn new(replies: &[(&str, bool)]) -> Self {
        Self {
            replies: Mutex::new(replies.iter().map(|(t, c)| (t.to_string(), *c)).collect()),
            calls: AtomicUsize::new(0),
            caps: Mutex::new(Vec::new()),
        }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn response(text: &str, truncated: bool) -> LlmResponse {
    LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: text.to_string(),
        model: "stub".to_string(),
        backend: "api".to_string(),
        cost_usd: Some(0.01),
        input_tokens: Some(1_000),
        output_tokens: Some(100),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated,
    }
}

#[async_trait::async_trait]
impl LlmPort for ScriptedLlm {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.caps.lock().unwrap().push(req.max_tokens);
        let mut replies = self.replies.lock().unwrap();
        let (text, truncated) = if replies.len() > 1 {
            replies.remove(0)
        } else {
            replies[0].clone()
        };
        Ok(response(&text, truncated))
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

async fn scan(llm: &ScriptedLlm, n_files: usize) -> PassesOut {
    let files: Vec<(String, String)> = (0..n_files)
        .map(|i| (format!("f{i}.rs"), format!("fn f{i}() {{}}")))
        .collect();
    let chunks: Vec<&[(String, String)]> = vec![files.as_slice()];
    let rules = vec![("RULE-0".to_string(), "rule zero".to_string())];
    let batches: Vec<&[(String, String)]> = vec![rules.as_slice()];
    let adopted: std::collections::HashSet<String> = ["RULE-0".to_string()].into();
    run_passes(
        llm,
        REPO,
        &RepoMap::whole_text(REPO_MAP),
        &crate::prompt_frame::FrameNonce::generate(),
        &adopted,
        None,
        None,
        None,
        &chunks,
        None,
        &batches,
        1,
        "pass",
        "fna",
        None,
        false,
    )
    .await
}

fn adopted() -> std::collections::HashSet<String> {
    ["RULE-0".to_string()].into()
}

fn finding(rule: &str, sev: &str, detail: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: "src/h.rs".to_string(),
        line: 3,
        rule_id: rule.to_string(),
        severity: sev.to_string(),
        snippet: "db.get(invoice_id)".to_string(),
        detail: detail.to_string(),
        ..Finding::default()
    }
}

fn adjustments(f: &Finding) -> Vec<String> {
    crate::severity_bounds::recorded_adjustments(f)
}

// ── H1: a reply still cut off after the retry ───────────────────────────────────────────────

#[test]
fn salvage_returns_every_complete_finding_and_stops_at_the_cut() {
    let (f, _p) = salvage_complete_findings(REPO, TWO_COMPLETE_ONE_CUT, &adopted());
    assert_eq!(f.len(), 2, "{f:?}");
    assert_eq!(f[0].severity, "low");
    assert_eq!(f[1].severity, "critical");
    // Braces and quotes inside a string value do not end an object early.
    assert!(f[1].snippet.contains("{2}"), "{}", f[1].snippet);
    assert!(f[1].detail.contains("second \" quote"), "{}", f[1].detail);
}

#[test]
fn salvage_of_a_reply_with_no_complete_finding_is_empty_not_a_panic() {
    assert!(salvage_complete_findings(REPO, CUT_OFF_EMPTY, &adopted())
        .0
        .is_empty());
    assert!(
        salvage_complete_findings(REPO, "no json at all", &adopted())
            .0
            .is_empty()
    );
    assert!(
        salvage_complete_findings(REPO, "{\"findings\": [", &adopted())
            .0
            .is_empty()
    );
}

/// A request whose reply is cut off every time is sent exactly twice: the first send and the
/// retry at a raised cap. The end-of-run second try would be a third send of the retry's own
/// request, paid for again; a content failure does not get it.
#[tokio::test]
async fn a_pass_cut_off_on_every_send_is_sent_twice_with_a_raised_cap_and_never_a_third_time() {
    let llm = ScriptedLlm::new(&[(CUT_OFF_EMPTY, true)]);
    let (_findings, _p, _r, ok, failures) = scan(&llm, 3).await;
    assert_eq!(ok, 0);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(llm.calls(), 2);
    let caps = llm.caps.lock().unwrap().clone();
    assert_eq!(caps.len(), 2);
    assert!(caps[1] > caps[0], "the retry changes the request: {caps:?}");
}

#[tokio::test]
async fn a_reply_cut_off_after_the_retry_is_a_failed_pass_that_keeps_its_complete_findings() {
    let llm = ScriptedLlm::new(&[(CUT_OFF, true)]);
    let (findings, _p, _r, ok, failures) = scan(&llm, 3).await;
    assert_eq!(
        llm.calls(),
        2,
        "the first send plus the one truncation retry at twice the cap; a cut-off reply is a \
         content failure, so the pass is not tried again unchanged at the end of the round"
    );
    assert_eq!(ok, 0, "a cut-off pass earns no `ran` credit");
    assert_eq!(
        findings.len(),
        1,
        "the complete finding is kept: {findings:?}"
    );
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(
        failures[0].files, 3,
        "it names how many files went unreviewed"
    );
    assert_eq!(failures[0].recovered, Some(1));
    assert!(
        failures[0]
            .error
            .contains("cut off at the output limit after 2 attempts"),
        "{}",
        failures[0].error
    );
    let rows = failed_pass_rows(REPO, ok, &failures);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].files_not_reviewed, 3);
    assert!(
        rows[0].reason.contains("1 complete finding recovered"),
        "{}",
        rows[0].reason
    );
    assert!(
        rows[0].reason.contains("past the cut-off is missing"),
        "{}",
        rows[0].reason
    );
}

#[tokio::test]
async fn a_cut_off_reply_with_nothing_complete_is_a_failed_pass_with_no_findings() {
    let llm = ScriptedLlm::new(&[(CUT_OFF_EMPTY, true)]);
    let (findings, _p, _r, ok, failures) = scan(&llm, 2).await;
    assert_eq!((ok, findings.len(), failures.len()), (0, 0, 1));
    assert_eq!(failures[0].files, 2);
    assert_eq!(failures[0].recovered, Some(0));
}

#[tokio::test]
async fn audit_repo_keeps_the_recovered_findings_instead_of_failing_the_whole_repo() {
    // Every pass is cut off, but one carried a complete finding: the repo is not "all passes
    // failed" (which would drop it); the finding ships and the gap is a disclosed failed pass.
    let llm = ScriptedLlm::new(&[(CUT_OFF, true)]);
    let files = vec![(
        "a.rs".to_string(),
        "let a = 1;\nfn b() {}\nlet a = 1;\n".to_string(),
    )];
    let selected = vec![("RULE-0".to_string(), "Rule zero.".to_string())];
    let (findings, _p, _recs, failed_passes, _samples) = audit_repo(
        &llm,
        REPO,
        &files,
        &crate::scan_routing::rules_from_pairs(&selected),
        &[],
        &std::collections::HashMap::new(),
        None,
        None,
        ScanMode::Parallel,
        false,
        None,
        None,
        None,
        None,
    )
    .await
    .expect("a recovered finding keeps the repo's result");
    assert!(findings.iter().any(|f| f.path == "a.rs"), "{findings:?}");
    assert!(
        failed_passes
            .iter()
            .any(|f| f.reason.contains("cut off at the output limit")),
        "{failed_passes:?}"
    );
}

// ── H2: a batch item cut off (also the legacy batch, which has no retry) ────────────────────

#[test]
fn a_batch_item_still_cut_off_is_a_failed_pass_with_its_complete_findings_kept() {
    let mut results = crate::llm::BatchResults::default();
    results
        .responses
        .insert("c0-b0".to_string(), response(CUT_OFF, true));
    results
        .responses
        .insert("c1-b0".to_string(), response(r#"{"findings":[]}"#, false));
    let (findings, _p, _r, ok, failures) = reassemble_batch_passes(
        REPO,
        "batch",
        2,
        1,
        &[(0, 0), (1, 0)],
        &[4, 2],
        &results,
        &std::collections::HashSet::new(),
        &adopted(),
        None,
        false,
        None,
    );
    assert_eq!(ok, 1, "only the complete item answered");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(
        failures[0].files, 4,
        "the cut-off item names its chunk's files"
    );
    assert_eq!(failures[0].recovered, Some(1));
    assert!(
        failures[0].error.contains("cut off at the output limit"),
        "{}",
        failures[0].error
    );
}

#[test]
fn a_batch_item_cut_off_with_nothing_complete_is_never_zero_findings() {
    let mut results = crate::llm::BatchResults::default();
    results
        .responses
        .insert("c0-b0".to_string(), response(CUT_OFF_EMPTY, true));
    let (findings, _p, _r, ok, failures) = reassemble_batch_passes(
        REPO,
        "batch",
        1,
        1,
        &[(0, 0)],
        &[5],
        &results,
        &std::collections::HashSet::new(),
        &adopted(),
        None,
        false,
        None,
    );
    assert_eq!((ok, findings.len(), failures.len()), (0, 0, 1));
    assert_eq!(failures[0].files, 5);
}

// ── H5: absorbed members keep their rating and headline ─────────────────────────────────────

#[test]
fn the_new_security_tokens_classify_idor_traversal_mass_assignment_and_privilege_ids() {
    for id in [
        "AI-IDOR-INVOICES",
        "AI-PATH-TRAVERSAL-DOWNLOAD",
        "AI-MASS-ASSIGNMENT-USER",
        "AI-UNAUTHENTICATED-DELETE",
        "AI-PRIVILEGE-ESCALATION-ADMIN",
    ] {
        let f = finding(id, "high", "d");
        assert_eq!(finding_class(&f), FindingClass::Security, "{id}");
    }
    assert_eq!(
        finding_class(&finding("AI-TREE-SHAKING-UNUSED", "low", "d")),
        FindingClass::Hygiene
    );
}

#[test]
fn a_collapsed_critical_raises_the_survivor_and_keeps_its_own_rule_and_line_in_flagged_by() {
    let files = vec![(
        "src/h.rs".to_string(),
        "fn a() {}\nfn b() {}\ndb.get(invoice_id)\n".to_string(),
    )];
    let det = finding("SEC-NO-RAW-SQL-CONCAT-1", "medium", "Raw SQL concatenation");
    let mut tool = finding(
        "camerata.security.sql-string-concat-python",
        "critical",
        &format!("Any user can read any invoice{HEADLINE_SEP}the handler never checks the owner"),
    );
    tool.preview = true;
    tool.preview_tool = Some("semgrep".to_string());
    let merged = collapse_located(vec![det, tool], &files);
    assert_eq!(merged.len(), 1);
    let row = &merged[0];
    assert_eq!(
        row.rule_id, "SEC-NO-RAW-SQL-CONCAT-1",
        "the floor row's text survives"
    );
    assert_eq!(
        row.severity, "critical",
        "a collapse keeps the maximum severity: a collapsed critical is never lowered"
    );
    assert_eq!(row.flagged_by.len(), 1, "{:?}", row.flagged_by);
    let source = &row.flagged_by[0];
    assert_eq!(source.rule_id, "camerata.security.sql-string-concat-python");
    assert_eq!(source.tool.as_deref(), Some("semgrep"));
    assert_eq!((source.path.as_str(), source.line), ("src/h.rs", 3));
    // The raising is on the record.
    let adj = adjustments(row);
    assert_eq!(adj.len(), 1, "{adj:?}");
    assert!(
        adj[0].starts_with("severity raised from medium to critical:"),
        "{}",
        adj[0]
    );
}

#[test]
fn a_collapsed_row_of_the_same_rating_leaves_its_source_and_no_adjustment() {
    let files = vec![(
        "src/h.rs".to_string(),
        "fn a() {}\nfn b() {}\ndb.get(invoice_id)\n".to_string(),
    )];
    let a = finding("AI-IDOR-INVOICES", "high", "IDOR on invoices");
    let b = finding("AI-IDOR-INVOICES", "high", "Missing owner check");
    let merged = collapse_located(vec![a, b], &files);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].flagged_by.len(), 1);
    assert!(adjustments(&merged[0]).is_empty());
}

// ── H7: the self-hedge cap reads the producer's words only and never caps a floor critical ──

#[test]
fn a_calibration_reason_that_says_confirm_whether_does_not_cap_a_floor_critical() {
    let f = finding(
        "AI-UNAUTH-DELETE",
        "critical",
        "The delete endpoint is unauthenticated and removes any account. [calibrated: confirm whether this is intended]",
    );
    let out = apply_severity_ceiling_rule(f);
    assert_eq!(out.severity, "critical");
    assert!(adjustments(&out).is_empty());
}

#[test]
fn a_calibration_reason_alone_does_not_trigger_the_self_hedge_cap() {
    let f = finding(
        "AI-MISSING-CHECK",
        "high",
        "The handler skips the owner check. [calibrated: confirm whether this is a defect]",
    );
    let out = apply_severity_ceiling_rule(f);
    assert_eq!(out.severity, "high", "the producer never hedged");
    assert_ne!(out.confidence.as_deref(), Some("needs-review"));
}

#[test]
fn the_producers_own_hedge_still_caps_to_low() {
    let f = finding(
        "AI-HEDGE",
        "high",
        "This appears intentional; confirm whether it is expected. [calibrated: ok]",
    );
    let out = apply_severity_ceiling_rule(f);
    assert_eq!(out.severity, "low");
    assert_eq!(out.confidence.as_deref(), Some("needs-review"));
    let adj = adjustments(&out);
    assert_eq!(adj.len(), 1, "{adj:?}");
    assert!(
        adj[0].starts_with("severity lowered from high to low:"),
        "{}",
        adj[0]
    );
}

// ── M1: the CORS clamp is for CORS rules ────────────────────────────────────────────────────

#[test]
fn cors_words_in_another_rules_prose_do_not_move_its_severity() {
    let f = finding(
        "AI-SQL-INJECTION-EXPORT",
        "critical",
        "String SQL in the export query lets a caller read every row; unrelated to the CORS setup nearby.",
    );
    let out = apply_severity_ceiling_rule(f);
    assert_eq!(out.severity, "critical");
}

#[test]
fn a_cors_rule_is_still_clamped_to_medium_and_the_move_is_recorded() {
    let f = finding(
        "AI-CORS-REFLECTED-ORIGIN",
        "critical",
        "The CORS policy reflects the request's Origin and allows credentials.",
    );
    let out = apply_severity_ceiling_rule(f);
    assert_eq!(out.severity, "medium");
    let adj = adjustments(&out);
    assert_eq!(adj.len(), 1, "{adj:?}");
    assert!(
        adj[0].starts_with("severity lowered from critical to medium:"),
        "{}",
        adj[0]
    );
}

#[test]
fn a_floor_earned_critical_on_a_cors_named_rule_is_not_clamped() {
    let f = finding(
        "AI-CORS-OPEN-ADMIN",
        "critical",
        "Wildcard CORS on an unauthenticated admin endpoint exposes every account.",
    );
    let out = apply_severity_ceiling_rule(f);
    assert_eq!(out.severity, "critical");
}

// ── M2: every severity move is on the record ────────────────────────────────────────────────

#[test]
fn a_verdict_downgrade_records_the_old_severity_and_a_fixed_basis_never_the_reason() {
    let f = finding("AI-X-1", "high", "d");
    let raw = r#"{"verdicts":[{"index":0,"severity":"low","real":"yes","reason":"only reachable from tests"}]}"#;
    let out = apply_verdicts(raw, vec![f]).remove(0);
    assert_eq!(out.severity, "low");
    let adj = adjustments(&out);
    assert_eq!(adj.len(), 1, "{adj:?}");
    assert!(
        adj[0].starts_with("severity lowered from high to low:"),
        "{}",
        adj[0]
    );
    // The sentence is a fixed template (the two severities and the rule's severity basis): the
    // model's reason is client-invisible and lives in the stage 1 record only.
    assert!(
        adj[0].contains("severity basis of rule AI-X-1"),
        "{}",
        adj[0]
    );
    assert!(!adj[0].contains("only reachable from tests"), "{}", adj[0]);
}

#[test]
fn an_unchanged_verdict_records_nothing() {
    let f = finding("AI-X-1", "high", "d");
    let raw = r#"{"verdicts":[{"index":0,"severity":"high","real":"yes","reason":"fine"}]}"#;
    assert!(adjustments(&apply_verdicts(raw, vec![f]).remove(0)).is_empty());
}

#[test]
fn the_floor_raise_is_recorded_too() {
    let f = finding(
        "AI-UNAUTH-EXPORT",
        "medium",
        "The export endpoint requires no authentication and returns every record.",
    );
    let out = apply_severity_calibration_rule(f);
    assert_eq!(out.severity, "critical");
    let adj = adjustments(&out);
    assert_eq!(adj.len(), 1, "{adj:?}");
    assert!(
        adj[0].starts_with("severity raised from medium to critical:"),
        "{}",
        adj[0]
    );
}

#[test]
fn a_repeated_adjustment_sentence_is_not_duplicated() {
    let mut f = finding("AI-X-1", "high", "d");
    record_severity_adjustment(&mut f, "high", "low", "same reason");
    record_severity_adjustment(&mut f, "high", "low", "same reason");
    record_severity_adjustment(&mut f, "low", "low", "no move");
    assert_eq!(adjustments(&f).len(), 1);
}

// ── M3: severity labels ─────────────────────────────────────────────────────────────────────

#[test]
fn model_severity_labels_are_trimmed_case_folded_and_mapped() {
    for (raw, want) in [
        ("Critical", "critical"),
        (" HIGH ", "high"),
        ("Severe", "high"),
        ("Moderate", "medium"),
        ("MEDIUM", "medium"),
        ("Informational", "low"),
        ("minor", "low"),
    ] {
        assert_eq!(parse_model_severity(raw, "medium"), want, "{raw}");
    }
    // An unknown label keeps what the caller already had.
    assert_eq!(parse_model_severity("bogus", "high"), "high");
}

#[test]
fn a_capitalised_scan_severity_is_not_flattened_to_medium() {
    let raw = r#"{"findings":[{"path":"a.rs","line":1,"severity":"Critical","rule":"RULE-0","title":"t","code":"c","detail":"d"}]}"#;
    let (f, _) = parse_ai_findings(REPO, raw, &adopted());
    assert_eq!(f[0].severity, "critical");
}

#[test]
fn an_unknown_verdict_severity_keeps_the_current_severity() {
    let f = finding("AI-X-1", "high", "d");
    let raw = r#"{"verdicts":[{"index":0,"severity":"urgent","real":"yes","reason":"r"}]}"#;
    assert_eq!(apply_verdicts(raw, vec![f]).remove(0).severity, "high");
}

#[test]
fn a_capitalised_verdict_severity_is_honoured() {
    let f = finding("AI-X-1", "medium", "d");
    let raw = r#"{"verdicts":[{"index":0,"severity":"High","real":"yes","reason":"r"}]}"#;
    assert_eq!(apply_verdicts(raw, vec![f]).remove(0).severity, "high");
}

// ── M4: rule labels ─────────────────────────────────────────────────────────────────────────

fn rule_of(raw_rule_field: &str, adopted_ids: &[&str]) -> String {
    let adopted: std::collections::HashSet<String> =
        adopted_ids.iter().map(|s| s.to_string()).collect();
    let raw = format!(
        r#"{{"findings":[{{"path":"a.rs","line":1,"severity":"high",{raw_rule_field},"title":"t","code":"c","detail":"d"}}]}}"#
    );
    parse_ai_findings(REPO, &raw, &adopted).0.remove(0).rule_id
}

#[test]
fn rule_labels_are_cleaned_before_they_are_matched_to_adopted_ids() {
    let adopted = ["SEC-NO-RAW-SQL-CONCAT-1"];
    for label in [
        r#""rule":"SEC-NO-RAW-SQL-CONCAT-1""#,
        r#""rule":"[SEC-NO-RAW-SQL-CONCAT-1]""#,
        r#""rule":"SEC-NO-RAW-SQL-CONCAT-1: string concatenation in the query""#,
        r#""rule":"sec_no_raw_sql_concat_1""#,
        r#""rule":"`SEC-NO-RAW-SQL-CONCAT-1`""#,
        r#""rule_id":"SEC-NO-RAW-SQL-CONCAT-1""#,
        r#""id":"SEC-NO-RAW-SQL-CONCAT-1""#,
        // A missing version suffix and an extended label both mean the adopted id.
        r#""rule":"SEC-NO-RAW-SQL-CONCAT""#,
        r#""rule":"SEC-NO-RAW-SQL-CONCAT-1-IN-REPORTS""#,
    ] {
        assert_eq!(
            rule_of(label, &adopted),
            "SEC-NO-RAW-SQL-CONCAT-1",
            "{label}"
        );
    }
}

#[test]
fn an_unrelated_label_is_still_an_invented_ai_rule() {
    assert_eq!(
        rule_of(r#""rule":"some new problem""#, &["SEC-NO-RAW-SQL-CONCAT-1"]),
        "AI-SOME-NEW-PROBLEM"
    );
    // An ambiguous prefix is not guessed at.
    assert_eq!(
        rule_of(r#""rule":"SEC-NO""#, &["SEC-NO-A-1", "SEC-NO-B-1"]),
        "AI-SEC-NO"
    );
}

// ── M5: lines and the duplicate key ─────────────────────────────────────────────────────────

fn line_of(line_json: &str) -> usize {
    let raw = format!(
        r#"{{"findings":[{{"path":"a.rs","line":{line_json},"severity":"high","rule":"RULE-0","title":"t","code":"c","detail":"d"}}]}}"#
    );
    parse_ai_findings(REPO, &raw, &adopted()).0.remove(0).line
}

#[test]
fn line_numbers_are_accepted_as_strings_and_ranges() {
    assert_eq!(line_of("42"), 42);
    assert_eq!(line_of(r#""42""#), 42);
    assert_eq!(line_of(r#""L42""#), 42);
    assert_eq!(line_of(r#""42-47""#), 42);
    assert_eq!(line_of("42.0"), 42);
    assert_eq!(line_of(r#""none""#), 0);
    assert_eq!(line_of("null"), 0);
}

#[test]
fn two_distinct_findings_of_one_rule_at_one_path_and_line_are_both_kept() {
    let mut a = finding("AI-X-1", "low", "first");
    a.line = 0;
    a.snippet = "first problem".to_string();
    let mut b = finding("AI-X-1", "high", "second");
    b.line = 0;
    b.snippet = "second problem".to_string();
    let mut all = vec![a, b];
    dedup_findings_keep_max_severity(&mut all);
    assert_eq!(all.len(), 2, "different snippets are different findings");
}

/// Every merge that changes a severity says so in the row's severity note.
#[test]
fn a_repeat_that_raises_the_kept_row_records_the_adjustment() {
    let a = finding("AI-X-1", "low", "first");
    let b = finding("AI-X-1", "high", "second");
    let mut all = vec![a, b];
    dedup_findings_keep_max_severity(&mut all);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].severity, "high");
    let notes = crate::severity_bounds::recorded_adjustments(&all[0]).join(" | ");
    assert!(
        notes.contains("severity raised from low to high"),
        "{notes}"
    );
}

#[test]
fn a_repeat_collapses_and_keeps_the_highest_severity_seen() {
    let a = finding("AI-X-1", "low", "first");
    let mut b = finding("AI-X-1", "critical", "second");
    b.snippet = "  DB.get(invoice_id) ".to_string();
    let c = finding("AI-X-2", "medium", "other rule");
    let mut all = vec![a, b, c];
    dedup_findings_keep_max_severity(&mut all);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].severity, "critical");
    assert_eq!(
        all[0].detail, "first",
        "the first repeat's text is the one kept"
    );
    assert_eq!(all[1].rule_id, "AI-X-2");
}

// ── M6: requested files ─────────────────────────────────────────────────────────────────────

#[test]
fn requested_paths_are_normalised_to_the_scan_form() {
    for raw in [
        "./src/b.rs",
        "/src/b.rs",
        "src\\b.rs",
        " `src/b.rs` ",
        ".//src/b.rs",
    ] {
        assert_eq!(normalize_requested_path(raw), "src/b.rs", "{raw}");
    }
}

#[tokio::test]
async fn a_deferred_judgment_resolves_a_dotted_path_and_names_a_file_that_is_not_in_the_scan() {
    let llm = ScriptedLlm::new(&[
        (
            r#"{"findings":[],"needs_files":["./src/b.rs","src/zzz.rs"]}"#,
            false,
        ),
        (r#"{"findings":[]}"#, false),
    ]);
    let files = vec![
        ("src/a.rs".to_string(), "fn a() {}\n".to_string()),
        ("src/b.rs".to_string(), "fn b() {}\n".to_string()),
    ];
    let selected = vec![("RULE-0".to_string(), "Rule zero.".to_string())];
    let (_f, _p, _recs, failed_passes, _s) = audit_repo(
        &llm,
        REPO,
        &files,
        &crate::scan_routing::rules_from_pairs(&selected),
        &[],
        &std::collections::HashMap::new(),
        None,
        None,
        ScanMode::Parallel,
        false,
        None,
        None,
        None,
        None,
    )
    .await
    .expect("the scan runs");
    assert_eq!(
        llm.calls(),
        2,
        "the dotted path resolved, so the resolution round ran"
    );
    let rows: Vec<_> = failed_passes
        .iter()
        .filter(|f| f.pass == "deferred judgment")
        .collect();
    assert_eq!(rows.len(), 1, "{failed_passes:?}");
    assert!(
        rows[0]
            .reason
            .contains("requested files not in scan: src/zzz.rs"),
        "{}",
        rows[0].reason
    );
    assert!(!rows[0].reason.contains("src/b.rs"), "{}", rows[0].reason);
}

// ── M7: the recommendation pass reads every file chunk ──────────────────────────────────────

fn two_option_alt(rule: &str) -> RuleAlternatives {
    let opt = |id: &str| crate::onboard::RuleOptionView {
        id: id.to_string(),
        label: id.to_string(),
        directive: format!("Do it the {id} way."),
        why: "why".to_string(),
        violates: false,
    };
    RuleAlternatives {
        rule_id: rule.to_string(),
        options: vec![opt("opt-a"), opt("opt-b")],
        selected_option_id: Some("opt-a".to_string()),
        kind: Some(camerata_rules::RuleKind::Decision),
    }
}

/// Two files that cannot share one digest chunk.
fn two_chunk_files() -> Vec<(String, String)> {
    let big = |name: &str| {
        (
            name.to_string(),
            format!("// {name}\n{}\n", "x".repeat(250_000)),
        )
    };
    vec![big("src/a.rs"), big("src/b.rs")]
}

const NOT_APPLICABLE: &str = r#"{"recommendations":[{"rule_id":"MULTI-RULE-1","applicable":false,"recommendation_reasoning":"nothing here"}]}"#;
const APPLICABLE: &str = r#"{"recommendations":[{"rule_id":"MULTI-RULE-1","recommended_option_id":"opt-b","recommendation_reasoning":"found it","applicable":true,"evidence":"src/b.rs:2"}]}"#;

async fn recommend(llm: &ScriptedLlm) -> Vec<RuleRecommendation> {
    let files = two_chunk_files();
    recommend_alternatives(
        llm,
        REPO,
        &files,
        &files,
        &crate::prompt_frame::FrameNonce::generate(),
        &[two_option_alt("MULTI-RULE-1")],
        None,
        None,
        None,
    )
    .await
    .expect("the recommendation pass runs")
    .0
}

#[tokio::test]
async fn a_rule_that_applies_only_in_a_later_chunk_is_not_judged_not_applicable() {
    let llm = ScriptedLlm::new(&[(NOT_APPLICABLE, false), (APPLICABLE, false)]);
    let recs = recommend(&llm).await;
    assert_eq!(llm.calls(), 2);
    assert_eq!(recs.len(), 1);
    assert!(recs[0].applicable, "{:?}", recs[0]);
    assert_eq!(recs[0].recommended_option_id, "opt-b");
}

#[tokio::test]
async fn a_rule_that_applies_in_the_first_chunk_costs_one_call() {
    let llm = ScriptedLlm::new(&[(APPLICABLE, false)]);
    let recs = recommend(&llm).await;
    assert_eq!(llm.calls(), 1);
    assert!(recs[0].applicable);
}

#[tokio::test]
async fn a_rule_every_chunk_calls_not_applicable_is_not_applicable() {
    let llm = ScriptedLlm::new(&[(NOT_APPLICABLE, false)]);
    let recs = recommend(&llm).await;
    assert_eq!(llm.calls(), 2, "asked once per file chunk");
    assert_eq!(recs.len(), 1);
    assert!(!recs[0].applicable);
}

// ── H1 (deep tier): the security lens's cut-off reply ───────────────────────────────────────

#[tokio::test]
async fn a_cut_off_deep_security_chunk_keeps_its_complete_findings_and_is_reported() {
    let llm = ScriptedLlm::new(&[(CUT_OFF, true)]);
    let files: Vec<(String, String)> = vec![("a.rs".to_string(), "let a = 1;\n".to_string())];
    let chunks: Vec<&[(String, String)]> = vec![files.as_slice()];
    let rules = vec![("RULE-0".to_string(), "rule zero".to_string())];
    let batches: Vec<&[(String, String)]> = vec![rules.as_slice()];
    let (findings, _p, _r, ok, failures) = run_security_passes(
        &llm,
        REPO,
        &RepoMap::whole_text(REPO_MAP),
        &crate::prompt_frame::FrameNonce::generate(),
        &adopted(),
        None,
        None,
        &chunks,
        &batches,
        1,
        None,
    )
    .await;
    assert_eq!((ok, findings.len(), failures.len()), (0, 1, 1));
    assert_eq!(failures[0].files, 1);
    assert_eq!(failures[0].recovered, Some(1));
    assert!(
        failures[0].error.contains("cut off at the output limit"),
        "{}",
        failures[0].error
    );
}

// ── follow-up: review fixes ─────────────────────────────────────────────────────────────────

#[test]
fn ai_adjustments_go_through_the_shared_writer_and_share_its_cap() {
    let mut f = finding("AI-X-1", "high", "d");
    // A sentence the corpus bounds wrote, then ours: one list, read by the one reader.
    crate::severity_bounds::record_adjustment(&mut f, "severity lowered from high to info: bound");
    record_severity_adjustment(&mut f, "high", "low", "ceiling");
    assert_eq!(adjustments(&f).len(), 2, "{:?}", adjustments(&f));
    for i in 0..20 {
        record_severity_adjustment(&mut f, "high", "low", &format!("reason {i}"));
    }
    assert_eq!(adjustments(&f).len(), 8, "the shared writer caps the list");
}

#[test]
fn a_snippet_inside_another_snippet_is_the_same_finding() {
    let mut a = finding("AI-X-1", "low", "first");
    a.line = 0;
    a.snippet = "let q = format!(\"SELECT * FROM t WHERE id = {}\", id);".to_string();
    let mut b = finding("AI-X-1", "high", "second");
    b.line = 0;
    b.snippet = "format!(\"select * from t where id = {}\", id)".to_string();
    let mut c = finding("AI-X-1", "medium", "third");
    c.line = 0;
    c.snippet = "something else entirely".to_string();
    let mut all = vec![a, b, c];
    dedup_findings_keep_max_severity(&mut all);
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(all[0].severity, "high");
}

#[test]
fn salvage_skips_one_bad_object_and_keeps_the_others() {
    let text = r#"{"findings":[
      {"path":"a.rs","line":1,"severity":"low","rule":"RULE-0","title":"One","code":"x = 1","detail":"ok"},
      {"path":"a.rs","line":2,"severity":,"rule":"RULE-0"},
      {"path":"a.rs","line":3,"severity":"high","rule":"RULE-0","title":"Three","code":"z = 3","detail":"ok"},
      {"path":"a.rs","li"#;
    let (f, _) = salvage_complete_findings(REPO, text, &adopted());
    assert_eq!(f.len(), 2, "{f:?}");
}

#[test]
fn salvage_ignores_the_word_findings_in_prose_before_the_object() {
    let text = r#"My "findings" are below: {"findings":[{"path":"a.rs","line":1,"severity":"low","rule":"RULE-0","title":"One","code":"x = 1","detail":"ok"},{"path":"b"#;
    let (f, _) = salvage_complete_findings(REPO, text, &adopted());
    assert_eq!(f.len(), 1);
    // A "findings" that is not a key of the object (no brace or comma before it) is not used.
    assert!(
        salvage_complete_findings(REPO, r#"see {"x": "findings" [{"a":1}"#, &adopted())
            .0
            .is_empty()
    );
}

#[test]
fn a_label_naming_two_adopted_rules_is_not_guessed_to_be_the_first() {
    let adopted = ["SEC-NO-A-1", "SEC-NO-B-1"];
    assert_eq!(
        rule_of(r#""rule":"SEC-NO-A-1-SEC-NO-B-1""#, &adopted),
        "AI-SEC-NO-A-1-SEC-NO-B-1"
    );
    // A plain extension still maps.
    assert_eq!(
        rule_of(r#""rule":"SEC-NO-A-1-IN-REPORTS""#, &adopted),
        "SEC-NO-A-1"
    );
}

#[test]
fn a_line_written_as_line_42_is_read() {
    assert_eq!(line_of(r#""line 42""#), 42);
    assert_eq!(line_of(r#""Line: 42""#), 42);
    assert_eq!(line_of(r#""lines 42-47""#), 42);
    assert_eq!(line_of(r##""#42""##), 42);
}

#[test]
fn a_legacy_batch_reply_that_bought_nothing_is_counted_wasted_without_being_staged_twice() {
    let mut results = crate::llm::BatchResults::default();
    results
        .responses
        .insert("c0-b0".to_string(), response(CUT_OFF, true));
    results.responses.insert(
        "c1-b0".to_string(),
        response("not json at all, just prose", false),
    );
    let m = UsageMeter::default();
    // As in production: the replies were staged when they arrived.
    for resp in results.responses.values() {
        m.record_stage(Stage::ScanPass, resp);
    }
    let _ = reassemble_batch_passes(
        REPO,
        "batch",
        2,
        1,
        &[(0, 0), (1, 0)],
        &[1, 1],
        &results,
        &std::collections::HashSet::new(),
        &adopted(),
        Some(&m),
        true,
        None,
    );
    let usage = m.stage_telemetry(1_000).stages[0].usage.clone();
    assert_eq!(
        usage.wasted_calls, 2,
        "both unusable replies are counted wasted"
    );
    assert_eq!(
        usage.calls, 2,
        "the replies were staged on arrival and not a second time here"
    );
}

#[tokio::test]
async fn a_rule_judged_not_applicable_is_asked_on_at_most_four_chunks_and_says_so() {
    let big = |name: &str| {
        (
            name.to_string(),
            format!("// {name}\n{}\n", "x".repeat(250_000)),
        )
    };
    let files: Vec<(String, String)> = (0..6).map(|i| big(&format!("src/f{i}.rs"))).collect();
    let llm = ScriptedLlm::new(&[(NOT_APPLICABLE, false)]);
    let recs = recommend_alternatives(
        &llm,
        REPO,
        &files,
        &files,
        &crate::prompt_frame::FrameNonce::generate(),
        &[two_option_alt("MULTI-RULE-1")],
        None,
        None,
        None,
    )
    .await
    .expect("the pass runs")
    .0;
    assert_eq!(llm.calls(), 4, "never more than four chunks");
    assert!(!recs[0].applicable);
    assert!(
        recs[0]
            .recommendation_reasoning
            .contains("Judged over 4 of 6 file chunks."),
        "{}",
        recs[0].recommendation_reasoning
    );
}

// ── bookkeeping captures are not identity ───────────────────────────────────────────────────

const SENTENCE: &str = "severity lowered from critical to medium: a ceiling applied";

fn with_bookkeeping(rule: &str, path: &str, line: usize) -> Finding {
    let mut f = finding(rule, "high", "Different defect entirely");
    f.path = path.to_string();
    f.line = line;
    f.snippet = format!("code at {path}");
    crate::severity_bounds::record_adjustment(&mut f, SENTENCE);
    f.captures
        .insert("carried_from".to_string(), "abc1234".to_string());
    f
}

#[test]
fn the_same_adjustment_sentence_is_not_a_shared_object() {
    let a = with_bookkeeping("CONFIG-FLAG-DEBUG-MODE", "config.rs", 5);
    let b = with_bookkeeping("AI-HANDLER-TRUSTS-FLAG", "handler.rs", 80);
    assert!(!shared_captured_object(&a, &b));
    assert!(normalized_capture_values(&a).is_empty());
    let out = cluster_heads(vec![a, b], &[]);
    assert_eq!(out.len(), 2, "unrelated findings must not fuse: {out:?}");
}

/// Two findings in different files and under different rule ids that share nothing but one
/// bookkeeping capture written by this branch or D8. They are two defects and stay two rows.
fn assert_sharing_only_this_key_does_not_fuse(key: &str, value: &str) {
    let mut a = finding(
        "CONFIG-FLAG-DEBUG-MODE",
        "high",
        "Different defect entirely",
    );
    a.path = "config.rs".to_string();
    a.line = 5;
    a.snippet = "code at config.rs".to_string();
    let mut b = finding("AI-HANDLER-TRUSTS-FLAG", "high", "A separate problem");
    b.path = "handler.rs".to_string();
    b.line = 80;
    b.snippet = "code at handler.rs".to_string();
    a.captures.insert(key.to_string(), value.to_string());
    b.captures.insert(key.to_string(), value.to_string());
    assert!(!shared_captured_object(&a, &b), "{key} linked two rows");
    let out = cluster_heads(vec![a, b], &[]);
    assert_eq!(out.len(), 2, "{key}: unrelated findings fused: {out:?}");
}

#[test]
fn rows_sharing_only_also_seen_by_are_not_fused() {
    assert_sharing_only_this_key_does_not_fuse(crate::ALSO_SEEN_BY_CAPTURE, "camerata-arch");
}

#[test]
fn rows_sharing_only_detail_source_are_not_fused() {
    assert_sharing_only_this_key_does_not_fuse(
        crate::report_export::DETAIL_SOURCE_CAPTURE,
        crate::report_export::SCAN_DETAIL,
    );
    assert_sharing_only_this_key_does_not_fuse(
        crate::report_export::DETAIL_REJECTION_CAPTURE,
        "added an exploit precondition that neither the statement nor the code shown makes",
    );
}

#[test]
fn rows_sharing_only_fix_source_are_not_fused() {
    assert_sharing_only_this_key_does_not_fuse(
        crate::report_export::FIX_SOURCE_CAPTURE,
        crate::report_export::STANDARD_FIX,
    );
    assert_sharing_only_this_key_does_not_fuse(
        crate::report_export::FIX_REJECTION_CAPTURE,
        "you named `zzRejectedName`, which appears nowhere in the repository",
    );
}

/// Control: a real shared object capture still fuses the same pair, beside those keys.
#[test]
fn a_real_shared_object_still_fuses_beside_the_new_bookkeeping_keys() {
    let mut a = finding("CONFIG-FLAG-DEBUG-MODE", "high", "Debug flag on");
    a.path = "config.rs".to_string();
    a.line = 5;
    let mut b = finding("AI-HANDLER-TRUSTS-FLAG", "high", "Handler trusts the flag");
    b.path = "handler.rs".to_string();
    b.line = 80;
    for f in [&mut a, &mut b] {
        f.captures.insert(
            crate::ALSO_SEEN_BY_CAPTURE.to_string(),
            "camerata-arch".to_string(),
        );
        f.captures
            .insert("flag".to_string(), "debug_mode".to_string());
    }
    assert!(shared_captured_object(&a, &b));
    assert_eq!(cluster_heads(vec![a, b], &[]).len(), 1);
}

#[test]
fn a_real_shared_object_still_matches_beside_the_bookkeeping() {
    let mut a = with_bookkeeping("CONFIG-FLAG-DEBUG-MODE", "config.rs", 5);
    let mut b = with_bookkeeping("AI-HANDLER-TRUSTS-FLAG", "handler.rs", 80);
    a.captures
        .insert("flag".to_string(), "debug_mode".to_string());
    b.captures
        .insert("flag".to_string(), "debug_mode".to_string());
    assert!(shared_captured_object(&a, &b));
}

#[test]
fn bookkeeping_does_not_stop_the_object_backfill() {
    let mut f = with_bookkeeping("AI-X-1", "a.rs", 1);
    f.snippet = "reads public.orders".to_string();
    backfill_captured_object(&mut f);
    assert!(
        f.captures.contains_key("object"),
        "a finding with only bookkeeping captures still gets its object: {:?}",
        f.captures
    );
}

// ── review round 3 ──────────────────────────────────────────────────────────────────────────

#[test]
fn a_short_snippet_inside_a_longer_one_is_not_a_repeat() {
    let mut a = finding("AI-X-1", "low", "first");
    a.line = 0;
    a.snippet = "id".to_string();
    let mut b = finding("AI-X-1", "high", "second");
    b.line = 0;
    b.snippet = "let user_id = req.query.id".to_string();
    let mut all = vec![a, b];
    dedup_findings_keep_max_severity(&mut all);
    assert_eq!(all.len(), 2, "{all:?}");
    // A substantial contained snippet still is.
    assert!(same_snippet(
        "format!(\"select 1\")",
        "let q = format!(\"select 1\");"
    ));
    assert!(!same_snippet("id", "let user_id = req.query.id"));
}

/// An absorbed site as the old merge recorded it, for the tests of how a stored report's
/// `also_locations` are counted and worded (a report from before grouping stopped absorbing
/// still holds them until it is loaded).
fn absorbed_site(f: &Finding) -> crate::onboard::MergedLocation {
    crate::onboard::MergedLocation::site(
        f.repo.clone(),
        f.path.clone(),
        f.line,
        f.rule_id.clone(),
        f.snippet.clone(),
        !f.located,
    )
    .with_rating(f.severity.clone(), finding_headline(f))
}

#[test]
fn two_line_zero_findings_are_two_places_and_one_when_they_are_one_row() {
    let mut a = finding("AI-X-1", "high", "Missing owner check");
    a.line = 0;
    a.snippet = String::new();
    let mut b = finding("AI-Y-2", "high", "No rate limit");
    b.line = 0;
    b.snippet = String::new();
    assert_ne!(a.place(), b.place());
    // Merged into one row, both are about the same whole file: the second reads "Also flagged here",
    // as at one line (#1772).
    a.also_locations = vec![absorbed_site(&b)];
    assert_eq!(a.places().len(), 1);
    // The same finding absorbed into itself is one place.
    let mut c = finding("AI-X-1", "high", "Missing owner check");
    c.line = 0;
    c.snippet = String::new();
    c.also_locations = vec![absorbed_site(&c.clone())];
    assert_eq!(c.places().len(), 1);
}

#[test]
fn an_em_dash_in_a_model_headline_never_reaches_the_flagged_here_note() {
    let mut f = finding("AI-X-1", "critical", "Owner\u{2014}check missing");
    f.line = 3;
    let site = absorbed_site(&f);
    assert_eq!(site.headline, "Owner, check missing");
    let note = crate::report_export::flagged_sentence(&site, true, None);
    assert!(!note.contains('\u{2014}'), "{note}");
    assert_eq!(note, "Also flagged here as Owner, check missing (critical)");
}

// ── one list of bookkeeping captures ────────────────────────────────────────────────────────

/// The four captures that are bookkeeping about a row. Written out as text here so a key dropped
/// from the one shared list fails this test instead of passing it.
const BOOKKEEPING_KEY_NAMES: [&str; 61] = [
    // Whether the place of a question from an earlier inspection is known or a guess.
    "earlier-place",
    // And the line that it went to.
    "earlier-line",
    // The question a row waited for, with its answer.
    "traced-question",
    "fix-written-for",
    // What an advisory says of the patched version of its own package.
    "osv_affected_versions",
    "osv_fixed_unknown",
    // #616: the library rule a finder-named id fits, and why.
    "rule_fit",
    "rule_fit_reason",
    // The agent finder's operator-only marks.
    "finder-business",
    "finder-unsure-why",
    "finder-why",
    "finder-piece",
    "finder-sure",
    "finder-sure-twin",
    "finder-effort",
    "finder-fix",
    "finder-problem",
    "finder-place",
    "finder-end-line",
    "finder-start-line",
    "finder-rules",
    "finder-named-fault",
    "finder-rule-by-itself",
    "severity_adjustments",
    "stage1_verdict",
    "outlier_reasons",
    "carried_from",
    "history-status",
    "produced_tier",
    "gitignore-status",
    "secret-kind",
    "fix_source",
    "fix_rejection",
    "detail_source",
    "detail_rejection",
    "also_seen_by",
    "code_line",
    "evidence_unverified",
    "evidence_unverified_sites",
    // The line the model named, on a row moved to where its quote starts.
    "quote-moved-from",
    // #559: when the export re-check first held the row.
    "evidence_recheck_since",
    "evidence_recheck_earlier",
    // #546: the birth mark the model-row parser writes, read by the evidence check.
    "model_written",
    "review_flags",
    "junk_content",
    "engine_discarded",
    // The reviewer overlay's marks (WO8).
    "engine_restored",
    "reviewer_edited",
    "reviewer_edited_fields",
    "reviewer_headline",
    "reviewer_detail",
    "provenance",
    "merged_into",
    "merged_into_label",
    // The note on a place unfolded from a ruled-out row.
    "unfolded_from",
    "severity_hold_detail",
    "undoubted_source_folded",
    // The convention model's departure rows (design 2026-11-20, section 4).
    "convention-place",
    "severity_raised_when_loaded",
    "reviewer_severity_reason",
    "checked_answer",
];

/// A value that would read as identity if it were counted: three or more characters, and shaped
/// like a credential name so the credential-identity scan would pick it up too.
const BOOKKEEPING_VALUE: &str = "STRIPE_SECRET_KEY recorded for this row";

fn row_with_one_bookkeeping_key(path: &str, key: &str) -> Finding {
    let mut f = finding("AI-X-1", "high", "Missing owner check");
    f.path = path.to_string();
    f.snippet = format!("code at {path}");
    f.captures
        .insert(key.to_string(), BOOKKEEPING_VALUE.to_string());
    f
}

#[test]
fn the_one_list_holds_every_bookkeeping_key() {
    let mut listed: Vec<&str> = BOOKKEEPING_CAPTURE_KEYS.to_vec();
    listed.sort_unstable();
    let mut expected = BOOKKEEPING_KEY_NAMES.to_vec();
    expected.sort_unstable();
    assert_eq!(listed, expected);
    assert_eq!(
        crate::onboard::HISTORY_STATUS_CAPTURE,
        "history-status",
        "the history-status key is public beside the produced-tier key"
    );
    assert_eq!(crate::onboard::PRODUCED_TIER_CAPTURE, "produced_tier");
}

#[test]
fn no_bookkeeping_key_is_identity_or_fix_evidence() {
    for key in BOOKKEEPING_KEY_NAMES {
        let a = row_with_one_bookkeeping_key("a.rs", key);
        let b = row_with_one_bookkeeping_key("b.rs", key);
        assert_eq!(object_captures(&a).count(), 0, "{key} counted as an object");
        assert!(normalized_capture_values(&a).is_empty(), "{key}");
        assert!(!shared_captured_object(&a, &b), "{key} linked two rows");
        let blob = fix_evidence_blob(&a, &[]);
        assert!(
            !blob.contains("STRIPE_SECRET_KEY"),
            "{key} in evidence: {blob}"
        );
        assert_eq!(captured_objects_line(&a), "", "{key}");
        assert!(
            root_cause_credential_identities(&a).is_empty(),
            "{key} gave a credential identity: {:?}",
            root_cause_credential_identities(&a)
        );
    }
}

#[test]
fn a_real_capture_beside_each_bookkeeping_key_is_still_an_object() {
    for key in BOOKKEEPING_KEY_NAMES {
        let mut f = row_with_one_bookkeeping_key("a.rs", key);
        f.captures
            .insert("flag".to_string(), "debug_mode".to_string());
        assert_eq!(object_captures(&f).count(), 1, "{key}");
        assert!(fix_evidence_blob(&f, &[]).contains("debug_mode"), "{key}");
        assert!(
            captured_objects_line(&f).contains("flag=debug_mode"),
            "{key}"
        );
    }
}

#[test]
fn two_findings_sharing_only_history_status_or_produced_tier_are_not_root_cause_linked() {
    for key in BOOKKEEPING_KEY_NAMES {
        let a = row_with_one_bookkeeping_key("config/a.env", key);
        let b = row_with_one_bookkeeping_key("src/b.rs", key);
        let ids_a = root_cause_credential_identities(&a);
        let ids_b = root_cause_credential_identities(&b);
        assert!(
            ids_a.is_empty() && ids_b.is_empty(),
            "{key}: {ids_a:?} / {ids_b:?}"
        );
    }
    // A credential both rows really name in their own text still links them.
    let mut a = row_with_one_bookkeeping_key("config/a.env", "history-status");
    let mut b = row_with_one_bookkeeping_key("src/b.rs", "produced_tier");
    a.detail = "STRIPE_SECRET_KEY is committed".to_string();
    b.detail = "client built from STRIPE_SECRET_KEY".to_string();
    assert!(
        !root_cause_credential_identities(&a).is_disjoint(&root_cause_credential_identities(&b))
    );
}
