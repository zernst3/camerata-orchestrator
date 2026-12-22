//! Four rules that called correct code wrong (#1679). The finder judges by these texts, so each
//! test holds the exception for the correct case, the words for the case that stays a fault and
//! none of the old sentences.

use camerata_rules::{corpus_path, load_corpus_lenient, Rule};

async fn rule(id: &str) -> Rule {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    corpus.get_by_id(id).expect("the rule ships").clone()
}

/// Everything a model or a client reads of the rule, on one line.
fn text(rule: &Rule) -> String {
    let mut parts = vec![rule.title.clone()];
    parts.extend(rule.qualifies().map(str::to_string));
    parts.extend(rule.decision_question.clone());
    parts.extend(rule.decision_why.clone());
    for option in &rule.options {
        parts.push(option.label.clone());
        parts.push(option.directive.clone());
        parts.push(option.why.clone());
        parts.extend(option.remediation.clone());
        parts.extend(option.finding_headline.clone());
        parts.extend(option.finding_detail.clone());
    }
    let joined = parts.join(" ");
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn check(id: &str, says: &[&str], old: &[&str], sources: &[&str]) {
    let rule = rule(id).await;
    let text = text(&rule);
    for said in says {
        assert!(text.contains(said), "{id} is missing: {said}\n{text}");
    }
    for wrong in old {
        assert!(!text.contains(wrong), "{id} still says: {wrong}\n{text}");
    }
    for source in sources {
        assert!(
            rule.sources.iter().any(|s| s.url.contains(source)),
            "{id} does not cite {source}"
        );
    }
}

#[tokio::test]
async fn an_email_link_with_a_token_that_works_once_and_expires_is_no_fault() {
    check(
        "ARCH-NO-SECRETS-IN-URL-1",
        &[
            "A link sent by email for a password reset, an email check, an invitation or a sign-in may carry a random token that works once and expires soon. The page it opens sets a no-referrer policy.",
            "Still a fault: a reset token that never expires or works twice, a session token in a link, a literal token value and an API key, password or secret in any address.",
            "session tokens, API keys or passwords are placed in URL query strings",
        ],
        &[
            "reset/verification tokens",
            "reset or verification tokens",
            "magic links",
            "no token, password or session value as a query parameter",
        ],
        &["Forgot_Password_Cheat_Sheet.html#url-tokens"],
    )
    .await;
}

#[tokio::test]
async fn a_role_read_in_the_browser_to_hide_a_button_is_no_fault() {
    check(
        "ARCH-SERVER-AUTHZ-1",
        &[
            "The fault is an action with no check on the server. A UI that reads a role or permission only to show or hide controls, while the server enforces the same rule, is not a fault.",
            "the answer is \"not determined\"",
            "are advice and not a condition",
            "the server performs that action without a check of its own",
        ],
        &[
            "the UI can recompute permissions in the browser",
            "never recomputes permission logic client-side",
            "rather than gating on server-computed permission flags",
            "Add a lint rule blocking client-side permission introspection",
        ],
        &["0x17-V8-Authorization", "Authorization_Cheat_Sheet.html"],
    )
    .await;
    let rule = rule("ARCH-SERVER-AUTHZ-1").await;
    let fix = rule.options[0].remediation.clone().expect("a fix");
    assert!(
        fix.starts_with("Add the check to the server endpoint"),
        "{fix}"
    );
}

#[tokio::test]
async fn a_step_the_workflow_lockfile_lists_is_no_fault_and_a_reusable_workflow_stays() {
    check(
        "CICD-PIN-THIRD-PARTY-ACTIONS-1",
        &[
            "A step in a workflow that is listed in `.github/workflows/actions.lock` is outside the rule, because the lockfile fixes it to a commit.",
            "A workflow or a step the lockfile does not list stays in the rule.",
            "So does every call to a reusable workflow (`jobs.<id>.uses`), because the lockfile does not pin those.",
            "GitHub's workflow lockfile is an equal way",
            "Give every call to a reusable workflow a full commit SHA in both cases",
        ],
        &[
            "it fails when any such reference is a tag or branch name",
            "never a mutable tag or branch",
            "you can increase the security of your workflows",
        ],
        &["security/secure-use", "workflow-dependency-lockfiles"],
    )
    .await;
}

#[tokio::test]
async fn the_realtime_rule_asks_for_policies_and_never_for_the_statement_that_fails() {
    check(
        "SUPABASE-REALTIME-AUTHORIZATION-1",
        &[
            "declare at least one CREATE POLICY on `realtime.messages`",
            "Row level security is already on for `realtime.messages` in every project, so migrations that never turn it on are not a fault.",
            "is worth a line in the finding",
            "Don't add `ALTER TABLE realtime.messages ENABLE ROW LEVEL SECURITY` to a migration. It fails and stops the migration, so the policies after it are not made either.",
            "`config: { private: true }`",
        ],
        &[
            "does the migration timeline enable RLS on",
            "`realtime.messages` has RLS enabled",
            "RLS enabled on `realtime.messages`",
        ],
        &["realtime/authorization"],
    )
    .await;
}

#[tokio::test]
async fn ids_kinds_severities_and_defaults_stay() {
    for (id, kind, severity, options) in [
        (
            "ARCH-NO-SECRETS-IN-URL-1",
            "DefaultWithExceptions",
            None,
            &[
                "body-or-headers-and-forms-post",
                "rely-on-client-js-to-intercept-the-submit",
                "allow-secrets-in-url-for-convenience",
            ][..],
        ),
        (
            "ARCH-SERVER-AUTHZ-1",
            "Defect",
            None,
            &[
                "authorization-on-the-server-ui-renders-permission-hints",
                "the-ui-inspects-raw-permission-codes-or-role-mem",
            ][..],
        ),
        (
            "CICD-PIN-THIRD-PARTY-ACTIONS-1",
            "Defect",
            None,
            &[
                "pin-third-party-actions-to-full-commit-sha",
                "reference-actions-by-mutable-tag-or-branch",
            ][..],
        ),
        (
            "SUPABASE-REALTIME-AUTHORIZATION-1",
            "Defect",
            Some("high"),
            &[
                "require-private-channel-plus-realtime-messages-policy",
                "treat-application-table-rls-as-sufficient-for-realtime-channels",
            ][..],
        ),
    ] {
        let rule = rule(id).await;
        let is = rule.kind.as_ref().map(|k| format!("{k:?}"));
        assert_eq!(is.as_deref(), Some(kind), "{id}");
        assert_eq!(rule.min_severity.as_deref(), severity, "{id}");
        assert_eq!(rule.default_option.as_deref(), Some(options[0]), "{id}");
        let ids: Vec<_> = rule.options.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, options, "{id}");
    }
}
