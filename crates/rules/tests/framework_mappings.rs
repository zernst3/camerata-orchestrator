//! #479: a rule's `[[frameworks]]` mappings, the data shape of epic #386.
//!
//! A mapping says which published framework item (an EU AI Act article, a NIST AI RMF
//! subcategory, an OWASP Top 10 entry) a finding under the rule is evidence for. It is kept apart
//! from `[[sources]]` on purpose: a source says what grounds the rule and is what the citation is
//! built from; a mapping changes no citation (the server's `framework_citation_golden_tests`
//! pins that byte for byte).
//!
//! These tests read the loaded rule through its serialized form (`serde_json::to_value`) where
//! they can, so they compiled and ran red before the field existed: serde drops a key a struct
//! has no field for, which is exactly the silent loss this story closes.

use camerata_rules::{corpus_files_with_unknown_fields, load_corpus, Rule};

/// A minimal valid rule with `extra` appended after its rule level keys.
fn rule_toml(id: &str, extra: &str) -> String {
    format!(
        r#"
id = "{id}"
version = 1
title = "Synthetic framework mapping fixture"
enforcement = "structured"
kind = "defect"
inspectable = true
default = true
verification = "grounded"

[[sources]]
url = "https://example.com/standard"
title = "Example Standard"

[decision]
question = "Synthetic?"
default = "do-it"

[[option]]
id = "do-it"
label = "Do it"
directive = "Do the correct thing."
why = "The natural fit."
{extra}
"#
    )
}

const TWO_MAPPINGS: &str = r#"
[[frameworks]]
framework = "eu-ai-act"
reference = "Article 15(1)"
title = "Accuracy, robustness and cybersecurity"
url = "https://eur-lex.europa.eu/eli/reg/2024/1689/oj"
relation = "evidence for"
confirmed = "2026-12-01"

[[frameworks]]
framework = "owasp-llm-2025"
reference = "LLM01:2025"
title = "Prompt Injection"
url = "https://genai.owasp.org/llmrisk/llm01-prompt-injection/"
relation = "relates to"
confirmed = "2026-12-02"
"#;

/// Write `files` into a `universal/` folder of a fresh temp corpus.
fn synthetic_corpus(files: &[(&str, String)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let domain = dir.path().join("universal");
    std::fs::create_dir_all(&domain).expect("mkdir universal");
    for (name, body) in files {
        std::fs::write(domain.join(name), body).expect("write fixture");
    }
    dir
}

async fn load_one(body: String) -> Rule {
    let dir = synthetic_corpus(&[("fixture-1.toml", body)]);
    let set = load_corpus(dir.path()).await.expect("the fixture loads");
    let rule = set.iter().next().expect("one rule").clone();
    rule
}

#[tokio::test]
async fn a_rules_frameworks_blocks_load_in_file_order() {
    let rule = load_one(rule_toml("FW-FIXTURE-1", TWO_MAPPINGS)).await;
    let json = serde_json::to_value(&rule).expect("the rule serializes");
    assert_eq!(
        json["frameworks"],
        serde_json::json!([
            {
                "framework": "eu-ai-act",
                "reference": "Article 15(1)",
                "title": "Accuracy, robustness and cybersecurity",
                "url": "https://eur-lex.europa.eu/eli/reg/2024/1689/oj",
                "relation": "evidence for",
                "confirmed": "2026-12-01"
            },
            {
                "framework": "owasp-llm-2025",
                "reference": "LLM01:2025",
                "title": "Prompt Injection",
                "url": "https://genai.owasp.org/llmrisk/llm01-prompt-injection/",
                "relation": "relates to",
                "confirmed": "2026-12-02"
            }
        ]),
        "the loaded rule carries both mappings, in file order"
    );
    // The mapping is not a source: the sources are exactly the one the file authored.
    assert_eq!(rule.sources.len(), 1);
    assert_eq!(rule.sources[0].title, "Example Standard");
}

#[tokio::test]
async fn a_rule_without_frameworks_has_none_and_serializes_as_before() {
    let rule = load_one(rule_toml("FW-FIXTURE-1", "")).await;
    let json = serde_json::to_value(&rule).expect("the rule serializes");
    assert!(
        json.get("frameworks").is_none(),
        "a rule with no mapping serializes without the key, so a run's rule snapshot of it is \
         byte identical to one written before #479: {json}"
    );
}

#[tokio::test]
async fn a_snapshot_written_before_479_reads_back_with_no_mappings() {
    let rule = load_one(rule_toml("FW-FIXTURE-1", "")).await;
    let json = serde_json::to_string(&rule).expect("serializes");
    assert!(!json.contains("frameworks"));
    let back: Rule = serde_json::from_str(&json).expect("an old snapshot reads");
    assert_eq!(back.content_hash(), rule.content_hash());
}

#[tokio::test]
async fn a_rule_with_mappings_round_trips_through_the_run_snapshot() {
    let rule = load_one(rule_toml("FW-FIXTURE-1", TWO_MAPPINGS)).await;
    let json = serde_json::to_value(&rule).expect("serializes");
    assert!(
        json.get("frameworks").is_some(),
        "the snapshot keeps the mappings"
    );
    let back: Rule = serde_json::from_value(json.clone()).expect("reads back");
    assert_eq!(back.content_hash(), rule.content_hash());
    assert_eq!(serde_json::to_value(&back).expect("serializes"), json);
}

#[tokio::test]
async fn a_misspelled_key_inside_a_frameworks_block_fails_the_unknown_key_gate() {
    let misspelled =
        TWO_MAPPINGS.replacen("reference = \"LLM01:2025\"", "refrence = \"LLM01:2025\"", 1);
    let dir = synthetic_corpus(&[("fixture-1.toml", rule_toml("FW-FIXTURE-1", &misspelled))]);
    let offenders = corpus_files_with_unknown_fields(dir.path())
        .await
        .expect("the gate runs");
    assert_eq!(
        offenders.len(),
        1,
        "exactly the misspelled key: {offenders:#?}"
    );
    let line = &offenders[0];
    assert!(line.contains("\"refrence\""), "names the key: {line}");
    assert!(
        line.contains("[[frameworks]][1]"),
        "names the block: {line}"
    );
    assert!(line.contains("FW-FIXTURE-1"), "names the rule: {line}");
}

#[tokio::test]
async fn a_correct_frameworks_block_is_not_an_unknown_field() {
    let dir = synthetic_corpus(&[("fixture-1.toml", rule_toml("FW-FIXTURE-1", TWO_MAPPINGS))]);
    let offenders = corpus_files_with_unknown_fields(dir.path())
        .await
        .expect("the gate runs");
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[tokio::test]
async fn a_mapping_is_rule_content_so_adding_one_moves_the_hash() {
    let without = load_one(rule_toml("FW-FIXTURE-1", "")).await;
    let with = load_one(rule_toml("FW-FIXTURE-1", TWO_MAPPINGS)).await;
    assert_ne!(
        without.content_hash(),
        with.content_hash(),
        "a mapping is reviewed and locked like every other rule fact, so adding one is a \
         revision of the rule (the lock gate then asks for a version bump)"
    );
    // Each locked field moves the hash on its own.
    for (from, to) in [
        ("framework = \"eu-ai-act\"", "framework = \"nist-ai-rmf\""),
        (
            "reference = \"Article 15(1)\"",
            "reference = \"Article 15(2)\"",
        ),
        (
            "title = \"Accuracy, robustness and cybersecurity\"",
            "title = \"Accuracy\"",
        ),
        (
            "url = \"https://eur-lex.europa.eu/eli/reg/2024/1689/oj\"",
            "url = \"https://eur-lex.europa.eu/eli/reg/2024/1689/oj/eng\"",
        ),
        ("relation = \"evidence for\"", "relation = \"relates to\""),
    ] {
        let edited = load_one(rule_toml(
            "FW-FIXTURE-1",
            &TWO_MAPPINGS.replacen(from, to, 1),
        ))
        .await;
        assert_ne!(edited.content_hash(), with.content_hash(), "{from} -> {to}");
    }
}

#[tokio::test]
async fn reconfirming_a_mapping_is_a_review_not_a_change() {
    let with = load_one(rule_toml("FW-FIXTURE-1", TWO_MAPPINGS)).await;
    let reconfirmed = load_one(rule_toml(
        "FW-FIXTURE-1",
        &TWO_MAPPINGS.replacen(
            "confirmed = \"2026-12-01\"",
            "confirmed = \"2026-12-08\"",
            1,
        ),
    ))
    .await;
    let json = serde_json::to_value(&reconfirmed).expect("serializes");
    assert_eq!(
        json["frameworks"][0]["confirmed"], "2026-12-08",
        "the date loads"
    );
    assert_eq!(
        reconfirmed.content_hash(),
        with.content_hash(),
        "`confirmed` is left out of the hash, as `last_reviewed` is: confirming a mapping again \
         against the publisher's page does not revise the rule"
    );
}

#[tokio::test]
async fn reordering_mappings_moves_the_hash() {
    let with = load_one(rule_toml("FW-FIXTURE-1", TWO_MAPPINGS)).await;
    let halves: Vec<&str> = TWO_MAPPINGS.split("\n[[frameworks]]").collect();
    let swapped = format!("\n[[frameworks]]{}\n[[frameworks]]{}", halves[2], halves[1]);
    let reordered = load_one(rule_toml("FW-FIXTURE-1", &swapped)).await;
    assert_ne!(
        reordered.content_hash(),
        with.content_hash(),
        "mappings keep their authored order, like options and sources"
    );
}
