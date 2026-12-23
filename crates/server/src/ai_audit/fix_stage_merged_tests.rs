//! #595: the collapse can fold a row of another rule into a finding (`flagged_by`). The fix stage
//! prompt lists each such row (its rule and its place) with that rule's generic remediation, and
//! tells the model the fix must cover it, so the written fix addresses every rule of the finding
//! and not only the survivor's. The export's library text for a merged rule (#586) stays, so a run
//! made before this change still shows a fix for the merged rule.

use super::*;
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::review_tree::FlaggedBy;

const SURVIVOR: &str = "SEC-ACME-SQL-1";
const MERGED: &str = "ARCH-ACME-PARSE-1";
const SURVIVOR_TEXT: &str = "Bind the value as a query parameter.";
const MERGED_TEXT: &str = "Parse the value in the handler before it is used.";

fn rule(id: &str, remediation: &str) -> camerata_rules::Rule {
    let mut rule = camerata_rules::bare_rule(id, "universal");
    rule.options = vec![camerata_rules::RuleOption {
        id: "default".to_string(),
        label: "Default".to_string(),
        directive: "Test directive.".to_string(),
        why: "Test rationale.".to_string(),
        remediation: Some(remediation.to_string()),
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates: false,
    }];
    rule.default_option = Some("default".to_string());
    rule
}

fn corpus() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule(SURVIVOR, SURVIVOR_TEXT));
    set.push(rule(MERGED, MERGED_TEXT));
    set
}

/// `src/orders.ts`: the survivor's line 3 builds SQL from `orderId`; line 20, far outside the
/// survivor's own context window, reads `pageSize` unparsed (the merged rule's row).
fn files() -> Vec<(String, String)> {
    let mut lines: Vec<String> = vec![
        "export async function listOrders(req, db) {".to_string(),
        "  const orderId = req.query.orderId;".to_string(),
        "  const sql = \"select * from orders where id = \" + orderId;".to_string(),
    ];
    while lines.len() < 19 {
        lines.push("  // paging".to_string());
    }
    lines.push("  const pageSize = req.query.limit;".to_string());
    lines.push("  return db.query(sql, pageSize);".to_string());
    lines.push("}".to_string());
    vec![("src/orders.ts".to_string(), lines.join("\n"))]
}

fn source(rule_id: &str, line: usize, tool: Option<&str>) -> FlaggedBy {
    FlaggedBy {
        rule_id: rule_id.to_string(),
        tool: tool.map(str::to_string),
        site_key: format!("k-{rule_id}-{line}"),
        path: "src/orders.ts".to_string(),
        line,
    }
}

/// The survivor, with the merged row of another rule, a source of its own rule and an external
/// tool's source folded into it.
fn survivor() -> Finding {
    Finding {
        repo: "o/r".to_string(),
        path: "src/orders.ts".to_string(),
        line: 3,
        rule_id: SURVIVOR.to_string(),
        severity: "high".to_string(),
        snippet: "\"select * from orders where id = \" + orderId".to_string(),
        detail: "The query is built by joining orderId into the SQL text.".to_string(),
        flagged_by: vec![
            source(MERGED, 20, None),
            source(SURVIVOR, 3, None),
            source("semgrep.sql-concat", 3, Some("semgrep")),
        ],
        ..Finding::default()
    }
}

/// The fix prompt block for `f` with `corpus` and the project's chosen options `chosen`.
fn block_with(
    f: &Finding,
    corpus: &camerata_rules::RuleSet,
    chosen: Option<&std::collections::HashMap<String, String>>,
) -> String {
    let refs = vec![f];
    build_fix_specific_block(
        &refs,
        &["f0".to_string()],
        &files(),
        Some(corpus),
        chosen,
        &std::collections::HashMap::new(),
        &crate::prompt_frame::FrameNonce::generate_avoiding(&[]),
    )
}

/// The block for a project that chose no option: every rule's default option stands.
fn block_for(f: &Finding) -> String {
    block_with(f, &corpus(), Some(&std::collections::HashMap::new()))
}

#[test]
fn the_fix_prompt_lists_each_merged_rule_with_its_place_and_its_remediation() {
    let block = block_for(&survivor());
    assert!(
        block.contains(&format!("Also covers rule {MERGED} at src/orders.ts:20\n")),
        "{block}"
    );
    // The merged row's own code is shown, so the fix can name what is there.
    assert!(
        block.contains("20:   const pageSize = req.query.limit;"),
        "{block}"
    );
    assert!(block.contains(MERGED_TEXT), "{block}");
    assert!(
        block.contains(&format!(
            "This finding also covers the rows of rule {MERGED} listed in its evidence. Your fix \
             must address each of them too."
        )),
        "{block}"
    );
    // Neither the survivor's own rule nor an external tool's source is another rule to cover.
    assert!(
        !block.contains(&format!("Also covers rule {SURVIVOR}")),
        "{block}"
    );
    assert!(!block.contains("semgrep"), "{block}");
}

const STRICT_TEXT: &str = "Reject the request when the value is not a whole number.";

/// [`corpus`] with the merged rule offering a second option, `strict`, whose remediation differs
/// from the default's.
fn corpus_with_two_options() -> camerata_rules::RuleSet {
    let mut merged = rule(MERGED, MERGED_TEXT);
    let mut strict = merged.options[0].clone();
    strict.id = "strict".to_string();
    strict.label = "Strict".to_string();
    strict.remediation = Some(STRICT_TEXT.to_string());
    merged.options.push(strict);
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule(SURVIVOR, SURVIVOR_TEXT));
    set.push(merged);
    set
}

fn chose_strict() -> std::collections::HashMap<String, String> {
    std::collections::HashMap::from([(MERGED.to_string(), "strict".to_string())])
}

#[test]
fn a_merged_rules_remediation_is_the_option_the_project_chose() {
    // The project chose `strict` for the merged rule: the fix prompt gives that option's
    // remediation, not the default's, and the export's "Also flagged as" text for the same row
    // gives the same option's text (EM ruling on #595, round 1).
    let corpus = corpus_with_two_options();
    let chosen = chose_strict();
    let block = block_with(&survivor(), &corpus, Some(&chosen));
    assert!(
        block.contains(&format!(
            "Rule {MERGED}'s generic remediation (inspiration only, for its rows in this \
             finding): {STRICT_TEXT}\n"
        )),
        "{block}"
    );
    assert!(!block.contains(MERGED_TEXT), "{block}");
    let export_texts = |chosen: &std::collections::HashMap<String, String>| -> Vec<String> {
        crate::report_export::merged_rule_fix_parts(SURVIVOR, Some(&corpus), &survivor(), chosen)
            .into_iter()
            .map(|m| m.text)
            .collect()
    };
    let export = export_texts(&chosen);
    assert_eq!(export.len(), 1, "{export:?}");
    assert!(export[0].contains(STRICT_TEXT), "{export:?}");
    // With no choice made, both read the default option.
    let none = std::collections::HashMap::new();
    let block = block_with(&survivor(), &corpus, Some(&none));
    assert!(block.contains(MERGED_TEXT), "{block}");
    assert!(!block.contains(STRICT_TEXT), "{block}");
    let export = export_texts(&none);
    assert!(export[0].contains(MERGED_TEXT), "{export:?}");
}

#[test]
fn a_merged_rules_remediation_is_left_out_when_the_choices_are_unknown() {
    // The project's choices were not given: no remediation is shown for the merged rule, and the
    // fix must still cover its row.
    let block = block_with(&survivor(), &corpus_with_two_options(), None);
    assert!(
        !block.contains(&format!("Rule {MERGED}'s generic remediation")),
        "{block}"
    );
    assert!(!block.contains(MERGED_TEXT), "{block}");
    assert!(!block.contains(STRICT_TEXT), "{block}");
    assert!(
        block.contains(&format!("Also covers rule {MERGED} at src/orders.ts:20\n")),
        "{block}"
    );
}

#[test]
fn a_choice_the_merged_rule_no_longer_has_gives_the_remediation_of_its_default() {
    let corpus = corpus_with_two_options();
    let gone = std::collections::HashMap::from([(MERGED.to_string(), "gone".to_string())]);
    let block = block_with(&survivor(), &corpus, Some(&gone));
    assert!(block.contains(MERGED_TEXT), "{block}");
    assert!(!block.contains(STRICT_TEXT), "{block}");
    // The export's text for the same row is the same option's.
    let export =
        crate::report_export::merged_rule_fix_parts(SURVIVOR, Some(&corpus), &survivor(), &gone);
    assert_eq!(export.len(), 1);
    assert!(export[0].text.contains(MERGED_TEXT), "{}", export[0].text);
}

#[tokio::test]
async fn the_fix_stage_sends_the_chosen_options_remediation_for_a_merged_rule() {
    // The run's path: the chosen options passed to the stage reach the prompt the model reads.
    let llm = ReadsThePrompt {
        prompts: std::sync::Mutex::new(Vec::new()),
    };
    let corpus = corpus_with_two_options();
    let chosen = chose_strict();
    let (_, failed) = generate_fix_specifics_in(
        &llm,
        "o/r",
        vec![survivor()],
        &files(),
        None,
        None,
        Some(&corpus),
        Some(&chosen),
        super::stage_batch::StageRoute::default(),
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    let prompts = llm.prompts.lock().unwrap();
    assert_eq!(prompts.len(), 1, "one call");
    assert!(prompts[0].contains(STRICT_TEXT), "{}", prompts[0]);
    assert!(!prompts[0].contains(MERGED_TEXT), "{}", prompts[0]);
}

#[test]
fn a_finding_with_no_merged_rule_has_no_merged_rule_lines() {
    let mut f = survivor();
    f.flagged_by.retain(|b| b.rule_id != MERGED);
    let block = block_for(&f);
    assert!(!block.contains("Also covers rule"), "{block}");
    assert!(!block.contains("also covers the rows of rule"), "{block}");
}

#[test]
fn the_merged_rows_code_is_evidence_the_fix_may_name() {
    // `pageSize` is only on the merged row's line: the grounding evidence holds it, so a fix that
    // names it is grounded in what the prompt showed.
    let evidence = fix_evidence_blob(&survivor(), &files());
    assert!(evidence.contains("pageSize"), "{evidence}");
    assert!(evidence.contains("src/orders.ts:20"), "{evidence}");
}

/// A stand-in model that writes, for each finding, a fix covering exactly what its prompt asks:
/// the survivor's query, and the merged rule's row only when the prompt lists that row.
struct ReadsThePrompt {
    prompts: std::sync::Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl LlmPort for ReadsThePrompt {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.prompts.lock().unwrap().push(req.prompt.clone());
        let ids = super::reply_schemas::check::prompt_ids(&req.prompt);
        let mut fix =
            "Bind `orderId` as a query parameter instead of joining it into `sql`.".to_string();
        if req
            .prompt
            .contains(&format!("Also covers rule {MERGED} at src/orders.ts:20"))
        {
            fix.push_str(" Parse `pageSize` as a number before it reaches the query.");
        }
        let fixes: Vec<serde_json::Value> = ids
            .iter()
            .map(|id| serde_json::json!({"id": id, "fix": fix}))
            .collect();
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: serde_json::json!({ "fixes": fixes }).to_string(),
            model: "stub".to_string(),
            backend: "stub".to_string(),
            cost_usd: Some(0.01),
            input_tokens: Some(100),
            output_tokens: Some(50),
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
        let resp = self.complete(req).await?;
        on_delta(&resp.text);
        Ok(resp)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[tokio::test]
async fn the_written_fix_addresses_a_merged_row_of_another_rule() {
    let llm = ReadsThePrompt {
        prompts: std::sync::Mutex::new(Vec::new()),
    };
    let corpus = corpus();
    let (out, failed) = generate_fix_specifics(
        &llm,
        "o/r",
        vec![survivor()],
        &files(),
        None,
        None,
        Some(&corpus),
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(
        out[0].fix_specific.as_deref(),
        Some(
            "Bind `orderId` as a query parameter instead of joining it into `sql`. Parse \
             `pageSize` as a number before it reaches the query."
        ),
        "the written fix covers the merged rule's row"
    );
    assert!(!out[0].needs_review, "the fix passed every check");
    assert_eq!(llm.prompts.lock().unwrap().len(), 1, "one call");
}

#[test]
fn a_run_made_before_the_change_keeps_the_library_text_for_the_merged_rule() {
    // A saved row whose written fix covers only the survivor: the export's fix still carries the
    // merged rule's standard remediation from the library (#586), with no model call.
    let mut f = survivor();
    f.fix_specific =
        Some("Bind `orderId` as a query parameter instead of joining it into `sql`.".to_string());
    let corpus = corpus();
    let fix = crate::report_export::resolve_fix_for_row_chosen(
        SURVIVOR,
        Some(&corpus),
        &f,
        None,
        &std::collections::HashMap::new(),
    )
    .expect("the row's fix");
    assert!(fix.contains(SURVIVOR_TEXT), "{fix}");
    assert!(fix.contains(MERGED_TEXT), "{fix}");
}

/// A row that was not judged under an option of its own (a deterministic check's, say) has the
/// fix of the option its rule was inspected with, in the prompt and in the authored fix it falls
/// back to, as in the exports.
#[test]
fn a_rows_own_rule_is_fixed_the_way_it_was_inspected() {
    let mut own = rule(SURVIVOR, SURVIVOR_TEXT);
    let mut strict = own.options[0].clone();
    strict.id = "strict".to_string();
    strict.remediation = Some(STRICT_TEXT.to_string());
    own.options.push(strict);
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(own);
    let chosen = std::collections::HashMap::from([(SURVIVOR.to_string(), "strict".to_string())]);
    let mut row = survivor();
    row.flagged_by.clear();
    let block = block_with(&row, &corpus, Some(&chosen));
    assert!(block.contains(STRICT_TEXT), "{block}");
    assert!(!block.contains(SURVIVOR_TEXT), "{block}");
    // No file is given, so there is no code to ask the model about.
    let mut rows = vec![row.clone()];
    let (left, handled) = apply_authored_remediation_without_model(
        &mut rows,
        vec![0],
        &[],
        Some(&corpus),
        Some(&chosen),
    );
    assert_eq!((left.len(), handled), (0, 1));
    assert_eq!(rows[0].fix_specific.as_deref(), Some(STRICT_TEXT));
    // A row that was judged under an option keeps that one.
    row.evaluated_option_id = Some("default".to_string());
    assert!(block_with(&row, &corpus, Some(&chosen)).contains(SURVIVOR_TEXT));
}
