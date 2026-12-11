//! #936: the Task column and the By Task view of the one review table, mounted.
//!
//! The grouping itself is unit-tested in `camerata_ui_core::task_view`. These render the header
//! and the button, and mount the real `FindingsTable` over a stub review server that answers the
//! Tasks, to check what only a mounted table shows: the column in the default view, the groups
//! under By Task in the client package's order with the rows in no Task last, and the way back.

use super::*;
use camerata_api_types::review_view::{ReviewTask, ReviewTasksView};
use camerata_ui::review_io::{RecordingWrites, ReviewApi};
use camerata_ui::review_source::{
    FixtureReviewSource, ReviewSource, ReviewSourceError, SourceFuture,
};
use camerata_ui_core::task_view::{TaskGroup, TaskHeader, NO_TASK_NOTE};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

fn render(el: fn() -> Element) -> String {
    let mut vdom = VirtualDom::new(el);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

fn group(title: &str, severity: &str, rows: usize, no_task: bool) -> TaskGroup {
    TaskGroup {
        key: format!("000001 {title}"),
        title: title.to_string(),
        severity: severity.to_string(),
        rows,
        no_task,
    }
}

#[test]
fn a_task_header_shows_the_title_the_severity_and_the_count_and_no_control() {
    fn page() -> Element {
        let g = group("Upgrade dependencies in acme/portal", "high", 3, false);
        rsx! { QueueTaskHeader { header: TaskHeader::of(&g, 3) } }
    }
    let html = render(page);
    assert!(html.contains("queue-hdr-task"), "{html}");
    assert!(
        html.contains("Upgrade dependencies in acme/portal"),
        "{html}"
    );
    assert!(html.contains(">High<"), "the severity: {html}");
    assert!(html.contains("3 rows"), "{html}");
    assert!(!html.contains("<button"), "read-only: {html}");
    assert!(!html.contains("<input"), "read-only: {html}");
    assert!(!html.contains(NO_TASK_NOTE), "{html}");
}

#[test]
fn the_no_task_header_says_why_its_rows_are_in_no_task() {
    fn page() -> Element {
        let g = group("No Task", "medium", 2, true);
        rsx! { QueueTaskHeader { header: TaskHeader::of(&g, 2) } }
    }
    let html = render(page);
    assert!(html.contains(">No Task<"), "{html}");
    assert!(html.contains(NO_TASK_NOTE), "{html}");
    assert!(html.contains("queue-hdr-no-task"), "{html}");
    assert!(!html.contains("<button"), "{html}");
}

#[test]
fn the_order_bar_has_a_by_task_view_button_pressed_only_under_by_task() {
    fn bar(preset: OrderPreset) -> Element {
        rsx! {
            QueueOrderBar {
                order: QueueOrder { text: preset.sentence(), manual: false },
                on_reset: Callback::new(|()| {}),
                preset,
            }
        }
    }
    fn off() -> Element {
        bar(OrderPreset::Curated)
    }
    fn on() -> Element {
        bar(OrderPreset::ByTask)
    }
    let html = render(off);
    assert!(
        html.contains("class=\"btn-edit-sm queue-by-task\""),
        "{html}"
    );
    assert!(html.contains("aria-pressed=\"false\""), "{html}");
    assert!(html.contains(">By Task<"), "{html}");
    let html = render(on);
    assert!(html.contains("aria-pressed=\"true\""), "{html}");
}

#[test]
fn by_task_groups_the_table_by_the_task_column() {
    assert_eq!(group_columns(OrderPreset::ByTask), vec![TASK_COLUMN]);
}

// ── The mounted table ─────────────────────────────────────────────────────────────────────

fn finding(rule: &str, sev: &str, path: &str, line: usize) -> FindingView {
    serde_json::from_value(serde_json::json!({
        "repo": "acme/portal", "path": path, "line": line, "rule_id": rule, "severity": sev,
        "snippet": format!("snip-{rule}-{line}"), "detail": "d", "status": "active",
        "kind": "defect"
    }))
    .expect("fixture")
}

/// Five rows: two in the dependency Task, one in the secrets Task, two in no Task.
fn rows() -> Vec<FindingView> {
    vec![
        finding("DEP-1", "medium", "Cargo.lock", 1),
        finding("STYLE-1", "low", "src/a.rs", 3),
        finding("SEC-1", "critical", "src/key.rs", 9),
        finding("DEP-1", "high", "Cargo.lock", 2),
        finding("CONV-1", "medium", "src/b.rs", 4),
    ]
}

fn tasks_view() -> ReviewTasksView {
    let rows = rows();
    ReviewTasksView {
        tasks: vec![
            ReviewTask {
                id: "t-sec".to_string(),
                title: "Remove the hardcoded key".to_string(),
                severity: "critical".to_string(),
                rows: vec![finding_key(&rows[2])],
            },
            ReviewTask {
                id: "t-dep".to_string(),
                title: "Upgrade dependencies in acme/portal".to_string(),
                severity: "high".to_string(),
                rows: vec![finding_key(&rows[0]), finding_key(&rows[3])],
            },
        ],
    }
}

/// A review source whose Tasks are [`tasks_view`], or a refusal when `fail` is set; every other
/// read is the fixture's.
struct TaskSource {
    inner: FixtureReviewSource,
    fail: bool,
    /// Reads refused before the first answer, when `fail` is not set.
    refusals: std::cell::Cell<usize>,
    /// Every answer after the first is [`later_tasks_view`], as when the report was replaced.
    grows: bool,
}

/// The Tasks after the report on screen was replaced: the row in no Task before (`CONV-1`) is
/// now in a Task of its own.
fn later_tasks_view() -> ReviewTasksView {
    let mut view = tasks_view();
    view.tasks.push(ReviewTask {
        id: "t-conv".to_string(),
        title: "Name the conventions".to_string(),
        severity: "medium".to_string(),
        rows: vec![finding_key(&rows()[4])],
    });
    view
}

/// The reason the failing source gives.
const REFUSAL: &str = "This screen is showing inspection insp-1, and the latest is insp-2. Reload.";

impl ReviewSource for TaskSource {
    fn shell(&self) -> SourceFuture<'_, camerata_api_types::review_view::ReviewShellView> {
        self.inner.shell()
    }
    fn tree(&self) -> SourceFuture<'_, camerata_api_types::review_view::TreeView> {
        self.inner.tree()
    }
    fn sites_page<'a>(
        &'a self,
        node: &'a str,
        cursor: Option<&'a str>,
        limit: usize,
    ) -> SourceFuture<'a, camerata_api_types::review_view::SitesPage> {
        self.inner.sites_page(node, cursor, limit)
    }
    fn queue(
        &self,
        show_below: bool,
        below_offset: usize,
        below_limit: usize,
    ) -> SourceFuture<'_, camerata_api_types::review_view::QueueView> {
        self.inner.queue(show_below, below_offset, below_limit)
    }
    fn engine_check(&self) -> SourceFuture<'_, camerata_api_types::review_view::EngineCheckLane> {
        self.inner.engine_check()
    }
    fn export_gate(&self) -> SourceFuture<'_, camerata_api_types::review_view::ExportGateView> {
        self.inner.export_gate()
    }
    fn settings(&self) -> SourceFuture<'_, camerata_api_types::review_view::ReviewSettingsView> {
        self.inner.settings()
    }
    fn tasks(&self) -> SourceFuture<'_, ReviewTasksView> {
        let asked = ASKED.with(|a| {
            a.set(a.get() + 1);
            a.get()
        });
        let refuse = self.fail || self.refusals.get() > 0;
        self.refusals.set(self.refusals.get().saturating_sub(1));
        Box::pin(std::future::ready(if refuse {
            Err(ReviewSourceError {
                message: REFUSAL.to_string(),
            })
        } else if self.grows && asked > 1 {
            Ok(later_tasks_view())
        } else {
            Ok(tasks_view())
        }))
    }
}

thread_local! {
    static PRESET: RefCell<Option<Signal<OrderPreset>>> = const { RefCell::new(None) };
    /// The generation of the report the mounted table is given.
    static EPOCH: RefCell<Option<Signal<u64>>> = const { RefCell::new(None) };
    /// How many times the mounted table asked for the Tasks.
    static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn app() -> Element {
    table(false, 0)
}

fn failing_app() -> Element {
    table(true, 0)
}

/// The first two reads of the Tasks (on mount and on choosing By Task) are refused; the next is
/// answered.
fn failing_twice_app() -> Element {
    table(false, 2)
}

/// A table on the saved run `run-1` whose report is replaced while it is mounted.
fn replaced_report_app() -> Element {
    table_with(false, 0, true)
}

fn table(fail: bool, refusals: usize) -> Element {
    table_with(fail, refusals, false)
}

fn table_with(fail: bool, refusals: usize, grows: bool) -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<FindingView>));
    let request = use_signal(|| Option::<String>::None);
    use_context_provider(|| super::super::viewer::ViewerRequest(request));
    use_context_provider(|| ReviewApi {
        reads: Rc::new(TaskSource {
            inner: FixtureReviewSource::base(),
            fail,
            refusals: std::cell::Cell::new(refusals),
            grows,
        }),
        writes: Rc::new(RecordingWrites::default()),
    });
    let dispositions = use_signal(std::collections::HashMap::<String, Disposition>::new);
    let preset = use_signal(|| OrderPreset::Curated);
    PRESET.with(|p| *p.borrow_mut() = Some(preset));
    let epoch = use_signal(|| 0_u64);
    EPOCH.with(|e| *e.borrow_mut() = Some(epoch));
    rsx! {
        FindingsTable {
            findings: rows(),
            repos: vec!["acme/portal".to_string()],
            descriptions: std::collections::HashMap::new(),
            triage_view: TriageState::Unresolved,
            dispositions,
            order_preset: preset,
            project_id: "acme-portal".to_string(),
            run_id: grows.then(|| "run-1".to_string()),
            rows_epoch: epoch(),
        }
    }
}

async fn pump(vdom: &mut VirtualDom, ms: u64) {
    let until = tokio::time::Instant::now() + Duration::from_millis(ms);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        let _ = vdom.render_immediate_to_vec();
    }
}

fn set_preset(vdom: &VirtualDom, preset: OrderPreset) {
    vdom.in_runtime(|| {
        let mut p = PRESET.with(|p| p.borrow().expect("mounted"));
        p.set(preset);
    });
}

/// The text of each Task header, in the order the table shows them.
fn task_headers(html: &str) -> Vec<String> {
    let marker = "queue-hdr-task";
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(marker) {
        rest = &rest[at + marker.len()..];
        let end = rest.find("</tr>").unwrap_or(rest.len());
        out.push(strip_tags(&rest[..end]));
    }
    out
}

/// The text of each Task cell, in the order the table shows them.
fn task_cells(html: &str) -> Vec<String> {
    let marker = "class=\"queue-task-cell\"";
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(marker) {
        rest = &rest[at + marker.len()..];
        let open = rest.find('>').map_or(0, |i| i + 1);
        let end = rest.find("</span>").unwrap_or(rest.len());
        out.push(strip_tags(&rest[open..end]));
    }
    out
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[tokio::test(flavor = "current_thread")]
async fn the_table_shows_the_task_column_and_by_task_groups_its_rows_and_switches_back() {
    let mut vdom = VirtualDom::new(app);
    vdom.rebuild_in_place();
    pump(&mut vdom, 300).await;

    // The default view: grouped by rule, with a read-only Task column.
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(">Task<"), "the column header: {html}");
    assert!(task_headers(&html).is_empty(), "no Task headers yet");
    assert!(!html.contains("000001"), "no sort value on screen");
    // The Task cells read the Task's title, never the column's sort value ("000001 ..."). The
    // curated cut opens with its rule groups closed, so the cells are read in the flat cut, where
    // every row is on screen.
    set_preset(&vdom, OrderPreset::CriticalFirst);
    pump(&mut vdom, 300).await;
    let html = dioxus_ssr::render(&vdom);
    let cells = task_cells(&html);
    assert_eq!(
        cells.len(),
        rows().len(),
        "every row has a Task cell: {cells:?}"
    );
    assert!(
        cells.iter().any(|c| c == "Remove the hardcoded key"),
        "a cell reads the Task's title: {cells:?}"
    );
    assert!(
        cells.iter().any(|c| c == "No Task"),
        "a row in no Task says so: {cells:?}"
    );
    assert!(
        !html.contains("000001"),
        "no sort value on screen: {cells:?}"
    );

    // By Task: one header per Task in the client package's order, the No Task group last.
    set_preset(&vdom, OrderPreset::ByTask);
    pump(&mut vdom, 300).await;
    let html = dioxus_ssr::render(&vdom);
    let h = task_headers(&html);
    assert_eq!(h.len(), 3, "{h:?}");
    assert!(
        h[0].contains("Remove the hardcoded key")
            && h[0].contains("Critical")
            && h[0].contains("1 row"),
        "{h:?}"
    );
    assert!(
        h[1].contains("Upgrade dependencies in acme/portal")
            && h[1].contains("High")
            && h[1].contains("2 rows"),
        "{h:?}"
    );
    assert!(
        h[2].contains("No Task") && h[2].contains("Medium") && h[2].contains("2 rows"),
        "{h:?}"
    );
    assert!(
        html.contains("aria-pressed=\"true\""),
        "the button is pressed"
    );
    // No rule header and no group action while grouped by Task.
    assert!(!html.contains("queue-hdr-rule"), "{html}");

    // And back: the rule groups return and the Task headers go.
    set_preset(&vdom, OrderPreset::Curated);
    pump(&mut vdom, 300).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(task_headers(&html).is_empty(), "{html}");
    assert!(html.contains("queue-hdr-rule"), "the rule headers are back");
}

/// A failed read of the Tasks says so, with the reason and how to try again: in each Task cell
/// and in the one group By Task shows. It never reads as "not read yet" forever, and never puts a
/// row in a Task or in No Task.
#[tokio::test(flavor = "current_thread")]
async fn a_failed_read_of_the_tasks_says_why_and_how_to_try_again() {
    let mut vdom = VirtualDom::new(failing_app);
    vdom.rebuild_in_place();
    pump(&mut vdom, 300).await;

    // The rows, in the flat cut where every row is on screen.
    set_preset(&vdom, OrderPreset::CriticalFirst);
    pump(&mut vdom, 300).await;
    let html = dioxus_ssr::render(&vdom);
    let cells = task_cells(&html);
    assert_eq!(cells.len(), rows().len(), "{cells:?}");
    assert!(cells.iter().all(|c| c == "Could not read"), "{cells:?}");

    set_preset(&vdom, OrderPreset::ByTask);
    pump(&mut vdom, 300).await;
    let html = dioxus_ssr::render(&vdom);
    let h = task_headers(&html);
    assert_eq!(h.len(), 1, "one group: {h:?}");
    assert!(
        h[0].contains(&format!(
            "Tasks could not be read: {} Press By Task to try again.",
            REFUSAL
        )),
        "{h:?}"
    );
    assert!(h[0].contains("5 rows"), "{h:?}");
    assert!(
        !html.contains("queue-hdr-no-task"),
        "no row claimed to be in no Task"
    );
    assert!(!html.contains("Tasks not read yet"), "{h:?}");
}

/// A press of By Task toggles the view, except under By Task after a failed read, where it stays
/// and reads the Tasks again (the failed header says "Press By Task to try again").
#[test]
fn a_press_of_by_task_after_a_failed_read_reads_again_and_stays() {
    assert_eq!(
        by_task_press(OrderPreset::Curated, false),
        OrderPreset::ByTask
    );
    assert_eq!(
        by_task_press(OrderPreset::ByTask, false),
        OrderPreset::Curated
    );
    assert_eq!(
        by_task_press(OrderPreset::Curated, true),
        OrderPreset::ByTask
    );
    assert_eq!(
        by_task_press(OrderPreset::ByTask, true),
        OrderPreset::ByTask,
        "a press under a failed By Task tries again"
    );
}

/// After a failed read, choosing By Task again reads the Tasks again, and a good answer clears
/// the failure: the Task groups come back.
#[tokio::test(flavor = "current_thread")]
async fn trying_again_after_a_failed_read_shows_the_tasks() {
    let mut vdom = VirtualDom::new(failing_twice_app);
    vdom.rebuild_in_place();
    pump(&mut vdom, 300).await;
    set_preset(&vdom, OrderPreset::ByTask);
    pump(&mut vdom, 300).await;
    let h = task_headers(&dioxus_ssr::render(&vdom));
    assert_eq!(h.len(), 1, "{h:?}");
    assert!(h[0].contains("Tasks could not be read"), "{h:?}");

    // The press under By Task, as the button makes it after a failed read.
    set_preset(&vdom, by_task_press(OrderPreset::ByTask, true));
    pump(&mut vdom, 300).await;
    let h = task_headers(&dioxus_ssr::render(&vdom));
    assert_eq!(h.len(), 3, "the Tasks after the second read: {h:?}");
    assert!(h[0].contains("Remove the hardcoded key"), "{h:?}");
    assert!(h.iter().all(|x| !x.contains("could not be read")), "{h:?}");
}

/// The report on screen is replaced while the table is mounted, on the same saved run (the
/// alternatives rescan amends the inspection in place): the table reads the Tasks again, and a
/// row the new answer places in a Task shows it, not "No Task".
#[tokio::test(flavor = "current_thread")]
async fn a_replaced_report_on_the_same_run_reads_the_tasks_again() {
    ASKED.with(|a| a.set(0));
    let mut vdom = VirtualDom::new(replaced_report_app);
    vdom.rebuild_in_place();
    pump(&mut vdom, 300).await;
    set_preset(&vdom, OrderPreset::CriticalFirst);
    pump(&mut vdom, 300).await;
    assert_eq!(ASKED.with(std::cell::Cell::get), 1, "asked once on mount");
    let cells = task_cells(&dioxus_ssr::render(&vdom));
    assert!(
        !cells.iter().any(|c| c == "Name the conventions"),
        "{cells:?}"
    );

    // The next generation of the report, on the same run.
    vdom.in_runtime(|| {
        let mut e = EPOCH.with(|e| e.borrow().expect("mounted"));
        e += 1;
    });
    pump(&mut vdom, 300).await;
    assert_eq!(
        ASKED.with(std::cell::Cell::get),
        2,
        "asked again for the replaced report"
    );
    let cells = task_cells(&dioxus_ssr::render(&vdom));
    assert!(
        cells.iter().any(|c| c == "Name the conventions"),
        "the row the new answer places shows its Task: {cells:?}"
    );
}
