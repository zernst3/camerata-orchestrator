//! #1111: list 1 of the framework wording contract on the text a model writes for a client.

use std::collections::BTreeMap;

use camerata_api_types::package_paths::INSPECTION_JSON;
use camerata_rules::{framework_claim_hits, ClaimKind, FrameworkRegistry, FRAMEWORK_CLAIM_WORDS};

use super::{current_flags, RowWording, WORDING_PARAGRAPH};
use crate::ai_audit::agent_finder::reply::FINDER_BUSINESS_CAPTURE;
use crate::onboard::Finding;
use crate::release_gate::framework_claims;

fn finding(detail: &str) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: "src/export.rs".to_string(),
        line: 4,
        rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        severity: "medium".to_string(),
        snippet: "run(query)".to_string(),
        detail: detail.to_string(),
        ..Finding::default()
    }
}

fn flags(f: &Finding) -> Vec<String> {
    RowWording::of([f]).flags_of(f)
}

/// Every system prompt whose reply a client reads.
fn client_prose_prompts() -> Vec<(&'static str, String)> {
    use crate::ai_audit as ai;
    use crate::ai_audit::agent_finder::brief_text;
    vec![
        ("finder", ai::audit_system_prompt_with(false)),
        ("finder, terse", ai::audit_system_prompt_with(true)),
        ("SOC-2 gap", ai::soc2_gap_system_prompt()),
        ("deep security", ai::deep_security_system_prompt_with(false)),
        (
            "deep security, terse",
            ai::deep_security_system_prompt_with(true),
        ),
        ("threat model", ai::threat_model_system_prompt()),
        (
            "full detail",
            ai::detail_regen::detail_regen_system_prompt(),
        ),
        ("fix", ai::fix_specific_system_prompt()),
        (
            "group review",
            ai::group_review::group_review_system_prompt(),
        ),
        (
            "rule summary",
            ai::group_review::rule_summary_system_prompt(),
        ),
        ("finder piece brief", brief_text::PIECE_BRIEF.to_string()),
        ("finder joints brief", brief_text::JOINTS_BRIEF.to_string()),
    ]
}

#[test]
fn every_prompt_for_client_prose_forbids_the_words_and_uses_none_of_them_itself() {
    let registry = FrameworkRegistry::bundled().expect("the registry parses");
    let rule = WORDING_PARAGRAPH.trim();
    for (stage, prompt) in client_prose_prompts() {
        assert_eq!(
            prompt.matches(rule).count(),
            1,
            "{stage} carries the rule once"
        );
        let rest = prompt.replace(rule, "");
        let used: Vec<String> = framework_claim_hits(&rest, &registry)
            .into_iter()
            .filter(|h| h.kind == ClaimKind::Word)
            .map(|h| h.found)
            .collect();
        assert!(used.is_empty(), "{stage} still uses {used:?}");
    }
}

#[test]
fn the_instruction_names_every_word_of_list_one() {
    for word in FRAMEWORK_CLAIM_WORDS {
        assert!(
            WORDING_PARAGRAPH.contains(word.word),
            "the instruction does not name {}",
            word.word
        );
    }
}

#[test]
fn a_word_in_any_text_a_model_wrote_is_flagged_by_word() {
    let mut f = finding("The export is not Compliant \u{2014} it writes every column.");
    f.fix_specific = Some("Make the handler conform to the list.".to_string());
    f.captures.insert(
        FINDER_BUSINESS_CAPTURE.to_string(),
        "A buyer may ask for a certification.".to_string(),
    );
    assert_eq!(
        flags(&f),
        [
            "claim_word:certification",
            "claim_word:compliant",
            "claim_word:conform"
        ]
    );
}

#[test]
fn a_route_in_backticks_a_rule_id_and_the_rows_own_folder_raise_no_flag() {
    assert!(flags(&finding("`/api/compliance/export` returns every column.")).is_empty());
    assert!(flags(&finding("This breaks ORCH-CONFORMANCE-1 on one path.")).is_empty());
    let mut f = finding("The handler in compliance-service/export.rs returns every column.");
    f.path = "compliance-service/export.rs".to_string();
    assert!(flags(&f).is_empty());
}

#[test]
fn a_word_alone_in_backticks_is_still_flagged() {
    assert_eq!(
        flags(&finding("The footer says `certified` to every visitor.")),
        ["claim_word:certified"]
    );
}

#[test]
fn sealing_a_report_writes_the_flag_on_its_row() {
    let mut report = crate::release_gate::tests::scan_report();
    report
        .findings
        .push(finding("The export is not compliant."));
    let sealed = report.seal();
    let row = sealed
        .findings
        .iter()
        .find(|f| f.path == "src/export.rs")
        .expect("the row");
    assert!(
        crate::review_flags::flags_of(row).contains(&"claim_word:compliant".to_string()),
        "{:?}",
        crate::review_flags::flags_of(row)
    );
}

#[test]
fn an_edit_that_rewords_the_text_clears_the_flag_and_one_that_adds_a_word_raises_it() {
    let mut f = finding("The export is not compliant.");
    let at_seal = flags(&f);
    crate::review_flags::set_stage_flags(&mut f, crate::review_flags::FlagStage::Content, at_seal);
    assert_eq!(current_flags(&f), ["claim_word:compliant"]);
    f.detail = "The export writes columns the list does not name.".to_string();
    assert!(current_flags(&f).is_empty());
    f.detail = "The export is certified.".to_string();
    assert_eq!(current_flags(&f), ["claim_word:certified"]);
}

fn archive(inspection: serde_json::Value) -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([(
        INSPECTION_JSON.to_string(),
        serde_json::to_vec(&inspection).expect("json"),
    )])
}

fn refusals(entries: &BTreeMap<String, Vec<u8>>) -> usize {
    framework_claims::archive_problems(entries, None, &BTreeMap::new()).len()
}

/// The PDF sets inline code without its backticks, so the gate reads the code our own JSON
/// quotes and excuses it where it stands without them.
#[test]
fn the_gate_excuses_a_quoted_route_in_text_that_lost_its_backticks() {
    let mut entries = archive(serde_json::json!({
        "findings": [{"detail": "`/api/compliance/export` returns every column."}]
    }));
    entries.insert(
        "README.txt".to_string(),
        b"/api/compliance/export returns every column.".to_vec(),
    );
    assert_eq!(refusals(&entries), 0);
    entries.insert(
        "README.txt".to_string(),
        b"The export is compliant.".to_vec(),
    );
    assert_eq!(refusals(&entries), 1);
}

#[test]
fn the_gate_excuses_a_quoted_route_that_is_a_code_run_of_the_pdf_data() {
    let data = |text: &str| {
        serde_json::json!({"fix": [
            {"code": true, "text": "/api/compliance/export"},
            {"code": false, "text": text}
        ]})
        .to_string()
    };
    let problems = |data: String| {
        let owned = framework_claims::owned_names_of(&[data.as_bytes()]);
        framework_claims::pdf_data_problems(&data, &owned).len()
    };
    assert_eq!(problems(data("returns every column.")), 0);
    assert_eq!(problems(data("is certified.")), 1);
}
