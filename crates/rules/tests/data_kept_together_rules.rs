//! The three rules on saved data (#1664): the shape each one must keep to do its job, the lines
//! of the brief its directive must hold and a fix that ends with a way to check it. The samples
//! and the text sent to the finder are tested in `camerata-server`
//! (`ai_audit/agent_finder/run/tests/data_kept_together.rs`).

use camerata_rules::{corpus_path, load_corpus_lenient, Rule, RuleKind};

struct Expected {
    id: &'static str,
    kind: RuleKind,
    min_severity: &'static str,
    /// Words the default option's directive must hold.
    directive: &'static [&'static str],
    /// Words the fix must hold, its check included.
    fix: &'static [&'static str],
    /// Parts of the addresses the rule cites.
    sources: &'static [&'static str],
}

const EXPECTED: [Expected; 3] = [
    Expected {
        id: "ARCH-MULTI-WRITE-ATOMIC-1",
        kind: RuleKind::DefaultWithExceptions,
        min_severity: "medium",
        directive: &[
            "in one database transaction or in one database function",
            "It doesn't matter which layer opens the transaction, or whether it is handed to each call, held in the surrounding context (Django's `transaction.atomic()`, a store built on Node's `AsyncLocalStorage`) or declared by a decorator or an annotation, as long as every one of these calls takes part in it.",
            // SQL-PRIVILEGED-WRITE-AUDIT-1 asks for that record in the same transaction.
            "The audit record of a privileged write is not such a log entry: the convention on audit records covers it.",
            // SeaORM is not on this list: its rule describes a choice and can't report a fault.
            "(GORM, sqlx, Entity Framework Core or Spring)",
            "These are correct and not a fault: a single write; a repository method that opens a transaction for its own writes when nothing else belongs to them; writes that don't depend on each other; a nested write, a single save or a batch that the library or the database commits as one (`batch()` in Cloudflare D1, a batched write in Firestore); a second write that is only a log entry or a counter whose loss leaves no record wrong; a repair step that really runs; writes that can run twice without harm in work that is repeated until all of them are saved (a payment event answered with an error so that it is sent again, a job in a queue).",
            // Tried with supabase-js 2.121.0: a refused row and a lost connection are both returned.
            "the Supabase client for JavaScript returns it unless `throwOnError()` is used",
        ],
        fix: &[
            "one transaction",
            "one database function",
            "Create it as `security invoker`, so that the table's policies still apply.",
            "check the caller inside it, take the right to call it from `public` and `anon` and set `search_path`",
            "If only the server calls it, take that right from `authenticated` too and grant it to the server's own role, such as `service_role`",
            "Verify in a test database by making the second write fail on purpose",
        ],
        sources: &["postgresql.org", "OWASP/ASVS", "PostgREST"],
    },
    Expected {
        id: "ARCH-ATOMIC-UPDATE-1",
        kind: RuleKind::Defect,
        min_severity: "medium",
        directive: &[
            "is checked and changed in one step in the database",
            // Tried on PostgreSQL 16 with two sessions in both orders.
            "A condition such as `stock >= 1` around a value that the app computed doesn't close the gap, and neither does repeatable read around a count of records.",
            "These are correct and not a fault: one conditional update that checks and computes the value in the database (`SET stock = stock - 1 WHERE stock > 0`), with the number of changed rows looked at; a row lock held from the read to the write; a version check in the write; a write whose condition names the value that was read (`.update({ stock: s - 1 }).eq('id', id).eq('stock', s).select()`) and that treats zero returned rows as a refusal; a unique constraint whose error is handled; a check constraint that refuses the result, when the database computes the value and the error is handled; a serializable transaction (a Firestore transaction that reads and writes through the transaction object works the same way), or on PostgreSQL a repeatable read one when both requests change the same row: the second change is refused, so without a retry one user sees an error and nothing is overwritten; an atomic step in another store whose result decides, such as Redis `INCR`; a field that only its owner edits, where the last change may win.",
        ],
        fix: &[
            "For stock, credits or a limit kept in one row, use one conditional update",
            "or counts other records, such as the seats taken, first lock the row they belong to",
            "add a unique constraint and handle its error",
            "The Supabase client can't write `stock = stock - 1`.",
            "(`.eq('stock', s)`), add `.select()`, because an update returns no rows without it, and treat zero returned rows as a refusal",
            "or use a database function: as `security invoker`, or with a check of the caller inside it, with `search_path` set and closed to `public` and `anon`",
            "Verify by sending two requests at the same moment",
        ],
        sources: &["transaction-iso", "explicit-locking", "OWASP/ASVS", "362.html"],
    },
    Expected {
        id: "ARCH-STATUS-TRANSITION-1",
        kind: RuleKind::DefaultWithExceptions,
        min_severity: "low",
        directive: &[
            "changes only along the allowed steps",
            "These are correct and not a fault: a status with two values and no order between them (such as visible and hidden); a status that people set freely and on which no money, access or delivery depends (a card on a task board, the stage of a lead); the progress of a background job, written by the job itself; a check in the database",
            "It is the same fault when a new record takes its first status from the request.",
            "the first status of a new record when the server sets it",
            "a correction by an administrator in a path of its own that checks their role and leaves a record",
            // ARCH-PAYMENT-RECONCILIATION-1 asks for exactly this copy, by event or by a job.
            "a copy of a status that another system decides, such as a subscription status taken from the payment provider's verified event or its API",
            "one function that every change goes through and that decides which steps are allowed",
        ],
        fix: &[
            "one function that reads the current status and refuses a step that isn't listed",
            "a database trigger",
            "Name the status it comes from in the write itself",
            "ask for a step that isn't allowed, such as refunded back to paid, and confirm that it is refused",
        ],
        sources: &["OWASP/ASVS", "841.html"],
    },
];

async fn rule(id: &str) -> Rule {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        corpus.iter().filter(|r| r.id_str() == id).count(),
        1,
        "{id}"
    );
    corpus.get_by_id(id).expect("the rule ships").clone()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[tokio::test]
async fn each_rule_arms_by_default_with_its_kind_and_its_severity_range() {
    for e in &EXPECTED {
        let r = rule(e.id).await;
        assert_eq!(r.domain, "api-layer", "{}", e.id);
        assert_eq!(r.kind, Some(e.kind), "{}", e.id);
        assert_eq!(r.inspectable, Some(true), "{}", e.id);
        assert!(r.is_auto_recommended() && !r.is_opt_in_only(), "{}", e.id);
        assert!(
            !r.enforcement.is_ci_enforced(),
            "{}: read by the finder",
            e.id
        );
        assert_eq!(r.min_severity.as_deref(), Some(e.min_severity), "{}", e.id);
        // A problem that breaks this rule and an older one goes to the rule with no maximum, so
        // the maximum is also what lets the older rule report it (`agent_finder/reply.rs`).
        assert_eq!(r.max_severity.as_deref(), Some("high"), "{}", e.id);
        assert!(r.options.iter().any(|o| o.violates), "{}", e.id);
        let default = r.resolved_option(None).expect("a default option");
        assert!(!default.violates, "{}", e.id);
    }
}

#[tokio::test]
async fn each_directive_holds_its_not_a_fault_list_and_the_not_determined_answer() {
    for e in &EXPECTED {
        let r = rule(e.id).await;
        let directive = one_line(&r.resolved_option(None).unwrap().directive);
        for said in e.directive {
            assert!(
                directive.contains(said),
                "{} is missing: {said}\n{directive}",
                e.id
            );
        }
        assert!(
            directive.contains("the answer is \"not determined\" and no fault is asserted"),
            "{}",
            e.id
        );
    }
}

#[tokio::test]
async fn each_option_has_a_fix_that_ends_with_a_way_to_check_it() {
    for e in &EXPECTED {
        let r = rule(e.id).await;
        for o in &r.options {
            let fix = one_line(o.remediation.as_deref().unwrap_or_default());
            for said in e.fix {
                assert!(
                    fix.contains(said),
                    "{} {} is missing: {said}\n{fix}",
                    e.id,
                    o.id
                );
            }
            let last = fix.trim_end_matches('.').rsplit(". ").next().unwrap();
            assert!(last.starts_with("Verify "), "{} {}: {last}", e.id, o.id);
            assert!(o.effort.is_some(), "{} {}", e.id, o.id);
        }
    }
}

#[tokio::test]
async fn each_rule_cites_the_publishers_own_pages() {
    for e in &EXPECTED {
        let r = rule(e.id).await;
        for part in e.sources {
            assert!(
                r.sources
                    .iter()
                    .any(|s| s.url.starts_with("https://") && s.url.contains(part)),
                "{} does not cite {part}",
                e.id
            );
        }
    }
}
