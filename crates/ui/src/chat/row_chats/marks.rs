//! What the review screen and the chat share about the conversations kept per row: which rows have
//! one, and the way from a conversation back to its row in the table.

use std::collections::HashMap;

use camerata_api_types::row_chat::{RowChatLine, RowChatList};
use camerata_ui_core::row_chat::questions_words;
use camerata_ui_core::tree::export::Door;
use chrono::{DateTime, Local, NaiveDateTime};
use dioxus::prelude::*;

use super::wire;
use crate::cockpit::CockpitView;

/// The conversations of one project as they were last read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Marks {
    pub project: String,
    pub list: RowChatList,
    /// Why the list could not be read.
    pub problem: Option<String>,
    /// By the key the row has in the latest inspection: its newest conversation in the list.
    by_key: HashMap<String, usize>,
}

impl Marks {
    fn new(project: String, read: Result<RowChatList, wire::Refused>) -> Self {
        let (list, problem) = match read {
            Ok(list) => (list, None),
            Err(e) => (RowChatList::default(), Some(e.message)),
        };
        let mut by_key = HashMap::new();
        for (i, line) in list.chats.iter().enumerate() {
            let key = line.place.row.as_ref().unwrap_or(&line.row).key.clone();
            by_key.entry(key).or_insert(i);
        }
        Self {
            project,
            list,
            problem,
            by_key,
        }
    }

    pub(crate) fn of_row(&self, project: &str, key: &str) -> Option<&RowChatLine> {
        let i = self.by_key.get(key).filter(|_| self.project == project)?;
        self.list.chats.get(*i)
    }
}

fn local(at: &str) -> Option<NaiveDateTime> {
    let at = DateTime::parse_from_rfc3339(at).ok()?;
    Some(at.with_timezone(&Local).naive_local())
}

/// "3 questions, last one today at 10:14 PM".
pub(crate) fn words(line: &RowChatLine) -> String {
    let now = Local::now().naive_local();
    questions_words(line.questions, local(&line.last_at), now)
}

/// "on Nov 2 at 10:14 PM", or nothing when the time cannot be read.
pub(super) fn when(at: &str) -> Option<String> {
    let now = Local::now().naive_local();
    Some(camerata_ui_core::row_chat::when_words(local(at)?, now))
}

/// Which rows have a conversation. One for the app: the chat writes it, the Ask buttons read it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct RowChatMarks {
    pub now: Signal<Marks>,
    /// Counts the reads, so an answer never takes the place of a newer one.
    reads: Signal<u64>,
    /// The project and repository whose source was deleted last, for the chat.
    deleted: Signal<Option<(String, String)>>,
}

impl RowChatMarks {
    /// `project` is the one open now: what was read of another one goes.
    pub(crate) fn open(mut self, project: &str) {
        if self.now.peek().project != project {
            let none = Ok(RowChatList::default());
            self.now.set(Marks::new(project.to_string(), none));
        }
    }

    pub(crate) fn deleted_source(self) -> ReadSignal<Option<(String, String)>> {
        self.deleted.into()
    }

    /// The source of `repo` was deleted, and with it the conversations about its rows.
    pub(crate) async fn source_deleted(mut self, project: &str, repo: &str) {
        self.deleted
            .set(Some((project.to_string(), repo.to_string())));
        self.read_again(project).await;
    }

    /// Read the conversations of `project` again, unless another one is open by now.
    pub(crate) async fn read_again(mut self, project: &str) {
        if project.is_empty() || self.now.peek().project != project {
            return;
        }
        *self.reads.write() += 1;
        let this = *self.reads.peek();
        let read = wire::list(project).await;
        if *self.reads.peek() == this && self.now.peek().project == project {
            self.now.set(Marks::new(project.to_string(), read));
        }
    }
}

/// The app's marks, or this component's own where the app provides none.
pub(crate) fn use_row_chat_marks() -> RowChatMarks {
    let own = own_marks();
    try_use_context::<RowChatMarks>().unwrap_or(own)
}

fn own_marks() -> RowChatMarks {
    RowChatMarks {
        now: use_signal(Marks::default),
        reads: use_signal(|| 0),
        deleted: use_signal(|| None),
    }
}

/// The row a person goes back to from its conversation, until the table has taken it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ChatDoor(pub Signal<Option<Door>>);

/// What the app provides over the cockpit and the chat.
pub(crate) fn provide_row_chats() {
    let marks = own_marks();
    use_context_provider(|| marks);
    let door = use_signal(|| Option::<Door>::None);
    use_context_provider(|| ChatDoor(door));
}

/// The review of `project` is on screen: read its conversations, and again when it shows another
/// inspection (`run`), whose rows can have other keys.
pub(crate) fn use_row_chats_of(project: &str, run: ReadSignal<Option<String>>) {
    let marks = try_use_context::<RowChatMarks>();
    let project = project.to_string();
    use_effect(move || {
        if run.read().is_none() {
            return;
        }
        if let Some(marks) = marks {
            let project = project.clone();
            marks.open(&project);
            spawn(async move { marks.read_again(&project).await });
        }
    });
}

/// Hand a row the chat goes back to on to the table's own door.
pub(crate) fn use_chat_door(mut table: Signal<Option<Door>>) {
    let door = try_use_context::<ChatDoor>();
    use_effect(move || {
        let Some(mut door) = door else {
            return;
        };
        let wanted = door.0.read().clone();
        if wanted.is_some() {
            door.0.set(None);
            table.set(wanted);
        }
    });
}

/// The table is on the Inspection page: go there for a row the chat goes back to.
pub(crate) fn use_chat_door_view(mut view: Signal<CockpitView>) {
    let door = try_use_context::<ChatDoor>();
    use_effect(move || {
        if door.is_some_and(|d| d.0.read().is_some()) && *view.peek() != CockpitView::Onboard {
            view.set(CockpitView::Onboard);
        }
    });
}
