//! What happens around the table when something is pressed (#1624): who has the keyboard, what a
//! door shows, what a ruling leaves open, and where the lines of a filter come in.

use std::sync::Arc;

use camerata_api_types::review_view::HoldReason;
use camerata_ui_core::tree::state::{LoadedSites, TreeIndex};

use super::*;
use crate::cockpit::tree::TREE_REGION_ID;
use crate::cockpit::viewer::FOCUS_LOG;

fn keyboard_goes_to() -> Vec<String> {
    FOCUS_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

#[tokio::test(flavor = "current_thread")]
async fn a_press_on_a_decision_gives_the_keyboard_back_to_the_table() {
    let row = open_row(&dataset_base());
    let mut on = Page::on(Some(door_to(&row))).await;
    keyboard_goes_to();
    on.page.click(CONFIRM);
    on.page.pump(50).await;
    assert_eq!(keyboard_goes_to(), [TREE_REGION_ID]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_door_shows_its_row_again_when_the_row_is_marked_already() {
    let row = open_row(&dataset_base());
    let mut on = Page::on(Some(door_to(&row))).await;
    let looks = on.state(|s| s.looks);
    keyboard_goes_to();
    let mut slot = DOOR_SLOT.with(|d| d.borrow().expect("the page's door"));
    let door = door_to(&row);
    on.page.vdom.in_scope(ScopeId::APP, || slot.set(Some(door)));
    on.page.pump(200).await;
    assert_eq!(on.row_in_hand(), Some(row.site_key));
    assert_eq!(on.state(|s| s.looks), looks + 1, "asked to be shown");
    assert_eq!(keyboard_goes_to(), [TREE_REGION_ID]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_finding_that_a_ruling_split_out_is_named_and_the_button_leads_there() {
    let ds = dataset_base();
    let row = open_row(&ds);
    // A row the server has, taken off the table until the ruling brings it.
    let split = ds
        .rows
        .iter()
        .find(|r| r.site_key != row.site_key && r.place_id.is_empty() && r.decision.is_none())
        .expect("another row")
        .clone();
    let mut on = Page::on(Some(door_to(&row))).await;
    let mut state = on.kept(|k| k.state);
    let node = on.page.vdom.in_scope(ScopeId::APP, || {
        let mut state = state.write();
        let holds = |l: &LoadedSites| l.rows.iter().any(|r| r.site_key == split.site_key);
        let node = state.loaded.iter().find(|(_, l)| holds(l));
        let node = node.expect("its group").0.clone();
        let group = state.loaded.get_mut(&node).expect("its group");
        group.rows.retain(|r| r.site_key != split.site_key);
        group.total = group.rows.len();
        node
    });
    on.page.pump(150).await;
    assert!(!on.html().contains("data-control=\"left-open\""));

    let held = SiteRow {
        held: Some(HoldReason::SplitOutWithoutDecision),
        ..split.clone()
    };
    on.page.vdom.in_scope(ScopeId::APP, || {
        let mut state = state.write();
        let group = state.loaded.get_mut(&node).expect("its group");
        group.rows.push(Arc::new(held));
        group.total += 1;
    });
    on.page.pump(150).await;
    let said = format!(
        "still needs a decision: {} at {}:{}",
        split.rule_id, split.path, split.line
    );
    assert!(on.html().contains(&said), "{}", on.html());

    on.page.click(super::super::LEFT_OPEN_GO);
    on.page.pump(300).await;
    assert_eq!(on.row_in_hand(), Some(split.site_key));
    assert!(!on.html().contains(&said), "said once");
}

#[tokio::test(flavor = "current_thread")]
async fn the_lines_of_the_escalated_filter_come_in_under_the_buttons_and_count_places() {
    let mut on = Page::on(None).await;
    on.page.click("chip:escalated");
    on.page
        .until("the line", |h| {
            h.contains("data-control=\"escalation-bar\"")
        })
        .await;
    let html = on.html();
    let at = |what: &str| html.find(what).unwrap_or_else(|| panic!("{what}: {html}"));
    let bar = at("data-control=\"escalation-bar\"");
    assert!(at("data-chip=\"escalated\"") < bar, "under the buttons");
    assert!(bar < at("class=\"review-table\""), "over the table");
    assert!(html.contains("places escalated"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
async fn the_headline_of_a_carried_row_is_no_way_to_another_row() {
    let mut on = Page::on(None).await;
    on.flat().await;
    // The first row, because the table draws only those that are in its box.
    let index = TreeIndex::new(&dataset_base().tree);
    let rows = on.state(|s| camerata_ui_core::tree::table::ordered_sites(&index, s));
    let key = rows[0].1.site_key.clone();
    let by = serde_json::from_value(serde_json::json!({
        "site_key": "carrier", "rule_id": "SEC-1", "path": "src/a.rs", "line": 7,
        "node_id": "sub:SEC-1/0",
    }))
    .expect("a carrier");
    let mut state = on.kept(|k| k.state);
    on.page.vdom.in_scope(ScopeId::APP, || {
        let mut state = state.write();
        let mut rows = state.loaded.values_mut().flat_map(|l| l.rows.iter_mut());
        let r = rows.find(|r| r.site_key == key).expect("its row");
        Arc::make_mut(r).carried_by = Some(by);
    });
    on.page.pump(150).await;
    let html = on.html();
    let at = html
        .find("class=\"carried-pointer\"")
        .expect("a carried row");
    assert!(html[..at].ends_with("<span "), "{}", &html[at - 40..at]);
}

/// The strip and the figures line are given the numbers of the table.
#[tokio::test(flavor = "current_thread")]
async fn the_page_is_told_the_totals_of_the_table_once_every_group_is_read() {
    let on = Page::on(None).await;
    let (control, _, _, _) = PAGE.with(|p| p.borrow().expect("the page"));
    let totals = on
        .page
        .vdom
        .in_scope(ScopeId::APP, || *control.totals.peek())
        .expect("the totals");
    let ds = dataset_base();
    let of_table = |r: &&SiteRow| on.state(|s| s.view.is_over(r));
    let high = ds.rows.iter().filter(of_table);
    let high = high.filter(|r| matches!(r.severity.as_str(), "critical" | "high"));
    assert_eq!(totals.high, high.count());
    let said = totals.of_the_table(&ds.shell.counts);
    assert_eq!(
        said.total + totals.thrown_out,
        ds.rows.iter().filter(of_table).count()
    );
}
