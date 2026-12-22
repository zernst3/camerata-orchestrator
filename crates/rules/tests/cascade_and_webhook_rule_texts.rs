//! Two rules that said the wrong thing (#1634): which row an `ON DELETE CASCADE` deletes, and when
//! the id of a payment event may be saved.

use camerata_rules::{corpus_path, load_corpus_lenient, Rule};

const CASCADE: &str = "SQL-FK-CASCADE-FINANCIAL-1";
const WEBHOOK: &str = "ARCH-WEBHOOK-EVENT-DEDUP-1";

async fn rule(id: &str) -> Rule {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    corpus.get_by_id(id).expect("the rule ships").clone()
}

/// Everything a model or a client reads of the rule, on one line.
fn text(rule: &Rule) -> String {
    let mut parts = vec![rule.title.clone()];
    parts.extend(rule.qualifies().map(|q| q.to_string()));
    parts.extend(rule.decision_question.clone());
    parts.extend(rule.decision_why.clone());
    for option in &rule.options {
        parts.push(option.label.clone());
        parts.push(option.directive.clone());
        parts.extend(option.remediation.clone());
        parts.push(option.why.clone());
    }
    let joined = parts.join(" ");
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[tokio::test]
async fn the_cascade_rule_names_the_table_that_holds_the_foreign_key() {
    let rule = rule(CASCADE).await;
    let text = text(&rule);
    for said in [
        "is never deleted by a cascade from a user, session, cart or other routinely deleted row",
        "where the REFERENCING table (the one holding the foreign key, whose rows the cascade deletes) has a name or column shape that suggests financial",
        "a foreign key held by a routine table that points to a financial record, because deleting the routine row leaves that record in place",
        "a line item that belongs to its own parent record",
        "(a payment, invoice or audit entry that points to a user, session or cart and is deleted with it)",
        "the referencing table's name suggesting",
        "Flag ON DELETE CASCADE on a foreign key held by a financial/audit/historical-named table",
        "A foreign key held by a financial, audit or historical table",
        "regardless of what the referencing table represents",
        "including ones held by financial, audit or historical tables",
        "Change the foreign key on `<referencing-table>` that points to `<referenced-table>`",
    ] {
        assert!(text.contains(said), "missing: {said}\n{text}");
    }
    for wrong in [
        "deletion of whose row triggers the cascade",
        "from a routine table into a financial",
        "from a mutable user table into",
        "from a routine, user-mutable table",
        "cascading a DELETE onto",
        "the referenced table's name suggesting",
        "regardless of what the referenced table represents",
        "including ones that reference financial",
        "deleting a referencing row",
        "that happened to reference it",
        "cascading delete into a financial",
    ] {
        assert!(!text.contains(wrong), "still says: {wrong}\n{text}");
    }
}

#[tokio::test]
async fn the_webhook_rule_saves_the_event_id_together_with_its_effect() {
    let rule = rule(WEBHOOK).await;
    let text = text(&rule);
    for said in [
        "in the same transaction as the side effect; a duplicate delivery is a no-op 2xx",
        "in the same database transaction as the event's side effect, so both are saved or neither is",
        "first stores the id as in progress and marks it completed afterwards",
        "Then stop the handler between the two steps and confirm that the next delivery still applies the effect.",
        "The id must not be saved on its own before the effect.",
        "a stale entry is retried or checked",
    ] {
        assert!(text.contains(said), "missing: {said}\n{text}");
    }
    for wrong in [
        "as a single atomic operation. If the insert succeeds",
        "insert before applying the side effect; a duplicate",
        "insert of the incoming event's id before applying",
    ] {
        assert!(!text.contains(wrong), "still says: {wrong}\n{text}");
    }
    assert!(
        rule.sources.iter().any(|s| s
            .url
            .ends_with("/architecture/patterns/idempotent-consumer")),
        "{:?}",
        rule.sources
    );
}

#[tokio::test]
async fn the_ids_severity_and_defaults_of_both_rules_stay() {
    let cascade = rule(CASCADE).await;
    assert_eq!(cascade.min_severity.as_deref(), Some("high"));
    let ids = |r: &Rule| r.options.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
    assert_eq!(
        ids(&cascade),
        [
            "restrict-or-null-cascades-into-financial-records",
            "cascade-deletes-uniformly-regardless-of-referenced-table-semantics",
        ]
    );
    let webhook = rule(WEBHOOK).await;
    assert_eq!(
        ids(&webhook),
        [
            "dedupe-by-provider-event-id-before-applying-effect",
            "apply-the-effect-unconditionally-on-every-delivery",
            "non-atomic-check-then-insert-dedup",
        ]
    );
}
