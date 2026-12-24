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

/// The weakness is missing authorization. No text names a chapter of OWASP ASVS that is about
/// something else: in version 5 chapter V4 is about APIs and V8 is about authorization.
#[tokio::test]
async fn the_write_rule_cites_missing_authorization_and_no_wrong_chapter() {
    let rule = rule(PRIVILEGED).await;
    assert!(
        rule.sources.iter().any(
            |s| s.url == "https://cwe.mitre.org/data/definitions/862.html"
                && s.title.contains("Missing Authorization")
        ),
        "{:?}",
        rule.sources
    );
    for source in rule.sources.iter().filter(|s| s.title.contains("ASVS")) {
        assert!(source.title.contains("V8 Authorization"), "{source:?}");
    }
    let why = rule.decision_why.clone().unwrap_or_default();
    assert!(why.contains("CWE-862"), "{why}");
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
    for said in [
        "a value whose type can't carry SQL, such as a number, boolean, uuid, date or `regclass`",
        "One unquoted value from outside in the same string is still a fault",
    ] {
        assert!(directive.contains(said), "missing: {said}\n{directive}");
    }
    assert!(rule
        .sources
        .iter()
        .any(|s| s.url == "https://www.postgresql.org/docs/current/datatype-oid.html"));
}

/// `regclass` is written with quotes where a name needs them. After a cast to text and a change,
/// such as `upper(p_table::text)`, that protection is gone.
#[tokio::test]
async fn a_safe_value_that_is_cast_to_text_and_changed_counts_as_text_again() {
    let rule = rule(FUNCTION_RULES[0]).await;
    let directive = &rule.options[0].directive;
    assert!(
        directive.contains("cast to text and changed"),
        "{directive}"
    );
}
