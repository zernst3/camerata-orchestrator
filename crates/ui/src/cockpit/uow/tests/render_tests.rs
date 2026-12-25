//! Tier-1 render tests (dioxus-ssr) for the UoW cockpit components.

// ════════════════════════════════════════════════════════════════════════════════
// Tier-1 — render tests (dioxus-ssr). Render a cleanly-isolatable component and assert
// its key static structure via stable class names / unescaped leading words. SSR
// HTML-escapes special chars, so we never assert on raw `&`/`<`/`>`.
// ════════════════════════════════════════════════════════════════════════════════

use super::{
    CiRuleItem, CiRulesPanel, CreateOrOpenUow, DecisionsReviewPanel, DevelopmentPhaseView,
    GovDevSel, InvestigationPhaseView, NewAuthoredUowButton, RunView, UowListEntry, UowStage,
    WorkItem,
};
use camerata_ui::app_folder::AppFolder;
use dioxus::prelude::*;

// CiRulesPanel takes plain props (Vec<String> repos + Vec<CiRuleItem> rules) and uses
// only use_signal — no use_context / use_resource — so it renders cleanly in isolation.
fn ci_panel_harness() -> Element {
    rsx! {
        CiRulesPanel {
            repos: vec!["owner/repo".to_string()],
            rules: vec![
                CiRuleItem {
                    id: "LINT-1".into(),
                    title: "No any".into(),
                    enforcement: "mechanical".into(),
                    linter: Some("eslint".into()),
                },
                CiRuleItem {
                    id: "ARCH-1".into(),
                    title: "Layering".into(),
                    enforcement: "architectural".into(),
                    linter: None,
                },
            ],
        }
    }
}

#[test]
fn ci_rules_panel_renders_panel_and_repo_row() {
    let mut vdom = VirtualDom::new(ci_panel_harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // Stable structural classes.
    assert!(html.contains("fix-panel"), "panel shell present");
    assert!(html.contains("scan-section-h"), "section header present");
    assert!(html.contains("fix-row"), "per-repo row present");
    assert!(html.contains("fix-repo"), "repo label present");
    // The repo name renders in its row.
    assert!(html.contains("owner/repo"), "repo name renders");
}

#[test]
fn ci_rules_panel_shows_a_button_per_present_tier() {
    let mut vdom = VirtualDom::new(ci_panel_harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // One mechanical + one architectural rule → both tier buttons appear (a button is
    // shown only when its tier has at least one rule). Asserting both guards the
    // "a tier's create-story button silently vanished" regression.
    assert!(
        html.contains("Create mechanical-rules CI story"),
        "mechanical tier button present"
    );
    assert!(
        html.contains("Create architectural-rules CI story"),
        "architectural tier button present"
    );
    // No VCS-metadata rule supplied → that button must NOT render.
    assert!(
        !html.contains("Create VCS-metadata CI story"),
        "absent tier must not render its button"
    );
}

#[test]
fn ci_rules_panel_hides_buttons_when_no_rules() {
    // With zero rules, every tier is empty: the panel shell + repo row still render,
    // but no create-story button does.
    fn harness() -> Element {
        rsx! {
            CiRulesPanel { repos: vec!["o/r".to_string()], rules: Vec::new() }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("fix-panel"));
    assert!(!html.contains("Create mechanical-rules CI story"));
    assert!(!html.contains("Create architectural-rules CI story"));
    assert!(!html.contains("Create VCS-metadata CI story"));
}

// CreateOrOpenUow + NewAuthoredUowButton read the toast signal off context (use_context)
// and take Signal props, so they must be mounted inside a root that PROVIDES the toast
// context and creates the signals via use_signal — render_element() alone would panic.
fn provide_toasts() {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
}

#[test]
fn create_or_open_uow_full_variant_shows_create_label_and_run_class() {
    // No existing UoW + compact=false → the "Create …" label on the .btn-run variant.
    fn harness() -> Element {
        provide_toasts();
        let uows_refresh = use_signal(|| 0u32);
        let sel = use_signal(|| GovDevSel::IssueManagement);
        rsx! {
            CreateOrOpenUow {
                item: WorkItem { id: "github:o/r#1".into(), ..Default::default() },
                existing: None,
                uows_refresh,
                sel,
                compact: false,
            }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // Full (non-compact) variant uses the btn-run class, never the compact btn-edit-sm.
    assert!(html.contains("btn-run"), "full variant uses btn-run");
    assert!(
        !html.contains("btn-edit-sm"),
        "full variant must not use the compact class"
    );
    // No existing UoW → the create-from-issue label (asserts on the unescaped leading
    // words to dodge any future special chars; the apostrophe-free label is stable).
    assert!(
        html.contains("Create Unit of Work from this issue"),
        "create label renders when no UoW exists"
    );
    assert!(
        !html.contains("Open Unit of Work"),
        "open label must not render when no UoW exists"
    );
}

#[test]
fn create_or_open_uow_compact_existing_shows_open_label_and_edit_class() {
    // An existing UoW + compact=true → the "Open …" label on the .btn-edit-sm variant.
    fn harness() -> Element {
        provide_toasts();
        let uows_refresh = use_signal(|| 0u32);
        let sel = use_signal(|| GovDevSel::IssueManagement);
        rsx! {
            CreateOrOpenUow {
                item: WorkItem { id: "github:o/r#2".into(), ..Default::default() },
                existing: Some(UowListEntry {
                    id: "uow-9".into(),
                    work_item: None,
                    stage: UowStage::default(),
                    authoring: false,
                    source_kind: None,
                }),
                uows_refresh,
                sel,
                compact: true,
            }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // Compact variant swaps to the small edit-button class.
    assert!(
        html.contains("btn-edit-sm"),
        "compact variant uses btn-edit-sm"
    );
    assert!(
        !html.contains("btn-run"),
        "compact variant must not use the full btn-run class"
    );
    // Existing UoW → the open label, not the create label.
    assert!(
        html.contains("Open Unit of Work"),
        "open label renders when a UoW already exists"
    );
    assert!(
        !html.contains("Create Unit of Work from this issue"),
        "create label must not render when a UoW exists"
    );
}

#[test]
fn new_authored_uow_button_renders_nav_structure_and_labels() {
    fn harness() -> Element {
        provide_toasts();
        let uows_refresh = use_signal(|| 0u32);
        let sel = use_signal(|| GovDevSel::IssueManagement);
        rsx! {
            NewAuthoredUowButton { uows_refresh, sel }
        }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    // Stable structural classes for the nav card + its button + the two text spans.
    assert!(
        html.contains("govdev-new-uow-area"),
        "nav card shell present"
    );
    assert!(
        html.contains("govdev-nav-top"),
        "top-level nav button present"
    );
    assert!(html.contains("govdev-nav-top-title"), "title span present");
    assert!(html.contains("govdev-nav-top-sub"), "subtitle span present");
    // The idle title + subtitle copy (unescaped words only — the title has an em-space
    // and a sparkle glyph, the subtitle a middot, all of which we sidestep by matching
    // stable plain words).
    assert!(html.contains("New Unit of Work"), "idle title copy renders");
    assert!(
        html.contains("Draft a story with AI"),
        "subtitle copy renders"
    );
    // The button is enabled on first render (working=false), so no disabled attr.
    assert!(
        !html.contains("disabled"),
        "button is not disabled in the idle state"
    );
}

// DecisionsReviewPanel consumes the toasts context and a `use_resource` fetch
// (`fetch_investigation_review`). On first SSR render the resource is pending, so the
// panel falls back to `InvestigationReviewView::default()` (no decisions, unreviewed,
// no note) — matching the credentials.rs / design.rs convention of asserting on the
// pending-resource default state rather than driving the future to completion.
fn decisions_review_investigating_harness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let uows_refresh = use_signal(|| 0u32);
    let active_run = use_signal(|| Option::<RunView>::None);
    let invest_model = use_signal(String::new);
    rsx! {
        DecisionsReviewPanel {
            story_id: "CAM-1".to_string(),
            stage: Some(UowStage::Investigating),
            uow_refresh,
            uows_refresh,
            active_run,
            models: None,
            invest_model,
        }
    }
}

fn decisions_review_decisions_approved_harness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let uows_refresh = use_signal(|| 0u32);
    let active_run = use_signal(|| Option::<RunView>::None);
    let invest_model = use_signal(String::new);
    rsx! {
        DecisionsReviewPanel {
            story_id: "CAM-1".to_string(),
            stage: Some(UowStage::DecisionsApproved),
            uow_refresh,
            uows_refresh,
            active_run,
            models: None,
            invest_model,
        }
    }
}

#[test]
fn decisions_review_panel_shows_disabled_approve_button_while_investigating() {
    // Fix for the "Approve decisions has no UI call site" bug: while stage is
    // Investigating, the panel must render the button (disabled, since the default
    // pre-load state has zero decisions so the gate isn't satisfied) plus the
    // not-ready hint — never the stale "Ready" copy against unloaded data.
    let mut vdom = VirtualDom::new(decisions_review_investigating_harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Approve decisions"),
        "the Approve decisions button renders while Investigating; html=\n{html}"
    );
    assert!(
        html.contains("uow-approve-decisions"),
        "the approve-decisions control wrapper renders; html=\n{html}"
    );
    assert!(
        html.contains("disabled"),
        "the button starts disabled (no decisions loaded yet); html=\n{html}"
    );
    assert!(
        !html.contains("uow-decisions-ready"),
        "the stale-data 'Ready' hint must not render before the gate is satisfied; html=\n{html}"
    );
}

#[test]
fn decisions_review_panel_hides_approve_button_once_decisions_approved() {
    // Once the server has already advanced the stage past Investigating, the
    // transition is done — re-showing "Approve decisions" would just invite a stale
    // click that 409s, so the button must not render.
    let mut vdom = VirtualDom::new(decisions_review_decisions_approved_harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        !html.contains("Approve decisions"),
        "the Approve decisions button must not render once past Investigating; html=\n{html}"
    );
}

// ── the phase chats name the open project (the client lock follows it) ────────────

async fn stub_for_phase_chat(active: serde_json::Value) -> wiremock::MockServer {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(active))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "text": "ok", "backend": "cli" })),
        )
        .mount(&server)
        .await;
    server
}

async fn chat_bodies(server: &wiremock::MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/api/chat")
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect()
}

// Both phase chats go through `phase_chat_turn`: it must name the project open on screen.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn phase_chat_turn_names_the_open_project() {
    let server =
        stub_for_phase_chat(serde_json::json!({ "id": "proj-16", "name": "Faktura" })).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::phase_chat_turn(
        &AppFolder::default(),
        "hi",
        "",
        "=== STORY ===\nS-1\n",
        vec![],
    )
    .await;
    assert_eq!(out.as_deref(), Ok("ok"));
    let bodies = chat_bodies(&server).await;
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["project_id"], "proj-16");
}

// With no project the request names none (the server then refuses story data).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn phase_chat_turn_with_no_open_project_names_none() {
    let server = stub_for_phase_chat(serde_json::Value::Null).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let _ = super::phase_chat_turn(
        &AppFolder::default(),
        "hi",
        "",
        "=== STORY ===\nS-1\n",
        vec![],
    )
    .await;
    let bodies = chat_bodies(&server).await;
    assert!(bodies[0]["project_id"].is_null(), "{}", bodies[0]);
}

// The REAL investigation panel: type a message, click Send, and the chat request names the
// project open on screen.
#[component]
fn InvestigationHarness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let uows_refresh = use_signal(|| 0u32);
    let active_run = use_signal(|| Option::<RunView>::None);
    let invest_model = use_signal(String::new);
    let finished = use_signal(|| false);
    rsx! {
        InvestigationPhaseView {
            story_id: "S-1".to_string(),
            story_work_item_id: "github:me/api#1".to_string(),
            uow_refresh,
            uows_refresh,
            active_run,
            models: None,
            invest_model,
            investigation_finished: finished,
            stage: None,
        }
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_investigation_chat_send_names_the_open_project() {
    use dioxus::dioxus_core::Mutation;
    use dioxus::html::{SerializedFormData, SerializedMouseData};
    let server =
        stub_for_phase_chat(serde_json::json!({ "id": "proj-16", "name": "Faktura" })).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(InvestigationHarness);
    let mut listeners: Vec<(String, dioxus::dioxus_core::ElementId)> = Vec::new();
    let take = |m: &dioxus::dioxus_core::Mutations, l: &mut Vec<_>| {
        for e in &m.edits {
            if let Mutation::NewEventListener { name, id } = e {
                l.push((name.clone(), *id));
            }
        }
    };
    take(&vdom.rebuild_to_vec(), &mut listeners);
    for _ in 0..20 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(20), vdom.wait_for_work()).await;
        take(&vdom.render_immediate_to_vec(), &mut listeners);
    }
    // The chat textarea is the first input listener; its Send button is the click listener
    // registered right after it in the same render (document order).
    let input_pos = listeners
        .iter()
        .position(|(n, _)| n == "input")
        .expect("chat input");
    let input_id = listeners[input_pos].1;
    let send_id = listeners[input_pos + 1..]
        .iter()
        .find(|(n, _)| n == "click")
        .expect("send button")
        .1;
    let runtime = vdom.runtime();
    let fire = |name: &str, id, data: Box<dyn std::any::Any>| {
        let platform: std::rc::Rc<dyn std::any::Any> =
            std::rc::Rc::new(dioxus::html::PlatformEventData::new(data));
        runtime.handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
    };
    fire(
        "input",
        input_id,
        Box::new(SerializedFormData::new(
            "What did the note say?".to_string(),
            Vec::new(),
        )),
    );
    for _ in 0..10 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(20), vdom.wait_for_work()).await;
        take(&vdom.render_immediate_to_vec(), &mut listeners);
    }
    let click: Box<dyn std::any::Any> = Box::new(SerializedMouseData::default());
    fire("click", send_id, click);
    for _ in 0..60 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(30), vdom.wait_for_work()).await;
        take(&vdom.render_immediate_to_vec(), &mut listeners);
    }
    let bodies = chat_bodies(&server).await;
    assert_eq!(bodies.len(), 1, "one chat request: {bodies:?}");
    assert_eq!(bodies[0]["project_id"], "proj-16", "{}", bodies[0]);
    assert!(bodies[0]["system"]
        .as_str()
        .unwrap()
        .contains("=== STORY ==="));
}

// The REAL development panel (its chat-back box, shown while a run waits for a clarification):
// type a message, click Send, and the chat request names the project open on screen.
#[component]
fn DevelopmentHarness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let uows_refresh = use_signal(|| 0u32);
    let active_run = use_signal(|| Option::<RunView>::None);
    let strongest = use_signal(String::new);
    let balanced = use_signal(String::new);
    let fast = use_signal(String::new);
    let finished = use_signal(|| false);
    let uow = use_resource(|| async { Option::<super::UowView>::None });
    rsx! {
        DevelopmentPhaseView {
            story_id: "S-1".to_string(),
            uow_refresh,
            uows_refresh,
            active_run,
            models: None,
            dev_strongest: strongest,
            dev_balanced: balanced,
            dev_fast: fast,
            development_finished: finished,
            uow_for_stage: uow,
        }
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_development_chat_send_names_the_open_project() {
    use dioxus::dioxus_core::Mutation;
    use dioxus::html::{SerializedFormData, SerializedMouseData};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let server =
        stub_for_phase_chat(serde_json::json!({ "id": "proj-16", "name": "Faktura" })).await;
    Mock::given(method("GET"))
        .and(path("/api/stories/S-1/clarifications"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "id": "c-1", "story_id": "S-1", "question": "Which way?", "addressee": "architect" }
        ])))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(DevelopmentHarness);
    let mut listeners: Vec<(String, dioxus::dioxus_core::ElementId)> = Vec::new();
    let take = |m: &dioxus::dioxus_core::Mutations, l: &mut Vec<_>| {
        for e in &m.edits {
            if let Mutation::NewEventListener { name, id } = e {
                l.push((name.clone(), *id));
            }
        }
    };
    take(&vdom.rebuild_to_vec(), &mut listeners);
    for _ in 0..30 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(30), vdom.wait_for_work()).await;
        take(&vdom.render_immediate_to_vec(), &mut listeners);
    }
    assert!(
        dioxus_ssr::render(&vdom).contains("Chat back (development scope)"),
        "the chat-back box is shown while a clarification is open"
    );
    // The chat textarea is the LAST input listener (it follows the clarification question);
    // its Send button is the first click listener registered after it.
    let input_pos = listeners
        .iter()
        .rposition(|(n, _)| n == "input")
        .expect("chat input");
    let input_id = listeners[input_pos].1;
    let send_id = listeners[input_pos + 1..]
        .iter()
        .find(|(n, _)| n == "click")
        .expect("send button")
        .1;
    let runtime = vdom.runtime();
    let fire = |name: &str, id, data: Box<dyn std::any::Any>| {
        let platform: std::rc::Rc<dyn std::any::Any> =
            std::rc::Rc::new(dioxus::html::PlatformEventData::new(data));
        runtime.handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
    };
    fire(
        "input",
        input_id,
        Box::new(SerializedFormData::new(
            "Which way?".to_string(),
            Vec::new(),
        )),
    );
    for _ in 0..10 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(20), vdom.wait_for_work()).await;
        take(&vdom.render_immediate_to_vec(), &mut listeners);
    }
    let click: Box<dyn std::any::Any> = Box::new(SerializedMouseData::default());
    fire("click", send_id, click);
    for _ in 0..60 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(30), vdom.wait_for_work()).await;
        take(&vdom.render_immediate_to_vec(), &mut listeners);
    }
    let bodies = chat_bodies(&server).await;
    assert_eq!(bodies.len(), 1, "one chat request: {bodies:?}");
    assert_eq!(bodies[0]["project_id"], "proj-16", "{}", bodies[0]);
    assert!(bodies[0]["system"]
        .as_str()
        .unwrap()
        .contains("=== STORY ==="));
}
