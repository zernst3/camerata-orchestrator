//! The mounted viewer, driven by real key events (no browser): a symbol-reference excursion
//! into another file and back, the Rule Hub round trip, and the search field. SSR cannot
//! press a key; this dispatches `keydown` and `input` to the element ids the VirtualDom
//! reports, then reads what the viewer renders and what the queue's cursor says.

use super::*;
use dioxus::dioxus_core::{Mutation, Mutations};
use dioxus::html::{Code, Key, Location, Modifiers, SerializedFormData, SerializedKeyboardData};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// What the harness lets the test look at.
#[derive(Clone, Copy)]
struct Probe {
    cursor: Signal<RowCursor>,
    hub: Signal<Option<RuleHubRequest>>,
    decisions: Signal<usize>,
}

thread_local! {
    static PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) };
    /// The project id the mounted viewer's link carries (empty by default).
    static PROJECT: RefCell<String> = const { RefCell::new(String::new()) };
    /// The path of the harness's second finding (the first is always `src/x.rs`).
    static SECOND_PATH: RefCell<String> = RefCell::new("src/x.rs".to_string());
    /// The commit the harness records for `me/api` (empty: none, so nothing is prefetched).
    static SHA: RefCell<String> = const { RefCell::new(String::new()) };
}

fn finding(line: usize) -> FindingView {
    finding_in("src/x.rs", line)
}

fn finding_in(file: &str, line: usize) -> FindingView {
    serde_json::from_value(serde_json::json!({
        "repo": "me/api", "path": file, "line": line, "rule_id": "SQL-INJECTION-1",
        "severity": "high", "snippet": format!("s{line}"), "detail": "d",
        "status": "active", "kind": "defect"
    }))
    .expect("fixture")
}

fn app() -> Element {
    let second = SECOND_PATH.with(|p| p.borrow().clone());
    let all = vec![finding(4), finding_in(&second, 9)];
    let table_rows: Vec<_> = all
        .iter()
        .map(|f| (chorale_core::RowId::new(), f.clone()))
        .collect();
    let handle = chorale_dioxus::use_table(move || {
        super::super::scan::finding_table_state(
            table_rows.clone(),
            vec!["me/api".to_string()],
            false,
        )
    });
    let dispositions = use_signal(HashMap::<String, Disposition>::new);
    let cursor = use_signal({
        let first = finding_key(&all[0]);
        move || RowCursor::focused_on(first)
    });
    let table = handle.signal();
    let visible_keys = use_memo(move || {
        chorale_core::visible_grouped_view(&table.read())
            .into_iter()
            .filter_map(|r| match r {
                chorale_core::GroupedRow::Data(_, f) => Some(finding_key(&f)),
                _ => None,
            })
            .collect::<Vec<String>>()
    });
    let open = use_signal(|| true);
    let hub = use_signal(|| Option::<RuleHubRequest>::None);
    let decisions = use_signal(|| 0_usize);
    use_context_provider(|| ViewerHubOpen(hub));
    let link = ViewerLink {
        handle,
        cursor,
        visible_keys,
        dispositions,
        all_findings: Arc::new(all),
        shas: Arc::new({
            let sha = SHA.with(|s| s.borrow().clone());
            if sha.is_empty() {
                HashMap::new()
            } else {
                HashMap::from([("me/api".to_string(), sha)])
            }
        }),
        sha_conflicts: Arc::new(HashSet::new()),
        project_id: PROJECT.with(|p| p.borrow().clone()),
        open,
        undo_entry: use_signal(|| None),
        now_ms: use_signal(|| 0),
        on_undo: Callback::default(),
        apply_disposition: Callback::new({
            let mut decisions = decisions;
            move |_: (TriageState, String)| {
                decisions += 1;
                true
            }
        }),
        on_close: Callback::default(),
        on_open_modal: Callback::default(),
        origins: Arc::new(HashMap::new()),
        descriptions: Arc::new(HashMap::new()),
        on_open_hub: Callback::new({
            let mut hub = hub;
            move |r: RuleHubRequest| hub.set(Some(r))
        }),
    };
    use_context_provider(crate::cockpit::kept_texts::TextSessions::default);
    let slot = use_context_provider(|| ViewerSlot(Signal::new(Some(link))));
    // What the results root does beside the hub.
    use_hub_focus_return(hub, Some(slot));
    PROBE.with(|p| {
        *p.borrow_mut() = Some(Probe {
            cursor,
            hub,
            decisions,
        })
    });
    rsx! { ViewerRoot {} }
}

/// A source-file answer for `lines` lines of `{prefix} N`, with `extra` replacing some.
fn file_body(prefix: &str, lines: usize, extra: &[(usize, &str)]) -> serde_json::Value {
    let body: Vec<serde_json::Value> = (1..=lines)
        .map(|n| {
            let text = extra
                .iter()
                .find(|(l, _)| *l == n)
                .map_or_else(|| format!("{prefix} {n}"), |(_, t)| (*t).to_string());
            serde_json::json!([[null, text]])
        })
        .collect();
    serde_json::json!({
        "status": "ok", "source": "git", "commit": "a".repeat(40), "head_differs": false,
        "language": "rust", "total_lines": lines,
        "window": {"from": 1, "to": lines, "total_lines": lines},
        "highlight": "ok", "classes": [], "block": null, "lines": body,
    })
}

async fn serve() -> MockServer {
    serve_with("git").await
}

/// The fixture server, with `src/x.rs` read from `source` (`git` or `working_tree`).
async fn serve_with(source: &str) -> MockServer {
    let server = MockServer::start().await;
    let ok = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("path", "src/x.rs"))
        .respond_with(ok({
            let mut body = file_body("here", 14, &[(4, "    let q = build_sql(x);")]);
            body["source"] = source.into();
            if source != "git" {
                body["status"] = "commit_unavailable".into();
                body["reason"] =
                    "Inspected commit not available in this clone; showing the working tree".into();
            }
            body
        }))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("path", "src/other.rs"))
        .respond_with(ok(file_body("there", 6, &[])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .respond_with(ok(serde_json::json!({"status": "file_missing"})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .and(query_param("symbol", "build_sql"))
        .respond_with(ok(serde_json::json!({
            "status": "ok", "source": "git", "symbol": "build_sql", "more": false,
            "hits": [
                {"path": "src/other.rs", "line": 3, "text": "build_sql(y)"},
                {"path": "src/x.rs", "line": 11, "text": "build_sql(z)"},
            ]
        })))
        .mount(&server)
        .await;
    server
}

fn named_key(key: &str) -> Key {
    match key {
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Backspace" => Key::Backspace,
        "ArrowDown" => Key::ArrowDown,
        "ArrowUp" => Key::ArrowUp,
        other => Key::Character(other.to_string()),
    }
}

/// Dispatch to `id`.
fn send(vdom: &VirtualDom, name: &str, id: dioxus::dioxus_core::ElementId, data: Box<dyn Any>) {
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
}

fn keydown(vdom: &VirtualDom, id: dioxus::dioxus_core::ElementId, key: &str, mods: Modifiers) {
    press(vdom, id, key, mods, false);
}

/// `repeats`: the press the keyboard sends by itself while the key is held down.
fn press(
    vdom: &VirtualDom,
    id: dioxus::dioxus_core::ElementId,
    key: &str,
    mods: Modifiers,
    repeats: bool,
) {
    let data = SerializedKeyboardData::new(
        named_key(key),
        Code::Unidentified,
        Location::Standard,
        repeats,
        mods,
        false,
    );
    send(vdom, "keydown", id, Box::new(data));
}

fn input(vdom: &VirtualDom, id: dioxus::dioxus_core::ElementId, value: &str) {
    let data = SerializedFormData::new(value.to_string(), Vec::new());
    send(vdom, "input", id, Box::new(data));
}

/// Everything the VirtualDom has told us about listeners so far.
#[derive(Default)]
struct Listeners(Vec<(String, dioxus::dioxus_core::ElementId)>);

impl Listeners {
    fn take(&mut self, m: &Mutations) {
        for e in &m.edits {
            if let Mutation::NewEventListener { name, id } = e {
                self.0.push((name.clone(), *id));
            }
        }
    }
    fn last(&self, name: &str) -> dioxus::dioxus_core::ElementId {
        self.0
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no {name} listener among {:?}", self.0))
    }
}

/// Let pending work run (fetches, effects), collecting the listeners it creates.
async fn settle(vdom: &mut VirtualDom, seen: &mut Listeners) {
    for _ in 0..4 {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(50), vdom.wait_for_work()).await;
        seen.take(&vdom.render_immediate_to_vec());
    }
}

fn html(vdom: &VirtualDom) -> String {
    dioxus_ssr::render(vdom)
}

fn data_key(html: &str) -> String {
    let attr = "data-finding-key=\"";
    let i = html.find(attr).expect("the viewer is mounted") + attr.len();
    html[i..i + html[i..].find('"').expect("closing quote")].to_string()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_reference_excursion_never_moves_the_cursor_and_backspace_returns() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let probe = PROBE.with(|p| p.borrow().expect("probe"));
    let panel = seen.last("keydown");
    let key_before = data_key(&html(&vdom));
    let cursor_before = probe.cursor.peek().clone();

    let page = html(&vdom);
    assert!(
        page.contains("here 1") && page.contains("finding 1 of 2 in this file"),
        "{page}"
    );
    assert!(!page.contains("cv-refchip"));

    // S: the prompt is pre-filled with the longest identifier on the violation line.
    keydown(&vdom, panel, "s", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("value=\"build_sql\""), "{page}");
    assert!(page.contains("cv-keys off"));
    // Enter in the field runs the search; the list shows both hits.
    let field = seen.last("keydown");
    keydown(&vdom, field, "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("2 references to build_sql"), "{page}");
    assert!(page.contains("src/other.rs:3") && page.contains("src/x.rs:11"));
    assert!(page.contains("Up Down choose a reference"));

    // A decision key does nothing while the list owns the keys.
    keydown(&vdom, panel, "c", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        *probe.decisions.peek(),
        0,
        "C is text-free but inert in the list"
    );

    // Enter opens the first hit: another file, shown as a reference, cursor untouched.
    keydown(&vdom, panel, "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("cv-refchip"), "{page}");
    assert!(
        page.contains("src/other.rs") && page.contains("there 1"),
        "{page}"
    );
    assert!(page.contains("line 3 of 6"), "{page}");
    assert!(
        !page.contains("cv-line-hit"),
        "the finding's line is in the other file"
    );
    assert!(!page.contains("class=\"cv-refs\""), "the list closed");
    assert_eq!(
        data_key(&page),
        key_before,
        "the viewer is still on the same finding"
    );
    assert!(
        *probe.cursor.peek() == cursor_before,
        "the queue cursor did not move"
    );

    // A decision key is refused: the finding is not on screen.
    keydown(&vdom, panel, "c", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(*probe.decisions.peek(), 0);
    assert!(html(&vdom).contains("A reference is on screen, not the finding"));
    keydown(&vdom, panel, "i", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(
        !html(&vdom).contains("Reason for"),
        "no reason prompt opens either"
    );

    // Backspace goes back to the finding's own line.
    keydown(&vdom, panel, "Backspace", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(!page.contains("cv-refchip"), "{page}");
    assert!(
        page.contains("src/x.rs") && page.contains("here 1"),
        "{page}"
    );
    assert!(page.contains("cv-line-hit"));
    assert_eq!(data_key(&page), key_before);
    assert!(*probe.cursor.peek() == cursor_before);
    assert_eq!(*probe.decisions.peek(), 0);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_hit_in_the_same_file_is_a_scroll_and_backspace_returns_to_the_line() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");

    keydown(&vdom, panel, "s", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, seen.last("keydown"), "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    // Down to the second hit (src/x.rs:11), then open it.
    keydown(&vdom, panel, "ArrowDown", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("data-selected=\"1\""));
    keydown(&vdom, panel, "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        !page.contains("cv-refchip"),
        "same file: not a reference, {page}"
    );
    assert!(page.contains("line 11 of 14"), "{page}");
    // Back to the violation line (4).
    keydown(&vdom, panel, "Backspace", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("line 4 of 14"), "{}", html(&vdom));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn escape_in_the_list_returns_to_the_code_and_a_bad_symbol_stays_in_the_prompt() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");

    // An invalid symbol is refused in the prompt; nothing is sent.
    keydown(&vdom, panel, "s", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    input(&vdom, seen.last("input"), "a b");
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, seen.last("keydown"), "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("Letters, digits and _ $ - . : only"),
        "{page}"
    );
    assert!(page.contains("cv-symbol-input"), "the prompt stays open");
    // Esc cancels the prompt and re-arms the keys.
    keydown(&vdom, seen.last("keydown"), "Escape", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("cv-symbol-input"));
    assert!(html(&vdom).contains("C confirm"));

    // A good one runs; Esc in the list closes it without leaving the viewer.
    keydown(&vdom, panel, "s", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, seen.last("keydown"), "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("class=\"cv-refs\""));
    keydown(&vdom, panel, "Escape", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(!page.contains("class=\"cv-refs\""), "{page}");
    assert!(page.contains("cv-panel"), "the viewer is still open");
    assert!(page.contains("C confirm"), "the code's keys are back");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn h_opens_the_hub_the_viewer_stands_aside_and_esc_returns() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let probe = PROBE.with(|p| p.borrow().expect("probe"));
    let panel = seen.last("keydown");
    let key_before = data_key(&html(&vdom));

    keydown(&vdom, panel, "h", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        probe.hub.peek().clone(),
        Some(RuleHubRequest {
            repo: "me/api".into(),
            rule_id: "SQL-INJECTION-1".into()
        })
    );
    let page = html(&vdom);
    assert!(page.contains("The Rule Hub is open"), "{page}");
    // Every other key is inert while the hub is up.
    keydown(&vdom, panel, "c", Modifiers::empty());
    keydown(&vdom, panel, "s", Modifiers::empty());
    keydown(&vdom, panel, "Backspace", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(*probe.decisions.peek(), 0);
    assert!(!html(&vdom).contains("cv-symbol-input"));

    // Esc closes the hub and the viewer is as it was.
    keydown(&vdom, panel, "Escape", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(probe.hub.peek().is_none());
    let page = html(&vdom);
    assert!(
        page.contains("cv-panel") && page.contains("C confirm"),
        "{page}"
    );
    assert_eq!(data_key(&page), key_before);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_search_field_highlights_counts_cycles_with_a_wrap_and_keeps_highlights_after_esc() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");

    keydown(&vdom, panel, "/", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("cv-search-input"));
    // "here 1" is on lines 1 and 10..14: 6 matches, case-insensitively. Typing starts on the
    // first at or after the finding's line (4), which is line 10: the second match.
    input(&vdom, seen.last("input"), "HERE 1");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("2 of 6"), "{page}");
    assert_eq!(page.matches("cv-match-cur").count(), 1);
    // Enter steps forward; at the last match it wraps and says so.
    let field = seen.last("keydown");
    for _ in 0..4 {
        keydown(&vdom, field, "Enter", Modifiers::empty());
    }
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("6 of 6") && !page.contains("wrapped"),
        "{page}"
    );
    keydown(&vdom, field, "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("1 of 6 (wrapped)"), "{}", html(&vdom));
    // Shift+Enter goes back, wrapping the other way.
    keydown(&vdom, field, "Enter", Modifiers::SHIFT);
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("6 of 6 (wrapped)"), "{}", html(&vdom));
    // Esc closes the field and leaves the highlights; the keys are back.
    keydown(&vdom, field, "Escape", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(!page.contains("cv-search-input"), "{page}");
    assert!(page.contains("cv-match"), "the highlights stay");
    assert!(page.contains("C confirm"));
    // The next navigation (go to line) retires them.
    keydown(&vdom, panel, "g", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("cv-match"), "{}", html(&vdom));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn space_pins_the_popover_for_the_finding_and_space_unpins_it() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");
    assert!(!html(&vdom).contains("cv-popover"));

    keydown(&vdom, panel, " ", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("cv-popover-pinned"), "{page}");
    assert!(
        page.contains("SQL-INJECTION-1") && page.contains("1 more in this file"),
        "{page}"
    );
    // The other finding in this file is a link to it.
    assert!(page.contains("L9 SQL-INJECTION-1"));

    keydown(&vdom, panel, " ", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("cv-popover"));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn y_reports_whether_the_permalink_was_copied() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, seen.last("keydown"), "y", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    // There is no webview here, so the copy cannot succeed; the point is that the viewer
    // answers either way, in words, and stays open. (The text copied is pinned in core.)
    let page = html(&vdom);
    assert!(
        page.contains("Copied the permalink.") || page.contains("Could not copy the permalink."),
        "{page}"
    );
    assert!(page.contains("cv-panel"));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn y_refuses_when_the_code_on_screen_is_the_working_tree() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve_with("working_tree").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("cv-banner-amber"),
        "the working tree is shown: {page}"
    );
    keydown(&vdom, seen.last("keydown"), "y", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("No inspected commit was recorded, so there is no permalink."),
        "{page}"
    );
    assert!(!page.contains("Copied the permalink."));
    assert!(
        !page.contains("Could not copy the permalink."),
        "nothing was attempted"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_reference_that_cannot_load_shows_no_evidence_line_of_the_finding() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = MockServer::start().await;
    let ok = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("path", "src/x.rs"))
        .respond_with(ok(file_body(
            "here",
            14,
            &[(4, "    let q = build_sql(x);")],
        )))
        .mount(&server)
        .await;
    // The referenced file is gone, and a third is too big to view.
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("path", "src/other.rs"))
        .respond_with(ok(serde_json::json!({
            "status": "too_large", "source": "git",
            "reason": "file is too large to view here (over 4 MB, or too slow to prepare)"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .respond_with(ok(serde_json::json!({"status": "file_missing"})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .respond_with(ok(serde_json::json!({
            "status": "ok", "source": "git", "symbol": "build_sql", "more": false,
            "hits": [{"path": "src/other.rs", "line": 3, "text": "build_sql(y)"}]
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");
    keydown(&vdom, panel, "s", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, seen.last("keydown"), "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, panel, "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("cv-refchip"), "{page}");
    assert!(page.contains("too large to view here"), "{page}");
    // The finding's stored line (`s4`) and the way to its enclosing block belong to its own
    // file: neither is offered under another file's refusal.
    assert!(!page.contains("pane-snippet"), "{page}");
    assert!(!page.contains("Show the enclosing block"), "{page}");
}
thread_local! {
    static HUB_CLOSED: RefCell<Option<Signal<usize>>> = const { RefCell::new(None) };
}

fn hub_app() -> Element {
    let mut closed = use_signal(|| 0_usize);
    HUB_CLOSED.with(|c| *c.borrow_mut() = Some(closed));
    let hub = camerata_ui_core::triage::rule_hub(&[finding(4)], "me/api", "SQL-INJECTION-1")
        .expect("the finding's rule has a hub");
    rsx! {
        super::super::scan::RuleHubModal {
            hub,
            on_jump: Callback::default(),
            on_close: Callback::new(move |()| closed += 1),
        }
    }
}

/// Esc closes the Rule Hub when the key goes to the hub itself, as it does after a click
/// inside it (which used to leave Esc with nowhere to go).
#[test]
fn escape_closes_the_rule_hub_and_nothing_else_does() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(hub_app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    let page = html(&vdom);
    assert!(page.contains("tabindex=\"0\"") && page.contains(super::super::scan::RULE_HUB_ID));
    let modal = seen.last("keydown");
    let closed = HUB_CLOSED.with(|c| c.borrow().expect("signal"));
    for key in ["a", "Enter", "ArrowDown", " ", "h", "Backspace"] {
        keydown(&vdom, modal, key, Modifiers::empty());
    }
    assert_eq!(*closed.peek(), 0, "only Escape closes it");
    keydown(&vdom, modal, "Escape", Modifiers::empty());
    assert_eq!(*closed.peek(), 1);
}

#[test]
fn the_selected_reference_is_scrolled_into_view_with_the_minimum_scroll() {
    let js = &scroll_selected_js(SELECTED_REF);
    assert!(js.contains(".cv-ref-sel"), "{js}");
    assert!(js.contains("scrollIntoView({block:'nearest'})"), "{js}");
    assert_eq!(js.matches("requestAnimationFrame").count(), 2);
    // The class it looks for is the one the list puts on the selected row.
    fn panel() -> Element {
        let v = Arc::new(SymbolRefsView {
            status: "ok".into(),
            symbol: "s".into(),
            hits: vec![RefHit::default(); 3],
            ..SymbolRefsView::default()
        });
        refs_panel(
            &RefsProps {
                symbol: "s".into(),
                load: RefsLoad::Loaded(v),
                selected: 2,
            },
            Callback::default(),
        )
    }
    let mut vdom = VirtualDom::new(panel);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert_eq!(html.matches("cv-ref-sel").count(), 1, "{html}");
}

fn focus_log() -> Vec<String> {
    FOCUS_LOG.with(|l| l.borrow().clone())
}

/// Opened from the viewer with `H`: closing the hub puts the keyboard back on the viewer
/// (and not on the pane underneath it), whichever way the hub is closed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_hub_opened_from_the_viewer_returns_focus_to_the_viewer() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let probe = PROBE.with(|p| p.borrow().expect("probe"));
    let panel = seen.last("keydown");
    let key_before = data_key(&html(&vdom));

    for close in ["Escape", "outside"] {
        keydown(&vdom, panel, "h", Modifiers::empty());
        settle(&mut vdom, &mut seen).await;
        assert!(probe.hub.peek().is_some(), "{close}: the hub opened");
        FOCUS_LOG.with(|l| l.borrow_mut().clear());
        if close == "Escape" {
            keydown(&vdom, panel, "Escape", Modifiers::empty());
        } else {
            // The hub's own close button, backdrop or jump: the root clears the signal.
            vdom.in_runtime(|| {
                let mut hub = probe.hub;
                hub.set(None);
            });
        }
        settle(&mut vdom, &mut seen).await;
        assert!(probe.hub.peek().is_none());
        let log = focus_log();
        assert!(log.contains(&VIEWER_ID.to_string()), "{close}: {log:?}");
        assert!(
            !log.contains(&super::super::scan::DETAIL_PANE_ID.to_string()),
            "{close}: the pane must not take focus from the viewer: {log:?}"
        );
        assert_eq!(data_key(&html(&vdom)), key_before, "{close}: same finding");
    }
}

thread_local! {
    static PANE_HUB: RefCell<Option<Signal<Option<RuleHubRequest>>>> =
        const { RefCell::new(None) };
}

/// The results root with the viewer CLOSED: the hub and nothing else.
fn pane_origin_app() -> Element {
    let hub = use_signal(|| Option::<RuleHubRequest>::None);
    // The Queue has registered its link, but the viewer is not open.
    let slot = use_context_provider(|| ViewerSlot(Signal::new(None)));
    use_hub_focus_return(hub, Some(slot));
    PANE_HUB.with(|h| *h.borrow_mut() = Some(hub));
    rsx! {}
}

/// Opened from the pane (or the deviation bar), viewer closed: closing the hub puts the
/// keyboard back on the detail pane, where its keys work without a click.
#[tokio::test(flavor = "current_thread")]
async fn the_hub_opened_from_the_pane_returns_focus_to_the_pane() {
    let mut vdom = VirtualDom::new(pane_origin_app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let hub = PANE_HUB.with(|h| h.borrow().expect("hub signal"));
    let open = || {
        Some(RuleHubRequest {
            repo: "me/api".into(),
            rule_id: "SQL-INJECTION-1".into(),
        })
    };

    for round in 0..2 {
        FOCUS_LOG.with(|l| l.borrow_mut().clear());
        vdom.in_runtime(|| {
            let mut hub = hub;
            hub.set(open());
        });
        settle(&mut vdom, &mut seen).await;
        assert!(
            focus_log().is_empty(),
            "round {round}: opening the hub moves nothing: {:?}",
            focus_log()
        );
        vdom.in_runtime(|| {
            let mut hub = hub;
            hub.set(None);
        });
        settle(&mut vdom, &mut seen).await;
        assert_eq!(
            focus_log().last().map(String::as_str),
            Some(super::super::scan::DETAIL_PANE_ID),
            "round {round}: {:?}",
            focus_log()
        );
        assert_eq!(focus_log().len(), 1, "one focus call per close");
    }
}

/// With the viewer open the root leaves the keyboard to the viewer.
#[test]
fn the_hub_gives_focus_to_the_viewer_exactly_when_it_is_open() {
    assert_eq!(hub_close_focus(true), FocusReturn::Viewer);
    assert_eq!(hub_close_focus(false), FocusReturn::Pane);
}

/// A mounted viewer on the finding `me/api` `src/x.rs`, its source-file answer being `body`
/// (and its finding-context answer too).
async fn mounted_with_answer(body: serde_json::Value) -> (VirtualDom, MockServer) {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = MockServer::start().await;
    let ok = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("repo", "me/api"))
        .respond_with(ok(body.clone()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .respond_with(ok(body))
        .mount(&server)
        .await;
    (VirtualDom::new(app), server)
}

/// The bug (2026-11-20): a project still in onboarding does not list its repo yet, so the
/// server answers `repo_unlinked`. The viewer must say so in plain words, never "file not
/// found, changed since scan?".
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_finding_whose_repo_is_unlinked_says_so_in_plain_words() {
    // Both shapes: the server's own reason, and an older or empty one (the UI's words).
    for (reason, expected) in [
        (
            "me/api is not linked to this project, so its code cannot be shown.",
            "me/api is not linked to this project, so its code cannot be shown.",
        ),
        (
            "me/api has no local folder at /work/me/api. Set its folder in Settings.",
            "me/api has no local folder at /work/me/api. Set its folder in Settings.",
        ),
        (
            "",
            "This repo is not linked to a project, or it has no local folder.",
        ),
    ] {
        let (mut vdom, server) =
            mounted_with_answer(serde_json::json!({"status": "repo_unlinked", "reason": reason}))
                .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut seen = Listeners::default();
        seen.take(&vdom.rebuild_to_vec());
        settle(&mut vdom, &mut seen).await;
        let page = html(&vdom);
        assert!(page.contains(expected), "{reason:?}: {page}");
        assert!(!page.contains("file not found"), "{reason:?}: {page}");
        assert!(!page.contains("changed since scan"), "{reason:?}: {page}");
        assert!(!page.contains("could not be loaded"), "{reason:?}: {page}");
        assert!(!page.contains("cv-line"), "no code is shown: {page}");
    }
}

/// The other path the operator takes: the file is present at the resolved folder.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_finding_whose_file_is_present_shows_its_code_not_a_note() {
    let (mut vdom, server) =
        mounted_with_answer(file_body("here", 14, &[(4, "    let q = build_sql(x);")])).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("build_sql(x)") && page.contains("here 1"),
        "{page}"
    );
    assert!(!page.contains("not linked to this project"), "{page}");
    assert!(!page.contains("no local folder"), "{page}");
}

/// A file really absent at a resolved folder keeps its own words.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_file_really_absent_keeps_the_file_missing_words() {
    let (mut vdom, server) = mounted_with_answer(serde_json::json!({
        "status": "file_missing", "reason": "file not found \u{2014} changed since scan?"
    }))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("file not found"), "{page}");
    assert!(!page.contains("not linked to this project"), "{page}");
}

/// The path the bug lived on: the operator is in a project (a non-empty id). Real key presses
/// (`S`, Enter in the prompt, Enter on the hit) open another file of the same repo, which the
/// server says is not linked. The request carries the project hint (the mock answers only
/// for `project=proj-7`) and the viewer shows the pinned words.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_real_key_press_reaches_the_unlinked_words_through_the_project_hint() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    PROJECT.with(|p| *p.borrow_mut() = "proj-7".to_string());
    let server = MockServer::start().await;
    let ok = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("path", "src/x.rs"))
        .and(query_param("project", "proj-7"))
        .respond_with(ok(file_body(
            "here",
            14,
            &[(4, "    let q = build_sql(x);")],
        )))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("path", "src/other.rs"))
        .and(query_param("project", "proj-7"))
        .respond_with(ok(serde_json::json!({
            "status": "repo_unlinked",
            "reason": "me/api is not linked to this project, so its code cannot be shown."
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .respond_with(ok(serde_json::json!({"status": "file_missing"})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .respond_with(ok(serde_json::json!({
            "status": "ok", "source": "git", "symbol": "build_sql", "more": false,
            "hits": [{"path": "src/other.rs", "line": 3, "text": "build_sql(y)"}]
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");
    let page = html(&vdom);
    assert!(page.contains("here 1"), "the first file shows code: {page}");
    assert!(!page.contains("not linked to this project"), "{page}");

    keydown(&vdom, panel, "s", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, seen.last("keydown"), "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, panel, "Enter", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("me/api is not linked to this project, so its code cannot be shown."),
        "{page}"
    );
    assert!(!page.contains("file not found"), "{page}");
    assert!(!page.contains("changed since scan"), "{page}");
    // Every request carried the project hint (the mocks above answer nothing without it).
    let urls: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/api/onboard/source-file")
        .map(|r| r.url.to_string())
        .collect();
    assert!(urls.len() >= 2, "{urls:?}");
    assert!(
        urls.iter().all(|u| u.contains("project=proj-7")),
        "{urls:?}"
    );

    PROJECT.with(|p| p.borrow_mut().clear());
}

/// The source-file requests the mock saw, as `path` + `around` query pairs.
async fn source_requests(server: &MockServer) -> Vec<(String, String)> {
    let q = |r: &wiremock::Request, k: &str| {
        r.url
            .query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.to_string())
            .unwrap_or_default()
    };
    server
        .received_requests()
        .await
        .expect("requests")
        .iter()
        .filter(|r| r.url.path() == "/api/onboard/source-file")
        .map(|r| (q(r, "path"), q(r, "around")))
        .collect()
}

/// The bug (2026-11-20): `ViewerRoot` keyed the host by the finding, but Dioxus 0.7 reads
/// `key` only when diffing a list, so the host kept the first finding's state. Moving with
/// `}` to a finding in another file fired no fetch and the viewer sat on "Loading" forever.
/// No commit is recorded, so the prefetch cannot paper over it: only the host's own fetch
/// can show the second file.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn moving_to_a_finding_in_another_file_fetches_and_shows_that_file() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    SECOND_PATH.with(|p| *p.borrow_mut() = "src/other.rs".to_string());
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");
    let page = html(&vdom);
    assert!(page.contains("here 1"), "the first file shows: {page}");
    assert_eq!(source_requests(&server).await.len(), 1);

    keydown(&vdom, panel, "}", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    SECOND_PATH.with(|p| *p.borrow_mut() = "src/x.rs".to_string());
    assert!(
        page.contains("<span>there 1</span>") && !page.contains("<span>here 1</span>"),
        "the second file's code is shown: {page}"
    );
    assert!(!page.contains("Loading"), "{page}");
    let reqs = source_requests(&server).await;
    assert!(
        reqs.iter().any(|(p, a)| p == "src/other.rs" && a == "9"),
        "a source-file request was made for the second file: {reqs:?}"
    );
}

/// The same-file move: the second finding's block and position are shown, not the first's.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn moving_within_a_file_shows_the_new_findings_block_and_position() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = MockServer::start().await;
    let ok = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("around", "4"))
        .respond_with(ok({
            let mut b = file_body("here", 14, &[]);
            b["block"] = serde_json::json!({"start_line": 2, "end_line": 4, "kind": "function"});
            b
        }))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("around", "9"))
        .respond_with(ok({
            let mut b = file_body("here", 14, &[]);
            b["block"] = serde_json::json!({"start_line": 8, "end_line": 10, "kind": "function"});
            b
        }))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .respond_with(ok(serde_json::json!({
            "status": "ok", "start_line": 8, "kind": "function",
            "lines": ["a", "b", "c"]
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");
    let page = html(&vdom);
    assert!(page.contains("finding 1 of 2 in this file"), "{page}");
    assert!(band_lines(&page).contains(&2), "{page}");

    keydown(&vdom, panel, "]", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("finding 2 of 2 in this file"), "{page}");
    let band = band_lines(&page);
    assert!(
        band.contains(&9) && !band.contains(&3),
        "the second finding's block (8 to 10) is banded, not the first's: {band:?}"
    );
}

/// With commit ids recorded, the next file in the group still loads ahead of the key press,
/// and the move to it then paints from the cache without asking again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn with_commits_the_next_file_is_prefetched_and_the_move_needs_no_new_request() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    SECOND_PATH.with(|p| *p.borrow_mut() = "src/other.rs".to_string());
    SHA.with(|s| *s.borrow_mut() = "a".repeat(40));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    settle(&mut vdom, &mut seen).await;
    let panel = seen.last("keydown");
    let ahead = source_requests(&server).await;
    assert!(
        ahead.iter().any(|(p, a)| p == "src/other.rs" && a == "9"),
        "the next file was requested before any key press: {ahead:?}"
    );

    keydown(&vdom, panel, "}", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    SECOND_PATH.with(|p| *p.borrow_mut() = "src/x.rs".to_string());
    SHA.with(|s| s.borrow_mut().clear());
    assert!(page.contains("<span>there 1</span>"), "{page}");
    let after = source_requests(&server).await;
    assert_eq!(
        after.len(),
        ahead.len(),
        "the cached file needed no second request: {after:?}"
    );
}

/// The numbers of the lines the page marks as inside the finding's block.
fn band_lines(page: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for chunk in page.split("<div class=\"cv-line").skip(1) {
        let head = chunk.split('>').next().unwrap_or("");
        if head.contains("cv-line-band") {
            if let Some(i) = chunk.find("here ") {
                let n: String = chunk[i + 5..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if let Ok(n) = n.parse() {
                    out.push(n);
                }
            }
        }
    }
    out
}

/// The viewer decides and goes on to the next finding of the file by itself. Neither a key held
/// down nor a second press in the same breath decides that one too.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_key_held_down_or_pressed_twice_decides_one_finding() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    for held in [true, false] {
        let mut vdom = VirtualDom::new(app);
        let mut seen = Listeners::default();
        seen.take(&vdom.rebuild_to_vec());
        settle(&mut vdom, &mut seen).await;
        let probe = PROBE.with(|p| p.borrow().expect("probe"));
        let first = data_key(&html(&vdom));
        keydown(&vdom, seen.last("keydown"), "c", Modifiers::empty());
        for _ in 0..200 {
            seen.take(&vdom.render_immediate_to_vec());
            if data_key(&html(&vdom)) != first {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let next = data_key(&html(&vdom));
        assert_ne!(next, first, "the next finding is on screen");
        assert_eq!(*probe.decisions.peek(), 1);
        if held {
            // Longer than the time in which a press is still taken for the finding before.
            for _ in 0..4 {
                press(&vdom, seen.last("keydown"), "c", Modifiers::empty(), true);
                settle(&mut vdom, &mut seen).await;
            }
        } else {
            for key in ["c", "f"] {
                keydown(&vdom, seen.last("keydown"), key, Modifiers::empty());
                seen.take(&vdom.render_immediate_to_vec());
            }
            let page = html(&vdom);
            assert!(page.contains("only just come up"), "{page}");
            assert!(!page.contains("Reason for"), "no form opens either");
        }
        assert_eq!(*probe.decisions.peek(), 1, "held {held}");
        // After a look at it a press is for the finding on screen.
        let look = camerata_ui_core::decide_now::HANDED_OVER_MS + 50;
        tokio::time::sleep(std::time::Duration::from_millis(look)).await;
        settle(&mut vdom, &mut seen).await;
        assert_eq!(data_key(&html(&vdom)), next);
        keydown(&vdom, seen.last("keydown"), "c", Modifiers::empty());
        settle(&mut vdom, &mut seen).await;
        assert_eq!(*probe.decisions.peek(), 2, "held {held}");
    }
}

/// What the open reason prompt holds.
fn reason(vdom: &VirtualDom) -> Option<String> {
    let page = html(vdom);
    let field = page.split("pane-reason-input\"").nth(1)?;
    let value = field.split('>').next()?.split("value=\"").nth(1)?;
    Some(value.split('"').next()?.to_string())
}

/// Esc closes the reason prompt and decides nothing, as before, and what was typed is there when
/// the same prompt opens again: at once, and after a look at another finding. **Cancel** ends it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_in_the_code_viewers_prompt_keeps_its_text() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    PROJECT.with(|p| *p.borrow_mut() = "p1".to_string());
    let mut vdom = VirtualDom::new(app);
    let mut seen = Listeners::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    let probe = PROBE.with(|p| p.borrow().expect("probe"));
    let first = data_key(&html(&vdom));
    let look = std::time::Duration::from_millis(camerata_ui_core::decide_now::HANDED_OVER_MS + 50);
    tokio::time::sleep(look).await;

    let panel = seen.last("keydown");
    keydown(&vdom, panel, "i", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(reason(&vdom).as_deref(), Some(""));
    input(&vdom, seen.last("input"), "called by refl");
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, seen.last("keydown"), "Escape", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(reason(&vdom), None, "closed");
    assert_eq!(*probe.decisions.peek(), 0, "and nothing decided");

    // Another kind of decision has none of it.
    keydown(&vdom, panel, "f", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(reason(&vdom).as_deref(), Some(""));
    keydown(&vdom, seen.last("keydown"), "Escape", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    keydown(&vdom, panel, "i", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(reason(&vdom).as_deref(), Some("called by refl"));
    keydown(&vdom, seen.last("keydown"), "Escape", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;

    // The next finding and back: another viewer, the same text.
    let mut cursor = probe.cursor;
    vdom.in_scope(ScopeId::APP, || {
        cursor.set(RowCursor::focused_on(finding_key(&finding(9))));
    });
    settle(&mut vdom, &mut seen).await;
    assert_ne!(data_key(&html(&vdom)), first);
    vdom.in_scope(ScopeId::APP, || {
        cursor.set(RowCursor::focused_on(first.clone()));
    });
    settle(&mut vdom, &mut seen).await;
    tokio::time::sleep(look).await;
    keydown(&vdom, seen.last("keydown"), "i", Modifiers::empty());
    settle(&mut vdom, &mut seen).await;
    assert_eq!(reason(&vdom).as_deref(), Some("called by refl"));
    PROJECT.with(|p| p.borrow_mut().clear());
}
