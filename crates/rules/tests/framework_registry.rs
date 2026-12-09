//! #480: the framework registry (`crates/rules/FRAMEWORKS.toml`) and the corpus gates that check
//! every `[[frameworks]]` mapping against it.
//!
//! Buyers read exact names and numbers, so a typo in an article number or an outdated edition is
//! refused mechanically before any human review. Every gate is proven to FIRE on a synthetic rule
//! built here, not only to pass on the real corpus (which carries no mapping yet, so it passes
//! vacuously).

use camerata_rules::{
    frameworks_registry_path, load_corpus, rules_with_invalid_framework_refs,
    rules_with_stale_framework_refs, CorpusFreshness, FrameworkRegistry, ReferenceForm, RuleSet,
    DEFAULT_CORPUS_PATH,
};

/// The day every synthetic check runs on, so no test reads a clock.
const TODAY: (i64, u32, u32) = (2026, 12, 9);

fn registry() -> FrameworkRegistry {
    FrameworkRegistry::load(&frameworks_registry_path()).expect("the bundled registry loads")
}

/// One mapping block with the given fields (each line is `key = value` TOML, or empty to leave
/// the key out).
#[allow(clippy::too_many_arguments)]
fn mapping(
    framework: &str,
    reference: &str,
    title: &str,
    url: &str,
    relation: &str,
    confirmed: &str,
) -> String {
    let mut out = String::from("\n[[frameworks]]\n");
    for (key, value) in [
        ("framework", framework),
        ("reference", reference),
        ("title", title),
        ("url", url),
        ("relation", relation),
        ("confirmed", confirmed),
    ] {
        out.push_str(&format!("{key} = {value:?}\n"));
    }
    out
}

/// A good EU AI Act mapping with one field replaced.
fn eu(field: &str, value: &str) -> String {
    let mut fields = [
        ("framework", "eu-ai-act"),
        ("reference", "Article 15(1)"),
        ("title", "Accuracy, robustness and cybersecurity"),
        ("url", "https://eur-lex.europa.eu/eli/reg/2024/1689/oj"),
        ("relation", "evidence for"),
        ("confirmed", "2026-12-01"),
    ];
    for f in fields.iter_mut() {
        if f.0 == field {
            f.1 = value;
        }
    }
    mapping(
        fields[0].1,
        fields[1].1,
        fields[2].1,
        fields[3].1,
        fields[4].1,
        fields[5].1,
    )
}

fn rule_toml(id: &str, mappings: &str) -> String {
    format!(
        r#"
id = "{id}"
version = 1
title = "Synthetic registry fixture"
enforcement = "structured"
kind = "defect"
inspectable = true
default = true
verification = "grounded"

[[option]]
id = "do-it"
label = "Do it"
directive = "Do the correct thing."
why = "The natural fit."
{mappings}
"#
    )
}

async fn corpus_of(rules: &[(&str, String)]) -> RuleSet {
    let dir = tempfile::tempdir().expect("temp dir");
    let domain = dir.path().join("universal");
    std::fs::create_dir_all(&domain).expect("mkdir");
    for (i, (id, mappings)) in rules.iter().enumerate() {
        std::fs::write(
            domain.join(format!("fixture-{i}.toml")),
            rule_toml(id, mappings),
        )
        .expect("write");
    }
    load_corpus(dir.path()).await.expect("the fixture loads")
}

async fn problems_of(mappings: &str) -> Vec<String> {
    let set = corpus_of(&[("FW-BAD-1", mappings.to_string())]).await;
    rules_with_invalid_framework_refs(&set, &registry(), TODAY)
}

/// Exactly one problem, naming the rule, containing every one of `needles`.
fn assert_one(problems: &[String], needles: &[&str]) {
    assert_eq!(problems.len(), 1, "exactly one problem: {problems:#?}");
    assert!(
        problems[0].starts_with("FW-BAD-1: "),
        "names the rule: {}",
        problems[0]
    );
    for needle in needles {
        assert!(
            problems[0].contains(needle),
            "{needle:?} in {}",
            problems[0]
        );
    }
}

// ── The registry itself ────────────────────────────────────────────────────────

#[test]
fn the_bundled_registry_lists_the_seven_initial_frameworks() {
    let reg = registry();
    let ids: Vec<&str> = reg.ids().collect();
    assert_eq!(
        ids,
        [
            "eu-ai-act",
            "iso-iec-42001",
            "nist-ai-600-1",
            "nist-ai-rmf",
            "owasp-agentic-2026",
            "owasp-llm-2025",
            "owasp-llm-2026",
        ]
    );
    let eu = reg.get("eu-ai-act").expect("the EU AI Act");
    assert_eq!(eu.name, "EU AI Act");
    assert_eq!(eu.edition, "Regulation (EU) 2024/1689");
    assert_eq!(eu.hosts, ["eur-lex.europa.eu"]);
    for id in reg.ids() {
        let entry = reg.get(id).expect("listed");
        assert!(!entry.name.is_empty() && !entry.edition.is_empty(), "{id}");
        assert!(!entry.hosts.is_empty() && !entry.forms.is_empty(), "{id}");
        assert!(
            entry.retired_by.is_none(),
            "{id}: no initial edition is retired"
        );
    }
}

#[tokio::test]
async fn the_real_corpus_passes_every_framework_gate() {
    let path = std::path::Path::new(DEFAULT_CORPUS_PATH);
    let set = load_corpus(path).await.expect("the corpus loads");
    let today = {
        use chrono::Datelike;
        let now = chrono::Utc::now().date_naive();
        (i64::from(now.year()), now.month(), now.day())
    };
    let freshness = CorpusFreshness::load(&camerata_rules::corpus_freshness_path())
        .expect("the watermark parses")
        .expect("the watermark file is bundled");
    assert_eq!(
        rules_with_invalid_framework_refs(&set, &registry(), today),
        Vec::<String>::new()
    );
    assert_eq!(
        rules_with_stale_framework_refs(&set, &freshness, today),
        Vec::<String>::new()
    );
}

#[test]
fn a_registry_form_with_an_unknown_or_ambiguous_token_is_refused() {
    for (form, why) in [
        ("Article {x}", "unknown token"),
        ("Article {n", "unclosed"),
        ("Article n}", "stray brace"),
        ("LLM{n}{n}", "two numbers in a row"),
        ("LLM{n}1", "a digit after a number"),
        ("LLM{10..01}", "a range that runs backwards"),
        ("LLM{01..100}", "a padded range whose ends differ in width"),
        ("LLM{0..10}", "a range from zero"),
        ("", "empty"),
    ] {
        assert!(
            ReferenceForm::parse(form).is_err(),
            "{form:?} ({why}) is refused"
        );
    }
}

#[test]
fn a_registry_entry_is_checked_when_it_loads() {
    let good = r#"
[frameworks.a]
name = "A"
edition = "1"
hosts = ["a.example"]
forms = ["A{n}"]
"#;
    FrameworkRegistry::parse(good).expect("a good registry parses");
    for (bad, why) in [
        (good.replace("A{n}", "A{x}"), "a bad form"),
        (
            good.replace("hosts = [\"a.example\"]", "hosts = []"),
            "no host",
        ),
        (
            good.replace("\"a.example\"", "\"https://a.example\""),
            "a host with a scheme",
        ),
        (
            good.replace("\"a.example\"", "\"A.example\""),
            "a host not in lower case",
        ),
        (good.replace("forms = [\"A{n}\"]", "forms = []"), "no form"),
        (good.replace("name = \"A\"", "name = \"\""), "no name"),
        (
            good.replace("edition = \"1\"", "edition = \"\""),
            "no edition",
        ),
        (
            format!("{good}retired_by = \"b\"\n"),
            "retired by an unknown id",
        ),
        (format!("{good}retired_by = \"a\"\n"), "retired by itself"),
        (format!("{good}colour = \"red\"\n"), "an unknown key"),
    ] {
        assert!(FrameworkRegistry::parse(&bad).is_err(), "{why} is refused");
    }
}

#[test]
fn a_registry_entry_retired_by_another_retired_edition_is_refused() {
    let text = r#"
[frameworks.a-1]
name = "A"
edition = "1"
hosts = ["a.example"]
forms = ["A{n}"]
retired_by = "a-2"

[frameworks.a-2]
name = "A"
edition = "2"
hosts = ["a.example"]
forms = ["A{n}"]
retired_by = "a-3"

[frameworks.a-3]
name = "A"
edition = "3"
hosts = ["a.example"]
forms = ["A{n}"]
"#;
    let err = FrameworkRegistry::parse(text).expect_err("a chain of retirements is refused");
    assert!(err.to_string().contains("a-1"), "{err}");
}

// ── Reference forms ────────────────────────────────────────────────────────────

#[test]
fn eu_ai_act_references_take_the_article_forms_only() {
    let reg = registry();
    let eu = reg.get("eu-ai-act").expect("listed");
    for good in [
        "Article 1",
        "Article 5",
        "Article 15(1)",
        "Article 113",
        "Article 50(12)",
    ] {
        assert!(
            eu.reference_matches(good),
            "{good:?} is a form of the EU AI Act"
        );
    }
    for bad in [
        "Art. 5",
        "article 5",
        "Article 05",
        "Article 0",
        "Article 114",
        "Article 5 (1)",
        "Article 5(1)(a)",
        "Article 5(0)",
        "Article 5(01)",
        "Article 5(1",
        "Article 5x",
        "Article ",
        "Article",
        " Article 5",
        "Article 5 ",
        "",
    ] {
        assert!(
            !eu.reference_matches(bad),
            "{bad:?} is not a form of the EU AI Act"
        );
    }
}

#[test]
fn owasp_and_nist_references_take_their_own_forms() {
    let reg = registry();
    let llm = reg.get("owasp-llm-2025").expect("listed");
    for good in ["LLM01:2025", "LLM09:2025", "LLM10:2025"] {
        assert!(llm.reference_matches(good), "{good}");
    }
    for bad in [
        "LLM1:2025",
        "LLM00:2025",
        "LLM11:2025",
        "LLM01:2026",
        "LLM01",
        "LLM001:2025",
    ] {
        assert!(!llm.reference_matches(bad), "{bad}");
    }
    let rmf = reg.get("nist-ai-rmf").expect("listed");
    assert!(rmf.reference_matches("GOVERN 1.1"));
    assert!(rmf.reference_matches("MEASURE 2.11"));
    assert!(!rmf.reference_matches("GV-1.1-001"));
    assert!(!rmf.reference_matches("GOVERN 1"));
    let profile = reg.get("nist-ai-600-1").expect("listed");
    assert!(profile.reference_matches("GV-1.1-001"));
    assert!(!profile.reference_matches("GV-1.1-1"));
    assert!(!profile.reference_matches("GV-1.1-000"));
    let iso = reg.get("iso-iec-42001").expect("listed");
    assert!(iso.reference_matches("A.6.2"));
    assert!(iso.reference_matches("Clause 6.1.2"));
    assert!(!iso.reference_matches("A.1.2"));
    assert!(!iso.reference_matches("Clause 3"));
    let agentic = reg.get("owasp-agentic-2026").expect("listed");
    assert!(agentic.reference_matches("ASI01:2026"));
    assert!(!agentic.reference_matches("ASI11:2026"));
}

// ── The gates, each proven to fire ─────────────────────────────────────────────

#[tokio::test]
async fn a_good_mapping_passes_every_gate() {
    assert_eq!(problems_of(&eu("", "")).await, Vec::<String>::new());
}

#[tokio::test]
async fn an_unknown_framework_id_fails_naming_the_rule() {
    let problems = problems_of(&eu("framework", "eu-ai-act-2024")).await;
    assert_one(&problems, &["\"eu-ai-act-2024\"", "FRAMEWORKS.toml"]);
}

#[tokio::test]
async fn a_malformed_eu_ai_act_reference_fails_naming_the_rule() {
    let problems = problems_of(&eu("reference", "Art. 15")).await;
    assert_one(&problems, &["\"Art. 15\"", "Article {1..113}"]);
}

#[tokio::test]
async fn a_url_off_the_publishers_hosts_fails() {
    for url in [
        "https://example.com/eu-ai-act",
        "http://eur-lex.europa.eu/eli/reg/2024/1689/oj",
        "https://eur-lex.europa.eu.example.com/oj",
        "https://user@eur-lex.europa.eu/oj",
        "https://example.com/?eur-lex.europa.eu",
        "eur-lex.europa.eu/oj",
        "https://",
    ] {
        let problems = problems_of(&eu("url", url)).await;
        assert_one(&problems, &["url", "eur-lex.europa.eu"]);
    }
}

#[tokio::test]
async fn a_url_on_the_publishers_host_passes_in_any_letter_case_and_with_a_port() {
    for url in [
        "https://EUR-LEX.europa.eu/eli/reg/2024/1689/oj",
        "https://eur-lex.europa.eu:443/eli/reg/2024/1689/oj",
        "https://eur-lex.europa.eu",
        "https://eur-lex.europa.eu?uri=CELEX:32024R1689",
        "https://eur-lex.europa.eu#art_15",
    ] {
        assert_eq!(
            problems_of(&eu("url", url)).await,
            Vec::<String>::new(),
            "{url}"
        );
    }
}

#[tokio::test]
async fn a_confirmed_date_that_is_not_a_date_or_is_in_the_future_fails() {
    assert_one(
        &problems_of(&eu("confirmed", "2026-13-01")).await,
        &["confirmed", "2026-13-01"],
    );
    assert_one(&problems_of(&eu("confirmed", "")).await, &["confirmed"]);
    assert_one(
        &problems_of(&eu("confirmed", "2026-12-10")).await,
        &["future"],
    );
    assert_eq!(
        problems_of(&eu("confirmed", "2026-12-09")).await,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn a_missing_or_blank_title_fails() {
    assert_one(&problems_of(&eu("title", "")).await, &["title"]);
    assert_one(&problems_of(&eu("title", "   ")).await, &["title"]);
}

#[tokio::test]
async fn a_relation_outside_the_vocabulary_fails() {
    assert_one(
        &problems_of(&eu("relation", "proves")).await,
        &["\"proves\"", "evidence for", "relates to"],
    );
}

#[tokio::test]
async fn the_same_reference_twice_on_one_rule_fails() {
    let twice = format!("{}{}", eu("", ""), eu("relation", "relates to"));
    assert_one(
        &problems_of(&twice).await,
        &["Article 15(1)", "more than once"],
    );
    // The same reference on two different rules is fine.
    let set = corpus_of(&[("FW-A-1", eu("", "")), ("FW-B-1", eu("", ""))]).await;
    assert_eq!(
        rules_with_invalid_framework_refs(&set, &registry(), TODAY),
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn a_mapping_to_a_retired_edition_fails_naming_the_current_one() {
    let reg = FrameworkRegistry::parse(
        &std::fs::read_to_string(frameworks_registry_path())
            .expect("the registry")
            .replace(
                "[frameworks.owasp-llm-2025]",
                "[frameworks.owasp-llm-2025]\nretired_by = \"owasp-llm-2026\"",
            ),
    )
    .expect("the edited registry parses");
    let old = mapping(
        "owasp-llm-2025",
        "LLM01:2025",
        "Prompt Injection",
        "https://genai.owasp.org/llmrisk/llm01-prompt-injection/",
        "relates to",
        "2026-12-01",
    );
    let set = corpus_of(&[("FW-BAD-1", old)]).await;
    let problems = rules_with_invalid_framework_refs(&set, &reg, TODAY);
    assert_one(
        &problems,
        &[
            "retired",
            "owasp-llm-2025",
            "owasp-llm-2026",
            "OWASP Top 10 for LLM Applications 2026",
        ],
    );
}

#[tokio::test]
async fn every_problem_of_one_rule_is_reported_not_only_the_first() {
    let bad = mapping(
        "eu-ai-act",
        "Art. 15",
        "",
        "https://example.com",
        "proves",
        "2026-12-01",
    );
    let problems = problems_of(&bad).await;
    assert_eq!(problems.len(), 4, "{problems:#?}");
    assert!(problems
        .iter()
        .all(|p| p.starts_with("FW-BAD-1: [[frameworks]][0] ")));
}

// ── Freshness: the corpus watermark's window ───────────────────────────────────

fn freshness(text: &str) -> CorpusFreshness {
    CorpusFreshness::parse(text).expect("the watermark parses")
}

#[tokio::test]
async fn a_stale_confirmed_date_is_reported_by_the_freshness_gate() {
    let set = corpus_of(&[("FW-OLD-1", eu("confirmed", "2026-09-09"))]).await;
    // 91 days before TODAY, against the 90 day default window.
    let stale = rules_with_stale_framework_refs(&set, &freshness("warn_after_days = 90"), TODAY);
    assert_eq!(stale.len(), 1, "{stale:#?}");
    assert!(stale[0].starts_with("FW-OLD-1: "), "{}", stale[0]);
    for needle in ["2026-09-09", "91 days", "90 day", "universal"] {
        assert!(stale[0].contains(needle), "{needle:?} in {}", stale[0]);
    }
    // On the last day of the window it is still fresh.
    let set = corpus_of(&[("FW-OLD-1", eu("confirmed", "2026-09-10"))]).await;
    assert_eq!(
        rules_with_stale_framework_refs(&set, &freshness("warn_after_days = 90"), TODAY),
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn the_freshness_gate_uses_the_rules_domain_window() {
    let set = corpus_of(&[("FW-OLD-1", eu("confirmed", "2026-11-01"))]).await;
    let tight = freshness("warn_after_days = 90\n[warn_after_days_overrides]\nuniversal = 30\n");
    assert_eq!(
        rules_with_stale_framework_refs(&set, &tight, TODAY).len(),
        1
    );
    let other = freshness("warn_after_days = 90\n[warn_after_days_overrides]\nrust = 30\n");
    assert!(rules_with_stale_framework_refs(&set, &other, TODAY).is_empty());
}

#[tokio::test]
async fn the_freshness_gate_leaves_a_bad_date_to_the_format_gate() {
    let set = corpus_of(&[("FW-OLD-1", eu("confirmed", "someday"))]).await;
    assert!(rules_with_stale_framework_refs(&set, &freshness(""), TODAY).is_empty());
}

// ── Mutation kills (cargo-mutants on `frameworks.rs`, first run) ────────────────

#[test]
fn a_range_end_must_be_plain_digits_not_a_signed_number() {
    // `u64::from_str` accepts a leading `+`, so the digit check is what refuses these.
    for form in ["LLM{+1..10}", "LLM{1..+10}", "LLM{..10}", "LLM{1..}"] {
        assert!(ReferenceForm::parse(form).is_err(), "{form:?} is refused");
    }
}

#[test]
fn range_edges_parse_and_match_as_written() {
    // An unpadded range whose ends differ in width.
    let wide = ReferenceForm::parse("S{10..113}").expect("an unpadded range of two widths");
    assert!(wide.matches("S10") && wide.matches("S113"));
    assert!(!wide.matches("S9") && !wide.matches("S114") && !wide.matches("S010"));
    // A padded range whose top starts with zero.
    let padded = ReferenceForm::parse("S{01..09}").expect("a padded range below ten");
    assert!(padded.matches("S01") && padded.matches("S09"));
    assert!(!padded.matches("S1") && !padded.matches("S10"));
    // A single value range.
    let one = ReferenceForm::parse("S{5..5}").expect("a range of one value");
    assert!(one.matches("S5") && !one.matches("S4") && !one.matches("S6"));
    // Backwards, or an unpadded low end with a zero padded top.
    for form in ["S{9..1}", "S{1..010}", "S{2..01}"] {
        assert!(ReferenceForm::parse(form).is_err(), "{form:?} is refused");
    }
}

#[test]
fn a_registry_id_must_be_lower_case_letters_digits_and_hyphens() {
    let entry = |id: &str| {
        format!(
            "[frameworks.{id:?}]\nname = \"A\"\nedition = \"1\"\nhosts = [\"a.example\"]\n\
             forms = [\"A{{n}}\"]\n"
        )
    };
    FrameworkRegistry::parse(&entry("a-1")).expect("a plain id parses");
    for id in ["", "A-1", "a_1", "a 1", "a.1"] {
        assert!(
            FrameworkRegistry::parse(&entry(id)).is_err(),
            "id {id:?} is refused"
        );
    }
}

#[tokio::test]
async fn a_url_with_an_empty_or_non_numeric_port_is_refused() {
    for url in [
        "https://eur-lex.europa.eu:/eli/reg/2024/1689/oj",
        "https://eur-lex.europa.eu:abc/eli/reg/2024/1689/oj",
        "https://eur-lex.europa.eu:44x3/eli",
    ] {
        assert_one(&problems_of(&eu("url", url)).await, &["url"]);
    }
}
