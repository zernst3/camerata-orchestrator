//! #488 and #490: the order a package lists framework references in. Frameworks come in the
//! order the registry file writes them (its authors put the EU AI Act first), not alphabetically,
//! and the references of one framework in natural order (Article 9 before Article 10).

use std::cmp::Ordering;

use camerata_rules::{compare_references, FrameworkRegistry};

/// A registry of three frameworks written out of alphabetical order.
const OUT_OF_ORDER: &str = r#"
[frameworks.zeta-list]
name = "Zeta List"
edition = "1"
hosts = ["zeta.example.org"]
forms = ["Z{n}"]

[frameworks.alpha-act]
name = "Alpha Act"
edition = "1"
hosts = ["alpha.example.org"]
forms = ["Article {n}"]

[frameworks.mid-frame]
name = "Mid Frame"
edition = "1"
hosts = ["mid.example.org"]
forms = ["M{n}"]
"#;

#[test]
fn the_registry_keeps_the_order_its_file_writes_the_frameworks_in() {
    let registry = FrameworkRegistry::parse(OUT_OF_ORDER).expect("the registry parses");
    let in_file: Vec<&str> = registry.ids_in_file_order().collect();
    assert_eq!(in_file, ["zeta-list", "alpha-act", "mid-frame"]);
    // `ids` stays alphabetical for the callers that list ids in messages.
    let sorted: Vec<&str> = registry.ids().collect();
    assert_eq!(sorted, ["alpha-act", "mid-frame", "zeta-list"]);
    assert_eq!(registry.file_position("zeta-list"), Some(0));
    assert_eq!(registry.file_position("mid-frame"), Some(2));
    assert_eq!(registry.file_position("not-listed"), None);
}

#[test]
fn the_bundled_registry_lists_the_eu_ai_act_first_as_its_file_does() {
    let registry = FrameworkRegistry::bundled().expect("the bundled registry parses");
    let in_file: Vec<&str> = registry.ids_in_file_order().collect();
    assert_eq!(
        in_file,
        [
            "eu-ai-act",
            "nist-ai-rmf",
            "nist-ai-600-1",
            "iso-iec-42001",
            "owasp-llm-2025",
            "owasp-llm-2026",
            "owasp-agentic-2026",
        ]
    );
}

#[test]
fn references_sort_in_natural_order() {
    let mut refs = vec![
        "Article 10",
        "Article 9",
        "Article 10(2)",
        "Article 4a",
        "Article 10(1)",
        "Article 4",
        "Article 113",
        "Article 4(1)",
        "GOVERN 1.10",
        "GOVERN 1.2",
        "LLM01:2025",
        "LLM10:2025",
        "LLM02:2025",
    ];
    refs.sort_by(|a, b| compare_references(a, b));
    assert_eq!(
        refs,
        [
            "Article 4",
            "Article 4(1)",
            "Article 4a",
            "Article 9",
            "Article 10",
            "Article 10(1)",
            "Article 10(2)",
            "Article 113",
            "GOVERN 1.2",
            "GOVERN 1.10",
            "LLM01:2025",
            "LLM02:2025",
            "LLM10:2025",
        ]
    );
}

#[test]
fn the_natural_order_is_total_and_tells_apart_what_differs() {
    assert_eq!(
        compare_references("Article 9", "Article 9"),
        Ordering::Equal
    );
    // A leading zero is a different reference, so it never compares equal to the plain number.
    assert_ne!(compare_references("A01", "A1"), Ordering::Equal);
    assert_eq!(
        compare_references("A01", "A1"),
        compare_references("A1", "A01").reverse()
    );
    // Letter case is read last, so two spellings still have one order.
    assert_ne!(
        compare_references("article 9", "Article 9"),
        Ordering::Equal
    );
    assert_eq!(
        compare_references("Article 9", "article 10"),
        Ordering::Less
    );
    // A shorter reference that the longer one starts with comes first.
    assert_eq!(
        compare_references("Article 9", "Article 9(1)"),
        Ordering::Less
    );
    assert_eq!(
        compare_references("Article 9(1)", "Article 9"),
        Ordering::Greater
    );
}
