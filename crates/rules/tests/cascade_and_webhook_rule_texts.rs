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

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
        "the event's id saved under a unique constraint in one transaction with the effect",
        "Saving the event's id in one transaction with the effect closes it, because the database refuses the second copy and a stop in between leaves neither",
        "A refused id means that the work is done: answer with a 2xx and do nothing more",
        "save the id as in progress first",
        "and mark the entry as done afterwards",
        "Then stop the handler between the two steps and confirm that the work is finished later",
        "It is also a fault when the handler saves the id before the effect in a step of its own and nothing finishes the work after a stop in between",
        "an id saved as in progress first, when a later delivery or a job looks at entries that stay open",
        "asks the service first whether it did",
        "when the handler first looks for the event's id and saves it later in a separate step with no unique constraint",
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
    let qualifies = one_line(rule.qualifies().unwrap_or_default());
    let directive = one_line(&rule.options[0].directive);
    let fix = one_line(rule.options[0].remediation.as_deref().unwrap_or_default());
    for (part, said) in [
        // Reported: a repeat is answered as done although the first attempt never finished.
        (&qualifies, "an id that is saved before the effect while nothing finishes the work after a stop"),
        (&directive, "the next delivery then looks like a repeat and the customer never gets what they paid for"),
        // The correct twin: only finished work is acknowledged, so the provider sends the event again.
        (&fix, "A refused id means that the work is done"),
        (&fix, "A delivery that finds the entry in progress gets an answer outside 2xx, so that the provider sends it again"),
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

/// An app may store the whole event, answer at once and let its own worker do the work, because it
/// needs no other delivery. The neighbor that stores the id alone and has no worker loses the event.
#[tokio::test]
async fn an_early_acknowledgment_is_right_when_the_apps_own_worker_finishes_the_event() {
    let rule = rule(WEBHOOK).await;
    let qualifies = one_line(rule.qualifies().unwrap_or_default());
    let directive = one_line(&rule.options[0].directive);
    let fix = one_line(rule.options[0].remediation.as_deref().unwrap_or_default());
    for (part, said) in [
        (&qualifies, "a stored event that the app's own worker finishes"),
        (&directive, "a handler that stores the whole event under its id, answers 2xx and lets its own worker do the work until it is complete"),
        (&fix, "unless the app stores the whole event and its own worker finishes the work"),
        (&directive, "saves the id before the effect in a step of its own and nothing finishes the work after a stop in between"),
    ] {
        assert!(part.contains(said), "missing: {said}\n{part}");
    }
}

/// The early answer rests on Stripe's own advice, so a source of the rule names it.
#[tokio::test]
async fn the_webhook_rule_cites_the_advice_to_answer_first_and_let_a_queue_do_the_work() {
    let rule = rule(WEBHOOK).await;
    assert!(
        rule.sources
            .iter()
            .any(|s| s.url.contains("docs.stripe.com/webhooks") && s.title.contains("queue")),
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
        stripe.contains("the same event can arrive more than once"),
        "{stripe}"
    );
    let paypal = title("developer.paypal.com");
    assert!(
        paypal.contains(
            "without a 2xx answer PayPal retries each delivery up to 25 times over 3 days"
        ),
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
        "The Supabase client can't hold a transaction over two calls, so put both steps into one database function that only the server calls",
        "Take the right to call it from `public`, `anon` and `authenticated`, set its `search_path`",
        "grant it to the server's own role, such as `service_role`",
        "confirm that a call with the public key is refused",
    ] {
        assert!(fix.contains(said), "missing: {said}\n{fix}");
    }
    let condition = fix.find("The Supabase client can't hold a transaction");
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
