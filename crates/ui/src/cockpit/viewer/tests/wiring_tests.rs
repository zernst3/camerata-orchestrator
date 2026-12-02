//! The real `FindingsTable` hands the viewer its link and takes it back. SSR cannot press a
//! key, but `render_immediate` runs the effects and the re-render they cause, and a signal
//! written from the test drives the rest.

use super::super::scan::FindingsTable;
use super::*;
use std::cell::RefCell;
use wiremock::{Mock, MockServer, ResponseTemplate};

type Handles = (Signal<Option<ViewerLink>>, Signal<bool>);

thread_local! {
    static HANDLES: RefCell<Option<Handles>> =
        const { RefCell::new(None) };
}

fn finding(line: usize) -> FindingView {
    serde_json::from_value(serde_json::json!({
        "repo": "me/api", "path": "src/x.rs", "line": line, "rule_id": "SQL-INJECTION-1",
        "severity": "high", "snippet": format!("s{line}"), "detail": "d",
        "status": "active", "kind": "defect"
    }))
    .expect("fixture")
}

/// Let the pending effects run and apply the re-renders they cause.
async fn settle(vdom: &mut VirtualDom) {
    for _ in 0..3 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(100), vdom.wait_for_work()).await;
        vdom.render_immediate(&mut dioxus::dioxus_core::NoOpMutations);
    }
}

fn app() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<FindingView>));
    let slot = use_context_provider(|| ViewerSlot(Signal::new(None)));
    let show = use_signal(|| true);
    HANDLES.with(|h| *h.borrow_mut() = Some((slot.0, show)));
    let dispositions = use_signal(HashMap::<String, Disposition>::new);
    rsx! {
        if show() {
            FindingsTable {
                findings: vec![finding(4), finding(9)],
                repos: vec!["me/api".to_string()],
                descriptions: HashMap::new(),
                dispositions,
            }
        }
        ViewerRoot {}
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_table_registers_its_link_the_viewer_opens_on_it_and_unmounting_clears_it() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    vdom.rebuild_in_place();
    let (slot, show) = HANDLES.with(|h| h.borrow().expect("the harness stored its handles"));
    // Before the effects run the table has registered nothing.
    assert!(slot.peek().is_none());
    // The effects run, and the table's link is in the slot.
    settle(&mut vdom).await;
    let link = slot.peek().clone().expect("the table registered its link");
    let html = dioxus_ssr::render(&vdom);
    assert!(
        !html.contains("cv-panel"),
        "closed: the root renders nothing"
    );

    // Opening it (what `O` and the doors do) mounts the viewer at the root. Every group is
    // collapsed on mount, so the cursor is on no row and the root says so.
    vdom.in_runtime(|| {
        let mut open = link.open;
        open.set(true);
    });
    settle(&mut vdom).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("cv-empty") && html.contains("No finding focused"),
        "{html}"
    );

    // The pane's own `use_callback` handle, reached through the link: nothing is focused,
    // so nothing is written, and the answer is `false`, not an inference from the map.
    let landed = vdom.in_runtime(|| {
        link.apply_disposition
            .call((TriageState::Confirmed, String::new()))
    });
    assert!(!landed);
    assert!(link.dispositions.peek().is_empty());

    // Unmounting the table clears the slot (`use_drop`), so a stale link cannot outlive it.
    vdom.in_runtime(|| {
        let mut show = show;
        show.set(false);
    });
    settle(&mut vdom).await;
    assert!(slot.peek().is_none(), "the link must not outlive its table");
    assert!(!dioxus_ssr::render(&vdom).contains("cv-panel"));
}
