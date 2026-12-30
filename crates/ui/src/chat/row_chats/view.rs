//! What the chat draws of the conversations kept per row: the list of them, the strip that names
//! the row, its questions and answers, and the question before a row is started afresh.

use camerata_api_types::row_chat::{ChatId, ChatRow, RowChatLine};
use camerata_ui_core::tree::export::Door;
use dioxus::prelude::*;

use super::super::{AiTurn, PressedPlace};
use super::marks::{when, words, ChatDoor, Marks};
use super::{AskNo, Talk};

/// The `data-test` marks of what can be clicked here, for the mounted tests.
pub(crate) mod mark {
    pub(crate) const TALKS: &str = "chat-talks";
    pub(crate) const TALK_GENERAL: &str = "chat-talk-general";
    pub(crate) const SHOW_ROW: &str = "chat-show-row";
    pub(crate) const TO_GENERAL: &str = "chat-general";
    pub(crate) const ASK_AGAIN: &str = "chat-ask-again";
    pub(crate) const AFRESH_DELETE: &str = "chat-afresh-delete";
    pub(crate) const AFRESH_KEEP: &str = "chat-afresh-keep";
    pub(crate) const AFRESH_CANCEL: &str = "chat-afresh-cancel";
}

pub(in crate::chat) const GENERAL_CHAT: &str = "General chat";
const GONE: &str = "This finding could not be found again in the latest inspection, so no further \
                    question can be asked about it. The conversation can still be read.";
const GONE_SHORT: &str = "not found again in the latest inspection";

/// Why no question can be sent on `talk`.
pub(in crate::chat) fn gone_block(talk: &Talk) -> Option<String> {
    talk.row_is_gone().then(|| GONE.to_string())
}

/// `src/api/orders.rs:41`.
fn place_words(row: &ChatRow) -> String {
    match row.line {
        0 => row.path.clone(),
        line => format!("{}:{line}", row.path),
    }
}

/// Take the table to `row`.
pub(in crate::chat) fn go_to_row(door: Option<ChatDoor>, row: &ChatRow, node_id: &str) {
    if let Some(mut door) = door {
        door.0.set(Some(Door::Site {
            key: row.key.clone(),
            rule_id: row.rule_id.clone(),
            node_id: node_id.to_string(),
        }));
    }
}

/// The project's conversations, newest first, behind one button.
#[component]
pub(in crate::chat) fn TalkList(
    marks: Marks,
    /// The conversation on screen; `None` for the general chat.
    shown: Option<ChatId>,
    on_open: EventHandler<RowChatLine>,
    on_general: EventHandler<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let lines = marks.list.chats;
    if lines.is_empty() && marks.problem.is_none() && !marks.list.set_aside {
        return rsx! {};
    }
    rsx! {
        div { class: "chat-talks",
            if let Some(why) = &marks.problem {
                p { class: "chat-talk-problem", "The conversations about rows could not be read: {why}" }
            }
            if marks.list.set_aside {
                p { class: "chat-talk-problem",
                    "The file with this project's conversations about rows was damaged. It was put aside, and a new one is started."
                }
            }
            if !lines.is_empty() {
                button {
                    class: "chat-context-toggle",
                    "data-test": mark::TALKS,
                    aria_expanded: "{open()}",
                    onclick: move |_| open.toggle(),
                    if open() { "Hide conversations" } else { "Conversations about rows ({lines.len()})" }
                }
            }
            if open() && !lines.is_empty() {
                ul { class: "chat-talk-list",
                    li {
                        button {
                            class: if shown.is_none() { "chat-talk on" } else { "chat-talk" },
                            "data-test": mark::TALK_GENERAL,
                            onclick: move |_| {
                                open.set(false);
                                on_general.call(());
                            },
                            "{GENERAL_CHAT}"
                        }
                    }
                    for line in lines {
                        li { key: "{line.id.0}",
                            button {
                                class: if shown.as_ref() == Some(&line.id) { "chat-talk on" } else { "chat-talk" },
                                "data-test": "chat-talk-{line.id.0}",
                                onclick: {
                                    let line = line.clone();
                                    move |_| {
                                        open.set(false);
                                        on_open.call(line.clone());
                                    }
                                },
                                span { class: "chat-finding-rule",
                                    "{line.place.row.as_ref().unwrap_or(&line.row).rule_id}"
                                }
                                span { class: "chat-finding-loc",
                                    "{place_words(line.place.row.as_ref().unwrap_or(&line.row))}"
                                }
                                span { class: "chat-talk-when",
                                    "{words(&line)}"
                                    if line.place.row.is_none() { ", {GONE_SHORT}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Which row the conversation on screen is about.
#[component]
pub(in crate::chat) fn RowStrip(
    row: ChatRow,
    /// `None` when there is no such row to go to.
    on_row: Option<EventHandler<()>>,
    on_general: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "chat-finding-banner", "data-test": "chat-row-strip",
            span { class: "chat-finding-label", "About" }
            span { class: "chat-finding-rule", "{row.rule_id}" }
            span { class: "chat-finding-loc", "{place_words(&row)}" }
            if let Some(on_row) = on_row {
                button {
                    class: "chat-context-toggle",
                    "data-test": mark::SHOW_ROW,
                    onclick: move |_| on_row.call(()),
                    "Show the row"
                }
            }
            button {
                class: "chat-context-toggle",
                "data-test": mark::TO_GENERAL,
                onclick: move |_| on_general.call(()),
                "{GENERAL_CHAT}"
            }
        }
    }
}

/// The questions about one row and their answers.
#[component]
pub(in crate::chat) fn TalkTurns(
    talk: Talk,
    /// Nothing can be sent now.
    blocked: bool,
    on_again: EventHandler<AskNo>,
    /// A place below an answer was pressed.
    on_place: Callback<PressedPlace>,
) -> Element {
    let earlier = talk.held_earlier();
    let started = talk.place.earlier.as_deref().and_then(when);
    let started = started.map_or(String::new(), |when| format!(", started {when}"));
    let gone = talk.row_is_gone();
    let other_place_than = talk.place.other_place_than;
    let blocked = blocked || talk.waiting();
    rsx! {
        for (i, a) in talk.asked.into_iter().enumerate() {
            div { key: "{a.no.0}", class: "chat-exchange",
                if let Some(line) = a.line_before.filter(|_| i > 0) {
                    p { class: "chat-earlier", "data-test": "chat-line-before",
                        "Up to here this was about line {line}. This code stood or stands in more than one place in this file, so from here on it can be about another one of them."
                    }
                }
                div { class: "chat-turn you",
                    div { class: "chat-turn-text", "{a.question}" }
                }
                if let Some(answer) = &a.answer {
                    AiTurn {
                        text: answer.text.clone(),
                        looked_at: answer.looked_at.clone(),
                        on_place,
                    }
                } else if a.waiting {
                    div { class: "chat-turn ai",
                        div { class: "chat-turn-text dim", "thinking…" }
                    }
                }
                if a.unanswered() {
                    div { class: "chat-unanswered", "data-test": "chat-unanswered",
                        span { "This question has no answer." }
                        button {
                            class: "chat-context-toggle",
                            "data-test": mark::ASK_AGAIN,
                            disabled: blocked,
                            onclick: move |_| on_again.call(a.no),
                            "Ask again"
                        }
                    }
                }
                if let Some(problem) = &a.problem {
                    p { class: "chat-talk-problem", "{problem}" }
                }
                if i + 1 == earlier {
                    p { class: "chat-earlier", "data-test": "chat-earlier",
                        "Up to here this was held on an earlier inspection{started}."
                        if !gone { " The next question is about the finding as it is now." }
                    }
                }
            }
        }
        if gone {
            p { class: "chat-earlier", "{GONE}" }
        }
        if let Some(line) = other_place_than {
            p { class: "chat-earlier", "data-test": "chat-other-place",
                "This code stood or stands in more than one place in this file, so this can be another one of them. The last question was asked about line {line}."
            }
        }
    }
}

/// What a person can do with the conversation so far when the row is started afresh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::chat) enum Afresh {
    Delete,
    Keep,
    Cancel,
}

#[component]
pub(in crate::chat) fn AfreshQuestion(on_choice: EventHandler<Afresh>) -> Element {
    rsx! {
        div { class: "chat-afresh", role: "group", "aria-label": "Start this row afresh",
            p { "Start this row afresh? The conversation so far can be deleted, or kept in the list." }
            div { class: "chat-afresh-choices",
                button {
                    class: "btn-edit-sm",
                    "data-test": mark::AFRESH_DELETE,
                    onclick: move |_| on_choice.call(Afresh::Delete),
                    "Delete it"
                }
                button {
                    class: "btn-edit-sm",
                    "data-test": mark::AFRESH_KEEP,
                    onclick: move |_| on_choice.call(Afresh::Keep),
                    "Keep it"
                }
                button {
                    class: "btn-edit-sm",
                    "data-test": mark::AFRESH_CANCEL,
                    onclick: move |_| on_choice.call(Afresh::Cancel),
                    "Cancel"
                }
            }
        }
    }
}
