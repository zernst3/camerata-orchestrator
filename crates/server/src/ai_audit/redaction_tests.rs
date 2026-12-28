//! Construction-time redaction at the AI-tier producers (docs/design/2026-10-23_secret-
//! redaction-and-release-gate.md section 4.2, paths A8 to A14 and B1 to B3) and the model-prompt
//! choke point (section 5). Every secret is built at runtime by `camerata_secrets::fixtures`.

use camerata_api_types::audit::FindingKind;
use camerata_secrets::fixtures::{planted, Planted};
use camerata_secrets::{detect_secrets, SecretShape};

use super::*;
use crate::llm::{LlmPort, LlmRequest, LlmResponse};

fn secret() -> Planted {
    planted(SecretShape::SupabaseSecretKey)
}

/// Whether the planted value appears anywhere in the serialized finding.
fn leaks(f: &Finding, p: &Planted) -> bool {
    serde_json::to_string(f)
        .expect("a finding serializes")
        .contains(&p.value)
}

#[test]
fn parse_ai_findings_redacts_model_code_and_detail() {
    let p = secret();
    let raw = serde_json::json!({
        "findings": [{
            "rule": "AI-SECRETS",
            "severity": "critical",
            "title": format!("Key committed: {}", p.value),
            "code": p.text,
            "detail": format!("The line {} holds a live credential.", p.value),
            "path": ".env",
            "line": 3,
            "captures": {"bucket": p.value},
        }]
    })
    .to_string();
    let (findings, _) = parse_ai_findings("acme/app", &raw, &std::collections::HashSet::new());
    assert_eq!(findings.len(), 1);
    assert!(!leaks(&findings[0], &p), "model code or detail leaked");
    assert!(
        findings[0].snippet.contains("sb_secret_…"),
        "{}",
        findings[0].snippet
    );
}

#[test]
fn violating_option_and_convention_rows_redact_evidence_and_reasoning() {
    let p = secret();
    let option = RuleOptionView {
        id: "bad".to_string(),
        label: format!("Keys live in code {}", p.value),
        directive: "d".to_string(),
        why: "w".to_string(),
        violates: true,
    };
    let mut selected = vec![crate::scan_routing::AuditRule::new("ARCH-X-1", "d")];
    let evidence = format!(".env:3 {}", p.text);
    let reasoning = format!("because {}", p.value);
    let violating = apply_alternative_decision(
        &mut selected,
        "acme/app",
        "ARCH-X-1",
        std::slice::from_ref(&option),
        &option,
        &reasoning,
        Some(&evidence),
    )
    .expect("a violating option yields a finding");
    assert!(!leaks(&violating, &p), "violating-option row leaked");

    let good = RuleOptionView {
        id: "good".to_string(),
        label: format!("Keys live in a vault {}", p.value),
        directive: "d".to_string(),
        why: "w".to_string(),
        violates: false,
    };
    let alternatives = vec![RuleAlternatives {
        rule_id: "ARCH-X-1".to_string(),
        options: vec![good],
        selected_option_id: Some("good".to_string()),
        kind: None,
    }];
    let rec = RuleRecommendation {
        repo: String::new(),
        rule_id: "ARCH-X-1".to_string(),
        recommended_option_id: "good".to_string(),
        recommendation_reasoning: reasoning.clone(),
        evidence: Some(evidence),
        currently_followed: Some(true),
        ..RuleRecommendation::default()
    };
    let convention = conventions_observed_findings("acme/app", &[], &[rec], &alternatives);
    assert_eq!(convention.len(), 1);
    assert!(!leaks(&convention[0], &p), "convention-observed row leaked");

    let no_conv_rec = RuleRecommendation {
        repo: String::new(),
        rule_id: "ARCH-Y-1".to_string(),
        no_convention: true,
        recommendation_reasoning: reasoning,
        observed_options: vec![camerata_api_types::audit::ObservedOptionUsage {
            option_id: "good".to_string(),
            label: format!("Keys in a vault {}", p.value),
            sites: Some(2),
        }],
        ..RuleRecommendation::default()
    };
    let no_conv = no_convention_findings("acme/app", &[no_conv_rec]);
    assert_eq!(no_conv.len(), 1);
    assert!(!leaks(&no_conv[0], &p), "no-convention row leaked");

    let skipped = not_assessed_findings("acme/app", &[("ARCH-Z-1".to_string(), p.text.clone())]);
    assert_eq!(skipped.len(), 1);
    assert!(!leaks(&skipped[0], &p), "not-assessed row leaked");
}

fn raw_finding(p: &Planted, line: usize) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: ".env".to_string(),
        line,
        rule_id: "SEC-NO-VENDOR-TOKEN-1".to_string(),
        severity: "high".to_string(),
        snippet: p.text.clone(),
        detail: format!("holds {}", p.value),
        fix_specific: Some(format!("Replace {} with an env var.", p.value)),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }
}

#[test]
fn merge_location_group_output_is_redacted_when_a_member_was_not() {
    // Belt and braces: both members bypass construction-time redaction (as a carried-forward
    // cache row from before the fix would), and the merged row still comes out clean.
    let p = secret();
    let files = vec![(".env".to_string(), format!("# top\n{}\n", p.text))];
    let mut other = raw_finding(&p, 2);
    other.rule_id = "SEC-NO-HARDCODED-SECRETS-1".to_string();
    let merged = crate::review_tree::collapse_and_group(vec![raw_finding(&p, 2), other], &files);
    assert!(!merged.is_empty());
    for f in &merged {
        assert!(!leaks(f, &p), "merged row leaked");
    }
}

#[test]
fn grouped_rows_are_redacted_when_a_member_was_not() {
    let p = secret();
    let mut a = raw_finding(&p, 2);
    a.category = Some("arch-conformance".to_string());
    a.confidence = Some("needs-review".to_string());
    a.severity = "low".to_string();
    let mut b = a.clone();
    b.line = 9;
    let files = vec![(".env".to_string(), format!("x\n{}\n", p.text))];
    let grouped = crate::review_tree::collapse_and_group(vec![a, b], &files);
    assert_eq!(grouped.len(), 2, "two rows in, two rows out");
    for f in &grouped {
        assert!(!leaks(f, &p), "grouped row leaked");
    }

    let merged = cluster_heads(vec![raw_finding(&p, 2), raw_finding(&p, 3)], &files);
    for f in &merged {
        assert!(!leaks(f, &p), "semantic group row leaked");
    }
}

#[test]
fn the_stage1_reason_kept_on_the_row_is_redacted_and_never_reaches_the_detail() {
    let p = secret();
    let findings = vec![Finding {
        detail: "A finding.".to_string(),
        ..raw_finding(&p, 3)
    }];
    let raw = serde_json::json!({"verdicts": [{
        "index": 0, "real": "unclear",
        "reason": format!("the key {} may be a test value", p.value),
    }]})
    .to_string();
    let out = apply_verdicts(&raw, findings);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].detail, "A finding.", "the client text is untouched");
    assert!(!out[0].detail.contains(&p.value));
    assert!(detect_secrets(&out[0].detail).is_empty());
    // The reason kept on the row for the group reviewer is redacted too.
    let kept = out[0]
        .captures
        .get(crate::ai_audit::STAGE1_CAPTURE)
        .expect("the stage 1 verdict is kept on the row");
    assert!(!kept.contains(&p.value), "{kept}");
}

/// Replies with one canned body to every call and records every request.
struct Stub {
    text: String,
    seen: std::sync::Mutex<Vec<LlmRequest>>,
}

impl Stub {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            seen: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Every system prompt and user prompt sent, concatenated.
    fn everything_sent(&self) -> String {
        self.seen
            .lock()
            .expect("lock")
            .iter()
            .map(|r| format!("{}\n{}", r.system.clone().unwrap_or_default(), r.prompt))
            .collect::<Vec<_>>()
            .join("\n=====\n")
    }
}

#[async_trait::async_trait]
impl LlmPort for Stub {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        let text = super::reply_schemas::check::address_by_id(&req.prompt, &self.text);
        self.seen.lock().expect("lock").push(req);
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text,
            model: "stub".to_string(),
            backend: "stub".to_string(),
            cost_usd: None,
            input_tokens: None,
            output_tokens: None,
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
async fn fix_specific_assignment_redacts_model_text_before_the_self_check() {
    let p = secret();
    // The finding was redacted at construction; the MODEL's fix repeats the raw value anyway.
    let mut finding = raw_finding(&p, 3);
    crate::onboard::redact::redact_finding(&mut finding);
    finding.fix_specific = None;
    let reply = serde_json::json!({"fixes": [{
        "index": 0,
        "fix": format!("Move the value {} on line 3 of `.env` into your secrets manager.", p.value),
    }]})
    .to_string();
    let stub = Stub::new(&reply);
    let files = vec![(".env".to_string(), format!("# top\n\n{}\n", p.text))];
    let (out, _) =
        generate_fix_specifics(&stub, "acme/app", vec![finding], &files, None, None, None).await;
    assert_eq!(out.len(), 1);
    let fix = out[0].fix_specific.as_deref().expect("a fix was assigned");
    assert!(!fix.contains(&p.value), "fix leaked: {fix}");
    assert!(
        fix.contains("sb_secret_…"),
        "the redacted form stands in: {fix}"
    );
}

#[tokio::test]
async fn fix_specific_prompt_carries_no_secret_value_and_forbids_repeating_one() {
    let p = secret();
    let prompt = fix_specific_system_prompt();
    assert!(prompt.contains("NEVER repeat a credential value"));
    assert!(prompt.contains("deliberate redaction"));

    let mut finding = raw_finding(&p, 3);
    finding.fix_specific = None;
    // The finding is NOT pre-redacted here: the prompt builder must still never send the value
    // because the file set it reads is the model-facing (redacted) one.
    let files = crate::onboard::redact::files_for_model_with(
        &[(".env".to_string(), format!("# top\n\n{}\n", p.text))],
        true,
    );
    crate::onboard::redact::redact_finding(&mut finding);
    let stub = Stub::new(r#"{"fixes":[]}"#);
    let _ =
        generate_fix_specifics(&stub, "acme/app", vec![finding], &files, None, None, None).await;
    let sent = stub.everything_sent();
    assert!(
        !sent.contains(&p.value),
        "the fix-specific prompt carried the value"
    );
    assert!(
        sent.contains("sb_secret_…"),
        "the redacted form is what the model sees"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fix_specific_entry_point_redacts_raw_files_before_the_model_reads_them() {
    // The caller hands over the RAW scanned files, as `onboard` does. The entry point itself
    // must route them through `files_for_model` before building the context window.
    let p = secret();
    let mut finding = raw_finding(&p, 3);
    finding.fix_specific = None;
    crate::onboard::redact::redact_finding(&mut finding);
    let raw_files = vec![(".env".to_string(), format!("# top\n\n{}\n", p.text))];
    let stub = Stub::new(r#"{"fixes":[]}"#);
    let _ = generate_fix_specifics(
        &stub,
        "acme/app",
        vec![finding],
        &raw_files,
        None,
        None,
        None,
    )
    .await;
    let sent = stub.everything_sent();
    assert!(
        !sent.contains(&p.value),
        "generate_fix_specifics sent the raw file to the model"
    );
    assert!(
        sent.contains("sb_secret_…"),
        "the redacted form is what the model sees"
    );
}

// ---- model-prompt redaction (section 5): every builder, end to end ------------------------

/// A repo whose `.env` holds the planted secret on line 3 and whose source quotes it again.
fn leaky_repo(p: &Planted) -> Vec<(String, String)> {
    vec![
        (".env".to_string(), format!("# production\n\n{}\n", p.text)),
        (
            "src/config.ts".to_string(),
            format!("export const client = make(\"{}\");\n", p.value),
        ),
    ]
}

fn two_options() -> Vec<RuleAlternatives> {
    let option = |id: &str, violates: bool| RuleOptionView {
        id: id.to_string(),
        label: format!("option {id}"),
        directive: format!("directive {id}"),
        why: "why".to_string(),
        violates,
    };
    vec![RuleAlternatives {
        rule_id: "ARCH-X-1".to_string(),
        options: vec![option("a", false), option("b", false)],
        selected_option_id: Some("a".to_string()),
        kind: None,
    }]
}

#[test]
fn build_digest_over_files_for_model_contains_no_secret_value() {
    let p = secret();
    let digest = build_digest(
        &crate::onboard::redact::files_for_model_with(&leaky_repo(&p), true),
        &crate::prompt_frame::FrameNonce::generate(),
    );
    assert!(!digest.contains(&p.value), "the digest carried the value");
    assert!(
        digest.contains("sb_secret_\u{2026}"),
        "the redacted form is in the digest"
    );
    assert!(digest.contains(".env"), "the file is still in the digest");
}

#[test]
fn fix_context_window_never_contains_a_secret_value() {
    let p = secret();
    let files = crate::onboard::redact::files_for_model_with(&leaky_repo(&p), true);
    let window = fix_context_window(&files, ".env", 3, 8);
    assert!(!window.is_empty());
    assert!(
        !window.contains(&p.value),
        "the context window carried the value"
    );
}

#[tokio::test]
async fn audit_repo_passes_alternatives_and_calibration_prompts_contain_no_secret_value() {
    let p = secret();
    let stub = Stub::new("{}");
    let selected = vec![("ARCH-X-1".to_string(), "A rule.".to_string())];
    let _ = audit_repo(
        &stub,
        "acme/app",
        &leaky_repo(&p),
        &crate::scan_routing::rules_from_pairs(&selected),
        &two_options(),
        &std::collections::HashMap::new(),
        None,
        None,
        ScanMode::Parallel,
        false,
        None,
        None,
        None,
        Some(&leaky_repo(&p)),
    )
    .await;
    let sent = stub.everything_sent();
    assert!(!sent.is_empty(), "the audit made model calls");
    assert!(
        !sent.contains(&p.value),
        "a model request (audit pass, alternatives pass or repo map) carried the value"
    );
    assert!(
        sent.contains("sb_secret_\u{2026}"),
        "the model saw the redacted form"
    );
}

#[tokio::test]
async fn deep_lens_prompts_contain_no_secret_value() {
    let p = secret();
    let stub = Stub::new("{}");
    let _ = run_deep_tier(
        &stub,
        "acme/app",
        &leaky_repo(&p),
        None,
        ScanMode::Parallel,
        None,
        None,
        true,
    )
    .await;
    let sent = stub.everything_sent();
    assert!(!sent.is_empty(), "the deep tier made model calls");
    assert!(
        !sent.contains(&p.value),
        "a deep lens prompt carried the value"
    );
}

#[tokio::test]
async fn verify_findings_prompt_contains_only_redacted_snippets() {
    let p = secret();
    // Deliberately NOT pre-redacted: a row that bypassed construction must still not reach the
    // calibration model raw.
    let findings = vec![raw_finding(&p, 3)];
    let stub = Stub::new(r#"{}"#);
    // The code window is cut from the file as given: a file that bypassed the run's own
    // redaction must not reach the model raw through the window either.
    let files = vec![(".env".to_string(), format!("x\ny\n{}\nz\n", p.text))];
    let _ = verify_findings(
        &stub,
        "acme/app",
        findings,
        None,
        None,
        None,
        &Stage1Inputs::new("").with_files(&files),
    )
    .await;
    let sent = stub.everything_sent();
    assert!(
        sent.contains("The finding (scanned severity"),
        "the calibration prompt was built"
    );
    assert!(
        sent.contains("The code around the site"),
        "the window was built from the file"
    );
    assert!(
        !sent.contains(&p.value),
        "the calibration prompt carried the value"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn model_prompt_redaction_flag_off_sends_raw_and_warns() {
    let p = secret();
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_MODEL_PROMPT_REDACTION", "false");
    let stub = Stub::new("{}");
    let selected = vec![("ARCH-X-1".to_string(), "A rule.".to_string())];
    let _ = audit_repo(
        &stub,
        "acme/app",
        &leaky_repo(&p),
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
    .await;
    assert!(
        stub.everything_sent().contains(&p.value),
        "with the operator flag OFF the raw code goes to the model"
    );
}

#[test]
fn every_system_prompt_explains_the_redaction_markers() {
    let prompts = [
        ("audit", audit_system_prompt()),
        ("verify", verify_system_prompt()),
        ("alternatives", alternatives_system_prompt()),
        ("fix-specific", fix_specific_system_prompt()),
        ("soc2", soc2_gap_system_prompt()),
        ("deep-security", deep_security_system_prompt()),
        ("threat-model", threat_model_system_prompt()),
        (
            "clone-judge",
            crate::onboard::clone_advisory::prompt::system_prompt(
                camerata_checks::clone_rules::CloneRule::SingleSourceLogic,
            ),
        ),
    ];
    for (name, prompt) in prompts {
        assert!(
            prompt.contains("deliberate redaction, not a bug in the code"),
            "{name} prompt does not explain redaction markers"
        );
        assert!(
            prompt.contains("Never reproduce a credential value"),
            "{name} prompt does not forbid reproducing a value"
        );
    }
}

// ---- published example keys: client masking must not change severity or model input ------------

/// A documentation key in `.env.example` is a placeholder row: after the client redaction it is
/// still capped at the placeholder ceiling (the mask's ellipsis is not a redacted REAL value).
#[test]
fn a_published_example_key_in_an_example_file_keeps_its_placeholder_cap() {
    let key = camerata_secrets::fixtures::stripe_docs_test_key();
    let mut finding = Finding {
        repo: "acme/portal".to_string(),
        path: ".env.example".to_string(),
        line: 2,
        rule_id: "SEC-NO-VENDOR-TOKEN-1".to_string(),
        severity: "high".to_string(),
        snippet: format!("STRIPE_SECRET_KEY={key}"),
        detail: "A key in a file".to_string(),
        ..Finding::default()
    };
    crate::onboard::redact::redact_finding(&mut finding);
    assert!(!finding.snippet.contains(&key), "{}", finding.snippet);
    finding_merge::cap_placeholder_severity(&mut finding);
    assert_eq!(finding.severity, "low", "the placeholder cap was lost");
    // A real secret, redacted, in the same file is still NOT capped.
    let real = secret();
    let mut leak = Finding {
        path: ".env.example".to_string(),
        rule_id: "SEC-NO-VENDOR-TOKEN-1".to_string(),
        severity: "high".to_string(),
        snippet: real.text,
        ..Finding::default()
    };
    crate::onboard::redact::redact_finding(&mut leak);
    finding_merge::cap_placeholder_severity(&mut leak);
    assert_eq!(leak.severity, "high");
}

/// The model reads the documentation key as it is: only the client text is masked.
#[test]
fn a_published_example_key_survives_the_model_side_redaction() {
    let key = camerata_secrets::fixtures::stripe_docs_test_key();
    let files = vec![(
        "src/billing.js".to_string(),
        format!("const k = '{key}';\n"),
    )];
    let out = crate::onboard::redact::files_for_model_with(&files, true);
    assert!(out[0].1.contains(&key), "{}", out[0].1);
}

#[tokio::test]
async fn a_fix_text_quoting_a_key_known_by_its_context_is_masked_with_model_redaction_off() {
    let p = secret();
    let key = camerata_secrets::fixtures::wallet_hex_key(543);
    let mut finding = raw_finding(&p, 3);
    crate::onboard::redact::redact_finding(&mut finding);
    finding.fix_specific = None;
    let reply = serde_json::json!({"fixes": [{
        "index": 0,
        "fix": format!("Move `const k = \"{key}\";` on line 3 of `.env` into your secrets manager."),
    }]})
    .to_string();
    let stub = Stub::new(&reply);
    let files = vec![(".env".to_string(), format!("# top\n\n{}\n", p.text))];
    let _off = crate::onboard::redact::RedactionOffOnThisThread::hold();
    let (out, _) =
        generate_fix_specifics(&stub, "acme/app", vec![finding], &files, None, None, None).await;
    let fix = out[0].fix_specific.as_deref().expect("a fix was assigned");
    assert!(!fix.contains(&key[2..]), "the key is in the fix");
    assert!(fix.contains("private signing material"));
}
