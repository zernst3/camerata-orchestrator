//! A recommendation's evidence is redacted before the 200 character cap that makes its snippet,
//! so the cap cannot cut a key in half (#856 story 3, review round 5).

use super::*;

#[test]
fn a_key_that_straddles_the_200th_character_of_the_evidence_is_masked_not_cut() {
    let key = camerata_secrets::fixtures::hex64(560);
    let evidence = format!(
        ".env:3 {} {key} // wallet private key",
        "config ".repeat(24)
    );
    let cut_at = evidence
        .char_indices()
        .nth(200)
        .map(|(i, _)| i)
        .expect("the evidence is longer than the cap");
    let key_start = evidence.find(&key).expect("the key is in the evidence");
    assert!(
        key_start < cut_at && cut_at < key_start + key.len(),
        "the cap falls inside the key"
    );
    let good = RuleOptionView {
        id: "good".to_string(),
        label: "Keys live in a vault".to_string(),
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
        rule_id: "ARCH-X-1".to_string(),
        recommended_option_id: "good".to_string(),
        evidence: Some(evidence),
        currently_followed: Some(true),
        ..RuleRecommendation::default()
    };
    let rows = conventions_observed_findings("acme/app", &[], &[rec], &alternatives);
    assert_eq!(rows.len(), 1);
    let partial = &key[..24];
    assert!(
        !rows[0].snippet.contains(partial),
        "a part of the key is in the snippet"
    );
}
