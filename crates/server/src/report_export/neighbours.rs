//! Two rules on the same matter: a line in "What is healthy" that praises one of them never stands
//! alone while the other reports a problem.
//!
//! "A request that places an order has its effect once" and "A webhook event that arrives twice has
//! its effect once" are two rules and one matter. A reader who sees the first praised and the
//! second reported as a problem believes neither. Both are true, so the healthy line stays and
//! names the problem beside it.
//!
//! Which rules are on one matter is written down in [`MATTERS`]. Shared words in two titles are no
//! sign of it: they made neighbours of rules that have nothing to do with each other. It is about
//! subjects and not about languages, so it seldom grows. No model is asked.

use std::collections::BTreeSet;

/// The rules on one matter: a problem under one of them makes a reader doubt the praise of another.
const MATTERS: &[&[&str]] = &[
    // The same request, event or job arriving twice.
    &[
        "ARCH-IDEMPOTENCY-KEYS-1",
        "ARCH-WEBHOOK-EVENT-DEDUP-1",
        "ARCH-JOB-SAFE-RERUN-1",
        "UI-DOUBLE-SUBMIT-1",
    ],
    // Whether the server checks what a caller may do.
    &[
        "ARCH-SERVER-AUTHZ-1",
        "ARCH-FETCH-THEN-AUTHORIZE-1",
        "ARCH-PRIVILEGED-FIELD-WRITE-1",
        "FIREBASE-FUNCTIONS-AUTH-1",
        "SUPABASE-AUTH-EDGE-JWT-1",
        "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
        "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1",
    ],
    // Which rows the database gives to whom.
    &[
        "SUPABASE-RLS-ENABLED-1",
        "SUPABASE-RLS-NO-POLICY-1",
        "SUPABASE-RLS-PERMISSIVE-TRUE-1",
        "SUPABASE-RLS-USER-METADATA-1",
        "SUPABASE-RLS-VIEW-INVOKER-1",
    ],
    &[
        "FIREBASE-RULES-OPEN-1",
        "FIREBASE-RULES-AUTH-ONLY-1",
        "FIREBASE-RULES-OWNERSHIP-1",
        "FIREBASE-RULES-RECURSIVE-WILDCARD-1",
        "FIREBASE-RULES-TEST-MODE-1",
    ],
    // Which files a user can reach.
    &[
        "SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1",
        "SUPABASE-STORAGE-OBJECT-POLICY-1",
        "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
    ],
    // Who hears a Realtime channel.
    &[
        "SUPABASE-REALTIME-AUTHORIZATION-1",
        "SUPABASE-REALTIME-CHANNEL-SCOPE-1",
    ],
    // Secrets in the code.
    &[
        "SEC-NO-HARDCODED-SECRETS-1",
        "SEC-NO-PRIVATE-KEY-1",
        "SEC-NO-SECRET-FILE-1",
        "SEC-NO-VENDOR-TOKEN-1",
    ],
    // A value from outside inside a query.
    &[
        "SEC-NO-QUERY-GRAMMAR-INJECTION-1",
        "SEC-NO-RAW-SQL-CONCAT-1",
        "SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1",
    ],
    // Where a login may send people.
    &[
        "SEC-NO-OPEN-REDIRECT-1",
        "SEC-SIGNIN-RETURN-ADDRESS-EXACT-1",
    ],
    // How long a login lives.
    &[
        "ARCH-TOKEN-REFRESH-ROTATION-1",
        "SUPABASE-AUTH-SESSION-LIFETIME-1",
    ],
    // Whether a failure is noticed.
    &[
        "ARCH-ERROR-REPORTING-1",
        "ARCH-FAILED-CALL-HANDLED-1",
        "ARCH-OBSERVABILITY-SILENT-FAILURE-1",
    ],
    // An index for a frequent query.
    &["SQL-DB-INDEX-1", "SQL-DB-INDEX-2"],
    // The zone of a point in time.
    &[
        "ARCH-UTC-TIMESTAMPS-1",
        "SQL-TIMESTAMPTZ-1",
        "UI-UTC-DATES-1",
    ],
    // The release the runtime is on.
    &[
        "SEC-NO-END-OF-LIFE-RUNTIME-1",
        "SEC-NO-KNOWN-VULNERABLE-RUNTIME-1",
    ],
];

/// The rules that reported a problem, ready to be asked for the neighbours of a clean one.
pub(crate) struct WithProblems<'a> {
    rules: Vec<(&'a str, &'a str)>,
}

impl<'a> WithProblems<'a> {
    /// `rules`: the id and the title of each rule with a problem.
    pub(crate) fn of(rules: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self {
            rules: rules.into_iter().collect(),
        }
    }

    /// The rules on the same matter as `rule`, by id and title.
    pub(crate) fn beside(&self, rule: &str) -> Vec<(&'a str, &'a str)> {
        let on_one_matter = |id: &str| {
            MATTERS
                .iter()
                .any(|matter| matter.contains(&rule) && matter.contains(&id))
        };
        self.rules
            .iter()
            .filter(|(id, _)| *id != rule && on_one_matter(id))
            .copied()
            .collect()
    }
}

/// Write on each healthy line the rules on its matter among `found`, the ids of the rules that
/// reported a problem.
pub(crate) fn name_the_neighbours(
    healthy: &mut [super::HealthyRuleJson],
    found: BTreeSet<String>,
    corpus: Option<&camerata_rules::RuleSet>,
) {
    let title = |id: &str| {
        corpus.and_then(|c| c.get_by_id(id)).map_or_else(
            || crate::client_text::plain_rule_name(id),
            |r| r.title.clone(),
        )
    };
    let titles: Vec<(String, String)> = found.into_iter().map(|id| (title(&id), id)).collect();
    let found = WithProblems::of(titles.iter().map(|(t, id)| (id.as_str(), t.as_str())));
    for rule in healthy {
        rule.beside_line = beside_line(&found.beside(&rule.rule_id));
    }
}

/// What a healthy line says of its neighbours with a problem. Empty with none.
pub(crate) fn beside_line(neighbours: &[(&str, &str)]) -> String {
    let named: Vec<String> = neighbours
        .iter()
        .map(|(id, title)| format!("{} ({id})", title.trim_end_matches('.')))
        .collect();
    match named.as_slice() {
        [] => String::new(),
        [one] => format!("A related rule did report a problem: {one}."),
        many => format!("Related rules did report problems: {}.", many.join("; ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rules_on_one_matter_are_neighbours() {
        let found = WithProblems::of([
            // Shares "a request ... has its effect once" with the rule asked for.
            (
                "SYN-EVENT-1",
                "A request that moves a file has its effect once",
            ),
            (
                "UI-DOUBLE-SUBMIT-1",
                "Pressing a button twice creates one order",
            ),
            ("ARCH-IDEMPOTENCY-KEYS-1", "The rule itself"),
        ]);
        let beside = found.beside("ARCH-IDEMPOTENCY-KEYS-1");
        assert_eq!(
            beside_line(&beside),
            "A related rule did report a problem: Pressing a button twice creates one order \
             (UI-DOUBLE-SUBMIT-1)."
        );
        assert_eq!(beside_line(&found.beside("SYN-EVENT-1")), "");
    }

    #[tokio::test]
    async fn each_rule_listed_is_in_the_library_and_on_one_matter() {
        let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
        let mut seen = BTreeSet::new();
        for id in MATTERS.iter().copied().flatten() {
            assert!(corpus.get_by_id(id).is_some(), "{id} is no rule");
            assert!(seen.insert(id), "{id} is on two matters");
        }
    }
}
