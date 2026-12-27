//! Where the table's own box is after its rows changed (tester, 26 December, points 2 and 3). The
//! box itself is the browser's (`tests/clickthrough/table_scroll.rs`); here it is what the table
//! draws by.

use camerata_ui_core::tree::state::TreeIndex;

use super::*;
use crate::cockpit::tree::review_table::TEST_HANDLE;
use crate::cockpit::tree::table_scroll::to_show;

impl Page {
    /// Every row in one list, so the table is longer than its box.
    pub(super) async fn flat(&mut self) {
        let mut state = self.kept(|k| k.state);
        self.page.vdom.in_scope(ScopeId::APP, || {
            let index = TreeIndex::new(&dataset_base().tree);
            state.write().set_order(&index, ReviewOrder::Flat);
        });
        self.page.pump(200).await;
    }

    fn scrolled(&self) -> f64 {
        let handle = TEST_HANDLE.with(|h| h.borrow().expect("the table"));
        let read = || handle.signal().peek().scroll_top;
        self.page.vdom.in_scope(ScopeId::APP, read)
    }

    /// As the browser says it after the wheel.
    async fn scroll(&mut self, top: f64) {
        let handle = TEST_HANDLE.with(|h| h.borrow().expect("the table"));
        self.page
            .vdom
            .in_scope(ScopeId::APP, || handle.set_scroll(top));
        self.page.pump(50).await;
        assert_eq!(self.scrolled(), top);
    }

    /// Whether what is marked is in the box.
    fn mark_is_in_the_box(&self) -> bool {
        let handle = TEST_HANDLE.with(|h| h.borrow().expect("the table"));
        let marked = self.state(|s| s.cursor.clone()).expect("a mark");
        self.page.vdom.in_scope(ScopeId::APP, || {
            to_show(&handle.signal().peek(), &marked).is_none()
        })
    }
}

#[tokio::test(flavor = "current_thread")]
async fn another_filter_starts_at_the_first_row() {
    let mut on = Page::on(None).await;
    on.flat().await;
    for press in ["tab:unresolved", "tab:all", "chip:escalated"] {
        on.scroll(300.0).await;
        on.page.click(press);
        on.page.pump(150).await;
        let marked = on.state(|s| s.cursor.clone());
        assert_eq!(on.scrolled(), 0.0, "{press}, with {marked:?} marked");
        assert!(on.html().contains("class=\"site-row"), "{press}: its rows");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_decision_that_takes_a_row_away_leaves_the_box_where_it_was() {
    let mut on = Page::on(None).await;
    on.flat().await;
    on.page.click("tab:unresolved");
    on.page.pump(150).await;
    // An undecided row near the end, alone at its place: the box has to go down for it.
    let index = TreeIndex::new(&dataset_base().tree);
    let rows = on.state(|s| camerata_ui_core::tree::table::ordered_sites(&index, s));
    let plain = |r: &SiteRow| {
        r.place_id.is_empty()
            && r.stale_decision.is_none()
            && r.held.is_none()
            && r.thrown_out_reason.is_none()
    };
    let (node, row) = rows
        .iter()
        .rev()
        .skip(2)
        .find(|(_, r)| plain(r))
        .expect("a plain row far down");
    let mut state = on.kept(|k| k.state);
    on.page.vdom.in_scope(ScopeId::APP, || {
        state.write().focus_site(node, &row.site_key);
    });
    on.page.pump(150).await;
    let before = on.scrolled();
    assert!(before > 0.0, "the box went to the row");
    assert!(on.mark_is_in_the_box());
    assert!(on.html().contains(CONFIRM), "{}: {row:?}", on.html());
    on.page.click(CONFIRM);
    on.page.pump(400).await;
    assert_eq!(on.written().len(), 1);
    assert!(on.mark_is_in_the_box(), "the next row too");
    let after = on.scrolled();
    assert!(
        (after - before).abs() <= 80.0,
        "it went from {before} to {after}"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_row_that_stays_marked_under_another_filter_is_in_the_box() {
    let index = TreeIndex::new(&dataset_base().tree);
    let mut on = Page::on(None).await;
    on.flat().await;
    let rows = on.state(|s| camerata_ui_core::tree::table::ordered_sites(&index, s));
    let undecided = |r: &SiteRow| r.decision.is_none();
    let (node, row) = rows
        .iter()
        .rfind(|(_, r)| undecided(r))
        .expect("an undecided row");
    let mut state = on.kept(|k| k.state);
    on.page.vdom.in_scope(ScopeId::APP, || {
        state.write().focus_site(node, &row.site_key);
    });
    on.page.pump(150).await;
    on.page.click("tab:unresolved");
    on.page.pump(150).await;
    assert_eq!(on.row_in_hand().as_ref(), Some(&row.site_key));
    assert!(on.mark_is_in_the_box(), "a key decides nothing unseen");
}
