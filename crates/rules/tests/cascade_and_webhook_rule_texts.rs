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
        "held by a table whose records have to outlive the row they point to",
        "a foreign key held by a routine table that points to a financial record, because deleting the routine row leaves that record in place",
        "a line item that belongs to its own parent record",
        "(a payment, invoice or audit entry that points to a user, session or cart and is deleted with it)",
        "held by a table of invoices, payments, ledger entries, paid orders or audit entries that points to a row that is deleted in daily use",
        "Judge by what the table holds, not by its name alone",
        "a line item that goes with its own parent record",
        "a table that only sounds financial, such as read receipts, a sort order or unpaid drafts",
        "a routine row that points to a financial record and is itself deleted with it",
        "Tables of invoices, payments, ledger entries, paid orders or audit entries hold a foreign key with `ON DELETE CASCADE` to a user",
        "replace the foreign key on `<referencing-table>` that points to `<referenced-table>`",
        "First change account deletion and cleanup jobs",
        "Verify in a test database, never on real data, by deleting a row of `<referenced-table>`",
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

/// A payment event is lost when a delivery is answered with success before its effect is applied:
/// the provider then never sends it again. The harmful handler and its correct twin, as the text
/// a model judges by names them.
#[tokio::test]
async fn a_delivery_is_acknowledged_only_when_the_effect_of_its_event_is_complete() {
    let rule = rule(WEBHOOK).await;
    let qualifies = rule.qualifies().unwrap_or_default().to_string();
    let default = &rule.options[0];
    let fix = default.remediation.clone().unwrap_or_default();
    let fix = fix.split_whitespace().collect::<Vec<_>>().join(" ");
    for (part, said) in [
        // Reported: 2xx while the first attempt is still in progress.
        (
            &qualifies,
            "or when a delivery is answered with a 2xx while the effect of its event is still in progress and only another delivery would complete it",
        ),
        // The correct twin: not acknowledged, so the provider sends the event again.
        (
            &qualifies,
            "Only an event whose effect is complete counts as a duplicate, which gets a 2xx without re-applying the effect. A delivery that finds its entry still in progress gets no 2xx, so that the provider sends the event again.",
        ),
        (
            &default.directive,
            "(this event id has already been recorded and its effect is complete)",
        ),
        (
            &default.directive,
            "An entry that is still in progress is not acknowledged as done: the handler answers with a status outside 2xx, so that the provider sends the event again.",
        ),
        (
            &fix,
            "answer a delivery that finds its entry in progress with a status outside 2xx, so that the provider sends it again",
        ),
    ] {
        assert!(part.contains(said), "missing: {said}\n{part}");
    }
    let text = text(&rule);
    for wrong in [
        "is not a stale entry in progress",
        "is still in progress, or when",
        "A delivery that finds such an entry must not get a 2xx",
        "In both cases a duplicate short-circuits",
        "treat any later delivery carrying the same id as a no-op",
    ] {
        assert!(!text.contains(wrong), "still says: {wrong}\n{text}");
    }
}

/// Stripe's own advice is to store the event, answer at once and let a queue do the work. The app
/// holds the whole event there, so no delivery is needed again. The neighbor that stores the id
/// alone and has no worker loses the event.
#[tokio::test]
async fn an_early_acknowledgment_is_right_when_the_apps_own_worker_finishes_the_event() {
    let rule = rule(WEBHOOK).await;
    let qualifies = rule.qualifies().unwrap_or_default().to_string();
    let why = rule.decision_why.clone().unwrap_or_default();
    let default = &rule.options[0];
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let fix = one_line(&default.remediation.clone().unwrap_or_default());
    let why = one_line(&why);
    let worker = "A handler that stores the whole event for its own worker, which applies the effect once and retries it until it is complete, may answer with a 2xx as soon as the event is stored.";
    for (part, said) in [
        (&qualifies, worker),
        (&default.directive, worker),
        (
            &fix,
            "unless the app stores the whole event and its own worker retries the effect until it is complete",
        ),
        (
            &why,
            "Only an app that stores the whole event and lets its own worker retry the effect until it is complete can answer at once, because it needs no other delivery.",
        ),
        (
            &qualifies,
            "A handler that stores only the id, answers with a 2xx and has no worker fails.",
        ),
    ] {
        assert!(part.contains(said), "missing: {said}\n{part}");
    }
    assert!(
        rule.sources.iter().any(|s| s.title.contains(
            "Configure your handler to process incoming events with an asynchronous queue"
        )),
        "{:?}",
        rule.sources
    );
}

/// What the pages of Stripe and PayPal said on 2026-12-22. Neither promises "at least once".
#[tokio::test]
async fn the_webhook_sources_say_what_their_pages_say() {
    let rule = rule(WEBHOOK).await;
    let title = |host: &str| {
        let source = rule.sources.iter().find(|s| s.url.contains(host));
        source.expect("the page is cited").title.clone()
    };
    let stripe = title("docs.stripe.com");
    assert!(
        stripe.contains("You can guard against duplicated event receipts by logging the event IDs you've processed, and then not processing already-logged events."),
        "{stripe}"
    );
    let paypal = title("developer.paypal.com");
    assert!(
        paypal.contains("PayPal will retry each delivery up to 25 times over 3 days"),
        "{paypal}"
    );
    let all = format!("{} {stripe} {paypal}", text(&rule));
    for wrong in ["at-least-once", "making your event processing idempotent"] {
        assert!(!all.contains(wrong), "still says: {wrong}\n{all}");
    }
}

/// One transaction means a database function in an app that has only the Supabase client, and
/// everyone may call a new one. The advice is for that case alone.
#[tokio::test]
async fn the_webhook_fix_closes_the_database_function_it_can_lead_to() {
    let rule = rule(WEBHOOK).await;
    let fix = rule.options[0].remediation.clone().unwrap_or_default();
    let fix = fix.split_whitespace().collect::<Vec<_>>().join(" ");
    for said in [
        "When the app has only a client that can't hold a transaction over two calls, such as the Supabase client, that transaction is a database function that only the server calls.",
        "Take the right to call it from `public`, `anon` and `authenticated` and set its `search_path`.",
        "grant it to the server's own role, such as `service_role`",
        "An app that opens the transaction in its own code needs no such function.",
    ] {
        assert!(fix.contains(said), "missing: {said}\n{fix}");
    }
    let condition = fix.find("When the app has only a client");
    assert!(condition < fix.find("Take the right to call it"), "{fix}");
    assert!(
        rule.sources
            .iter()
            .any(|s| s.url == "https://supabase.com/docs/guides/api/securing-your-api"),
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
