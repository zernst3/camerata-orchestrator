//! Real-click tests for the Rules delivery controls on a client engagement: Open governance PR
//! (#785, round 3), Add rules to repo(s) and Emit rules locally (#814). The real proposed-rules
//! table with the Start panel below it (#1591), or the real Emit control, is mounted over a stub
//! server whose active project is a client engagement, the control is clicked (it stays enabled
//! there, so it can explain itself) and the assertions read the notice under the control, its link
//! button and the requests that went out.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::cockpit::scan::StartPanel;
use crate::delivery_notice::click_support::{
    assert_key_value_notice_under, assert_notice_under, escaped, key_value_repo_refusal, posts,
    refusal_body, Mounted, ToastList, GOVERNANCE_KEY_VALUE_SENTENCE,
};
use crate::delivery_notice::{CTRL_APPLY_RULES, CTRL_EMIT_LOCAL, CTRL_OPEN_GOV_PR, NOTICE};

#[component]
fn RulesPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(std::collections::HashMap::<String, String>::new()));
    use_context_provider(|| Signal::new("me/api".to_string()));
    use_context_provider(|| Signal::new(std::collections::HashMap::<String, Vec<String>>::new()));
    use_context_provider(|| Signal::new(true));
    use_context_provider(|| Signal::new(Option::<ProposedRuleView>::None));
    use_context_provider(|| Signal::new(0usize));
    let repo_selection = use_signal(std::collections::HashMap::<String, Vec<String>>::new);
    rsx! {
        ProposedRulesTable {
            rules: Vec::<ProposedRuleView>::new(),
            view_repo: "me/api".to_string(),
            repo_selection,
        }
        StartPanel {
            rules: Vec::<ProposedRuleView>::new(),
            view_repo: "me/api".to_string(),
            repo_selection,
            findings: Vec::<FindingView>::new(),
            on_audit: move |_| {},
            auditing: false,
        }
        ToastList {}
    }
}

async fn stub(client_engagement: bool, answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "proj-1", "name": "Acme", "repos": ["me/api"],
            "client_engagement": client_engagement,
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/open-pr"))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

fn button_tag(html: &str) -> String {
    let at = html
        .find("data-control=\"open-governance-pr\"")
        .unwrap_or_else(|| panic!("no Open governance PR button: {html}"));
    let start = html[..at].rfind("<button").expect("a button");
    let end = html[at..].find('>').expect("a tag end") + at;
    html[start..=end].to_string()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_governance_pr_on_a_client_engagement_stays_enabled_and_shows_the_notice() {
    let server = stub(
        true,
        ResponseTemplate::new(409).set_body_json(refusal_body()),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(RulesPage);
    page.until("the button, enabled", |h| {
        h.contains("open-governance-pr") && !button_tag(h).contains("disabled")
    })
    .await;
    page.click("open-governance-pr");
    let html = page
        .until("the notice", |h| h.contains(&escaped(NOTICE)))
        .await;
    assert!(!html.contains("needs PR write"), "{html}");
    // #814: the notice and its link sit under the button, and the sentence is not a toast.
    assert_notice_under(&mut page, &server, CTRL_OPEN_GOV_PR).await;
    let sent: Vec<_> = posts(&server)
        .await
        .into_iter()
        .filter(|(p, _)| p == "/api/onboard/open-pr")
        .collect();
    assert_eq!(sent.len(), 1, "one request");
    assert_eq!(sent[0].1["repos"], serde_json::json!(["me/api"]));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_governance_pr_on_an_internal_project_waits_for_an_apply() {
    let server = stub(false, ResponseTemplate::new(200)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(RulesPage);
    page.pump(400).await;
    assert!(
        button_tag(&page.html()).contains("disabled"),
        "an internal project still has to apply first"
    );
}

// ── #814: the per-repository refusal, Apply and Emit ─────────────────────────────────────────

/// Open governance PR under an internal project whose repository a client engagement lists: the
/// server answers per repository, and the refused one shows as the notice under the button.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_governance_pr_shows_a_refused_repository_as_the_notice_under_the_button() {
    let server = stub(
        true,
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "results": [{ "repo": "me/api", "ok": false, "refused": "client_delivery", "message": NOTICE }],
        })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(RulesPage);
    page.until("the button, enabled", |h| {
        h.contains("open-governance-pr") && !button_tag(h).contains("disabled")
    })
    .await;
    page.click(CTRL_OPEN_GOV_PR);
    assert_notice_under(&mut page, &server, CTRL_OPEN_GOV_PR).await;
    assert!(
        !page.html().contains("me/api: Not sent"),
        "not a per-repository toast"
    );
}

/// One rule, recommended (so it starts ticked) and with no alternatives (so Apply needs no
/// choice first), bound to the repository in view.
fn one_rule() -> Vec<ProposedRuleView> {
    vec![serde_json::from_value(serde_json::json!({
        "id": "R-1", "title": "Run the formatter", "kind": "mechanical",
        "enforcement": "mechanical", "scope": "repo-local", "domain": "style",
        "repos": ["me/api"], "is_auto_recommended": true, "verification": "verified",
    }))
    .expect("a rule")]
}

#[component]
fn ApplyPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(std::collections::HashMap::<String, String>::new()));
    use_context_provider(|| Signal::new("me/api".to_string()));
    use_context_provider(|| Signal::new(std::collections::HashMap::<String, Vec<String>>::new()));
    use_context_provider(|| Signal::new(true));
    use_context_provider(|| Signal::new(Option::<ProposedRuleView>::None));
    use_context_provider(|| Signal::new(0usize));
    let repo_selection = use_signal(std::collections::HashMap::<String, Vec<String>>::new);
    rsx! {
        ProposedRulesTable { rules: one_rule(), repo_selection }
        StartPanel {
            rules: one_rule(),
            repo_selection,
            findings: Vec::<FindingView>::new(),
            on_audit: move |_| {},
            auditing: false,
        }
        ToastList {}
    }
}

/// A stub whose active project is `client_engagement`, whose Apply preflight finds nothing to
/// overwrite and whose Apply answers `answer`.
async fn apply_stub(client_engagement: bool, answer: ResponseTemplate) -> MockServer {
    let server = stub(client_engagement, ResponseTemplate::new(200)).await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/apply/preflight"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "ok": true, "repos": [] })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/apply"))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

/// The paths of the POSTs the stub saw.
async fn post_paths(server: &MockServer) -> Vec<String> {
    posts(server).await.into_iter().map(|(p, _)| p).collect()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn apply_on_a_client_engagement_shows_the_notice_under_the_button_and_sends_one_apply() {
    let server = apply_stub(
        true,
        ResponseTemplate::new(409).set_body_json(refusal_body()),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ApplyPage);
    page.until("Apply", |h| h.contains("Add rules to repo(s)"))
        .await;
    page.pump(200).await;
    page.click(CTRL_APPLY_RULES);
    assert_notice_under(&mut page, &server, CTRL_APPLY_RULES).await;
    assert_eq!(
        post_paths(&server).await,
        vec![
            "/api/onboard/apply/preflight".to_string(),
            "/api/onboard/apply".to_string()
        ],
        "the local preflight read then the one Apply, nothing else"
    );
    let html = page.html();
    assert!(html.contains("Add rules to repo(s)"), "the control stays");
    assert!(!html.contains("Apply failed"), "{html}");
}

/// Apply under an internal project whose repository a client engagement lists: the refused
/// repository is the notice under Apply, not a line in a toast.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn apply_shows_a_refused_repository_as_the_notice_under_the_button() {
    let server = apply_stub(
        false,
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "results": [{ "repo": "me/api", "ok": false, "refused": "client_delivery", "message": NOTICE }],
        })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ApplyPage);
    page.until("Apply", |h| h.contains("Add rules to repo(s)"))
        .await;
    page.pump(200).await;
    page.click(CTRL_APPLY_RULES);
    assert_notice_under(&mut page, &server, CTRL_APPLY_RULES).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn apply_on_an_internal_project_applies_with_no_notice() {
    let server = apply_stub(
        false,
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "results": [{ "repo": "me/api", "ok": true, "branch": "camerata/onboard-governance", "path": "/w/me/api" }],
        })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ApplyPage);
    page.until("Apply", |h| h.contains("Add rules to repo(s)"))
        .await;
    page.pump(200).await;
    page.click(CTRL_APPLY_RULES);
    let html = page
        .until("the applied toast", |h| h.contains("applied to branch"))
        .await;
    assert!(!html.contains("delivery-notice"), "{html}");
    // The rule went out: the Apply body names it for the repository.
    let sent = posts(&server).await;
    let apply = sent
        .iter()
        .find(|(p, _)| p == "/api/onboard/apply")
        .expect("the Apply");
    assert_eq!(apply.1["rules"][0]["id"], "R-1", "{}", apply.1);
}

const EMIT_ROUTE: &str = "/api/projects/proj-1/emit-local";

#[component]
fn EmitPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    rsx! {
        EmitControl { project_id: "proj-1".to_string() }
        ToastList {}
    }
}

async fn emit_stub(answer: serde_json::Value) -> MockServer {
    let server = MockServer::start().await;
    // emit-local answers every outcome, a refusal included, with 200 and a body.
    Mock::given(method("POST"))
        .and(path(EMIT_ROUTE))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(&server)
        .await;
    server
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn emit_with_push_ticked_on_a_client_engagement_shows_the_notice_under_the_button() {
    let server = emit_stub(refusal_body()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(EmitPage);
    page.until("Emit", |h| h.contains("Emit rules locally"))
        .await;
    page.change(super::CTRL_EMIT_BRANCH, "true");
    page.pump(50).await;
    page.change(super::CTRL_EMIT_PUSH, "true");
    page.pump(50).await;
    page.click(CTRL_EMIT_LOCAL);
    assert_notice_under(&mut page, &server, CTRL_EMIT_LOCAL).await;
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 1, "the one emit and nothing else: {sent:?}");
    assert_eq!(sent[0].0, EMIT_ROUTE);
    assert_eq!(
        sent[0].1,
        serde_json::json!({ "branch": true, "push": true, "open_pr": false }),
        "Push was asked for"
    );
    assert!(
        page.html().contains("Emit rules locally"),
        "the control stays"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn emit_with_open_a_pr_ticked_on_a_client_engagement_shows_the_notice_under_the_button() {
    let server = emit_stub(refusal_body()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(EmitPage);
    page.until("Emit", |h| h.contains("Emit rules locally"))
        .await;
    for toggle in [
        super::CTRL_EMIT_BRANCH,
        super::CTRL_EMIT_PUSH,
        super::CTRL_EMIT_PR,
    ] {
        page.change(toggle, "true");
        page.pump(50).await;
    }
    page.click(CTRL_EMIT_LOCAL);
    assert_notice_under(&mut page, &server, CTRL_EMIT_LOCAL).await;
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        sent[0].1,
        serde_json::json!({ "branch": true, "push": true, "open_pr": true })
    );
}

/// A local emit (nothing ticked) sends nothing to the client and is not refused: the summary
/// toast, no notice.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn emit_with_nothing_ticked_writes_locally_with_no_notice() {
    let server = emit_stub(serde_json::json!({
        "ok": true, "results": [{ "repo": "me/api", "ok": true }],
    }))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(EmitPage);
    page.until("Emit", |h| h.contains("Emit rules locally"))
        .await;
    page.click(CTRL_EMIT_LOCAL);
    let html = page
        .until("the summary toast", |h| {
            h.contains("me/api: emitted locally")
        })
        .await;
    assert!(!html.contains("delivery-notice"), "{html}");
    assert!(!html.contains(&escaped(NOTICE)), "{html}");
}

// ── #1006: a key-value refusal of one repository, Apply, Open governance PR and Emit ─────────

/// Apply whose governance update for the repository holds a key value the secret search found:
/// the server refuses that repository with the seal sweep's sentence, and Apply shows it as the
/// notice under the button with the link to the key-value Docs section, not as a failure toast.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn apply_shows_a_key_value_refusal_of_a_repository_as_the_notice_under_the_button() {
    let server = apply_stub(
        false,
        ResponseTemplate::new(200).set_body_json(key_value_repo_refusal()),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ApplyPage);
    page.until("Apply", |h| h.contains("Add rules to repo(s)"))
        .await;
    page.pump(200).await;
    page.click(CTRL_APPLY_RULES);
    assert_key_value_notice_under(
        &mut page,
        &server,
        CTRL_APPLY_RULES,
        GOVERNANCE_KEY_VALUE_SENTENCE,
    )
    .await;
    assert!(!page.html().contains(&escaped(NOTICE)), "{}", page.html());
}

/// Open governance PR whose governance update holds a found key value: the notice under the
/// button, with the key-value link, and no per-repository toast.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_governance_pr_shows_a_key_value_refusal_of_a_repository_as_the_notice() {
    let server = stub(
        true,
        ResponseTemplate::new(200).set_body_json(key_value_repo_refusal()),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(RulesPage);
    page.until("the button, enabled", |h| {
        h.contains("open-governance-pr") && !button_tag(h).contains("disabled")
    })
    .await;
    page.click(CTRL_OPEN_GOV_PR);
    assert_key_value_notice_under(
        &mut page,
        &server,
        CTRL_OPEN_GOV_PR,
        GOVERNANCE_KEY_VALUE_SENTENCE,
    )
    .await;
    assert!(!page.html().contains(&escaped(NOTICE)), "{}", page.html());
}

/// Emit rules locally with Push ticked, whose governance update holds a found key value: the
/// refused repository is the notice under Emit, with the key-value link.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn emit_with_push_shows_a_key_value_refusal_of_a_repository_as_the_notice() {
    let server = emit_stub(key_value_repo_refusal()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(EmitPage);
    page.until("Emit", |h| h.contains("Emit rules locally"))
        .await;
    page.change(super::CTRL_EMIT_BRANCH, "true");
    page.pump(50).await;
    page.change(super::CTRL_EMIT_PUSH, "true");
    page.pump(50).await;
    page.click(CTRL_EMIT_LOCAL);
    assert_key_value_notice_under(
        &mut page,
        &server,
        CTRL_EMIT_LOCAL,
        GOVERNANCE_KEY_VALUE_SENTENCE,
    )
    .await;
    assert_eq!(
        posts(&server).await.len(),
        1,
        "the one emit and nothing else"
    );
}
