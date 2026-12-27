//! #1588: what the one table took over from the old Queue, drawn by the real screen: the Order
//! select and the flat table, Export CSV, and the cited standard and the code around a row in the
//! side pane.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use camerata_ui_core::order_preset::OrderPreset;
use camerata_ui_core::test_support::review_fixtures::{dataset_base, read_first_pages};
use camerata_ui_core::tree::order::ReviewOrder;
use camerata_ui_core::tree::state::{TreeIndex, TreeRef, TreeState};
use camerata_ui_core::triage::PaneFocus;
use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::table_extras::ReviewLink;
use super::{TreeScreen, TreeStatus};
use crate::style::GLOBAL_CSS;

const SHA: &str = "c0ffee1";
const STANDARD: &str = "Bind every value; never build a query by joining strings";

/// Every sub-group's first page read, every group closed.
fn read() -> (Rc<TreeIndex>, TreeState) {
    let ds = dataset_base();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    read_first_pages(&ds, &index, &mut state);
    (Rc::new(index), state)
}

#[derive(Clone, PartialEq, Props)]
struct Props {
    index: Rc<TreeIndex>,
    state: TreeState,
    /// Provide the results screen's link (a saved order and the rules' standards).
    linked: bool,
}

#[component]
fn Screen(props: Props) -> Element {
    if props.linked {
        let rule = props
            .state
            .cursor_site()
            .map(|r| r.rule_id.clone())
            .unwrap_or_default();
        use_context_provider(|| ReviewLink {
            order_preset: Signal::new(OrderPreset::default()),
            standards: Signal::new(Arc::new(HashMap::from([(rule, STANDARD.to_string())]))),
        });
        use_context_provider(|| camerata_ui::review_io::ReviewProject("p1".to_string()));
    }
    let shas: BTreeMap<String, String> = props
        .state
        .cursor_site()
        .map(|r| BTreeMap::from([(r.repo.clone(), SHA.to_string())]))
        .unwrap_or_default();
    rsx! {
        TreeScreen {
            index: props.index.clone(),
            state: props.state.clone(),
            status: TreeStatus::Ready,
            group_reviewed: true,
            focus: PaneFocus::Elsewhere,
            prompt: None,
            undo: None,
            audited_shas: shas,
        }
    }
}

fn render(index: Rc<TreeIndex>, state: TreeState) -> String {
    crate::test_harness::render_props(
        Screen,
        Props {
            index,
            state,
            linked: false,
        },
    )
    .replace(GLOBAL_CSS, "")
}

/// The toolbar has the Order select, Area first by default, and Export CSV.
#[test]
fn the_toolbar_has_the_order_select_and_export_csv() {
    let (index, state) = read();
    let html = render(index, state);
    assert!(
        html.contains("data-control=\"review-order\""),
        "an Order select"
    );
    for order in ReviewOrder::ALL {
        assert!(
            html.contains(&format!("value=\"{}\"", order.slug())),
            "the select offers {}",
            order.label()
        );
        assert!(html.contains(order.label()));
    }
    let selected = html
        .split("<option")
        .skip(1)
        .find(|o| o.contains("selected"))
        .expect("an option is selected");
    assert!(selected.contains("value=\"category-first\""), "{selected}");
    assert!(
        html.contains("data-control=\"review-export-csv\"") && html.contains(">Export CSV<"),
        "an Export CSV button"
    );
}

/// The toolbar has a button for every area of the inspection with the rows it shows, and the picked
/// one shows its own rows alone (#1789; tester, 26 December, point 1).
#[test]
fn the_toolbar_has_every_area_with_its_rows_and_filters_by_the_picked_one() {
    use camerata_ui_core::tree::facets::facets;
    use camerata_ui_core::tree::views::{area_choices, ViewState};
    let (index, mut state) = read();
    let choices = area_choices(&index, &facets(&state));
    assert!(choices.len() > 1);
    let html = render(index.clone(), state.clone());
    for c in &choices {
        let button = html
            .split("<button")
            .find(|b| b.contains(&format!("data-area=\"{}\"", c.node)))
            .unwrap_or_else(|| panic!("no button for {}", c.label));
        assert!(button.contains("aria-pressed=\"false\""), "{button}");
        let rows = camerata_ui_core::tree::thousands(c.rows);
        assert!(button.contains(&format!(">{rows}</span>")), "{button}");
    }

    let picked = choices.iter().find(|c| c.rows > 0).expect("an area");
    let before = mounted(index.clone(), state.clone()).1;
    state.set_view(ViewState {
        area: Some(picked.node.clone()),
        ..ViewState::default()
    });
    let (_, shown, _, html) = mounted(index, state);
    assert!(shown > 0 && shown < before, "{shown} of {before}");
    assert_eq!(shown, picked.rows, "the number on the button");
    let button = html
        .split("<button")
        .find(|b| b.contains(&format!("data-area=\"{}\"", picked.node)))
        .expect("the picked area");
    assert!(button.contains("aria-pressed=\"true\""), "{button}");
    assert!(html.contains("data-control=\"review-clear\""));
}

/// The table `state` mounts: how it groups, how many rows it holds, how many its one view holds,
/// and the page it draws.
fn mounted(index: Rc<TreeIndex>, state: TreeState) -> (usize, usize, usize, String) {
    use super::review_table::TEST_HANDLE;
    let mut vdom = VirtualDom::new_with_props(
        Screen,
        Props {
            index,
            state,
            linked: false,
        },
    );
    vdom.rebuild_in_place();
    let handle = TEST_HANDLE.with(|h| h.borrow().expect("the table stored its handle"));
    let (levels, rows, page) = vdom.in_scope(ScopeId::APP, || {
        let sig = handle.signal();
        let t = sig.read();
        (t.grouping.len(), t.rows.len(), t.page_size)
    });
    (levels, rows, page, dioxus_ssr::render(&vdom))
}

/// The flat order holds every row read in one view with no group row; Area first groups the
/// same rows under three levels.
#[test]
fn the_flat_order_draws_every_row_read_and_no_group_row() {
    let (index, mut state) = read();
    let read: usize = state.loaded.values().map(|l| l.rows.len()).sum();
    // A group row is a `tr` of that class (the stylesheet names the class too).
    let group_rows = |html: &str| html.matches("chorale-group-header\" style=").count();

    let (levels, rows, _, grouped) = mounted(index.clone(), state.clone());
    assert_eq!(
        (levels, rows),
        (3, read),
        "Area first: three levels over every row read"
    );
    assert!(group_rows(&grouped) > 0, "Area first draws its group rows");
    assert_eq!(
        grouped.matches("class=\"site-row").count(),
        0,
        "every group closed"
    );

    state.set_order(&index, ReviewOrder::Flat);
    let (levels, rows, page, flat) = mounted(index.clone(), state.clone());
    assert_eq!(levels, 0, "the flat table groups nothing");
    assert_eq!(rows, read, "every row read, closed groups included");
    assert!(page >= read, "one view holds them all ({page} of {read})");
    assert_eq!(group_rows(&flat), 0, "no group row in the flat order");
    assert!(
        flat.contains("class=\"site-row"),
        "the rows are drawn with no group open"
    );
    let selected = flat
        .split("<option")
        .skip(1)
        .find(|o| o.contains("selected"))
        .expect("an option is selected");
    assert!(selected.contains("value=\"flat\""), "{selected}");
}

/// The Flat view lane no longer sends the reviewer to the old Queue.
#[test]
fn the_flat_view_lane_points_at_the_flat_order_not_the_queue() {
    let html = crate::test_harness::render_fragment(|()| rsx! { super::FlatLanePointer {} }, ());
    assert!(html.contains("Order set to Flat"), "{html}");
    assert!(html.contains("Show the flat list"), "{html}");
    assert!(!html.contains("Queue"), "{html}");
}

// ── The side pane ─────────────────────────────────────────────────────────────────────────

/// The batch endpoint, faked: every item answers `ok` with the line and one either side.
struct Answerer;

impl Respond for Answerer {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
        let items: Vec<serde_json::Value> = body["items"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let line = item["line"].as_u64().unwrap();
                // The row's own line is the line the window holds there.
                let code = item["expect"].as_str().unwrap_or("").to_string();
                serde_json::json!({
                    "status": "ok", "index": index, "key": item["key"],
                    "repo": item["repo"], "path": item["path"], "line": line,
                    "source": "git", "start_line": line - 1, "violation_line": line,
                    "lines": ["the line above", code, "the line below"],
                    "matches_snippet": true,
                })
            })
            .collect();
        ResponseTemplate::new(200).set_body_json(serde_json::json!({ "items": items }))
    }
}

/// The pane of a row cites its rule's standard and, once the cursor rests, shows the code around
/// the row read at the commit the repo was inspected at (the old Queue pane's two lines).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_pane_cites_the_standard_and_shows_the_code_around_the_row() {
    crate::cockpit::pane_context::send_requests_here();
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/finding-context/batch"))
        .respond_with(Answerer)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let (index, mut state) = read();
    let (node, key, line) = {
        let (node, l) = state
            .loaded
            .iter()
            .find(|(_, l)| l.rows.iter().any(|r| r.line > 1 && !r.path.is_empty()))
            .expect("a row with a place");
        let row = l
            .rows
            .iter()
            .find(|r| r.line > 1 && !r.path.is_empty())
            .unwrap();
        (node.clone(), row.site_key.clone(), row.line)
    };
    let _ = state.open_path(&index, &node);
    state.cursor = Some(TreeRef::Site { node, key });

    let mut vdom = VirtualDom::new_with_props(
        Screen,
        Props {
            index,
            state,
            linked: true,
        },
    );
    vdom.rebuild_in_place();
    let first = dioxus_ssr::render(&vdom);
    assert!(
        first.contains("Cited standard"),
        "the standard is cited at once"
    );
    assert!(first.contains(STANDARD));
    assert!(
        !first.contains("data-pane-context"),
        "the code comes when the cursor rests"
    );
    // Its place is kept from the start: code that made room for itself when it came would push the
    // decision buttons down under a reviewer's pointer (#779).
    assert!(
        first.contains("pane-ctx-slot"),
        "the code's place is kept: {first}"
    );

    // The cursor rests: the request goes out and its answer is drawn. A loaded machine is given
    // up to ten seconds; nothing here moves the cursor, so a longer wait cannot add a request.
    let until = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < until
        && !dioxus_ssr::render(&vdom).contains("data-pane-context")
    {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        let _ = vdom.render_immediate_to_vec();
    }
    let posted: Vec<serde_json::Value> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|q| q.method.as_str() == "POST")
        .map(|q| serde_json::from_slice(&q.body).unwrap())
        .collect();
    assert_eq!(
        posted.len(),
        1,
        "one request, for the row the cursor rests on"
    );
    assert_eq!(posted[0]["items"][0]["line"], line);
    assert_eq!(
        posted[0]["items"][0]["sha"], SHA,
        "read at the inspected commit"
    );
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("data-pane-context"), "{html}");
    assert!(html.contains("the line above") && html.contains("the line below"));
}

/// A table mounted alone (no results screen) cites nothing it does not know.
#[test]
fn without_the_results_screen_the_pane_cites_no_standard() {
    let (index, mut state) = read();
    let (node, key) = {
        let (node, l) = state
            .loaded
            .iter()
            .find(|(_, l)| !l.rows.is_empty())
            .unwrap();
        (node.clone(), l.rows[0].site_key.clone())
    };
    let _ = state.open_path(&index, &node);
    state.cursor = Some(TreeRef::Site { node, key });
    let html = render(index, state);
    assert!(html.contains("site-detail"), "the row's pane is drawn");
    assert!(!html.contains("Cited standard"));
}
