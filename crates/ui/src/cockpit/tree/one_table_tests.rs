//! The one table on the Inspection page (#1624, #1592): the real `TreeHost` with what the page
//! shares with it. A group button never decides a critical, high or unsure row that was not on the
//! table; the lanes that were tabs are filters; a decided row can go back.

use std::cell::RefCell;
use std::rc::Rc;

use camerata_api_types::decisions::{DecisionState, Scope};
use camerata_api_types::review_view::SiteRow;
use camerata_ui::review_io::{RecordingWrites, ReviewApi, Written};
use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::inspection_views::{InspectionView, ViewCounts};
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::tree::state::TreeState;
use camerata_ui_core::tree::views::{Chip, StateTab};
use dioxus::prelude::*;

use super::super::one_table::{KeptTable, ReviewPage, ViewControl};
use super::super::review_shell::ShownInspection;
use super::{DoorRequest, ShellRefresh, TreeHost, BATCH_DEBT_NOW, GROUP_UNRESOLVED};
use crate::click_harness::Mounted;
use crate::cockpit::site_detail::{DEBT_BUCKET, MOVE_TO_UNRESOLVED};

type Toasts = Signal<Vec<crate::toast::Toast>>;

thread_local! {
    static WRITES: RefCell<Option<Rc<RecordingWrites>>> = const { RefCell::new(None) };
    static DOOR: RefCell<Option<Door>> = const { RefCell::new(None) };
    static PAGE: RefCell<Option<(ViewControl, KeptTable, Toasts, Signal<bool>)>> =
        const { RefCell::new(None) };
}

/// The page around the table, as `ScanResults` and the shell provide it. `table-on` stands for
/// the page's buttons: the table is gone while another one is on.
fn app() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    let wanted = DOOR.with(|d| d.borrow().clone());
    let door = use_signal(move || wanted);
    use_context_provider(|| DoorRequest(door));
    let writes = WRITES.with(|w| w.borrow().clone().expect("a write side"));
    use_context_provider(move || ReviewApi {
        reads: Rc::new(FixtureReviewSource::base()),
        writes,
    });
    let view = use_signal(InspectionView::default);
    let counts = use_signal(ViewCounts::default);
    let queue_rows = use_signal(|| Option::<usize>::None);
    let control = use_context_provider(|| ViewControl {
        view,
        counts,
        queue_rows,
    });
    let kept = use_context_provider(KeptTable::new);
    let sampled = use_memo(|| Some(dataset_base().engine.cards.len()));
    let settings_open = use_signal(|| false);
    let (card, wanted_card) = (use_signal(|| None), use_signal(|| None));
    use_context_provider(|| ReviewPage {
        settings_open,
        sampled: sampled.into(),
        card,
        wanted_card,
    });
    use_context_provider(|| ShownInspection("p1\0latest".to_string()));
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
        let writes = Rc::new(RecordingWrites::default());
        WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
        DOOR.with(|d| *d.borrow_mut() = door);
        let mut this = Self {
            page: Mounted::mount_app(app),
            writes,
        };
        this.page
            .until("every row read", |h| {
                h.contains("review-shown") && !h.contains("review-feed-progress")
            })
            .await;
        this.page.pump(200).await;
        this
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
    let at = html.find(" rows shown").expect("the line");
    let from = html[..at].rfind('>').expect("its tag") + 1;
    let clean = html[from..at].replace(',', "");
    let (shown, over) = clean.split_once(" of ").expect("two numbers");
    (shown.parse().expect("a number"), over.parse().expect("one"))
}

/// A sub-group a decision may cover, with at least two rows and at least one the gate needs a
/// decision on.
fn group_with_a_major_row() -> (String, Vec<SiteRow>) {
    let ds = dataset_base();
    ds.node_rows
        .iter()
        .filter(|(id, _)| id.starts_with("sub:"))
        .find_map(|(id, idx)| {
            let rows: Vec<SiteRow> = idx.iter().map(|i| ds.rows[*i].clone()).collect();
            let plan = camerata_ui_core::tree::batch::batch_plan(
                id,
                &DecisionState::TechDebtNow,
                &rows,
                &std::collections::BTreeSet::new(),
            );
            let major = rows
                .iter()
                .any(|r| r.needs_own_decision && plan.keys.contains(&r.site_key));
            (major && plan.keys.len() >= 2 && !plan.is_place_plan()).then(|| (id.clone(), rows))
        })
        .expect("a group with a row the gate needs")
}

/// found.md 46: one press on a closed group used to raise the prompt at once, and a reason decided
/// critical rows whose text was never on the screen.
#[tokio::test(flavor = "current_thread")]
async fn a_group_button_shows_the_major_rows_first_and_decides_nothing_until_the_next_press() {
    let (node, rows) = group_with_a_major_row();
    let mut on = Page::on(Some(Door::Node { id: node.clone() })).await;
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
    let major = rows.iter().find(|r| r.needs_own_decision).expect("one");
    assert!(
        html.contains(&format!("{}:{}", major.path, major.line)),
        "{html}"
    );
    on.page
        .type_text("prompt-reason", "one plan for all of them");
    on.page.pump(50).await;
    on.page.click("prompt-commit");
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
    for chip in Chip::ALL
        .into_iter()
        .map(Chip::slug)
        .chain(["engine-check"])
    {
        let said = number_on(&html, &format!("data-chip=\"{chip}\""));
        on.page.click(&format!("chip:{chip}"));
        on.page.pump(200).await;
        assert_eq!(rows_shown(&on.html()).0, said, "the {chip} chip");
        on.page.click(&format!("chip:{chip}"));
        on.page.pump(200).await;
    }
    let said = number_on(&html, "data-control=\"review-held\"");
    on.page.click("review-held");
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
}

/// Another button and back: the search, the filters, the open groups and the cursor stay.
#[tokio::test(flavor = "current_thread")]
async fn a_look_at_another_button_and_back_keeps_the_filters_and_the_place() {
    let row = dataset_base()
        .rows
        .iter()
        .find(|r| r.group_path.len() == 3 && r.decision.is_none())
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
    on.page.click("chip:engine-check");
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

/// A row decided long ago has the way back, with no undo bar needed. The fixture answers every
/// read with the decision it had, so the way back stops and says so: it never goes round for ever.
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
    assert_eq!(on.written(), vec![Written::Revoke(id)]);
    assert!(
        on.toasts().contains("could not be taken back"),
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
    let Some(node) = ds.tree.nodes.iter().find(|n| n.decision.is_some()) else {
        return;
    };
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
