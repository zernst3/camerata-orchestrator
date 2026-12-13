//! #791, the real components with real clicks over a stub server: the Workspace card's
//! **Rescan changes** carries **Also read files that import a changed file**, off by default. An
//! unticked press asks for the changed files only; a ticked press sends the setting and the
//! started rescan's header adds "N files that import a changed file (L lines)". A unit's retest (a
//! Fix verification) never shows the box and never asks for more than the changed files.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};

use crate::delivery_notice::click_support::{posts, Mounted, ToastList};
use crate::source_ui::{RescanChangesButton, CTRL_READ_IMPORTERS, CTRL_RESCAN_CHANGES};

const ROUTE: &str = "/api/projects/p1/repos/acme%2Fapp/rescan-changes";
const FROM: &str = "3f2a9c14e0b7aaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// The Workspace card's action row as the card draws it, with the cockpit's toasts.
#[component]
fn WorkspaceCard() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    rsx! {
        RescanChangesButton { project_id: "p1".to_string(), repo: "acme/app".to_string() }
        ToastList {}
    }
}

/// A unit's Development panel, whose **Rescan changes for acme/app** is the Fix verification.
#[component]
fn UnitRetest() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    rsx! {
        super::FindingsSourceSection {
            source: super::FindingsSourceView::default(),
            retests: Vec::new(),
            repo: "acme/app".to_string(),
            story_id: "story-1".to_string(),
            project_id: Some("p1".to_string()),
            uow_refresh,
        }
        ToastList {}
    }
}

/// The started rescan the stub server answers with; `importers` as the server sends it.
fn started(importers: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "ok": true, "job_id": "job-1", "notes": [], "changed_files": 6,
        "from_sha": FROM, "to_sha": "9b7e21c0000bbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "commits_newer": 14, "importers": importers,
    })
}

async fn stub(answer: serde_json::Value) -> (wiremock::MockServer, camerata_test_env::EnvGuard) {
    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(answer))
        .mount(&server)
        .await;
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    (server, env)
}

/// The check box's own tag, as the page draws it.
fn box_tag(html: &str) -> Option<String> {
    let at = html.find(&format!("data-control=\"{CTRL_READ_IMPORTERS}\""))?;
    let start = html[..at].rfind('<')?;
    let end = at + html[at..].find('>')?;
    Some(html[start..=end].to_string())
}

fn ticked(html: &str) -> bool {
    let tag = box_tag(html).unwrap_or_else(|| panic!("no check box: {html}"));
    tag.contains("checked=true") || tag.contains("checked=\"true\"")
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_box_is_off_by_default_and_an_unticked_rescan_reads_the_changed_files_only() {
    let (server, _env) = stub(started(serde_json::Value::Null)).await;
    let mut page = Mounted::mount(WorkspaceCard);
    let html = page
        .until("the button and its check box", |h| {
            h.contains("Rescan changes") && box_tag(h).is_some()
        })
        .await;
    assert!(
        html.contains("Also read files that import a changed file"),
        "the box is labelled: {html}"
    );
    assert!(!ticked(&html), "off by default: {html}");

    page.click(CTRL_RESCAN_CHANGES);
    let html = page
        .until("the started rescan's header", |h| {
            h.contains("Delta retest of changes since 3f2a9c1")
        })
        .await;
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, ROUTE);
    assert_eq!(
        sent[0].1,
        serde_json::json!({ "read_importers": false }),
        "unticked: the changed files only"
    );
    assert!(
        html.contains("Delta retest of changes since 3f2a9c1 (14 commits, 6 files changed)<"),
        "the header is as before: {html}"
    );
    assert!(!html.contains("import a changed file ("), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ticking_the_box_sends_the_setting_and_the_header_adds_the_importer_line() {
    let (server, _env) = stub(started(serde_json::json!({
        "files": 3, "lines": 120,
        "list": [{ "repo": "acme/app", "path": "src/cart.ts", "lines": 40,
                   "reason": "imports a changed file", "imports": ["src/money.ts"] }],
    })))
    .await;
    let mut page = Mounted::mount(WorkspaceCard);
    page.until("the check box", |h| box_tag(h).is_some()).await;

    page.click(CTRL_READ_IMPORTERS);
    let html = page.until("the box ticked", ticked).await;
    assert!(
        posts(&server).await.is_empty(),
        "ticking sends nothing: {html}"
    );

    page.click(CTRL_RESCAN_CHANGES);
    let html = page
        .until("the started rescan's header", |h| {
            h.contains("Delta retest of changes since 3f2a9c1")
        })
        .await;
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].1, serde_json::json!({ "read_importers": true }));
    assert!(
        html.contains(
            "Delta retest of changes since 3f2a9c1 (14 commits, 6 files changed), plus 3 files \
             that import a changed file (120 lines)"
        ),
        "{html}"
    );

    // Unticking it again puts the request back to the changed files only.
    page.click(CTRL_READ_IMPORTERS);
    page.until("the box unticked", |h| !ticked(h)).await;
    page.click(CTRL_RESCAN_CHANGES);
    for _ in 0..40 {
        if posts(&server).await.len() == 2 {
            break;
        }
        page.pump(50).await;
    }
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[1].1, serde_json::json!({ "read_importers": false }));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_unit_retest_never_shows_the_box_and_never_widens_its_scope() {
    let (server, _env) = stub(started(serde_json::Value::Null)).await;
    let mut page = Mounted::mount(UnitRetest);
    let html = page
        .until("the retest button", |h| {
            h.contains("Rescan changes for acme/app")
        })
        .await;
    assert!(
        box_tag(&html).is_none(),
        "no check box on a Fix verification: {html}"
    );
    assert!(
        !html.contains("Also read files that import a changed file"),
        "{html}"
    );

    page.click(CTRL_RESCAN_CHANGES);
    for _ in 0..40 {
        if !posts(&server).await.is_empty() {
            break;
        }
        page.pump(50).await;
    }
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, ROUTE);
    assert_eq!(
        sent[0].1,
        serde_json::json!({}),
        "the retest asks for the changed files only"
    );
}
