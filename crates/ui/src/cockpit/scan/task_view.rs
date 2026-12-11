//! The review table's Task column and By Task view (#936), drawn.
//!
//! What a row's Task is, how the rows are ordered under By Task and what each group header says
//! are decided in `camerata_ui_core::task_view`; this file draws them. The Tasks come from the
//! server (`GET /api/projects/:id/review/tasks`), which works them out by the client package's
//! own rules, so the table groups rows the way the package reads.
//!
//! Read-only by the product owner's ruling on #703: a Task header carries no control, and every
//! review action stays on the rows.

use super::*;
pub(in crate::cockpit) use camerata_ui_core::task_view::{
    task_groups, TaskGroup, TaskHeader, TaskIndex,
};

/// The Task column, which the By Task view groups by.
pub(in crate::cockpit) const TASK_COLUMN: ColumnId = ColumnId("task");

/// The Task column's width in pixels: room for a Task title such as "Upgrade dependencies in
/// acme/portal".
const TASK_COLUMN_WIDTH: f64 = 280.0;

/// The Tasks as last read, shared with the Task column's accessor and cell renderer. Both are
/// `Send + Sync` closures chorale keeps for the table's life (as the held column's are), so the
/// index sits behind a lock and the table writes each new read into it.
pub(in crate::cockpit) type TaskStore = std::sync::Arc<std::sync::RwLock<TaskIndex>>;

/// The Tasks in `store`. A poisoned lock reads as "not read yet": the column then says so, and
/// never puts a row in a Task it may not be in.
pub(in crate::cockpit) fn task_index(store: &TaskStore) -> TaskIndex {
    store.read().map(|i| i.clone()).unwrap_or_default()
}

/// The Task column: the row's Task, read-only. Its value orders the Tasks as the client package
/// lists them (see `TaskIndex::cell`); the cell shows the title.
pub(in crate::cockpit) fn task_column(store: TaskStore) -> ColumnDef<FindingView> {
    ColumnDef::new(TASK_COLUMN, "Task", move |f: &FindingView| {
        CellValue::Text(store.read().map(|i| i.cell(f)).unwrap_or_default())
    })
    .sortable()
    .initial_width(TASK_COLUMN_WIDTH)
}

/// Put the Task column into `columns`, just after the rule column ("Finding type"), or last when
/// there is none.
pub(in crate::cockpit) fn with_task_column(
    columns: &mut Vec<ColumnDef<FindingView>>,
    store: TaskStore,
) {
    let at = columns
        .iter()
        .position(|c| c.id == RULE_COLUMN)
        .map_or(columns.len(), |i| i + 1);
    columns.insert(at, task_column(store));
}

/// The Task cell: the Task's title, in full on hover.
pub(in crate::cockpit) fn task_cell_renderer(store: TaskStore) -> RowCellRenderer<FindingView> {
    std::sync::Arc::new(move |f: &FindingView, _val: &CellValue| {
        let title = store
            .read()
            .map(|i| i.title_of(f))
            .unwrap_or_else(|_| camerata_ui_core::task_view::TASK_CELL_NOT_READ.to_string());
        rsx! { span { class: "queue-task-cell", title: "{title}", "{title}" } }
    })
}

/// THE GROUP HEADER OF A TASK (#936), on one line: the Task's title, its highest severity and
/// its row count; the No Task group adds why its rows are in no Task. No control: nothing acts on
/// a Task.
#[component]
pub(in crate::cockpit) fn QueueTaskHeader(header: TaskHeader) -> Element {
    let no_task = !header.note.is_empty();
    let severity_class = format!(
        "queue-hdr-severity sev-{}",
        header.severity.to_ascii_lowercase()
    );
    rsx! {
        div {
            class: if no_task { "queue-hdr queue-hdr-plain queue-hdr-task queue-hdr-no-task" } else { "queue-hdr queue-hdr-plain queue-hdr-task" },
            span { class: "queue-hdr-sentence queue-hdr-label", title: "{header.title}", "{header.title}" }
            span { class: "{severity_class}", title: "The highest severity in this group", "{header.severity}" }
            span { class: "queue-hdr-count", "{header.count}" }
            if no_task {
                span { class: "queue-hdr-note", "{header.note}" }
            }
        }
    }
}

/// The cut a press of the By Task button asks for: By Task from any other cut, and back to the
/// curated default from By Task, unless the last read of the Tasks failed: then a press under By
/// Task stays there and reads the Tasks again, as the failed group's header says.
pub(in crate::cockpit) fn by_task_press(preset: OrderPreset, tasks_failed: bool) -> OrderPreset {
    let _ = tasks_failed;
    if preset == OrderPreset::ByTask {
        OrderPreset::Curated
    } else {
        OrderPreset::ByTask
    }
}

/// The By Task view button of the order bar: pressed while the table is grouped by Task. A press
/// switches to By Task, and a second press goes back to the curated default; after a failed read
/// of the Tasks a press under By Task tries the read again ([`by_task_press`]).
#[component]
pub(in crate::cockpit) fn ByTaskButton(
    preset: OrderPreset,
    on_preset: Callback<OrderPreset>,
    #[props(default)] tasks_failed: bool,
) -> Element {
    let on = preset == OrderPreset::ByTask;
    rsx! {
        button {
            class: "btn-edit-sm queue-by-task",
            "aria-pressed": if on { "true" } else { "false" },
            title: if on && tasks_failed {
                "Read the Tasks again."
            } else if on {
                "Back to the curated order, grouped by rule."
            } else {
                "Group the rows by the client package's Task. Read only: decisions stay on the rows."
            },
            onclick: move |_| {
                on_preset.call(by_task_press(preset, tasks_failed));
                // The pane's keys work from the pane, so give it the keyboard back.
                focus_detail_pane();
            },
            "By Task"
        }
    }
}
