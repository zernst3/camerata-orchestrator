//! #1007: the Queue table's bulk decisions say how many of their rows replaced an earlier
//! decision, in the group decision bar's words.
//!
//! The real results screen (`ScanResults`) is mounted over a stub server. The Queue table writes
//! a decision through the write-through bridge one site at a time (`DecisionTransport::post`), not
//! through `ReviewWrites`, so the stub store is what answers `DecisionRecorded.replaced` here: the
//! field `RecordingWrites.replaced` stands for in the Tree's tests. Two of the rule's three rows
//! have a stale decision waiting. **Confirm all 3** on the rule's group header is pressed, and the
//! undo bar must say "Confirmed 3 findings. 2 of them replace an earlier decision."

use super::*;
use camerata_api_types::decisions::{Decision, DecisionRecorded, DecisionState, Scope};
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

thread_local! {
    /// The element each dynamic `id` attribute landed on, newest last.
    static IDS: RefCell<Vec<(String, ElementId)>> = const { RefCell::new(Vec::new()) };
}

fn key_of(line: usize) -> String {
    format!(
        "acme/api\0src/a.rs\0{:016x}\0{line}",
        0xD0C5_0000_u64 + line as u64
    )
}

/// Three rows of one deviation rule, so the rule's group header offers **Confirm all 3**. They are
/// medium: a group action leaves a major row (critical or high) for a decision of its own (#1133).
fn deviation_json(line: usize) -> serde_json::Value {
    serde_json::json!({
        "repo": "acme/api", "path": "src/a.rs", "line": line, "rule_id": "API-1",
        "severity": "medium", "snippet": format!("code at {line}"), "detail": "d",
        "status": "active", "kind": "deviation", "deviating_sites": 3,
        "assessed_sites": 40, "convention_label": "URI versioning",
        "site_key": key_of(line),
    })
}

/// The stub store's decision route: it records every post and answers, as the server does, that
/// the record replaced a stale decision when one was waiting on the row.
struct DecisionPost {
    stale: Vec<String>,
    posted: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl wiremock::Respond for DecisionPost {
    fn respond(&self, request: &wiremock::Request) -> wiremock::ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let key = body["key"].as_str().unwrap_or_default().to_string();
        let replaces = self.stale.contains(&key).then(|| format!("stale-{key}"));
        let n = {
            let mut posted = self.posted.lock().expect("the post log");
            posted.push(key.clone());
            posted.len()
        };
        wiremock::ResponseTemplate::new(200).set_body_json(DecisionRecorded {
            kept: Vec::new(),
            replaced: usize::from(replaces.is_some()),
            decision: Decision {
                ruling_scope: None,
                id: format!("d{n}"),
                key,
                state: DecisionState::Confirmed,
                reason: String::new(),
                scope: Scope::Site,
                applies_to: Vec::new(),
                except: Vec::new(),
                inherited_from: None,
                decided_by: "reviewer".to_string(),
                decided_at: "2026-12-11T00:00:00Z".to_string(),
                run_id: "insp-2".to_string(),
                engine_version: "test".to_string(),
                needed_me: None,
                sample_verdict: None,
                confirmed_by_client: None,
                kept_own: Vec::new(),
                replaces,
                revoked_at: None,
            },
            inherited_count: 0,
        })
    }
}

fn screen() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView = serde_json::from_value(serde_json::json!({
        "repos": ["acme/api"], "files_scanned": 1, "findings": [],
        "proposed_rules": [], "gated": false
    }))
    .expect("the scan the draft belongs to");
    rsx! { ScanResults { report } }
}

fn note_ids(m: &Mutations) {
    IDS.with(|ids| {
        let mut ids = ids.borrow_mut();
        for e in &m.edits {
            if let Mutation::SetAttribute {
                name: "id",
                value: dioxus::dioxus_core::AttributeValue::Text(text),
                id,
                ..
            } = e
            {
                ids.push((text.clone(), *id));
            }
        }
    });
}

fn element(dom_id: &str) -> Option<ElementId> {
    IDS.with(|ids| {
        ids.borrow()
            .iter()
            .rev()
            .find(|(t, _)| t == dom_id)
            .map(|(_, id)| *id)
    })
}

/// Let the screen's tasks and effects run. The time given is a floor four times over.
async fn pump(vdom: &mut VirtualDom, ms: u64) {
    let until = tokio::time::Instant::now() + Duration::from_millis(ms * 4);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        note_ids(&vdom.render_immediate_to_vec());
    }
}

fn click(vdom: &VirtualDom, id: ElementId) {
    let data: Box<dyn std::any::Any> = Box::new(dioxus::html::SerializedMouseData::default());
    let platform: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
}

/// The undo bar's words, as drawn.
fn undo_words(html: &str) -> Option<String> {
    let at = html.find("class=\"pane-undo-msg\">")? + "class=\"pane-undo-msg\">".len();
    let end = html[at..].find("</span>")?;
    Some(html[at..at + end].to_string())
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn confirm_all_on_a_rule_header_says_how_many_rows_replace_an_earlier_decision() {
    let _old = crate::cockpit::old_screens::for_this_test();
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    let lines = [3_usize, 7, 12];
    let scan = serde_json::json!({
        "repos": ["acme/api"], "files_scanned": 1,
        "findings": lines.iter().map(|l| deviation_json(*l)).collect::<Vec<_>>(),
        "proposed_rules": [], "gated": false
    });
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "scan": { "repos": ["acme/api"], "files_scanned": 1, "findings": [],
                      "proposed_rules": [], "gated": false },
            "audit": scan,
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p1", "name": "Acme", "client_name": ""
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "decisions": [], "standings": [], "migrated_from_draft": true,
            "latest_run_id": "insp-2"
        })))
        .mount(&server)
        .await;
    let posted = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/decisions"))
        .respond_with(DecisionPost {
            // Rows 3 and 12 moved since an earlier run, each with its decision waiting as stale.
            stale: vec![key_of(3), key_of(12)],
            posted: posted.clone(),
        })
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/export-gate"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(camerata_api_types::review_view::ExportGateView::default()),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    IDS.with(|ids| ids.borrow_mut().clear());
    let mut vdom = VirtualDom::new(screen);
    note_ids(&vdom.rebuild_to_vec());
    let confirm_id = super::rule_options::header_control_id("confirm", "API-1");
    let mut html = String::new();
    for _ in 0..60 {
        pump(&mut vdom, 50).await;
        html = dioxus_ssr::render(&vdom);
        if html.contains("Confirm all 3") && element(&confirm_id).is_some() {
            break;
        }
    }
    let confirm = element(&confirm_id)
        .unwrap_or_else(|| panic!("the rule header's Confirm all 3 is drawn: {html}"));
    // The group action reads the release gate first; let that read land.
    pump(&mut vdom, 100).await;

    click(&vdom, confirm);
    let mut words = None;
    for _ in 0..60 {
        pump(&mut vdom, 50).await;
        html = dioxus_ssr::render(&vdom);
        // The bar's last words before its five-second window closes.
        if let Some(now) = undo_words(&html) {
            words = Some(now);
        }
        if words
            .as_deref()
            .is_some_and(|w| w.contains("replace an earlier decision"))
        {
            break;
        }
    }
    let mut stored = posted.lock().expect("the post log").clone();
    stored.sort();
    let mut all: Vec<String> = lines.iter().map(|l| key_of(*l)).collect();
    all.sort();
    assert_eq!(
        stored, all,
        "each of the three rows was written to the store"
    );
    assert_eq!(
        words.as_deref(),
        Some("Confirmed 3 findings. 2 of them replace an earlier decision."),
        "the undo bar says how many of the rows replaced an earlier decision: {html}"
    );
}
