//! The one table on the Inspection page (#1624, #1592): the real `TreeHost` with what the page
//! shares with it. A group button never decides a critical, high or unsure row that was not on the
//! table; the lanes that were tabs are filters; a decided row can go back.

use std::cell::RefCell;
use std::rc::Rc;

use camerata_api_types::decisions::{DecisionState, Scope};
use camerata_api_types::review_view::SiteRow;
use camerata_ui::review_io::{RecordingWrites, ReviewApi, Written};
use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::decide_now::HANDED_OVER_MS;
use camerata_ui_core::inspection_views::{InspectionView, ViewCounts};
use camerata_ui_core::test_support::review_fixtures::{dataset_base, ReviewDataSet};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::tree::order::ReviewOrder;
use camerata_ui_core::tree::state::{TreeIndex, TreeRef, TreeState};
use camerata_ui_core::tree::views::{Chip, StateTab, ViewState};
use dioxus::prelude::*;

use super::super::one_table::{
    KeptTable, ReviewPage, RuleHubDoor, ViewControl, ENGINE_CHIP, HELD_SWITCH,
};
use super::super::review_shell::ShownInspection;
use super::{
    DoorRequest, ShellRefresh, TableBridge, TableLink, TreeHost, WritesOut, BATCH_DEBT_NOW,
    GROUP_UNRESOLVED, PROMPT_ABOUT, PROMPT_COMMIT, PROMPT_REASON,
};
use crate::click_harness::Mounted;
use crate::cockpit::site_detail::{DEBT_BUCKET, MOVE_TO_UNRESOLVED};
use crate::cockpit::stack::StackSlot;

mod answers;
mod around;
mod cards;
mod in_hand;
mod palette;
mod saved_form;
mod scroll;
mod severity;

type Toasts = Signal<Vec<crate::toast::Toast>>;
/// What a test reads of the page: its buttons, the kept table, the toasts and whether the
/// settings are open.
type Shared = (ViewControl, KeptTable, Toasts, Signal<bool>);
type Cards = (Signal<Option<String>>, Signal<Option<String>>);

thread_local! {
    static WRITES: RefCell<Option<Rc<RecordingWrites>>> = const { RefCell::new(None) };
    static DOOR: RefCell<Option<Door>> = const { RefCell::new(None) };
    static DATA: RefCell<Option<ReviewDataSet>> = const { RefCell::new(None) };
    static PAGE: RefCell<Option<Shared>> = const { RefCell::new(None) };
    /// The table's own doors for the palette, and the rules the Rule Hub was asked for.
    static LINK: RefCell<Option<Signal<Option<TableLink>>>> = const { RefCell::new(None) };
    static HUB_ASKED: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// The sample card on screen, and the one the table asks for.
    static CARDS: RefCell<Option<Cards>> = const { RefCell::new(None) };
    /// Every row the cursor was on, in order.
    static VISITED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static WRITES_OUT: RefCell<Option<WritesOut>> = const { RefCell::new(None) };
    /// What the table offers the stacked view.
    static STACK: RefCell<Option<StackSlot>> = const { RefCell::new(None) };
    /// What the page still has to open: `None` once the way of a door has ended.
    static DOOR_SLOT: RefCell<Option<Signal<Option<Door>>>> = const { RefCell::new(None) };
}

/// The project of the page.
const PROJECT: &str = "p1";

/// The page around the table, as `ScanResults` and the shell provide it. `table-on` stands for
/// the page's buttons: the table is gone while another one is on.
fn app() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    let wanted = DOOR.with(|d| d.borrow().clone());
    let door = use_signal(move || wanted);
    use_context_provider(|| DoorRequest(door));
    DOOR_SLOT.with(|d| *d.borrow_mut() = Some(door));
    let writes = WRITES.with(|w| w.borrow().clone().expect("a write side"));
    use_context_provider(move || ReviewApi {
        reads: Rc::new(FixtureReviewSource::new(
            DATA.with(|d| d.borrow().clone()).expect("the data"),
        )),
        writes,
    });
    let view = use_signal(InspectionView::default);
    let counts = use_signal(ViewCounts::default);
    let queue_rows = use_signal(|| Option::<usize>::None);
    let control = use_context_provider(|| ViewControl {
        view,
        counts,
        queue_rows,
        tree_rows: Signal::new(None),
        totals: Signal::new(None),
    });
    let kept = use_context_provider(KeptTable::new);
    use_effect(move || {
        if let Some(TreeRef::Site { key, .. }) = &kept.state.read().cursor {
            VISITED.with(|v| v.borrow_mut().push(key.clone()));
        }
    });
    let sampled = use_memo(|| Some(dataset_base().engine.cards.len()));
    let settings_open = use_signal(|| false);
    let (card, wanted_card) = (use_signal(|| None), use_signal(|| None));
    CARDS.with(|c| *c.borrow_mut() = Some((card, wanted_card)));
    use_context_provider(|| ReviewPage {
        settings_open,
        sampled: sampled.into(),
        card,
        wanted_card,
    });
    use_context_provider(|| ShownInspection(format!("{PROJECT}\0latest")));
    use_context_provider(|| camerata_ui::review_io::ReviewProject(PROJECT.to_string()));
    let out = use_context_provider(WritesOut::default);
    WRITES_OUT.with(|w| *w.borrow_mut() = Some(out));
    use_context_provider(|| {
        RuleHubDoor(Callback::new(|r: crate::cockpit::scan::RuleHubRequest| {
            HUB_ASKED.with(|h| h.borrow_mut().push((r.repo, r.rule_id)));
        }))
    });
    let link = use_signal(|| None);
    use_context_provider(|| TableBridge(link));
    let stack = use_context_provider(|| StackSlot(Signal::new(None)));
    STACK.with(|s| *s.borrow_mut() = Some(stack));
    LINK.with(|l| *l.borrow_mut() = Some(link));
    let mut on = use_signal(|| true);
    PAGE.with(|p| *p.borrow_mut() = Some((control, kept, toasts, settings_open)));
    let switch = "table-on";
    rsx! {
        button { "data-control": switch, onclick: move |_| on.toggle() }
        if on() {
            TreeHost {}
        }
    }
}

struct Page {
    page: Mounted,
    writes: Rc<RecordingWrites>,
}

impl Page {
    /// The table with its cursor on what `door` opens, every row read.
    async fn on(door: Option<Door>) -> Self {
        Self::over(dataset_base(), door).await
    }

    /// The same, over `data`.
    async fn over(data: ReviewDataSet, door: Option<Door>) -> Self {
        // A press in the first moment of a row that a door has brought decides nothing.
        let first_moment = if door.is_some() { HANDED_OVER_MS } else { 0 };
        let mut this = Self::mount(data, door);
        this.page
            .until("every row read", |h| {
                h.contains("review-shown") && !h.contains("review-feed-progress")
            })
            .await;
        // On a slow machine the rows are all read before the way to the door's row has ended.
        let start = std::time::Instant::now();
        while this.is_on_its_way() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(30),
                "the door never opened"
            );
            this.page.pump(20).await;
        }
        this.page.pump(200 + first_moment).await;
        this
    }

    /// The door's row or group is not in hand yet.
    fn is_on_its_way(&self) -> bool {
        let slot = DOOR_SLOT.with(|d| d.borrow().expect("the page"));
        self.page
            .vdom
            .in_scope(ScopeId::APP, || slot.peek().is_some())
    }

    /// The key of the row in hand.
    fn row_in_hand(&self) -> Option<String> {
        self.state(|s| match &s.cursor {
            Some(TreeRef::Site { key, .. }) => Some(key.clone()),
            _ => None,
        })
    }

    /// The place the prompt over the cards says it is for.
    fn prompt_is_for(&self) -> String {
        let html = self.html();
        let mark = html.find(PROMPT_ABOUT).expect("the prompt says its row");
        let from = mark + html[mark..].find("For ").expect("its words") + "For ".len();
        let to = from + html[from..].find(":</p>").expect("their end");
        html[from..to].to_string()
    }

    fn mount(data: ReviewDataSet, door: Option<Door>) -> Self {
        let writes = Rc::new(RecordingWrites::default());
        WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
        DOOR.with(|d| *d.borrow_mut() = door);
        DATA.with(|d| *d.borrow_mut() = Some(data));
        Self {
            page: Mounted::mount_app(app),
            writes,
        }
    }

    fn state<R>(&self, read: impl FnOnce(&TreeState) -> R) -> R {
        let (_, kept, _, _) = PAGE.with(|p| p.borrow().expect("the page"));
        self.page
            .vdom
            .in_scope(ScopeId::APP, || read(&kept.state.peek()))
    }

    fn toasts(&self) -> String {
        let (_, _, toasts, _) = PAGE.with(|p| p.borrow().expect("the page"));
        self.page.vdom.in_scope(ScopeId::APP, || {
            let all = toasts.peek();
            all.iter()
                .map(|t| t.message.clone())
                .collect::<Vec<_>>()
                .join("\n")
        })
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.page.vdom)
    }

    fn written(&self) -> Vec<Written> {
        self.writes.log.borrow().clone()
    }
}

fn door_to(row: &SiteRow) -> Door {
    Door::Site {
        key: row.site_key.clone(),
        rule_id: row.rule_id.clone(),
        node_id: row.group_path[2].clone(),
    }
}

/// The number on the button or chip marked `attr="value"`.
fn number_on(html: &str, mark: &str) -> usize {
    let at = html.find(mark).unwrap_or_else(|| panic!("no {mark}"));
    let rest = &html[at..];
    let from = rest.find("review-tab-count\">").expect("a number") + "review-tab-count\">".len();
    let digits: String = rest[from..]
        .chars()
        .take_while(|c| *c != '<')
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().expect("a number")
}

/// `(shown, over)` of "N of M rows shown".
fn rows_shown(html: &str) -> (usize, usize) {
    let mark = html
        .find("data-control=\"review-shown\"")
        .expect("the line");
    let from = mark + html[mark..].find('>').expect("its tag") + 1;
    let at = from + html[from..].find(" rows shown").expect("its words");
    let clean = html[from..at].replace(',', "");
    let (shown, over) = clean.split_once(" of ").expect("two numbers");
    (shown.parse().expect("a number"), over.parse().expect("one"))
}

/// The fixture with two critical rows the gate needs a decision on in one group of three rows or
/// more: the data, the group and its rows.
fn group_with_major_rows() -> (ReviewDataSet, String, Vec<SiteRow>) {
    let mut ds = dataset_base();
    let (node, at) = ds
        .node_rows
        .iter()
        .find(|(id, at)| {
            id.starts_with("sub:")
                && (3..=20).contains(&at.len())
                && at.iter().all(|i| {
                    let r = &ds.rows[*i];
                    r.thrown_out_reason.is_none() && r.group_path.last() == Some(*id)
                })
        })
        .map(|(id, at)| (id.clone(), at.clone()))
        .expect("a group of three rows");
    for i in at.iter().take(2) {
        let row = &mut ds.rows[*i];
        row.needs_own_decision = true;
        row.decided_alone = false;
        row.severity = "critical".into();
        row.held = None;
        row.decision = None;
        row.markers.clear();
        if let Some(s) = row.stage2.as_mut() {
            s.outlier_reason = None;
        }
    }
    let rows = at.iter().map(|i| ds.rows[*i].clone()).collect();
    (ds, node, rows)
}

/// found.md 46: one press on a closed group used to raise the prompt at once, and a reason decided
/// critical rows whose text was never on the screen.
#[tokio::test(flavor = "current_thread")]
async fn a_group_button_shows_the_major_rows_first_and_decides_nothing_until_the_next_press() {
    let (data, node, rows) = group_with_major_rows();
    let mut on = Page::over(data, Some(Door::Node { id: node.clone() })).await;
    // The group is closed, as every group is on a table just opened.
    if on.state(|s| s.is_open(&node)) {
        let (_, kept, _, _) = PAGE.with(|p| p.borrow().expect("the page"));
        let mut state = kept.state;
        on.page.vdom.in_scope(ScopeId::APP, || {
            state.write().open.remove(&node);
        });
        on.page.pump(100).await;
    }

    on.page.click(BATCH_DEBT_NOW);
    on.page.pump(400).await;
    let html = on.html();
    assert!(!html.contains("batch-sentence"), "no prompt yet: {html}");
    assert!(on.written().is_empty(), "{:?}", on.written());
    assert!(
        on.toasts().contains("Nothing is decided yet."),
        "{}",
        on.toasts()
    );
    assert!(on.state(|s| s.is_open(&node)), "the group is open now");

    // Now they are on the table: the next press raises the prompt, which names each of them.
    on.page.click(BATCH_DEBT_NOW);
    let html = on
        .page
        .until("the prompt", |h| h.contains("data-control=\"batch-major\""))
        .await;
    for major in rows.iter().filter(|r| r.needs_own_decision) {
        assert!(
            html.contains(&format!("{}:{}", major.path, major.line)),
            "{html}"
        );
    }
    on.page.type_text(PROMPT_REASON, "one plan for all of them");
    on.page.pump(HANDED_OVER_MS + 50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let written = on.written();
    let [Written::Decision(req)] = written.as_slice() else {
        panic!("one decision: {written:?}");
    };
    assert_eq!(req.state, DecisionState::TechDebtNow, "now, not later");
    assert!(matches!(&req.scope, Scope::Node(_)), "{req:?}");
}

/// Every number on a control is the number of rows a press on it shows, and the statuses together
/// are the total.
#[tokio::test(flavor = "current_thread")]
async fn the_number_on_every_status_and_chip_is_the_rows_it_shows() {
    let mut on = Page::on(None).await;
    let html = on.html();
    let mut together = 0;
    let total = rows_shown(&html).1;
    for tab in StateTab::ALL {
        let slug = tab.slug();
        let said = number_on(&html, &format!("data-tab=\"{slug}\""));
        on.page.click(&format!("tab:{slug}"));
        on.page.pump(120).await;
        let (shown, over) = rows_shown(&on.html());
        assert_eq!(said, shown, "the {slug} tab says {said} and shows {shown}");
        assert_eq!(over, total, "the total does not follow the filter");
        if tab != StateTab::All {
            together += said;
        }
    }
    assert_eq!(together, total, "every row is under one status");
    on.page.click("tab:all");
    on.page.pump(120).await;
    // On All, each chip alone.
    let html = on.html();
    for chip in Chip::ALL.into_iter().map(Chip::slug).chain([ENGINE_CHIP]) {
        let said = number_on(&html, &format!("data-chip=\"{chip}\""));
        on.page.click(&format!("chip:{chip}"));
        on.page.pump(200).await;
        assert_eq!(rows_shown(&on.html()).0, said, "the {chip} chip");
        on.page.click(&format!("chip:{chip}"));
        on.page.pump(200).await;
    }
    let said = number_on(&html, &format!("data-control=\"{HELD_SWITCH}\""));
    on.page.click(HELD_SWITCH);
    on.page.pump(120).await;
    assert_eq!(rows_shown(&on.html()).0, said, "the Held switch");
}

/// The page's Queue number is the rows the table is over.
#[tokio::test(flavor = "current_thread")]
async fn the_table_tells_the_page_how_many_rows_it_is_over() {
    let on = Page::on(None).await;
    let (_, over) = rows_shown(&on.html());
    let (control, _, _, _) = PAGE.with(|p| p.borrow().expect("the page"));
    let told = on
        .page
        .vdom
        .in_scope(ScopeId::APP, || *control.queue_rows.peek());
    assert_eq!(told, Some(over));
    // The rows of the whole inspection, as its tree counts them.
    let all = on
        .page
        .vdom
        .in_scope(ScopeId::APP, || *control.tree_rows.peek());
    assert_eq!(all, Some(dataset_base().rows.len()));
}

/// Another button and back: the search, the filters, the open groups and the cursor stay.
#[tokio::test(flavor = "current_thread")]
async fn a_look_at_another_button_and_back_keeps_the_filters_and_the_place() {
    // An escalated row: the filter that is pressed below keeps it on the table.
    let escalated = camerata_api_types::review_view::Marker::Escalated;
    let row = dataset_base()
        .rows
        .iter()
        .find(|r| r.group_path.len() == 3 && r.decision.is_none() && r.markers.contains(&escalated))
        .expect("a row")
        .clone();
    let mut on = Page::on(Some(door_to(&row))).await;
    on.page.click("tab:all");
    on.page.pump(100).await;
    on.page.click("chip:escalated");
    on.page.pump(100).await;
    let before = on.state(|s| (s.view.clone(), s.open.clone(), s.cursor.clone()));
    let shown = rows_shown(&on.html());
    assert!(before.2.is_some(), "the door put the cursor on the row");

    on.page.click("table-on");
    on.page.pump(150).await;
    assert!(!on.html().contains("tree-lane"), "the table is gone");
    on.page.click("table-on");
    on.page.pump(400).await;
    let after = on.state(|s| (s.view.clone(), s.open.clone(), s.cursor.clone()));
    assert_eq!(before, after);
    assert_eq!(rows_shown(&on.html()), shown);
}

/// Escalated is a filter: the line that was on the lane's head is above the table while it is on.
#[tokio::test(flavor = "current_thread")]
async fn the_escalated_filter_draws_the_escalation_line_above_the_table() {
    let mut on = Page::on(None).await;
    assert!(!on.html().contains("data-control=\"escalation-bar\""));
    on.page.click("chip:escalated");
    on.page
        .until("the line", |h| {
            h.contains("data-control=\"escalation-bar\"")
        })
        .await;
    on.page.click("chip:escalated");
    on.page.pump(200).await;
    assert!(!on.html().contains("data-control=\"escalation-bar\""));
}

/// Engine Check is a filter: the sampled rows, with their cards beside the table.
#[tokio::test(flavor = "current_thread")]
async fn the_engine_check_filter_puts_the_cards_beside_the_one_table() {
    let mut on = Page::on(None).await;
    on.page.click(&format!("chip:{ENGINE_CHIP}"));
    let html = on
        .page
        .until("the cards", |h| h.contains("engine-region"))
        .await;
    assert_eq!(html.matches("class=\"review-table").count(), 1, "one table");
    let keys: std::collections::BTreeSet<String> = dataset_base()
        .engine
        .cards
        .iter()
        .map(|c| c.site.site_key.clone())
        .collect();
    let on_it = on
        .state(|s| s.view.engine_check.clone())
        .expect("the filter");
    assert_eq!(*on_it, keys);
}

/// A row decided long ago has the way back, with no undo bar needed. It is one request.
#[tokio::test(flavor = "current_thread")]
async fn a_decided_row_has_move_to_unresolved_and_takes_back_the_record_that_decides_it() {
    let ds = dataset_base();
    let row = ds
        .rows
        .iter()
        .find(|r| r.decision.is_some() && r.thrown_out_reason.is_none() && r.group_path.len() == 3)
        .expect("a decided row")
        .clone();
    let id = row.decision.as_ref().expect("its decision").id.clone();
    let mut on = Page::on(Some(door_to(&row))).await;
    on.page
        .until("the button", |h| h.contains(MOVE_TO_UNRESOLVED))
        .await;
    on.page.click(MOVE_TO_UNRESOLVED);
    on.page.pump(300).await;
    assert_eq!(on.written(), vec![Written::RevokeRow(id)]);
    assert!(
        on.toasts().contains("1 row moved to Unresolved."),
        "{}",
        on.toasts()
    );
}

/// An open row has nothing to take back.
#[tokio::test(flavor = "current_thread")]
async fn an_open_row_has_no_move_to_unresolved() {
    let row = dataset_base()
        .rows
        .iter()
        .find(|r| r.decision.is_none() && r.thrown_out_reason.is_none() && r.group_path.len() == 3)
        .expect("an open row")
        .clone();
    let on = Page::on(Some(door_to(&row))).await;
    let html = on.html();
    assert!(!html.contains(MOVE_TO_UNRESOLVED), "{html}");
    assert!(!html.contains(DEBT_BUCKET), "{html}");
}

/// A group decision can be taken back from the group itself.
#[tokio::test(flavor = "current_thread")]
async fn a_decided_group_can_be_taken_back() {
    let ds = dataset_base();
    let node = ds
        .tree
        .nodes
        .iter()
        .find(|n| n.decision.is_some())
        .expect("a decided group");
    let id = node.decision.as_ref().expect("it is decided").id.clone();
    let mut on = Page::on(Some(Door::Node {
        id: node.id.clone(),
    }))
    .await;
    on.page
        .until("the button", |h| h.contains(GROUP_UNRESOLVED))
        .await;
    on.page.click(GROUP_UNRESOLVED);
    on.page.pump(200).await;
    assert_eq!(on.written(), vec![Written::Revoke(id)]);
}

/// An open row that is alone at its place, with the door to it.
fn open_row(ds: &ReviewDataSet) -> SiteRow {
    ds.rows
        .iter()
        .find(|r| {
            r.decision.is_none()
                && r.stale_decision.is_none()
                && r.thrown_out_reason.is_none()
                && r.place_id.is_empty()
                && r.group_path.len() == 3
        })
        .expect("an open row")
        .clone()
}

const CONFIRM: &str = "site-detail-decide-confirmed";

impl Page {
    /// Another button of the page, and its table back.
    async fn press_another_button(&mut self) {
        self.page.click("table-on");
        self.page.pump(100).await;
        assert!(!self.html().contains("tree-lane"), "the table is gone");
    }

    async fn press_queue(&mut self) {
        self.page.click("table-on");
        self.page.pump(400).await;
    }

    fn kept<R>(&self, read: impl FnOnce(&KeptTable) -> R) -> R {
        let (_, kept, _, _) = PAGE.with(|p| p.borrow().expect("the page"));
        self.page.vdom.in_scope(ScopeId::APP, || read(&kept))
    }

    /// The Undo bar's words.
    fn undo(&self) -> Option<String> {
        self.kept(|k| k.undo.peek().as_ref().map(|u| u.message.clone()))
    }
}

/// Review of PR 1846, must-fix 1. A digit is pressed while the decision on a row is out. The
/// request ended with the table: nothing was decided, or the server had it and the page did not
/// know. It arrives, and on the way back the row is decided and has its Undo.
#[tokio::test(flavor = "current_thread")]
async fn a_row_decision_that_is_out_outlives_the_table() {
    let ds = dataset_base();
    let row = open_row(&ds);
    let mut on = Page::on(Some(door_to(&row))).await;
    on.writes.held_back.set(true);
    on.page.click(CONFIRM);
    on.page.pump(50).await;
    on.press_another_button().await;
    on.writes.held_back.set(false);
    on.page.pump(200).await;
    let written = on.written();
    let [Written::Decision(req)] = written.as_slice() else {
        panic!("one decision: {written:?}");
    };
    assert_eq!(req.key, row.site_key);
    assert_eq!(on.undo().as_deref(), Some("1 row confirmed."));
    let decided = on.state(|s| {
        let read = s.site(&row.group_path[2], &row.site_key);
        read.and_then(|r| r.decision.clone()).map(|d| d.state)
    });
    assert_eq!(decided, Some(DecisionState::Confirmed));
    on.press_queue().await;
    assert!(
        on.html().contains("data-control=\"tree-undo\""),
        "its Undo is there"
    );
}

/// The same for a decision that is refused while another list is on: the reviewer is told, with
/// the row it was about.
#[tokio::test(flavor = "current_thread")]
async fn a_refusal_that_comes_after_the_table_has_gone_names_its_row() {
    let ds = dataset_base();
    let row = open_row(&ds);
    let mut on = Page::on(Some(door_to(&row))).await;
    *on.writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
    on.writes.held_back.set(true);
    on.page.click(CONFIRM);
    on.page.pump(50).await;
    on.press_another_button().await;
    on.writes.held_back.set(false);
    on.page.pump(200).await;
    let said = format!("{}:{}: The project is locked.", row.path, row.line);
    assert!(on.toasts().contains(&said), "{}", on.toasts());
}

/// The same for a decision on a group. Its prompt came back open after the decision was stored,
/// and a second Commit stored it again.
#[tokio::test(flavor = "current_thread")]
async fn a_group_decision_that_is_out_outlives_the_table_and_closes_its_prompt() {
    let (mut on, node) = with_a_group_prompt().await;
    on.writes.held_back.set(true);
    on.page.click(PROMPT_COMMIT);
    on.page.pump(50).await;
    on.press_another_button().await;
    on.writes.held_back.set(false);
    on.page.pump(200).await;
    assert_eq!(on.written().len(), 1, "{:?}", on.written());
    assert!(on.undo().is_some(), "the page has its Undo");
    assert!(on.kept(|k| k.prompt.peek().is_none()), "{node} is decided");
    on.press_queue().await;
    assert!(!on.html().contains("batch-sentence"), "no prompt again");
}

/// A group prompt that was open when another button was pressed is open on the way back, with the
/// reason typed so far.
#[tokio::test(flavor = "current_thread")]
async fn a_group_prompt_is_still_there_after_another_button_and_back() {
    let (mut on, _) = with_a_group_prompt().await;
    on.press_another_button().await;
    on.press_queue().await;
    let html = on.html();
    assert!(html.contains("batch-sentence"), "{html}");
    assert!(html.contains("one plan for all of them"), "{html}");
    on.page.pump(HANDED_OVER_MS + 50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    assert_eq!(on.written().len(), 1);
}

/// Enter pressed twice on a slow server wrote the decision twice, and Undo took back the second.
#[tokio::test(flavor = "current_thread")]
async fn a_group_decision_is_sent_once_however_often_enter_is_pressed() {
    let (mut on, _) = with_a_group_prompt().await;
    on.writes.held_back.set(true);
    for _ in 0..3 {
        on.page.click(PROMPT_COMMIT);
        on.page.pump(20).await;
    }
    on.writes.held_back.set(false);
    on.page.pump(200).await;
    assert_eq!(on.written().len(), 1, "{:?}", on.written());
}

/// No answer to a group decision: the prompt stays with its reason, says that it is not known, and
/// a second Commit is possible.
#[tokio::test(flavor = "current_thread")]
async fn a_group_decision_without_an_answer_keeps_its_prompt_and_says_so() {
    let (mut on, _) = with_a_group_prompt().await;
    on.writes.away.set(true);
    on.page.click(PROMPT_COMMIT);
    let html = on
        .page
        .until("the words", |h| h.contains("It is not known whether"))
        .await;
    assert!(html.contains("one plan for all of them"), "{html}");
    on.writes.away.set(false);
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    assert_eq!(on.written().len(), 1);
    assert!(!on.html().contains("batch-sentence"));
}

/// The prompt of a group decision, open with a reason typed.
async fn with_a_group_prompt() -> (Page, String) {
    let (data, node, _) = group_with_major_rows();
    let mut on = Page::over(data, Some(Door::Node { id: node.clone() })).await;
    for _ in 0..2 {
        if !on.html().contains("batch-sentence") {
            on.page.click(BATCH_DEBT_NOW);
            on.page.pump(400).await;
        }
    }
    assert!(on.html().contains("batch-sentence"), "{}", on.toasts());
    on.page.type_text(PROMPT_REASON, "one plan for all of them");
    on.page.pump(HANDED_OVER_MS + 50).await;
    (on, node)
}

/// Review of PR 1846, must-fix 3: in Flat and in Critical first a group was decided at the first
/// press, with its rows somewhere in the list. Such a list shows no group, so none is in hand and
/// its pane has no button to press (tester, 26 December, points 7 and 12).
#[tokio::test(flavor = "current_thread")]
async fn in_an_order_without_groups_no_group_can_be_decided() {
    for order in [ReviewOrder::Flat, ReviewOrder::CriticalFirst] {
        let (data, node, _) = group_with_major_rows();
        let mut on = Page::over(data, Some(Door::Node { id: node.clone() })).await;
        let mut state = on.kept(|k| k.state);
        on.page.vdom.in_scope(ScopeId::APP, || {
            let mut s = state.write();
            s.order = order;
            s.cursor = Some(TreeRef::Node(node.clone()));
        });
        on.page.pump(200).await;
        assert!(!on.html().contains(BATCH_DEBT_NOW), "{order:?}");
        let table = *on.page.keyed_regions().first().expect("the table");
        for key in ["c", "t", "i", "f"] {
            on.page.press_key(table, Key::Character(key.to_string()));
            on.page.pump(200).await;
            assert!(!on.html().contains("batch-sentence"), "{order:?} {key}");
        }
        assert!(on.written().is_empty());
        assert!(on.state(|s| s.order == order), "the order stays");
    }
}

/// A group decision over a critical row that keeps the reviewer's own decision: the bar that offers
/// to replace it names the row, and pressing it with no answer from the server says that it is not
/// known whether it was done and has the table read again.
#[tokio::test(flavor = "current_thread")]
async fn apply_to_them_too_names_the_critical_rows_and_says_when_nobody_answered() {
    let (mut on, rows) = with_an_apply_offer().await;
    on.page.click(super::OFFER_APPLY_KEPT_ID);
    let html = on
        .page
        .until("the names", |h| h.contains("tree-kept-names"))
        .await;
    let offer = &html[html.find("tree-kept-offer").expect("the offer")..];
    let offer = &offer[..offer.find("review-lane-body").unwrap_or(offer.len())];
    let named = format!("{} at {}:{}", rows[0].rule_id, rows[0].path, rows[0].line);
    assert!(offer.contains(&named), "{named}: {offer}");

    let read = on.kept(|k| *k.reads.peek());
    on.writes.away.set(true);
    on.page.click(super::OFFER_APPLY_NAMED_ID);
    on.said_unknown_and_read_again(read).await;
}

/// Third look at #1713, Later 3. The server refuses **Apply to them too** because a row became more
/// severe since. The reviewer is told, and the table is read again: it would go on showing the old
/// severity, and the same press would be refused for ever.
#[tokio::test(flavor = "current_thread")]
async fn after_a_refused_apply_to_them_too_the_table_is_read_again() {
    use camerata_api_types::decisions::{is_members_changed, MEMBERS_CHANGED_FRAGMENT};
    let (mut on, _) = with_an_apply_offer().await;
    let refusal =
        format!("How severe a row is {MEMBERS_CHANGED_FRAGMENT}: src/a.rs:4 is high now.");
    assert!(is_members_changed(&refusal));
    *on.writes.refuse.borrow_mut() = Some(refusal.clone());
    let read = on.kept(|k| *k.reads.peek());
    on.page.click(super::OFFER_APPLY_KEPT_ID);
    on.page
        .until("the names", |h| h.contains("tree-kept-names"))
        .await;
    on.page.click(super::OFFER_APPLY_NAMED_ID);
    on.page.pump(100).await;
    assert!(on.toasts().contains(&refusal), "{}", on.toasts());
    on.read_again_after(read).await;
}

/// A group decision is stored, and the bar offers to replace the reviewer's own decision on a
/// critical row of the group. With the major rows of the group.
async fn with_an_apply_offer() -> (Page, Vec<SiteRow>) {
    let (mut data, node, rows) = group_with_major_rows();
    let own = data.rows.iter().find_map(|r| r.decision.clone());
    let mut own = own.expect("a decided row");
    own.scope = Scope::Site;
    own.inherited_from = None;
    own.state = DecisionState::FalsePositive;
    let kept = data
        .rows
        .iter_mut()
        .find(|r| r.site_key == rows[0].site_key)
        .expect("the row");
    kept.decision = Some(own);
    kept.decided_alone = true;
    let mut on = Page::over(data, Some(Door::Node { id: node })).await;
    for _ in 0..2 {
        if !on.html().contains("batch-sentence") {
            on.page.click(BATCH_DEBT_NOW);
            on.page.pump(400).await;
        }
    }
    on.page.type_text(PROMPT_REASON, "one plan for all of them");
    on.page.pump(HANDED_OVER_MS + 50).await;
    *on.writes.kept_own.borrow_mut() = vec![rows[0].site_key.clone()];
    on.page.click(PROMPT_COMMIT);
    on.page
        .until("the offer", |h| h.contains("tree-kept-offer"))
        .await;
    (on, rows)
}

impl Page {
    /// The write had no answer: the reviewer is told, and the tree is read again after `read`.
    async fn said_unknown_and_read_again(&mut self, read: u32) {
        self.page.pump(100).await;
        assert!(
            self.toasts().contains("It is not known whether"),
            "{}",
            self.toasts()
        );
        self.read_again_after(read).await;
    }

    async fn read_again_after(&mut self, read: u32) {
        for _ in 0..100 {
            if self.kept(|k| *k.reads.peek()) > read {
                return;
            }
            self.page.pump(50).await;
        }
        panic!("the table was not read again");
    }
}

/// The Undo of a group decision got no answer. The bar is spent, and the reviewer is told that it
/// is not known.
#[tokio::test(flavor = "current_thread")]
async fn an_undo_without_an_answer_says_so_and_has_the_table_read_again() {
    let (mut on, _) = with_a_group_prompt().await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(300).await;
    let read = on.kept(|k| *k.reads.peek());
    on.writes.away.set(true);
    on.page.click(super::UNDO_CONTROL);
    on.said_unknown_and_read_again(read).await;
}

/// The same for "Take the group decision back".
#[tokio::test(flavor = "current_thread")]
async fn a_group_taken_back_without_an_answer_says_so_and_has_the_table_read_again() {
    let ds = dataset_base();
    let node = ds.tree.nodes.iter().find(|n| n.decision.is_some());
    let id = node.expect("a decided group").id.clone();
    let mut on = Page::on(Some(Door::Node { id })).await;
    on.page
        .until("the button", |h| h.contains(GROUP_UNRESOLVED))
        .await;
    let read = on.kept(|k| *k.reads.peek());
    on.writes.away.set(true);
    on.page.click(GROUP_UNRESOLVED);
    on.said_unknown_and_read_again(read).await;
}

/// While a decision of a group is on its way, another decision for it is not lost without a word.
#[tokio::test(flavor = "current_thread")]
async fn another_decision_for_a_group_that_is_being_saved_says_that_the_first_one_is_out() {
    let (mut on, _) = with_a_group_prompt().await;
    on.writes.held_back.set(true);
    on.page.click(PROMPT_COMMIT);
    on.page.pump(50).await;
    on.page.type_text(PROMPT_REASON, "another reason");
    on.page.pump(50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(50).await;
    let still = "This group is still being saved as";
    assert!(on.toasts().contains(still), "{}", on.toasts());
    on.writes.held_back.set(false);
    on.page.pump(200).await;
    assert_eq!(on.written().len(), 1);
}

/// Key `1` is pressed in the page's buttons: the table takes the keyboard as soon as it is there.
#[tokio::test(flavor = "current_thread")]
async fn the_table_takes_the_keyboard_after_a_press_on_its_digit() {
    let mut on = Page::on(None).await;
    on.press_another_button().await;
    let kept = on.kept(|k| *k);
    on.page.vdom.in_scope(ScopeId::APP, || {
        let mut wants = kept.wants_keyboard;
        wants.set(true);
    });
    on.page.pump(50).await;
    assert!(on.kept(|k| *k.wants_keyboard.peek()), "no table yet");
    on.press_queue().await;
    assert!(!on.kept(|k| *k.wants_keyboard.peek()), "it has it");
}

/// The fix beside the table is the one of the row the cursor is on.
#[tokio::test(flavor = "current_thread")]
async fn the_fix_beside_the_table_is_the_one_of_the_row_in_focus() {
    let mut data = dataset_base();
    let first = open_row(&data);
    let second = data
        .rows
        .iter()
        .find(|r| {
            r.decision.is_none()
                && r.thrown_out_reason.is_none()
                && r.place_id.is_empty()
                && r.group_path.len() == 3
                && r.site_key != first.site_key
        })
        .expect("another open row")
        .clone();
    for (key, fix) in [
        (&first.site_key, "Bind the first value."),
        (&second.site_key, "Quote the second name."),
    ] {
        let row = data.rows.iter_mut().find(|r| r.site_key == *key);
        row.expect("the row").fix = fix.to_string();
    }
    let mut on = Page::over(data, Some(door_to(&first))).await;
    for (row, own, other) in [
        (&first, "Bind the first value.", "Quote the second name."),
        (&second, "Quote the second name.", "Bind the first value."),
        (&first, "Bind the first value.", "Quote the second name."),
    ] {
        super::go_to_row(
            &on.page.vdom,
            &row.site_key,
            &row.rule_id,
            &row.group_path[2],
        );
        let html = on
            .page
            .until("the fix of the row", |h| h.contains(own))
            .await;
        assert!(!html.contains(other), "{html}");
    }
}

/// A card of the Engine Check beside the table.
async fn with_an_engine_card() -> Page {
    use crate::cockpit::engine_check::ENGINE_NO;
    let mut data = dataset_base();
    for card in &mut data.engine.cards {
        card.verdict = None;
    }
    let mut on = Page::over(data, None).await;
    on.page.click(&format!("chip:{ENGINE_CHIP}"));
    on.page.until("the card", |h| h.contains(ENGINE_NO)).await;
    on
}

impl Page {
    /// Whether a write is out that an export has to wait for.
    fn is_writing(&self) -> bool {
        WRITES_OUT.with(|w| w.borrow().as_ref().expect("the page").any(PROJECT))
    }
}

/// Third look at PR 1846, the must-fix: a digit pressed right after Commit took the cards off the
/// page and ended their task, so the correction was stored without the No it belongs to.
#[tokio::test(flavor = "current_thread")]
async fn a_correction_that_is_out_outlives_the_card_and_stores_its_no() {
    use crate::cockpit::engine_check::{ENGINE_COMMIT, ENGINE_NO, ENGINE_REASON};
    let mut on = with_an_engine_card().await;
    on.page.click(ENGINE_NO);
    on.page.pump(100).await;
    on.page.click("engine-wrong-1");
    on.page.pump(100).await;
    on.page.type_text(ENGINE_REASON, "the policy is on a view");
    on.page.pump(50).await;
    on.writes.held_back.set(true);
    on.page.click(ENGINE_COMMIT);
    on.page.pump(50).await;
    assert!(on.is_writing(), "an export waits for it");
    on.press_another_button().await;
    assert_eq!(on.written().len(), 1, "the No has not been sent yet");
    assert!(on.is_writing(), "also without the card");
    on.writes.held_back.set(false);
    on.page.pump(200).await;
    let written = on.written();
    let [Written::Decision(req), Written::EngineVerdict(key, answer)] = written.as_slice() else {
        panic!("the correction and its No: {written:?}");
    };
    assert_eq!(&req.key, key);
    assert!(!answer.right && answer.correction.is_some(), "{answer:?}");
    assert!(!on.is_writing());
}

/// A Yes and a No that are refused after the card has gone: the reviewer is told, with the place.
#[tokio::test(flavor = "current_thread")]
async fn an_engine_check_answer_refused_after_the_card_has_gone_is_said() {
    use crate::cockpit::engine_check::{ENGINE_LEAVE, ENGINE_NO, ENGINE_YES};
    for yes in [true, false] {
        let mut on = with_an_engine_card().await;
        *on.writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
        on.writes.held_back.set(true);
        if yes {
            on.page.click(ENGINE_YES);
        } else {
            on.page.click(ENGINE_NO);
            on.page.pump(100).await;
            on.page.click("engine-wrong-1");
            on.page.pump(100).await;
            on.page.click(ENGINE_LEAVE);
        }
        on.page.pump(50).await;
        assert!(on.is_writing());
        on.press_another_button().await;
        on.writes.held_back.set(false);
        on.page.pump(200).await;
        let said = on.toasts();
        assert!(
            said.contains("Engine Check, ") && said.contains(": The project is locked."),
            "yes {yes}: {said}"
        );
        assert!(!on.is_writing());
    }
}

/// The text of a group got no answer. It may be stored: the prompt says that it is not known, keeps
/// what was typed, and an export waits until the table was read again.
#[tokio::test(flavor = "current_thread")]
async fn a_text_without_an_answer_says_so_and_has_the_table_read_again() {
    use super::PROMPT_TEXT;
    let (_, node, _) = group_with_major_rows();
    let mut on = Page::on(Some(Door::Node { id: node })).await;
    for region in on.page.keyed_regions() {
        // Once for the edits of the group, once more for its summary.
        on.page.press_key(region, Key::Character("e".to_string()));
        on.page.press_key(region, Key::Character("e".to_string()));
        on.page.pump(100).await;
        if on.html().contains(PROMPT_TEXT) {
            break;
        }
    }
    on.page.type_text(PROMPT_TEXT, "Both read the same table.");
    on.page.type_text(PROMPT_REASON, "it named another rule");
    on.page.pump(50).await;
    let read = on.kept(|k| *k.reads.peek());
    on.writes.away.set(true);
    on.page.click(PROMPT_COMMIT);
    let html = on
        .page
        .until("not known", |h| h.contains("It is not known whether"))
        .await;
    assert!(html.contains("Both read the same table."), "{html}");
    assert!(on.is_writing(), "an export waits");
    for _ in 0..100 {
        if on.kept(|k| *k.reads.peek()) > read && !on.is_writing() {
            return;
        }
        on.page.pump(50).await;
    }
    panic!("the table was not read again");
}

/// The server says no to an Undo. "Not stored, not in an export" is what it says of a decision:
/// here there is one, and it counts.
#[tokio::test(flavor = "current_thread")]
async fn a_refused_undo_says_that_the_earlier_decision_stands() {
    let row = open_row(&dataset_base());
    let mut on = Page::on(Some(door_to(&row))).await;
    on.page.click(CONFIRM);
    on.page.pump(200).await;
    *on.writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
    on.page.click(super::UNDO_CONTROL);
    on.page.pump(200).await;
    let said = "The undo was refused: The project is locked. The earlier decision still stands";
    assert!(on.toasts().contains(said), "{}", on.toasts());
}

/// An open row that the engine's sample has.
fn an_open_row_of_the_sample() -> SiteRow {
    let ds = dataset_base();
    let sampled: Vec<&String> = ds.engine.cards.iter().map(|c| &c.site.site_key).collect();
    ds.rows
        .iter()
        .find(|r| {
            sampled.contains(&&r.site_key)
                && r.decision.is_none()
                && r.thrown_out_reason.is_none()
                && r.carries.is_empty()
                && r.group_path.len() == 3
        })
        .expect("an open row of the sample")
        .clone()
}

/// The page on an open row of the engine's sample with the Engine Check cards beside the table, and
/// the prompt of `I` (Ignored, which needs a reason) for that row.
async fn with_a_prompt_over_the_cards() -> (Page, SiteRow) {
    let row = an_open_row_of_the_sample();
    let mut on = Page::on(Some(door_to(&row))).await;
    on.page.click(&format!("chip:{ENGINE_CHIP}"));
    on.page
        .until("the cards", |h| h.contains("engine-region"))
        .await;
    assert!(!on.html().contains("queue-reason-prompt"));
    assert_eq!(on.row_in_hand().as_ref(), Some(&row.site_key));
    for region in on.page.keyed_regions() {
        on.page.press_key(region, Key::Character("i".to_string()));
        on.page.pump(100).await;
        if on.html().contains(PROMPT_ABOUT) {
            break;
        }
    }
    on.page
        .until("the prompt", |h| h.contains(PROMPT_ABOUT))
        .await;
    (on, row)
}

/// The Engine Check opens on its first card, and the table asks for the card of the row in hand.
/// In between the first card took the table's cursor along, so the next key decided another row.
#[tokio::test(flavor = "current_thread")]
async fn the_row_in_hand_stays_when_the_engine_check_cards_come_on() {
    let row = an_open_row_of_the_sample();
    let mut on = Page::on(Some(door_to(&row))).await;
    VISITED.with(|v| v.borrow_mut().clear());
    for press in 0..12 {
        on.page.click(&format!("chip:{ENGINE_CHIP}"));
        for _ in 0..10 {
            on.page.pump(20).await;
            assert_eq!(
                on.row_in_hand().as_ref(),
                Some(&row.site_key),
                "press {press}"
            );
        }
        let cards = on.html().contains("engine-region");
        assert_eq!(cards, press % 2 == 0, "press {press}");
        if cards {
            let (card, wanted) = CARDS.with(|c| c.borrow().expect("the page"));
            on.page.vdom.in_scope(ScopeId::APP, || {
                assert_eq!(card.peek().as_ref(), Some(&row.site_key), "press {press}");
                assert_eq!(*wanted.peek(), None, "press {press}");
            });
        }
    }
    // Not for an instant either: a key pressed in it is for the other row.
    let others: Vec<String> = VISITED.with(|v| {
        let all = v.borrow();
        all.iter()
            .filter(|k| **k != row.site_key)
            .cloned()
            .collect()
    });
    assert!(others.is_empty(), "the cursor went to {others:?}");
}

/// Review of PR 1846, must-fix 2: with the Engine Check cards in the side pane a key opened a
/// prompt that nobody saw, and the next Enter decided. The prompt is above the cards, with the
/// row it is for.
#[tokio::test(flavor = "current_thread")]
async fn a_prompt_is_above_the_engine_check_cards_with_the_row_it_is_for() {
    let (mut on, row) = with_a_prompt_over_the_cards().await;
    let html = on.html();
    assert!(html.contains("engine-region"), "the cards stay: {html}");
    assert!(html.find(PROMPT_ABOUT) < html.find("engine-region"));
    assert_eq!(on.prompt_is_for(), format!("{}:{}", row.path, row.line));
    on.page.type_text(PROMPT_REASON, "a generated file");
    on.page.pump(50).await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let written = on.written();
    let [Written::Decision(req)] = written.as_slice() else {
        panic!("one decision: {written:?}");
    };
    assert_eq!(req.key, row.site_key);
    assert_eq!(req.state, DecisionState::Ignored);
}

/// Another row comes into hand while the prompt is open: the prompt goes on naming the row it was
/// opened for, and that row is the one it decides.
#[tokio::test(flavor = "current_thread")]
async fn a_prompt_decides_the_row_it_names_also_when_another_row_comes_into_hand() {
    let (mut on, row) = with_a_prompt_over_the_cards().await;
    let place = format!("{}:{}", row.path, row.line);
    let other = dataset_base()
        .rows
        .iter()
        .find(|r| {
            r.site_key != row.site_key && r.group_path.len() == 3 && r.thrown_out_reason.is_none()
        })
        .expect("another row")
        .clone();
    let (_, kept, _, _) = PAGE.with(|p| p.borrow().expect("the page"));
    let mut state = kept.state;
    on.page.vdom.in_scope(ScopeId::APP, || {
        state.write().cursor = Some(TreeRef::Site {
            node: other.group_path[2].clone(),
            key: other.site_key.clone(),
        });
    });
    on.page.pump(200).await;
    assert_eq!(on.row_in_hand().as_ref(), Some(&other.site_key));
    assert_eq!(on.prompt_is_for(), place);
    on.page.type_text(PROMPT_REASON, "a generated file");
    on.page.pump(50).await;
    assert_eq!(on.prompt_is_for(), place);
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let written = on.written();
    let [Written::Decision(req)] = written.as_slice() else {
        panic!("one decision: {written:?}");
    };
    assert_eq!(req.key, row.site_key);
}

/// An open inspection with no finding said "No inspection to review. Run an inspection or open a
/// saved one."
#[tokio::test(flavor = "current_thread")]
async fn an_open_inspection_with_no_rows_does_not_say_that_there_is_none() {
    let mut data = dataset_base();
    data.tree.nodes.clear();
    data.node_rows.clear();
    data.rows.clear();
    let mut on = Page::mount(data, None);
    let html = on
        .page
        .until("the words", |h| {
            h.contains("This inspection has no findings to review.")
        })
        .await;
    assert!(!html.contains("No inspection to review"), "{html}");
}

/// The numbers over the table are counted once for every change of the rows or the view: a move of
/// the cursor counts nothing again.
#[tokio::test(flavor = "current_thread")]
async fn a_move_of_the_cursor_leaves_the_rows_stamp_as_it_was() {
    let on = Page::on(None).await;
    let before = on.state(|s| s.loaded.stamp());
    let index = std::rc::Rc::new(camerata_ui_core::tree::state::TreeIndex::new(
        &dataset_base().tree,
    ));
    let mut state = on.kept(|k| k.state);
    on.page.vdom.in_scope(ScopeId::APP, || {
        for _ in 0..5 {
            state
                .write()
                .move_cursor(&index, camerata_ui_core::triage::FocusMove::Down);
        }
    });
    assert_eq!(on.state(|s| s.loaded.stamp()), before);
}

/// #1007: the undo bar of a group decision says how many of its rows replaced an earlier decision.
#[tokio::test(flavor = "current_thread")]
async fn a_group_decision_says_how_many_rows_replace_an_earlier_decision() {
    let (mut on, _) = with_a_group_prompt().await;
    *on.writes.replaced.borrow_mut() = 2;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let words = on.undo().expect("the undo bar");
    assert!(
        words.contains("2 of them replace an earlier decision."),
        "{words}"
    );
}

/// #1713: the way back is one request for everything on the row, so it cannot stop halfway, and a
/// decision made elsewhere since is not taken back with the rest. A refusal says why.
#[tokio::test(flavor = "current_thread")]
async fn a_way_back_is_one_request_for_the_whole_row_and_says_why_it_was_refused() {
    let ds = dataset_base();
    let decided = |r: &&SiteRow| r.decision.is_some() && r.thrown_out_reason.is_none();
    let row = ds.rows.iter().find(decided).expect("a decided row");
    let id = row.decision.as_ref().expect("its decision").id.clone();
    let writes = RecordingWrites::default();
    let done = super::page::back_to_unresolved(&writes, row).await;
    assert!(done.is_ok());
    assert_eq!(*writes.log.borrow(), vec![Written::RevokeRow(id)]);

    *writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
    let refused = super::page::back_to_unresolved(&writes, row).await;
    assert_eq!(refused.unwrap_err().message, "The project is locked.");
    assert_eq!(writes.log.borrow().len(), 1);
}

/// Another inspection is opened while a search and a prompt are on: neither is about its rows.
#[tokio::test(flavor = "current_thread")]
async fn another_inspection_starts_with_no_filter_and_no_prompt_of_the_one_before() {
    let (on, _) = with_a_group_prompt().await;
    let kept = on.kept(|k| *k);
    on.page.vdom.in_scope(ScopeId::APP, || {
        let mut state = kept.state;
        state.write().view.query = "secret".to_string();
        let (mut left_open, mut last_look) = (kept.left_open, kept.last_look);
        left_open.set(Some(camerata_ui_core::tree::left_open::LeftOpen {
            node: "sub:A/0".to_string(),
            key: "a".to_string(),
            rule_id: "A-1".to_string(),
            place: "a.ts:1".to_string(),
            count: 1,
        }));
        last_look.set(Some(Default::default()));
        kept.take_up("p1\0another", None);
    });
    assert!(on.kept(|k| k.prompt.peek().is_none() && k.undo.peek().is_none()));
    assert!(on.kept(|k| k.left_open.peek().is_none() && k.last_look.peek().is_none()));
    assert!(on.state(|s| s.view.is_default() && s.open.is_empty()));
}

/// The words of the empty table with `narrow` on.
async fn empty_words(
    data: ReviewDataSet,
    words: &str,
    narrow: impl FnOnce(&mut ViewState),
) -> String {
    let mut on = Page::over(data, None).await;
    let mut state = on.kept(|k| k.state);
    on.page.vdom.in_scope(ScopeId::APP, || {
        narrow(&mut state.write().view);
    });
    // The number changes first and the table one draw later, so it is the table that is waited for.
    on.page
        .until("no row", |h| {
            h.contains("review-shown") && rows_shown(h).0 == 0 && h.contains(words)
        })
        .await
}

/// The filters take the rows out before the table holds them, so it said "Nothing to show here
/// yet." for a search without a hit and for Unresolved when all is decided.
#[tokio::test(flavor = "current_thread")]
async fn a_filter_that_lets_no_row_through_says_so() {
    let no_match = "No rows match the current filter.";
    let not_yet = "Nothing to show here yet.";

    let html = empty_words(dataset_base(), no_match, |v| v.query = "zzqqxx".to_string()).await;
    assert!(html.contains(no_match) && !html.contains(not_yet), "{html}");

    let mut decided = dataset_base();
    let decision = decided
        .rows
        .iter()
        .find_map(|r| {
            r.decision
                .clone()
                .filter(|d| d.state == DecisionState::Confirmed)
        })
        .expect("a confirmed row");
    for row in &mut decided.rows {
        row.decision = Some(decision.clone());
    }
    let html = empty_words(decided, no_match, |v| v.tab = StateTab::Unresolved).await;
    assert!(html.contains(no_match) && !html.contains(not_yet), "{html}");
}

/// A click on the arrow of the group `node`, as the table takes it, and `beside` in the moment
/// before the page draws again.
async fn click_arrow(on: &mut Page, node: &str, beside: impl FnOnce(&mut TreeState)) {
    let table =
        super::review_table::TEST_HANDLE.with(|h| h.borrow().expect("the table stored its handle"));
    let key = super::review_table::group_key_of(&TreeIndex::new(&dataset_base().tree), node);
    let mut state = on.kept(|k| k.state);
    on.page.vdom.in_scope(ScopeId::APP, || {
        table.toggle_group(key);
        beside(&mut state.write());
    });
    on.page.pump(200).await;
}

/// Two areas with rows and no door to them: both are shut.
async fn two_shut_areas() -> (Page, [String; 2]) {
    let on = Page::on(None).await;
    let index = TreeIndex::new(&dataset_base().tree);
    let areas: Vec<String> = index.roots().map(|n| n.id.clone()).take(2).collect();
    let areas: [String; 2] = areas.try_into().expect("two areas");
    assert!(on.state(|s| areas.iter().all(|a| !s.is_open(a))));
    (on, areas)
}

/// Which of `areas` are open in the tree, and which the table draws open.
fn open_in_both(on: &Page, areas: &[String; 2]) -> [(bool, bool); 2] {
    let index = TreeIndex::new(&dataset_base().tree);
    let table =
        super::review_table::TEST_HANDLE.with(|h| h.borrow().expect("the table stored its handle"));
    let shut = on.page.vdom.in_scope(ScopeId::APP, || {
        table.signal().peek().collapsed_groups.clone()
    });
    areas.each_ref().map(|a| {
        let key = super::review_table::group_key_of(&index, a);
        (on.state(|s| s.is_open(a)), !shut.contains(&key))
    })
}

/// Two quick clicks on two groups: the rows the first one asked for arrive in the moment of the
/// second. Bringing the new rows in shut the second group again.
#[tokio::test(flavor = "current_thread")]
async fn a_group_clicked_in_the_moment_rows_arrive_stays_open() {
    let (mut on, areas) = two_shut_areas().await;
    let index = TreeIndex::new(&dataset_base().tree);
    let late = index.subgroups_under(&areas[0]).remove(0);
    let mut rows = None;
    click_arrow(&mut on, &areas[0], |s| rows = s.loaded.remove(&late)).await;
    let rows = rows.expect("the rows of the first area's group");
    assert_eq!(open_in_both(&on, &areas), [(true, true), (false, false)]);

    click_arrow(&mut on, &areas[1], |s| {
        s.loaded.insert(late, rows);
    })
    .await;
    assert_eq!(open_in_both(&on, &areas), [(true, true); 2]);
}

/// A key opens a group in the moment a click opens another: neither takes the other back.
#[tokio::test(flavor = "current_thread")]
async fn a_group_opened_by_a_key_in_the_moment_of_a_click_stays_open() {
    let (mut on, areas) = two_shut_areas().await;
    let by_key = areas[0].clone();
    click_arrow(&mut on, &areas[1], |s| {
        s.open.insert(by_key);
    })
    .await;
    assert_eq!(open_in_both(&on, &areas), [(true, true); 2]);
}

/// The checked cards of the stacked view, decided twice while the first decision is being saved.
#[tokio::test(flavor = "current_thread")]
async fn the_stacked_views_decision_is_sent_once_however_often_it_is_pressed() {
    use camerata_ui_core::triage::TriageState;
    let row = open_row(&dataset_base());
    let mut on = Page::on(None).await;
    let link = STACK.with(|s| s.borrow().expect("the page"));
    let link = on
        .page
        .vdom
        .in_scope(ScopeId::APP, || link.0.peek().clone())
        .expect("the table's rows for the stacked view");
    let rows = vec![camerata_ui_core::edits::bridge::finding_view_of(&row)];
    on.writes.held_back.set(true);
    for _ in 0..2 {
        let press = (rows.clone(), TriageState::Confirmed, String::new());
        on.page
            .vdom
            .in_scope(ScopeId::APP, || link.on_dispose.call(press));
        on.page.pump(50).await;
    }
    on.writes.held_back.set(false);
    on.page.pump(200).await;
    assert_eq!(on.written().len(), 1, "{:?}", on.written());
}
