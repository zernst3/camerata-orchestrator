//! #487: the framework wording contract. The client package never says a client is compliant or
//! certified with a framework, by construction.
//!
//! Table tests over both lists (every form refused, near misses allowed), the allowlist, the two
//! fixed sentences and the corpus gate over every text field of a rule's `[[frameworks]]`
//! mappings. The release gate's own tests (the server's `framework_claims_tests.rs`) tamper real
//! package files.

use camerata_rules::{
    code_shaped_spans, framework_claim_hits, framework_claim_hits_about, inline_code_ranges,
    load_corpus, rule_text_with_framework_claim_words, rules_with_framework_claim_words, ClaimKind,
    FrameworkRegistry, RuleSet, FRAMEWORK_CLAIM_ALLOWLIST, FRAMEWORK_CLAIM_PHRASES,
    FRAMEWORK_CLAIM_WORDS, FRAMEWORK_LIMITS_NOTE, FRAMEWORK_REFERENCES_DISCLAIMER,
};

fn registry() -> FrameworkRegistry {
    FrameworkRegistry::bundled().expect("the bundled registry parses")
}

/// The contract words `text` holds, as written.
fn found(text: &str) -> Vec<String> {
    framework_claim_hits(text, &registry())
        .into_iter()
        .map(|h| h.found)
        .collect()
}

// ── List 1: refused everywhere ────────────────────────────────────────────────

#[test]
fn list_one_holds_exactly_the_ten_words_the_contract_names() {
    let words: Vec<&str> = FRAMEWORK_CLAIM_WORDS.iter().map(|w| w.word).collect();
    assert_eq!(
        words,
        [
            "compliant",
            "compliance",
            "noncompliant",
            "certified",
            "certification",
            "certify",
            "conformity",
            "conforms",
            "conformant",
            "accredited",
        ]
    );
    for w in FRAMEWORK_CLAIM_WORDS {
        assert!(w.forms.contains(&w.word), "{} lists itself", w.word);
    }
}

#[test]
fn every_form_of_every_list_one_word_is_refused_with_case_ignored() {
    // Written out, so the table does not lean on the list it tests.
    let table: &[(&str, &str)] = &[
        ("The product is compliant.", "compliant"),
        ("It is COMPLIANT today", "COMPLIANT"),
        ("A compliance review", "compliance"),
        ("Compliances differ", "Compliances"),
        ("The setup is noncompliant.", "noncompliant"),
        ("The setup is non-compliant.", "compliant"),
        ("They comply with it", "comply"),
        ("It complies.", "complies"),
        ("It complied last year", "complied"),
        ("complying systems", "complying"),
        ("a noncompliance", "noncompliance"),
        ("The vendor is certified.", "certified"),
        ("an uncertified model", "uncertified"),
        ("Certification is pending", "Certification"),
        ("two certifications", "certifications"),
        ("We certify nothing", "certify"),
        ("It certifies the build", "certifies"),
        ("certifying bodies", "certifying"),
        ("a conformity assessment", "conformity"),
        ("It conforms.", "conforms"),
        ("to conform", "conform"),
        ("conformed yesterday", "conformed"),
        ("the conforming option", "conforming"),
        ("a nonconforming subject", "nonconforming"),
        ("a spec-conformant shape", "conformant"),
        ("conformance holds", "conformance"),
        ("an accredited lab", "accredited"),
        ("Accreditation follows", "Accreditation"),
        ("they accredit labs", "accredit"),
    ];
    for (text, word) in table {
        let hits = framework_claim_hits(text, &registry());
        assert_eq!(
            hits.iter().map(|h| h.found.as_str()).collect::<Vec<_>>(),
            [*word],
            "{text:?}"
        );
        assert_eq!(hits[0].kind, ClaimKind::Word, "{text:?}");
        assert_eq!(&text[hits[0].start..hits[0].end], *word, "{text:?}");
    }
}

#[test]
fn every_listed_form_is_refused_on_its_own_and_in_upper_case() {
    let mut forms = 0;
    for w in FRAMEWORK_CLAIM_WORDS {
        for form in w.forms {
            forms += 1;
            for text in [
                format!("x {form} y"),
                format!("X {} Y", form.to_uppercase()),
            ] {
                let hits = framework_claim_hits(&text, &registry());
                assert_eq!(hits.len(), 1, "{text:?}: {hits:?}");
                assert_eq!(hits[0].listed, w.word, "{text:?}");
            }
        }
    }
    assert!(
        forms >= 30,
        "the forms are listed, not left to a guess: {forms}"
    );
}

#[test]
fn near_misses_of_list_one_stay_allowed() {
    for text in [
        "Pin the TLS certificate.",
        "Two certificates expired.",
        "A conformal map of the area.",
        "The acmecompliance service reads it.",
        "It is complicated.",
        "The certifier field is empty",
        "compliancy_check_v2",
    ] {
        // `compliancy_check_v2` is one word to the matcher: letters, digits and `_` run on.
        assert_eq!(found(text), Vec::<String>::new(), "{text:?}");
    }
}

// ── List 2: refused near a framework ───────────────────────────────────────────

#[test]
fn list_two_holds_exactly_the_eight_phrases_the_contract_names() {
    let words: Vec<&str> = FRAMEWORK_CLAIM_PHRASES.iter().map(|w| w.word).collect();
    assert_eq!(
        words,
        [
            "meets",
            "satisfies",
            "fulfills",
            "passes",
            "approved",
            "audited",
            "adheres",
            "aligned with",
        ]
    );
}

#[test]
fn a_phrase_word_in_a_sentence_that_names_a_framework_is_refused() {
    // Each names a framework a different way: name, id or a reference in one of its forms.
    let table: &[(&str, &str, &str)] = &[
        ("The app meets the EU AI Act.", "meets", "EU AI Act"),
        ("It met eu-ai-act duties.", "met", "EU AI Act"),
        ("This satisfies Article 50(1) in full.", "satisfies", "EU AI Act"),
        ("It fulfills LLM01:2026 today.", "fulfills", "OWASP GenAI LLM Top 10 2026"),
        ("The code passes GOVERN 1.1.", "passes", "Artificial Intelligence Risk Management Framework (AI RMF 1.0)"),
        ("Approved under ISO/IEC 42001.", "Approved", "ISO/IEC 42001"),
        ("Audited against A.6.2.4 last year.", "Audited", "ISO/IEC 42001"),
        ("It adheres to ASI03.", "adheres", "OWASP Top 10 for Agentic Applications"),
        ("Fully aligned with the owasp-llm-2026 list.", "aligned with", "OWASP GenAI LLM Top 10 2026"),
        ("Aligns with article 9 of the regulation.", "Aligns with", "EU AI Act"),
        ("Fulfilment of MS-2.5-001 is shown.", "Fulfilment", "Artificial Intelligence Risk Management Framework: Generative Artificial Intelligence Profile"),
    ];
    for (text, word, framework) in table {
        let hits = framework_claim_hits(text, &registry());
        assert_eq!(hits.len(), 1, "{text:?}: {hits:?}");
        assert_eq!(hits[0].found, *word, "{text:?}");
        assert_eq!(
            hits[0].kind,
            ClaimKind::NearFramework {
                framework: (*framework).to_string()
            },
            "{text:?}"
        );
    }
}

#[test]
fn every_listed_phrase_form_is_refused_next_to_a_framework() {
    for w in FRAMEWORK_CLAIM_PHRASES {
        for form in w.forms {
            let text = format!("The service {form} Article 50 of the EU AI Act.");
            let hits = framework_claim_hits(&text, &registry());
            assert_eq!(hits.len(), 1, "{text:?}: {hits:?}");
            assert_eq!(hits[0].listed, w.word, "{text:?}");
            assert_eq!(hits[0].found, *form, "{text:?}");
        }
    }
}

#[test]
fn a_phrase_word_with_no_framework_in_its_sentence_stays_allowed() {
    for text in [
        "The Fix was approved by the reviewer.",
        "The check passes.",
        "Meet the owner on Friday.",
        "The audit log is written. It relates to EU AI Act, Article 12.",
        "The Fix was approved!\nEU AI Act, Article 50 (relates to)",
        "It passes?  Article 50 is listed.",
        "The build passed.\n\nArticle 50 of the EU AI Act",
        "Align with the team's conventions.",
        "aligned, with care",
        "The articles 50 passed",
        "Article 114 passes",
        "LLM11:2026 passes",
        "MAP 1.7 passes",
    ] {
        assert_eq!(found(text), Vec::<String>::new(), "{text:?}");
    }
}

#[test]
fn a_sentence_wrapped_over_two_lines_is_still_one_sentence() {
    assert_eq!(found("The service meets\nArticle 50 in full."), ["meets"]);
    assert_eq!(
        found("The service meets\n\nArticle 50 in full."),
        Vec::<String>::new()
    );
}

#[test]
fn a_full_stop_ends_a_sentence_on_the_same_line() {
    // The phrase word and the framework sit in two sentences of one line: no hit.
    assert_eq!(
        found("The service meets every deadline. Article 50 is listed."),
        Vec::<String>::new()
    );
    assert_eq!(
        found("Article 50 is listed. The service meets every deadline!"),
        Vec::<String>::new()
    );
}

#[test]
fn a_text_that_opens_with_a_line_break_is_read() {
    assert_eq!(found("\nThe service meets Article 50."), ["meets"]);
    assert_eq!(found("\n\nThe service meets Article 50."), ["meets"]);
}

#[test]
fn a_wrapped_line_with_no_space_in_it_does_not_end_the_sentence() {
    // The middle line is one word: the line breaks around it are single, not a blank line.
    assert_eq!(
        found("The service meets\nevery-rule\nof Article 50."),
        ["meets"]
    );
}

#[test]
fn a_framework_id_inside_another_word_does_not_name_the_framework() {
    for text in [
        "The service meets the neu-ai-act plan.",
        "The service meets the eu-ai-actor plan.",
    ] {
        assert_eq!(found(text), Vec::<String>::new(), "{text:?}");
    }
    assert_eq!(found("The service meets the eu-ai-act plan."), ["meets"]);
}

#[test]
fn a_phrase_word_inside_another_word_is_not_a_hit() {
    for text in [
        "The bypasses of Article 50 are listed.",
        "Its metadata names Article 50.",
        "A passenger list under Article 50.",
    ] {
        assert_eq!(found(text), Vec::<String>::new(), "{text:?}");
    }
}

// ── The allowlist ──────────────────────────────────────────────────────────────

#[test]
fn an_allowlisted_published_name_is_allowed_only_as_its_exact_text() {
    assert!(
        !FRAMEWORK_CLAIM_ALLOWLIST.is_empty(),
        "the corpus cites one published title that holds a contract word"
    );
    for name in FRAMEWORK_CLAIM_ALLOWLIST {
        assert!(
            !name.reason.trim().is_empty(),
            "{:?} has a reason",
            name.text
        );
        let words: Vec<String> = name
            .text
            .split(|c: char| !c.is_alphanumeric())
            .map(str::to_lowercase)
            .collect();
        let holds_one = FRAMEWORK_CLAIM_WORDS
            .iter()
            .chain(FRAMEWORK_CLAIM_PHRASES)
            .flat_map(|w| w.forms.iter())
            .any(|form| words.iter().any(|w| w == form));
        assert!(
            holds_one,
            "{:?} holds no contract word, so it does not belong on the list",
            name.text
        );
        let wrapped = format!("See {}.", name.text);
        assert_eq!(found(&wrapped), Vec::<String>::new(), "{wrapped:?}");
    }
    // The same word outside the name is still refused, in the same text too.
    let text = "Rust API Guidelines: Casing conforms to RFC 430. The crate conforms.";
    assert_eq!(found(text), ["conforms"]);
    assert_eq!(found("casing conforms to rfc 430"), ["conforms"]);
}

#[test]
fn every_allowlist_entry_is_a_name_the_corpus_cites() {
    let corpus = tokio_corpus();
    let titles: Vec<&str> = corpus
        .iter()
        .flat_map(|r| r.sources.iter().map(|s| s.title.as_str()))
        .chain(
            corpus
                .iter()
                .flat_map(|r| r.frameworks.iter().map(|m| m.title.as_str())),
        )
        .collect();
    for name in FRAMEWORK_CLAIM_ALLOWLIST {
        assert!(
            titles.iter().any(|t| t.contains(name.text)),
            "{:?} is on the allowlist but no source or mapping title cites it",
            name.text
        );
    }
}

// ── The fixed sentences ────────────────────────────────────────────────────────

#[test]
fn the_disclaimer_and_the_limits_note_are_the_po_ruled_sentences() {
    assert_eq!(
        FRAMEWORK_REFERENCES_DISCLAIMER,
        "These references name the published framework items each finding relates to. They are \
         material for your own review and say nothing about whether your product or \
         organization follows any framework."
    );
    assert_eq!(
        FRAMEWORK_LIMITS_NOTE,
        "An inspection of code shows part of the picture. Many framework items depend on \
         documents, processes and decisions that a code inspection does not see."
    );
}

#[test]
fn the_fixed_sentences_pass_the_contract_with_no_exemption() {
    for text in [FRAMEWORK_REFERENCES_DISCLAIMER, FRAMEWORK_LIMITS_NOTE] {
        // Read as text about a framework, so list 2 applies to every sentence of it as well.
        assert_eq!(
            framework_claim_hits_about(text, &registry(), "a framework"),
            Vec::new(),
            "{text:?}"
        );
        assert_eq!(
            framework_claim_hits(text, &registry()),
            Vec::new(),
            "{text:?}"
        );
        for name in FRAMEWORK_CLAIM_ALLOWLIST {
            assert!(!text.contains(name.text), "{text:?} leans on the allowlist");
        }
    }
}

#[test]
fn a_fixed_sentence_with_a_phrase_word_swapped_in_is_refused() {
    let variant = FRAMEWORK_REFERENCES_DISCLAIMER.replace("follows", "fulfills");
    assert_ne!(variant, FRAMEWORK_REFERENCES_DISCLAIMER);
    let hits = framework_claim_hits_about(&variant, &registry(), "a framework");
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].found, "fulfills");
    assert!(
        hits[0].describe().contains("\"fulfills\""),
        "{}",
        hits[0].describe()
    );

    let variant = FRAMEWORK_LIMITS_NOTE.replace("depend on", "are met by");
    let hits = framework_claim_hits_about(&variant, &registry(), "a framework");
    assert_eq!(
        hits.iter().map(|h| h.found.as_str()).collect::<Vec<_>>(),
        ["met"]
    );

    let variant = FRAMEWORK_LIMITS_NOTE.replace("shows part", "certifies part");
    assert_eq!(found(&variant), ["certifies"]);
}

#[test]
fn a_hit_says_which_word_and_why() {
    let hits = framework_claim_hits("Certified. It meets the EU AI Act.", &registry());
    let said: Vec<String> = hits.iter().map(|h| h.describe()).collect();
    assert_eq!(
        said,
        [
            "the word \"Certified\" (a form of \"certified\")",
            "\"meets\" (a form of \"meets\") in a sentence that names EU AI Act",
        ]
    );
}

// ── The corpus gate ────────────────────────────────────────────────────────────

fn tokio_corpus() -> RuleSet {
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(load_corpus(&camerata_rules::corpus_path()))
        .expect("the bundled corpus loads")
}

#[tokio::test]
async fn no_mapping_in_the_bundled_corpus_breaks_the_contract() {
    let corpus = load_corpus(&camerata_rules::corpus_path())
        .await
        .expect("the bundled corpus loads");
    assert_eq!(
        rules_with_framework_claim_words(&corpus, &registry()),
        Vec::<String>::new()
    );
}

/// #487 round 1: no rule text a client package prints (title, summary, decision, option
/// label, directive, why and remediation, source titles) breaks the contract. A bad rule sentence
/// fails the build here instead of refusing a client export at the gate.
#[tokio::test]
async fn no_printed_rule_text_in_the_bundled_corpus_breaks_the_contract() {
    let corpus = load_corpus(&camerata_rules::corpus_path())
        .await
        .expect("the bundled corpus loads");
    assert_eq!(
        rule_text_with_framework_claim_words(&corpus, &registry()),
        Vec::<String>::new()
    );
}

/// A whole rule id is an identifier, not a claim; a longer token that only contains it is not
/// that id, and a contract word next to it is still refused.
#[test]
fn a_contract_word_inside_a_whole_rule_id_is_not_a_claim() {
    let ids = ["ORCH-CONFORMANCE-1"];
    let hits = |text: &str| {
        camerata_rules::framework_claim_hits_outside_rule_ids(text, &registry(), &ids)
            .into_iter()
            .map(|h| text[h.start..h.end].to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        hits("AGENTS.md: ORCH-CONFORMANCE-1 (the rule)."),
        Vec::<String>::new()
    );
    assert_eq!(
        hits("See `ORCH-CONFORMANCE-1`, then go on."),
        Vec::<String>::new()
    );
    assert_eq!(hits("ORCH-CONFORMANCE-12 is another id."), ["CONFORMANCE"]);
    assert_eq!(hits("XORCH-CONFORMANCE-1 is not the id."), ["CONFORMANCE"]);
    assert_eq!(hits("ORCH-CONFORMANCE-1_x is not the id."), ["CONFORMANCE"]);
    assert_eq!(hits("ORCH-CONFORMANCE-1 is conforming."), ["conforming"]);
    assert_eq!(
        camerata_rules::rule_id_ranges("a ORCH-CONFORMANCE-1 b ORCH-CONFORMANCE-1", &ids),
        vec![(2, 20), (23, 41)]
    );
    assert_eq!(
        camerata_rules::rule_id_ranges("anything", &[""]),
        Vec::new()
    );
}

/// Every printed field of a rule is read and named; the fields the package does not print (the
/// id, a source's URL, `qualifies`, which the summary comes from) are not.
#[tokio::test]
async fn every_printed_rule_text_field_is_held_and_named() {
    let (_dir, set) = corpus_with(RULE_WITH_EVERY_FIELD.to_string()).await;
    assert_eq!(
        rule_text_with_framework_claim_words(&set, &registry()),
        [
            "decision.question",
            "decision.why",
            "options[0].directive",
            "options[0].label",
            "options[0].remediation",
            "options[0].why",
            "sources[0].title",
            "title",
        ]
        .map(|field| format!(
            "FW-WORDING-1: {field} holds the word \"certified\" (a form of \"certified\")"
        ))
    );
}

/// A rule whose every printed field holds "certified", and whose `qualifies` and source URL hold
/// it where the package does not print them.
const RULE_WITH_EVERY_FIELD: &str = r#"
id = "FW-WORDING-1"
version = 1
title = "A certified title"
enforcement = "structured"
kind = "defect"
inspectable = true
default = true
verification = "grounded"
qualifies = "Holds when certified."

[[sources]]
url = "https://example.com/certified"
title = "A certified source"

[decision]
question = "Is it certified?"
why = "Because certified."
default = "do-it"

[[option]]
id = "do-it"
label = "A certified option"
directive = "Do the certified thing."
why = "It is certified."
remediation = "Make it certified."
"#;

/// A rule with one `[[frameworks]]` mapping whose `field` is `value`.
fn rule_with_mapping(field: &str, value: &str) -> String {
    let mut mapping = [
        ("framework", "eu-ai-act".to_string()),
        ("reference", "Article 50".to_string()),
        (
            "title",
            "Transparency obligations for providers and deployers".to_string(),
        ),
        (
            "url",
            "https://eur-lex.europa.eu/eli/reg/2024/1689/oj".to_string(),
        ),
        ("relation", "relates to".to_string()),
        ("confirmed", "2026-12-01".to_string()),
    ];
    for (k, v) in mapping.iter_mut() {
        if *k == field {
            *v = value.to_string();
        }
    }
    let block: String = mapping
        .iter()
        .map(|(k, v)| format!("{k} = {v:?}\n"))
        .collect();
    format!(
        r#"
id = "FW-WORDING-1"
version = 1
title = "Synthetic wording fixture"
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

[[frameworks]]
{block}"#
    )
}

async fn corpus_with(body: String) -> (tempfile::TempDir, RuleSet) {
    let dir = tempfile::tempdir().expect("temp dir");
    let domain = dir.path().join("universal");
    std::fs::create_dir_all(&domain).expect("mkdir");
    std::fs::write(domain.join("fw-wording-1.toml"), body).expect("write");
    let set = load_corpus(dir.path()).await.expect("loads");
    (dir, set)
}

#[tokio::test]
async fn a_mapping_title_with_a_refused_word_fails_naming_the_rule_and_the_field() {
    let (_dir, set) = corpus_with(rule_with_mapping("title", "Certified AI systems")).await;
    let problems = rules_with_framework_claim_words(&set, &registry());
    assert_eq!(
        problems,
        ["FW-WORDING-1: [[frameworks]][0].title holds the word \"Certified\" (a form of \"certified\")"]
    );
}

#[tokio::test]
async fn every_text_field_of_a_mapping_is_held_to_the_contract() {
    for field in [
        "framework",
        "reference",
        "title",
        "url",
        "relation",
        "confirmed",
    ] {
        let (_dir, set) = corpus_with(rule_with_mapping(field, "compliance")).await;
        let problems = rules_with_framework_claim_words(&set, &registry());
        assert_eq!(problems.len(), 1, "{field}: {problems:?}");
        assert!(
            problems[0].starts_with(&format!("FW-WORDING-1: [[frameworks]][0].{field} ")),
            "{}",
            problems[0]
        );
    }
}

#[tokio::test]
async fn a_mapping_title_with_a_phrase_word_fails_because_it_speaks_of_its_framework() {
    let (_dir, set) = corpus_with(rule_with_mapping("title", "Systems that meet the duties")).await;
    let problems = rules_with_framework_claim_words(&set, &registry());
    assert_eq!(
        problems,
        ["FW-WORDING-1: [[frameworks]][0].title holds \"meet\" (a form of \"meets\") in a sentence that names EU AI Act"]
    );
}

#[tokio::test]
async fn a_clean_mapping_passes() {
    let (_dir, set) = corpus_with(rule_with_mapping("title", "Transparency obligations")).await;
    assert_eq!(
        rules_with_framework_claim_words(&set, &registry()),
        Vec::<String>::new()
    );
}

/// Code form is the text between a pair of backticks on one line: pairs are taken in order, and
/// an empty pair, an unpaired backtick and a pair split by a line break give nothing.
#[test]
fn inline_code_is_the_text_between_paired_backticks_on_one_line() {
    let spans = |text: &str| -> Vec<String> {
        inline_code_ranges(text)
            .into_iter()
            .map(|(a, b)| text[a..b].to_string())
            .collect()
    };
    assert_eq!(
        spans("the `compliance` repo and `acme/web`"),
        ["compliance", "acme/web"]
    );
    assert_eq!(spans("a `` pair and one ` alone"), Vec::<String>::new());
    assert_eq!(spans("split `compli\nance` here"), Vec::<String>::new());
    assert_eq!(
        spans("first line\nthen `certified` on the second"),
        ["certified"]
    );
    assert_eq!(spans("`a` `b` `c"), ["a", "b"]);
}

// ── Code-shaped inline code (#1111) ──────────────────────────────────────────

/// The text of every code-shaped span of `text`.
fn code_of(text: &str) -> Vec<&str> {
    code_shaped_spans(text)
        .into_iter()
        .map(|(a, b)| &text[a..b])
        .collect()
}

#[test]
fn a_route_a_path_and_an_identifier_in_backticks_are_code() {
    for code in [
        "/api/compliance/export",
        "src/compliance.rs",
        "is_compliant",
        "isCompliant",
        "Audit::certify",
        "certify(user)",
        "config.compliance",
    ] {
        let text = format!("The handler reads `{code}` first.");
        assert_eq!(code_of(&text), [code], "{text}");
    }
}

#[test]
fn a_word_a_hyphenated_word_or_a_sentence_in_backticks_is_not_code() {
    for quoted in [
        "compliance",
        "certified",
        "Certified.",
        "SOC2-certified",
        "This is certified",
        "it is compliant/certified",
        "A.",
    ] {
        let text = format!("The page says `{quoted}` in its footer.");
        assert!(code_of(&text).is_empty(), "{text}");
    }
}

#[test]
fn a_route_outside_backticks_is_not_a_code_span() {
    assert!(code_of("GET /api/compliance/export returns it.").is_empty());
}
