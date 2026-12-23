//! Why a finding has no fix, when its batch was never sent: the spend limit and the outage stop
//! (#582) each name themselves.

use super::*;

fn finding(path: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/acme-api".to_string(),
        path: path.to_string(),
        line,
        rule_id: "AI-UNCHECKED-INPUT".to_string(),
        severity: "high".to_string(),
        ..Finding::default()
    }
}

#[test]
fn a_batch_the_outage_stop_refused_says_so_and_not_the_spend_limit() {
    let findings = vec![finding("src/a.rs", 1), finding("src/b.rs", 2)];
    let mut ledger = FixLedger::default();
    ledger.miss(&[0], FixMiss::CapStopped);
    ledger.miss(&[1], FixMiss::OutageStopped);
    let why = fix_rejections(
        &findings,
        &[0, 1],
        &std::collections::HashMap::new(),
        &ledger,
    );
    assert_eq!(
        why,
        vec![
            "src/a.rs:1 AI-UNCHECKED-INPUT: the spend limit stopped the call".to_string(),
            "src/b.rs:2 AI-UNCHECKED-INPUT: the run stopped because the model provider could not \
             be reached, so the call was not sent"
                .to_string(),
        ]
    );
    // Neither was sent, so neither counts as a transport failure.
    let tally = ledger.outcome(&[0, 1], 0);
    assert_eq!(tally.cap_stopped, 2);
    assert_eq!(tally.transport_failed, 0);
}

// ── the authored fallback, with model redaction off (#856 story 3, review round 6) ─────────────

#[test]
fn an_authored_fallback_quoting_a_key_known_by_its_context_is_masked_with_model_redaction_off() {
    let key = camerata_secrets::fixtures::wallet_hex_key(570);
    let mut rule = camerata_rules::bare_rule("ARCH-X-1", "universal");
    rule.options = vec![camerata_rules::RuleOption {
        id: "only".to_string(),
        label: "only".to_string(),
        directive: "d".to_string(),
        why: String::new(),
        remediation: Some(format!(
            "Move `const k = \"{key}\";` into your secrets manager and rotate it."
        )),
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates: false,
    }];
    rule.default_option = Some("only".to_string());
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(rule);
    let mut findings = vec![Finding {
        rule_id: "ARCH-X-1".to_string(),
        ..finding("src/a.rs", 1)
    }];
    // A reply that tells the client to redo what is done is worse than the authored fix.
    let worse = FixReply {
        text: "Redo it.".to_string(),
        failures: vec![FixFailure::MethodologyLeak("a scan".to_string())],
    };
    let _off = crate::onboard::redact::RedactionOffOnThisThread::hold();
    settle_fix_wording(&mut findings, 0, &[worse], Some(&corpus), None);
    let fix = findings[0]
        .fix_specific
        .as_deref()
        .expect("the authored fix");
    assert!(!fix.contains(&key[2..]), "the key is in the fix");
    assert!(fix.contains("private signing material"));
}
