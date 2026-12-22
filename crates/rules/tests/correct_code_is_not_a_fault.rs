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
            "a link sent by email for a password reset, an email check, an invitation or a sign-in, with a random token that works once and expires soon",
            "Set a `no-referrer` policy on that page",
            "Still a fault: a reset token that never expires or works twice, and a session token in a link",
            "The fault is code that puts one of them into a path or a query string although a header or the body would do",
            "The code puts a session token, a password or a secret API key into a path or a query string",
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
            "The fault is an action that the app means to limit and that the server performs with no check of its own",
            "a UI that reads a role only to show or hide controls while the server enforces the same rule",
            "the answer is \"not determined\"",
            "Permission flags that the server sends with a resource are advice and not a condition",
            "the server performs that action without a check of its own or checks only the login",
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
    let fix = fix.split_whitespace().collect::<Vec<_>>().join(" ");
    let server = fix.find("Then add the check to the endpoint, the function or the Server Action that performs the action");
    let page = fix.find("Keep the check on the page only to show or hide the control");
    assert!(server.is_some() && server < page, "{fix}");
}

#[tokio::test]
async fn a_step_the_workflow_lockfile_lists_is_no_fault_and_a_reusable_workflow_stays() {
    check(
        "CICD-PIN-THIRD-PARTY-ACTIONS-1",
        &[
            "or for an action by the workflow lockfile `.github/workflows/actions.lock`",
            "a tag in a workflow that the lockfile lists",
            "The fault is a tag, a branch or a short commit id (`some-org/some-action@v4`, `@main`) that no lockfile fixes",
            "The lockfile doesn't fix a reusable workflow (`jobs.<id>.uses`), so one by an outside publisher needs the full commit id there too",
            "GitHub's lockfile does the same for the workflows it lists",
            "a call to an outside reusable workflow still needs the commit id",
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
async fn the_realtime_rule_asks_for_a_private_channel_and_never_for_the_statement_that_fails() {
    check(
        "SUPABASE-REALTIME-AUTHORIZATION-1",
        &[
            "First add policies on `realtime.messages` for `<topic>`",
            "a private channel for which the code shows no policy on `realtime.messages`: without a policy nobody gets in, so it's closed and not open",
            "Leave out `ALTER TABLE realtime.messages ENABLE ROW LEVEL SECURITY`: it's on already, the statement fails and the policies after it are not made",
            "the channel is created without `config: { private: true }`",
            "No policy is checked on a public channel, so anyone with the project's public API key who knows or guesses the topic can join it",
            "set `config: { private: true }` on every client that uses the topic",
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
            Some("medium"),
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
