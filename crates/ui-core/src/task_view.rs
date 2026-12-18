//! The review table's By Task view and Task column (#936), as pure data with no rendering
//! framework.
//!
//! The client package's top level is the Task (#690): one thing a developer needs to do, covering
//! one or more Fixes. The server works the Tasks out by the client package's own rules and says
//! which Task each row is in (`GET /api/projects/:id/review/tasks`, [`ReviewTasksView`]). This
//! module turns that answer into what the Queue table needs:
//!
//! - the Task column's value and text for a row ([`TaskIndex::cell`], [`TaskIndex::title_of`]);
//! - the order of the rows under By Task ([`order_by_task`]): Tasks in the client package's
//!   order, the rows with no Task last, each Task's rows in the order they already had;
//! - the group headers ([`task_groups`], [`TaskHeader`]): the Task's title, its highest severity
//!   and its row count, and one clearly labeled group for the rows with no Task.
//!
//! Nothing here acts on a Task. Review actions stay on rows.

use camerata_api_types::review_view::{ReviewTask, ReviewTasksView};

use crate::triage::{finding_key, severity_rank, FindingView};

/// The title of the group that holds the rows in no Task.
pub const NO_TASK_TITLE: &str = "No Task";

/// What the No Task group's header says beside its title.
pub const NO_TASK_NOTE: &str =
    "Rows the client package puts in no Task: ruled out, accepted as risk, conventions and rules not checked";

/// The title of the one group while the Tasks have not been read.
pub const TASKS_NOT_READ_TITLE: &str = "Tasks not read yet";

/// What the Task cell says while the Tasks have not been read.
pub const TASK_CELL_NOT_READ: &str = "Not read yet";

/// The start of the one group's title when the Tasks could not be read; the reason follows.
pub const TASKS_FAILED_TITLE: &str = "Tasks could not be read";

/// What follows the reason when the Tasks could not be read.
pub const TASKS_RETRY_HINT: &str = "Press By Task to try again.";

/// What the Task cell says when the Tasks could not be read.
pub const TASK_CELL_FAILED: &str = "Could not read";

/// The one group's title when the Tasks could not be read: "Tasks could not be read: <reason>.
/// Press By Task to try again."
pub fn tasks_failed_title(reason: &str) -> String {
    let reason = reason.trim().trim_end_matches('.');
    if reason.is_empty() {
        format!("{TASKS_FAILED_TITLE}. {TASKS_RETRY_HINT}")
    } else {
        format!("{TASKS_FAILED_TITLE}: {reason}. {TASKS_RETRY_HINT}")
    }
}

/// Where a row stands in the Task order: its Task's position, or after every Task.
const NO_TASK_POSITION: usize = usize::MAX;

/// The Tasks of the run and the Task of each row, as the server answered them. The default is
/// "not read yet": every row is then in one group that says so, never in a No Task group that
/// would claim the client package leaves it out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskIndex {
    read: Option<ReviewTasksView>,
    /// The position of each listed row's Task, by site key.
    at: std::collections::HashMap<String, usize>,
    /// Why the last read failed, when it did (then `read` is `None`).
    failed: Option<String>,
}

impl TaskIndex {
    /// The index over the server's answer. A row listed under two Tasks is in the first.
    pub fn of(view: ReviewTasksView) -> Self {
        let mut at = std::collections::HashMap::new();
        for (position, task) in view.tasks.iter().enumerate() {
            for key in &task.rows {
                at.entry(key.clone()).or_insert(position);
            }
        }
        Self {
            read: Some(view),
            at,
            failed: None,
        }
    }

    /// The index after a read of the Tasks failed with `reason`. Every row is then in one group
    /// that says the Tasks could not be read and how to try again, never in a Task or in No Task.
    pub fn failed(reason: impl Into<String>) -> Self {
        Self {
            failed: Some(reason.into()),
            ..Self::default()
        }
    }

    /// Why the last read of the Tasks failed, when it did.
    pub fn failure(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Whether the Tasks have been read.
    pub fn is_read(&self) -> bool {
        self.read.is_some()
    }

    /// The Task `f` is in, with its position in the client package's order.
    pub fn task_of(&self, f: &FindingView) -> Option<(usize, &ReviewTask)> {
        let view = self.read.as_ref()?;
        let at = *self.at.get(&finding_key(f))?;
        view.tasks.get(at).map(|t| (at, t))
    }

    /// Where `f` stands in the Task order: its Task's position, or after every Task.
    fn position(&self, f: &FindingView) -> usize {
        self.task_of(f).map_or(NO_TASK_POSITION, |(at, _)| at)
    }

    /// The Task column's VALUE for `f`, which the By Task view groups by and a click on the column
    /// header sorts by. Unique for each Task (two Tasks may share a title) and ordered as the
    /// client package lists the Tasks, with the rows in no Task last. The cell shows
    /// [`Self::title_of`]; this value is never read as text by a person.
    pub fn cell(&self, f: &FindingView) -> String {
        match self.task_of(f) {
            // Zero-padded so the column's text sort is the Task order.
            Some((at, task)) => format!("{:06} {}", at + 1, task.title),
            // `~` sorts after every digit, so these rows come last on a sort.
            None if self.is_read() => format!("~ {NO_TASK_TITLE}"),
            None if self.failed.is_some() => format!("~ {TASKS_FAILED_TITLE}"),
            None => format!("~ {TASKS_NOT_READ_TITLE}"),
        }
    }

    /// The Task column's TEXT for `f`: its Task's title, [`NO_TASK_TITLE`],
    /// [`TASK_CELL_FAILED`] after a failed read or [`TASK_CELL_NOT_READ`] before the Tasks are
    /// read.
    pub fn title_of(&self, f: &FindingView) -> String {
        match self.task_of(f) {
            Some((_, task)) => task.title.clone(),
            None if self.is_read() => NO_TASK_TITLE.to_string(),
            None if self.failed.is_some() => TASK_CELL_FAILED.to_string(),
            None => TASK_CELL_NOT_READ.to_string(),
        }
    }
}

/// `rows` in the By Task order: Tasks in the client package's order, the rows in no Task last.
/// A stable sort, so each Task's rows keep the order they were given (the curated order).
pub fn order_by_task<T>(
    index: &TaskIndex,
    mut rows: Vec<(T, FindingView)>,
) -> Vec<(T, FindingView)> {
    rows.sort_by_key(|(_, f)| index.position(f));
    rows
}

/// One group of the By Task view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskGroup {
    /// The group's key: the Task column's value ([`TaskIndex::cell`]) its rows share.
    pub key: String,
    /// The Task's title, or the No Task group's.
    pub title: String,
    /// The highest severity, lower case: the Task's own (the severity the client package prints
    /// for it); for the No Task group, the highest among its rows.
    pub severity: String,
    /// How many of the given rows are in it.
    pub rows: usize,
    /// The group of the rows in no Task.
    pub no_task: bool,
}

/// The groups the By Task view shows for `findings`, in the order it shows them: each Task with a
/// row here, in the client package's order, then the rows in no Task as one group at the end.
pub fn task_groups(index: &TaskIndex, findings: &[FindingView]) -> Vec<TaskGroup> {
    let mut by_position: std::collections::BTreeMap<usize, TaskGroup> =
        std::collections::BTreeMap::new();
    for f in findings {
        let at = index.position(f);
        let group = by_position
            .entry(at)
            .or_insert_with(|| match index.task_of(f) {
                Some((_, task)) => TaskGroup {
                    key: index.cell(f),
                    title: task.title.clone(),
                    severity: task.severity.to_ascii_lowercase(),
                    rows: 0,
                    no_task: false,
                },
                None => TaskGroup {
                    key: index.cell(f),
                    title: match index.failure() {
                        _ if index.is_read() => NO_TASK_TITLE.to_string(),
                        Some(reason) => tasks_failed_title(reason),
                        None => TASKS_NOT_READ_TITLE.to_string(),
                    },
                    severity: f.severity.to_ascii_lowercase(),
                    rows: 0,
                    no_task: index.is_read(),
                },
            });
        group.rows += 1;
        // A Task's severity is its own; the other group's is the highest among its rows.
        if at == NO_TASK_POSITION && severity_rank(&f.severity) < severity_rank(&group.severity) {
            group.severity = f.severity.to_ascii_lowercase();
        }
    }
    by_position.into_values().collect()
}

/// What a By Task group header says, word for word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskHeader {
    pub title: String,
    /// "Critical", "High", "Medium" or "Low".
    pub severity: String,
    /// "1 row" or "3 rows".
    pub count: String,
    /// The No Task group's note; empty for a Task.
    pub note: String,
}

impl TaskHeader {
    /// The header of `group`, with `rows` as its count (the table's own count of the group, which
    /// a column filter can make smaller than the group's).
    pub fn of(group: &TaskGroup, rows: usize) -> Self {
        Self {
            title: group.title.clone(),
            severity: crate::tree::severity_label(&group.severity),
            count: if rows == 1 {
                "1 row".to_string()
            } else {
                format!("{rows} rows")
            },
            note: if group.no_task {
                NO_TASK_NOTE.to_string()
            } else {
                String::new()
            },
        }
    }
}

#[cfg(test)]
#[path = "task_view/tests.rs"]
mod tests;
