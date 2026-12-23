//! What the three rules about Supabase database functions say of the exposed schemas, of more
//! than one project in a repository and of the OWASP chapter they cite (#1637).

use camerata_rules::{corpus_path, load_corpus_lenient, Rule};

const PRIVILEGED: &str = "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1";
const FUNCTION_RULES: [&str; 3] = [
    "SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1",
    PRIVILEGED,
    "SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1",
];

async fn rule(id: &str) -> Rule {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    corpus.get_by_id(id).expect("the rule ships").clone()
}

#[tokio::test]
async fn the_function_rules_say_when_a_schema_is_closed_and_what_one_project_is() {
    for id in FUNCTION_RULES {
        let rule = rule(id).await;
        let text = rule.qualifies().unwrap_or_default().to_string();
        for said in [
            "statements of all SQL files of one Supabase project are replayed in order and the last one wins",
            "Two projects in one repository don't share their rights",
            "A function in a schema that the list in `supabase/config.toml` leaves out is not reachable",
            "Without such a list a grant by name still counts in every schema and the finding says that the exposed schemas are unknown",
        ] {
            assert!(text.contains(said), "{id} is missing: {said}\n{text}");
        }
        assert!(
            !text.contains("A function in a schema the API does not expose is not reachable"),
            "{id}: {text}"
        );
    }
}

#[tokio::test]
async fn the_write_rule_cites_the_authorization_chapter_of_asvs_5() {
    let rule = rule(PRIVILEGED).await;
    let source = rule
        .sources
        .iter()
        .find(|s| s.title.contains("ASVS"))
        .expect("ASVS is cited");
    assert_eq!(
        source.url,
        "https://github.com/OWASP/ASVS/blob/v5.0.0/5.0/en/0x17-V8-Authorization.md"
    );
    assert!(
        source.title.contains("V8 Authorization"),
        "{}",
        source.title
    );
    let why = rule.decision_why.clone().unwrap_or_default();
    assert!(why.contains("8.3.1"), "{why}");
    assert!(!why.contains("(V4)"), "{why}");
}

#[tokio::test]
async fn the_dynamic_sql_rule_leaves_out_the_types_that_cannot_carry_sql() {
    let rule = rule(FUNCTION_RULES[0]).await;
    let qualifies = rule.qualifies().unwrap_or_default().to_string();
    assert!(
        qualifies.contains("a value whose type can't carry SQL (a number, boolean, uuid, date or time, or regclass and its relatives"),
        "{qualifies}"
    );
    let directive = &rule.options[0].directive;
    assert!(
        directive
            .contains("Once such a value is cast\nto text and changed, it counts as text again."),
        "{directive}"
    );
    assert!(rule
        .sources
        .iter()
        .any(|s| s.url == "https://www.postgresql.org/docs/current/datatype-oid.html"));
}
