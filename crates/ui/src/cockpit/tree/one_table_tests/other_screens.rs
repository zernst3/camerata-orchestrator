//! The table after another screen or another inspection (story B4 of the navigation plan): the
//! filters, the open groups, the row in hand, the scroll, the Undo bar and what was typed are
//! there again, because the window keeps them above the page.

use camerata_ui_core::test_support::review_fixtures::dataset_30k;
use camerata_ui_core::triage::TriageState;

use super::*;
use crate::cockpit::kept_texts::{HalfTypedHere, TextSessions, COPY_HALF_TYPED};
use crate::cockpit::one_table::{shown_inspection, use_latest_table, KeptTables};
use crate::cockpit::tree::PROMPT_CANCEL;

/// What the window shows: an inspection of a project, or another screen.
#[derive(Clone, PartialEq)]
struct Shown {
    project: &'static str,
    /// `None` is the latest.
    inspection: Option<&'static str>,
    run: &'static str,
}

const LATEST: Shown = Shown {
    project: PROJECT,
    inspection: None,
    run: "insp-1",
};
/// The latest after another inspection has run.
const NEWER: Shown = Shown {
    run: "insp-2",
    ..LATEST
};
const EARLIER: Shown = Shown {
    inspection: Some("insp-0"),
    run: "insp-0",
    ..LATEST
};
const OTHER_PROJECT: Shown = Shown {
    project: "p2",
    ..LATEST
};

thread_local! {
    static SCREEN: RefCell<Option<Signal<Option<Shown>>>> = const { RefCell::new(None) };
    static KEPT: RefCell<Option<KeptTables>> = const { RefCell::new(None) };
}

fn window() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(TextSessions::default);
    let tables = use_context_provider(KeptTables::default);
    let screen = use_signal(|| Some(LATEST));
    SCREEN.with(|s| *s.borrow_mut() = Some(screen));
    KEPT.with(|k| *k.borrow_mut() = Some(tables));
    let shown = screen.read().clone();
    rsx! {
        if let Some(shown) = shown {
            for shown in std::iter::once(shown) {
                InspectionPage {
                    key: "{shown.project} {shown.run} {shown.inspection.unwrap_or_default()}",
                    shown,
                }
            }
        } else {
            p { "Another screen" }
        }
    }
}

/// The part of the page around the table that keeps its state, as `ScanResults` and the shell
/// provide it.
#[component]
fn InspectionPage(shown: Shown) -> Element {
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    use_context_provider(|| DoorRequest(Signal::new(DOOR.with(|d| d.borrow().clone()))));
    let run = shown.run;
    use_context_provider(move || {
        let mut data = DATA.with(|d| d.borrow().clone()).expect("the data");
        data.tree.run_id = run.to_string();
        ReviewApi {
            reads: Rc::new(FixtureReviewSource::new(data)),
            writes: WRITES.with(|w| w.borrow().clone().expect("a write side")),
        }
    });
    let of = shown_inspection(shown.project, shown.inspection);
    if shown.inspection.is_none() {
        use_latest_table(Some(shown.project));
    } else {
        let tables = use_context::<KeptTables>();
        let of = of.clone();
        use_context_provider(move || tables.of(&of));
    }
    use_context_provider(|| ShownInspection(of));
    use_context_provider(|| camerata_ui::review_io::ReviewProject(shown.project.to_string()));
    use_context_provider(|| StackSlot(Signal::new(None)));
    use_context_provider(|| ViewControl {
        view: Signal::new(InspectionView::default()),
        counts: Signal::new(ViewCounts::default()),
        queue_rows: Signal::new(None),
        tree_rows: Signal::new(None),
        totals: Signal::new(None),
    });
    rsx! {
        if shown.inspection.is_some() {
            HalfTypedHere { project_id: shown.project, inspection: shown.run }
        }
        TreeHost {}
    }
}

struct Window {
    page: Mounted,
    writes: Rc<RecordingWrites>,
}

impl Window {
    async fn over(data: ReviewDataSet, door: Option<Door>) -> Self {
        let writes = Rc::new(RecordingWrites::default());
        WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
        DOOR.with(|d| *d.borrow_mut() = door);
        DATA.with(|d| *d.borrow_mut() = Some(data));
        let page = Mounted::mount_app(window);
        let mut this = Self { page, writes };
        this.rows_are_read().await;
        this.page.pump(300 + HANDED_OVER_MS).await;
        DOOR.with(|d| *d.borrow_mut() = None);
        this
    }

    async fn rows_are_read(&mut self) {
        for _ in 0..40 {
            self.page.pump(100).await;
            let html = self.html();
            if html.contains("review-shown") && !html.contains("review-feed-progress") {
                return;
            }
        }
        panic!("the rows were never read: {}", self.html());
    }

    /// Open `next`, `None` for a screen that is no inspection.
    async fn go_to(&mut self, next: Option<Shown>) {
        let mut screen = SCREEN.with(|s| s.borrow().expect("the window"));
        let is_table = next.is_some();
        self.page.vdom.in_scope(ScopeId::APP, || screen.set(next));
        self.page.pump(100).await;
        if is_table {
            self.rows_are_read().await;
            self.page.pump(200).await;
        } else {
            assert!(self.html().contains("Another screen"));
            assert!(!self.html().contains("tree-lane"));
        }
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.page.vdom)
    }

    fn kept<R>(&self, of: &Shown, read: impl FnOnce(KeptTable) -> R) -> R {
        let tables = KEPT.with(|k| k.borrow().clone().expect("the window"));
        let table = self.page.vdom.in_scope(ScopeId::APP, || {
            tables.of(&shown_inspection(of.project, of.inspection))
        });
        self.page.vdom.in_scope(ScopeId::APP, || read(table))
    }

    /// Put the row in hand and press **Ignored** on it.
    async fn ignore(&mut self, row: &SiteRow) {
        self.kept(&LATEST, |mut kept| {
            let open = &row.group_path;
            let mut state = kept.state.write();
            for node in open {
                state.open.insert(node.clone());
            }
            state.focus_site(&row.group_path[2], &row.site_key);
        });
        self.page.pump(200 + HANDED_OVER_MS).await;
        self.page.click(IGNORE);
        self.page.pump(200).await;
        assert!(self.html().contains(PROMPT_REASON), "{}", self.html());
    }

    async fn type_reason(&mut self, reason: &str) {
        self.page.type_text(PROMPT_REASON, reason);
        self.page.pump(50).await;
    }

    /// What the reason field holds; `None` without one.
    fn reason(&self) -> Option<String> {
        let html = self.html();
        let field = html
            .split(&format!("data-control=\"{PROMPT_REASON}\""))
            .nth(1)?;
        let value = field.split('>').next()?.split("value=\"").nth(1)?;
        Some(value.split('"').next()?.to_string())
    }
}

const IGNORE: &str = "site-detail-decide-ignored";
const HALF: &str = "called by refl";

/// A row on its own place that nobody decided, and another one.
fn two_rows() -> (SiteRow, SiteRow) {
    let ds = dataset_base();
    let mut plain = ds.rows.iter().filter(|r| {
        r.group_path.len() == 3
            && r.decision.is_none()
            && r.place_id.is_empty()
            && r.carries.is_empty()
            && r.stale_decision.is_none()
            && r.held.is_none()
            && r.thrown_out_reason.is_none()
    });
    let row = plain.next().expect("an open row").clone();
    (row, plain.next().expect("another").clone())
}

async fn with_half_a_reason() -> (Window, SiteRow) {
    let (row, _) = two_rows();
    let mut on = Window::over(dataset_base(), None).await;
    on.ignore(&row).await;
    on.type_reason(HALF).await;
    (on, row)
}

/// Every piece at once, on 30,000 rows: the search, the filters, the order, the open groups, the
/// ticks, the row in hand and how far the table was scrolled.
#[tokio::test(flavor = "current_thread")]
async fn after_another_screen_the_table_is_as_it_was_left() {
    let mut on = Window::over(dataset_30k(), None).await;
    let row = on.kept(&LATEST, |mut kept| {
        let row = {
            let state = kept.state.peek();
            let mut rows = state.loaded.values().flat_map(|l| l.rows.iter());
            rows.find(|r| r.decision.is_none() && r.group_path.len() == 3)
                .expect("a row")
                .clone()
        };
        let mut state = kept.state.write();
        for node in &row.group_path {
            state.open.insert(node.clone());
        }
        state.focus_site(&row.group_path[2], &row.site_key);
        state.ticked.insert(row.site_key.clone());
        let view = ViewState {
            query: row.rule_id.clone(),
            ..state.view.clone()
        };
        state.set_view(view);
        drop(state);
        kept.scroll.set((4_200.0, 310.0));
        row
    });
    on.page.pump(400).await;
    let look = |on: &Window| {
        on.kept(&LATEST, |kept| {
            let s = kept.state.peek();
            (
                (s.view.clone(), s.order, s.open.clone(), s.cursor.clone()),
                (s.ticked.clone(), *kept.scroll.peek()),
            )
        })
    };
    let before = look(&on);
    let shown = rows_shown(&on.html());
    assert!(
        matches!(&before.0 .3, Some(TreeRef::Site { key, .. }) if *key == row.site_key),
        "{:?}",
        before.0 .3
    );
    assert_eq!(before.1 .1, (4_200.0, 310.0));

    on.go_to(None).await;
    on.go_to(Some(LATEST)).await;
    assert_eq!(look(&on), before);
    assert_eq!(rows_shown(&on.html()), shown);
}

#[tokio::test(flavor = "current_thread")]
async fn the_undo_bar_and_an_edit_half_typed_are_there_after_another_screen() {
    use crate::cockpit::site_detail::EDIT_REASON;
    let (row, _) = two_rows();
    let mut on = Window::over(dataset_base(), Some(door_to(&row))).await;
    on.page.click(CONFIRM);
    on.page.pump(200).await;
    let undo = |on: &Window| {
        on.kept(&LATEST, |k| {
            k.undo.peek().as_ref().map(|u| u.message.clone())
        })
    };
    let said = undo(&on);
    assert!(said.is_some(), "{}", on.html());
    // The decided row went to its status, and the next one of its group is in hand.
    let next = on.kept(&LATEST, |k| k.state.peek().cursor.clone());
    assert!(on.html().contains("data-control=\"edit-fix\""), "{next:?}");
    on.page.click("edit-fix");
    on.page
        .until("the form", |html| html.contains(EDIT_REASON))
        .await;
    on.page.type_text(EDIT_REASON, "half a wh");
    on.page.pump(50).await;
    on.go_to(None).await;
    on.go_to(Some(LATEST)).await;
    assert!(on.html().contains("half a wh"), "{}", on.html());
    assert_eq!(undo(&on), said);
    assert!(on.html().contains("data-control=\"tree-undo\""));
}

#[tokio::test(flavor = "current_thread")]
async fn half_a_reason_is_there_after_the_page_was_left() {
    let (mut on, row) = with_half_a_reason().await;
    on.go_to(None).await;
    on.go_to(Some(LATEST)).await;
    assert_eq!(on.reason().as_deref(), Some(HALF));
    on.type_reason("called by reflection").await;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    let written = on.writes.log.borrow().clone();
    let [Written::Decision(req)] = written.as_slice() else {
        panic!("one decision: {written:?}");
    };
    assert_eq!(
        (&req.key, req.reason.as_str()),
        (&row.site_key, "called by reflection")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn another_inspection_or_project_does_not_replace_half_a_reason() {
    let (mut on, _) = with_half_a_reason().await;
    for other in [EARLIER, OTHER_PROJECT] {
        on.go_to(Some(other)).await;
        assert_eq!(on.reason(), None, "it is about another table");
        on.go_to(Some(LATEST)).await;
        assert_eq!(on.reason().as_deref(), Some(HALF));
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_prompt_closed_by_esc_opens_again_with_its_text() {
    let (mut on, row) = with_half_a_reason().await;
    on.page.press_in(PROMPT_REASON, Key::Escape);
    on.page.pump(100).await;
    assert_eq!(on.reason(), None, "Esc closes it");
    assert!(on.writes.log.borrow().is_empty(), "and decides nothing");
    // Neither another decision nor another row takes it.
    on.page.click("site-detail-decide-false-positive");
    on.page.pump(200).await;
    assert_eq!(on.reason().as_deref(), Some(""));
    on.page.press_in(PROMPT_REASON, Key::Escape);
    on.ignore(&two_rows().1).await;
    assert_eq!(on.reason().as_deref(), Some(""));
    on.page.press_in(PROMPT_REASON, Key::Escape);
    on.go_to(None).await;
    on.go_to(Some(LATEST)).await;
    on.ignore(&row).await;
    assert_eq!(on.reason().as_deref(), Some(HALF));
}

#[tokio::test(flavor = "current_thread")]
async fn cancel_or_a_stored_decision_ends_the_text() {
    let (mut on, row) = with_half_a_reason().await;
    on.page.click(PROMPT_CANCEL);
    on.page.pump(100).await;
    on.ignore(&row).await;
    assert_eq!(on.reason().as_deref(), Some(""), "Cancel threw it away");

    // A refused decision leaves it, a stored one ends it.
    on.type_reason(HALF).await;
    *on.writes.refuse.borrow_mut() = Some("The project is locked.".to_string());
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    on.page.press_in(PROMPT_REASON, Key::Escape);
    on.page.pump(100).await;
    on.ignore(&row).await;
    assert_eq!(on.reason().as_deref(), Some(HALF));
    *on.writes.refuse.borrow_mut() = None;
    on.page.click(PROMPT_COMMIT);
    on.page.pump(200).await;
    assert_eq!(on.writes.log.borrow().len(), 1);
    on.go_to(Some(NEWER)).await;
    on.ignore(&row).await;
    assert_eq!(on.reason().as_deref(), Some(""));
}

/// The text follows its place, as a decision does.
#[tokio::test(flavor = "current_thread")]
async fn half_a_reason_follows_its_place_into_a_new_inspection() {
    let (mut on, row) = with_half_a_reason().await;
    on.go_to(None).await;
    on.go_to(Some(NEWER)).await;
    assert_eq!(on.reason(), None, "a new inspection opens with no prompt");
    on.ignore(&row).await;
    assert_eq!(on.reason().as_deref(), Some(HALF));
}

/// Its row is not in the new inspection: the old one, which is read only by then, has the text.
#[tokio::test(flavor = "current_thread")]
async fn a_reason_whose_place_is_gone_can_be_copied_from_the_old_inspection() {
    let (mut on, row) = with_half_a_reason().await;
    on.go_to(Some(NEWER)).await;
    assert!(!on.html().contains(HALF));
    let old = Shown {
        inspection: Some("insp-1"),
        ..LATEST
    };
    on.go_to(Some(old)).await;
    let html = on.html();
    assert!(html.contains(HALF), "{html}");
    let place = format!(
        "{}:{}, {}",
        row.path,
        row.line,
        TriageState::Ignored.label()
    );
    assert!(html.contains(&place), "{place}: {html}");
    assert!(html.contains(COPY_HALF_TYPED));
    on.go_to(Some(EARLIER)).await;
    assert!(!on.html().contains(HALF), "it was typed in another one");
}

/// A reason for a group is for the rows the decision would write: with one row more or less it is
/// about something else.
#[tokio::test(flavor = "current_thread")]
async fn a_reason_for_several_places_comes_back_only_for_the_same_set() {
    let (data, node, rows) = group_with_major_rows();
    let mut on = Window::over(data, Some(Door::Node { id: node.clone() })).await;
    let ask = async |on: &mut Window| {
        for _ in 0..2 {
            if !on.html().contains("batch-sentence") {
                on.page.click(BATCH_DEBT_NOW);
                on.page.pump(400).await;
            }
        }
        on.reason()
    };
    assert_eq!(ask(&mut on).await.as_deref(), Some(""));
    on.type_reason("one plan for all").await;
    on.page.press_in(PROMPT_REASON, Key::Escape);
    on.page.pump(100).await;
    assert_eq!(ask(&mut on).await.as_deref(), Some("one plan for all"));
    on.page.press_in(PROMPT_REASON, Key::Escape);
    on.page.pump(100).await;

    // One of its rows alone does not have it.
    on.page.click("node-debt-now");
    on.page.pump(400).await;
    on.page.press_in(PROMPT_REASON, Key::Escape);
    on.ignore(&rows[0]).await;
    assert_eq!(on.reason().as_deref(), Some(""));
}
