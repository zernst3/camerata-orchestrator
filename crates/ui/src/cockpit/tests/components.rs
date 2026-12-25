use super::*;
use camerata_ui::app_folder::AppFolder;

// ══════════════════════════════════════════════════════════════════════════
// Tier 1 — render tests (dioxus-ssr). Render a component headlessly and assert
// its static STRUCTURE via stable class names / labels. No interaction, no
// async-loaded data (use_resource is pending on first render → fallback branch).
// SSR HTML-escapes special chars, so we assert on class names / leading words.
// ══════════════════════════════════════════════════════════════════════════

/// `CockpitNotice` is props-only (no context, no hooks beyond the match). Each
/// `kind` renders its distinct title + body.
#[test]
fn cockpit_notice_renders_error_kind() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        rsx! { super::super::CockpitNotice { kind: "error".to_string() } }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("cockpit-notice-title"),
        "the title class renders; html=\n{html}"
    );
    // SSR escapes the apostrophe in "Can't" to &#39;, so assert on the apostrophe-free portion.
    assert!(
        html.contains("reach the engine"),
        "the error title; html=\n{html}"
    );
}

/// `CockpitNotice` "loading" kind renders the distinct "connecting" copy (a different
/// title + body from the error/empty variants), so the operator sees a transient
/// "reaching the engine" state rather than the alarming "can't reach" error.
#[test]
fn cockpit_notice_renders_loading_kind() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        rsx! { super::super::CockpitNotice { kind: "loading".to_string() } }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("cockpit-notice-title"),
        "the title class renders; html=\n{html}"
    );
    // The loading title is "Connecting to the engine…" — distinct from the error copy.
    assert!(
        html.contains("Connecting to the engine"),
        "the loading title; html=\n{html}"
    );
    assert!(
        html.contains("Reaching the local Camerata server"),
        "the loading body; html=\n{html}"
    );
    // It must NOT show the error-kind copy (proves the match picked the loading arm).
    assert!(
        !html.contains("isn&#39;t responding"),
        "loading is not the error variant; html=\n{html}"
    );
}

/// `CockpitNotice` with an unknown kind falls back to the empty-state copy.
#[test]
fn cockpit_notice_unknown_kind_is_empty_state() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        rsx! { super::super::CockpitNotice { kind: "anything-else".to_string() } }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("No stories yet"),
        "the empty-state title; html=\n{html}"
    );
}

/// `GateSelfCheck` renders its title + the run button before any result is fetched
/// (no context needed; the result use_signal starts None).
#[test]
fn gate_self_check_renders_title_and_button() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        rsx! { super::super::GateSelfCheck {} }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("gate-selfcheck"),
        "the wrapper class; html=\n{html}"
    );
    assert!(html.contains("Gate self-check"), "the title; html=\n{html}");
    assert!(
        html.contains("Run gate self-check"),
        "the run button label; html=\n{html}"
    );
}

/// `HomeNav` renders the three project-independent tabs (a bound signal prop; no
/// context). The active tab carries the `on` modifier class.
#[test]
fn home_nav_renders_three_tabs_with_active_modifier() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        let hv = use_signal(|| super::super::HomeView::Projects);
        rsx! { super::super::HomeNav { home_view: hv } }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("cockpit-nav"),
        "the nav wrapper; html=\n{html}"
    );
    assert!(html.contains("Projects"), "the Projects tab; html=\n{html}");
    assert!(html.contains("Docs"), "the Docs tab; html=\n{html}");
    assert!(html.contains("Settings"), "the Settings tab; html=\n{html}");
    // Projects is the active view → its button carries the `on` modifier.
    assert!(
        html.contains("cockpit-nav-tab on"),
        "the active tab modifier; html=\n{html}"
    );
}

/// `DocsView` renders its two doc tabs + the markdown body wrapper. The body uses
/// `dangerous_inner_html` (does NOT render under SSR), so we assert the surrounding
/// structure only, not the rendered markdown.
#[test]
fn docs_view_renders_tabs_and_body_wrapper() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        rsx! { super::super::DocsView {} }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("docs-view"),
        "the docs wrapper; html=\n{html}"
    );
    assert!(
        html.contains("User Guide"),
        "the user-guide tab; html=\n{html}"
    );
    assert!(
        html.contains("Technical"),
        "the technical tab; html=\n{html}"
    );
    assert!(
        html.contains("docs-body"),
        "the body wrapper (dangerous_inner_html); html=\n{html}"
    );
}

/// `UsageMeter` renders its neutral placeholder before the first poll lands (the
/// usage use_signal starts None, and the use_future fetch is pending under SSR).
#[test]
fn usage_meter_renders_loading_placeholder() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        rsx! { super::super::UsageMeter {} }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("usage-meter-loading"),
        "the loading placeholder class; html=\n{html}"
    );
}

// Build a minimal ProjectView fixture from JSON (it has many serde-default
// fields; a bare {id, name} fills the rest with defaults).
fn project_fixture() -> super::super::ProjectView {
    serde_json::from_value(serde_json::json!({ "id": "p-1", "name": "Acme" }))
        .expect("valid ProjectView fixture")
}

/// `ProjectView.backend` (`docs/design/2026-09-22_per-project-backend.md`) round-trips
/// both wire values, and a project with no `backend` field at all (either a bare fixture
/// or one still carrying the dead `cli_active` key from before the migration) deserializes
/// to `Cli`, the same zero-setup default a freshly-created project gets.
#[test]
fn project_view_deserializes_backend_with_legacy_absent_default() {
    assert_eq!(
        project_fixture().backend,
        ProjectBackend::Cli,
        "bare fixture defaults to Cli"
    );

    let cli: super::super::ProjectView = serde_json::from_value(
        serde_json::json!({ "id": "p-1", "name": "Acme", "backend": "cli" }),
    )
    .expect("valid ProjectView fixture");
    assert_eq!(cli.backend, ProjectBackend::Cli);

    let api: super::super::ProjectView = serde_json::from_value(
        serde_json::json!({ "id": "p-1", "name": "Acme", "backend": "api" }),
    )
    .expect("valid ProjectView fixture");
    assert_eq!(api.backend, ProjectBackend::Api);

    // A project persisted before the migration carries the old `cli_active` key and no
    // `backend` key at all; it's an unknown field now, ignored, and `backend` still
    // lands on the Cli default.
    let legacy: super::super::ProjectView = serde_json::from_value(serde_json::json!({
        "id": "p-1", "name": "Acme", "cli_active": true,
    }))
    .expect("valid ProjectView fixture despite the dead cli_active field");
    assert_eq!(
        legacy.backend,
        ProjectBackend::Cli,
        "legacy cli_active project migrates to Cli"
    );
}

/// `ProductBriefEditor` needs the toast context (use_context::<Signal<Vec<Toast>>>),
/// so the harness provides it. Asserts the card structure + the brief textarea.
#[test]
fn product_brief_editor_renders_card_and_textarea() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        let refresh = use_signal(|| 0u32);
        rsx! { super::super::ProductBriefEditor { project: project_fixture(), refresh } }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("soft-ctx-card"),
        "the card wrapper; html=\n{html}"
    );
    assert!(html.contains("Product brief"), "the title; html=\n{html}");
    assert!(
        html.contains("soft-ctx-brief"),
        "the brief textarea; html=\n{html}"
    );
    assert!(
        html.contains("Save brief"),
        "the save button label; html=\n{html}"
    );
}

/// `OperatingPrinciplesEditor` (toast context provided) renders the card + add control.
#[test]
fn operating_principles_editor_renders_card_and_add() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        let refresh = use_signal(|| 0u32);
        rsx! { super::super::OperatingPrinciplesEditor { project: project_fixture(), refresh } }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("soft-ctx-card"),
        "the card wrapper; html=\n{html}"
    );
    assert!(
        html.contains("Operating principles"),
        "the title; html=\n{html}"
    );
    assert!(
        html.contains("op-add"),
        "the add-principle row; html=\n{html}"
    );
    assert!(
        html.contains("Save principles"),
        "the save button; html=\n{html}"
    );
}

/// `MemoryEditor` (toast context provided) renders the card, the empty-state line
/// (the fixture has no memory), and the add-learning controls.
#[test]
fn memory_editor_renders_card_empty_state_and_add() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        let refresh = use_signal(|| 0u32);
        rsx! { super::super::MemoryEditor { project: project_fixture(), refresh } }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("soft-ctx-card"),
        "the card wrapper; html=\n{html}"
    );
    assert!(html.contains("Project memory"), "the title; html=\n{html}");
    assert!(
        html.contains("mem-empty"),
        "the empty-state line (no memory in the fixture); html=\n{html}"
    );
    assert!(
        html.contains("mem-kind-select"),
        "the kind selector; html=\n{html}"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// Work hierarchy schema builder (design page §3)
// ══════════════════════════════════════════════════════════════════════════

fn project_with_schema() -> super::super::ProjectView {
    serde_json::from_value(serde_json::json!({
        "id": "p-1",
        "name": "Acme",
        "hierarchy_schema": {
            "types": [
                { "name": "Epic", "builtin": true, "is_design_root": true },
                { "name": "Feature", "builtin": true, "is_design_root": false },
                { "name": "Story", "builtin": true, "is_design_root": false }
            ],
            "relations": [
                { "parent": "Epic", "child": "Feature" },
                { "parent": "Feature", "child": "Story" }
            ]
        }
    }))
    .expect("valid ProjectView fixture")
}

/// Tier-1 render: `HierarchySchemaEditor` (toast context provided) renders the palette, a card
/// per schema type, the children drop zone, and the save button. Guards the "the builder lost a
/// section" class of regression.
#[test]
fn hierarchy_editor_renders_palette_types_and_children_zone() {
    use dioxus::prelude::*;

    fn harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        let refresh = use_signal(|| 0u32);
        rsx! { super::super::HierarchySchemaEditor { project: project_with_schema(), refresh } }
    }
    let mut vdom = VirtualDom::new(harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("Work hierarchy"), "the title; html=\n{html}");
    assert!(
        html.contains("hier-palette"),
        "the type palette; html=\n{html}"
    );
    assert!(
        html.contains("hier-type-card"),
        "a card per type; html=\n{html}"
    );
    assert!(
        html.contains("Epic"),
        "a schema type renders; html=\n{html}"
    );
    assert!(
        html.contains("hier-children"),
        "the children drop zone; html=\n{html}"
    );
    assert!(
        html.contains("hier-child-chip"),
        "an allowed-child chip renders; html=\n{html}"
    );
    assert!(
        html.contains("Save hierarchy"),
        "the save button; html=\n{html}"
    );
}

// ── Pure schema-mutation logic (the highest-ROI layer) ──────────────────────

#[test]
fn schema_add_type_dedups_and_ignores_blank() {
    let mut s = super::super::HierarchySchemaView::default();
    assert!(super::super::schema_add_type(&mut s, "Epic", true));
    assert!(
        !super::super::schema_add_type(&mut s, "Epic", true),
        "no duplicate"
    );
    assert!(
        !super::super::schema_add_type(&mut s, "   ", false),
        "blank ignored"
    );
    assert_eq!(s.types.len(), 1);
}

#[test]
fn schema_remove_type_drops_its_relations() {
    let mut s = super::super::HierarchySchemaView::default();
    super::super::schema_add_type(&mut s, "Epic", true);
    super::super::schema_add_type(&mut s, "Feature", true);
    super::super::schema_add_relation(&mut s, "Epic", "Feature").unwrap();
    super::super::schema_remove_type(&mut s, "Feature");
    assert!(s.types.iter().all(|t| t.name != "Feature"));
    assert!(
        s.relations.is_empty(),
        "the relation referencing Feature is removed too"
    );
}

#[test]
fn schema_toggle_root_flips() {
    let mut s = super::super::HierarchySchemaView::default();
    super::super::schema_add_type(&mut s, "Epic", true);
    super::super::schema_toggle_root(&mut s, "Epic");
    assert!(s.types[0].is_design_root);
    super::super::schema_toggle_root(&mut s, "Epic");
    assert!(!s.types[0].is_design_root);
}

#[test]
fn schema_add_relation_rejects_self_dup_and_cycle() {
    let mut s = super::super::HierarchySchemaView::default();
    for t in ["A", "B", "C"] {
        super::super::schema_add_type(&mut s, t, false);
    }
    assert!(
        super::super::schema_add_relation(&mut s, "A", "A").is_err(),
        "self-loop rejected"
    );
    super::super::schema_add_relation(&mut s, "A", "B").unwrap();
    super::super::schema_add_relation(&mut s, "B", "C").unwrap();
    assert!(
        super::super::schema_add_relation(&mut s, "A", "B").is_err(),
        "duplicate rejected"
    );
    // C→A would close the cycle A→B→C→A.
    assert!(
        super::super::schema_add_relation(&mut s, "C", "A").is_err(),
        "cycle rejected"
    );
    // A→C is fine: C may sit under BOTH A and B (a DAG with multiple parents, not a cycle).
    assert!(
        super::super::schema_add_relation(&mut s, "A", "C").is_ok(),
        "multi-parent DAG edge allowed"
    );
}

#[test]
fn schema_remove_relation_removes_only_that_edge() {
    let mut s = super::super::HierarchySchemaView::default();
    for t in ["A", "B", "C"] {
        super::super::schema_add_type(&mut s, t, false);
    }
    super::super::schema_add_relation(&mut s, "A", "B").unwrap();
    super::super::schema_add_relation(&mut s, "A", "C").unwrap();
    super::super::schema_remove_relation(&mut s, "A", "B");
    assert_eq!(s.relations.len(), 1);
    assert_eq!(s.relations[0].child, "C");
}

/// Tier-2 network: the save helper POSTs the WHOLE schema graph to the hierarchy endpoint with
/// the exact body the server expects.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_hierarchy_schema_posts_the_whole_graph() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-9/hierarchy"))
        .and(body_json(serde_json::json!({
            "types": [{ "name": "Epic", "builtin": true, "is_design_root": true }],
            "relations": [{ "parent": "Epic", "child": "Feature" }]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;

    let schema = super::super::HierarchySchemaView {
        types: vec![super::super::WorkTypeView {
            name: "Epic".into(),
            builtin: true,
            is_design_root: true,
        }],
        relations: vec![super::super::TypeRelationView {
            parent: "Epic".into(),
            child: "Feature".into(),
        }],
    };
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::set_hierarchy_schema(&AppFolder::default(), "p-9", &schema).await;
    assert!(ok, "the helper POSTs the schema graph and reports success");
}

// ── Settings > Chat assistant tells the truth about what is set ──────────────────
#[component]
fn ChatModelSettingHarness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    rsx! { super::super::ChatModelSetting {} }
}

async fn render_chat_model_setting(saved: serde_json::Value, ready: &str) -> String {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/models/registry"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "models": [
                { "id": "claude-haiku-4-5", "display": "Haiku", "provider": "claude" },
                { "id": "claude-opus-5", "display": "Opus", "provider": "claude" }
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(saved))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut vdom = VirtualDom::new(ChatModelSettingHarness);
    vdom.rebuild_in_place();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(200), vdom.wait_for_work()).await;
        vdom.render_immediate(&mut dioxus::core::NoOpMutations);
        let html = dioxus_ssr::render(&vdom);
        if html.contains(ready) || tokio::time::Instant::now() >= deadline {
            return html;
        }
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn chat_assistant_setting_shows_not_set_when_saved_value_is_not_a_registry_model() {
    for saved in [
        serde_json::json!({ "chat_model": "default" }),
        serde_json::json!({ "chat_model": null }),
        serde_json::json!({}),
    ] {
        let html = render_chat_model_setting(saved.clone(), "(not set)").await;
        assert!(html.contains("(not set)"), "saved {saved}; html=\n{html}");
        assert!(
            html.contains("value=\"\" selected=true"),
            "(not set) must be the selected option; saved {saved}; html=\n{html}"
        );
        assert!(
            !html.contains("value=\"claude-haiku-4-5\" selected=true"),
            "no model may look ticked; saved {saved}; html=\n{html}"
        );
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn chat_assistant_setting_ticks_a_saved_registry_model() {
    let html = render_chat_model_setting(
        serde_json::json!({ "chat_model": "claude-opus-5" }),
        "value=\"claude-opus-5\" selected=true",
    )
    .await;
    assert!(
        html.contains("value=\"claude-opus-5\" selected=true"),
        "html=\n{html}"
    );
    assert!(!html.contains("value=\"\" selected=true"), "html=\n{html}");
}

/// The operator's real action on the real Settings control: pick in the select. The stub
/// server records what is saved; the screen must keep telling the truth afterwards.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn picking_in_the_chat_assistant_select_saves_a_real_model_and_not_the_not_set_option() {
    use dioxus::dioxus_core::Mutation;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/models/registry"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "models": [
                { "id": "claude-haiku-4-5", "display": "Haiku", "provider": "claude" },
                { "id": "claude-opus-5", "display": "Opus", "provider": "claude" }
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/settings"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "chat_model": "default" })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/settings/chat-model"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(ChatModelSettingHarness);
    let mut change = None;
    let mut take = |m: &dioxus::dioxus_core::Mutations| {
        for e in &m.edits {
            if let Mutation::NewEventListener { name, id } = e {
                if name == "change" {
                    change = Some(*id);
                }
            }
        }
    };
    take(&vdom.rebuild_to_vec());
    for _ in 0..30 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(20), vdom.wait_for_work()).await;
        take(&vdom.render_immediate_to_vec());
    }
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("(not set)"), "{html}");
    assert!(html.contains("value=\"\" selected=true"), "{html}");
    let select = change.expect("the select registered a change listener");
    let runtime = vdom.runtime();
    let pick = |value: &str| {
        let data: std::rc::Rc<dyn std::any::Any> =
            std::rc::Rc::new(dioxus::html::PlatformEventData::new(Box::new(
                dioxus::html::SerializedFormData::new(value.to_string(), Vec::new()),
            )));
        runtime.handle_event(
            "change",
            dioxus::dioxus_core::Event::new(data, true),
            select,
        );
    };
    // Picking "(not set)" saves nothing.
    pick("");
    for _ in 0..10 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(20), vdom.wait_for_work()).await;
        vdom.render_immediate_to_vec();
    }
    let posts = || async {
        server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/api/settings/chat-model")
            .map(|r| serde_json::from_slice::<serde_json::Value>(&r.body).unwrap())
            .collect::<Vec<_>>()
    };
    assert!(
        posts().await.is_empty(),
        "(not set) is not a model and is not saved"
    );
    // Picking a real model saves it.
    pick("claude-opus-5");
    for _ in 0..20 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(20), vdom.wait_for_work()).await;
        vdom.render_immediate_to_vec();
    }
    assert_eq!(
        posts().await,
        vec![serde_json::json!({ "model": "claude-opus-5" })]
    );
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("value=\"claude-opus-5\" selected=true"),
        "{html}"
    );
    assert!(!html.contains("value=\"\" selected=true"), "{html}");
}

#[test]
fn chat_model_setting_value_only_returns_registry_ids() {
    use super::super::chat_model_setting_value as v;
    let ids = ["a", "b"];
    assert_eq!(v(Some(&ids), Some("a")), "a");
    assert_eq!(v(Some(&ids), Some("default")), "");
    assert_eq!(v(Some(&ids), None), "");
    assert_eq!(v(None, Some("a")), "");
}
