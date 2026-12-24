//! The line over every screen that says why there is no server and what to do.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

use dioxus::prelude::*;
use tokio::sync::{watch, Notify};

/// The mark of the button that starts the server.
const CTRL_START: &str = "server-start";

/// What the line says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct News {
    text: String,
    /// Whether it has the button that starts the server.
    start_again: bool,
}

/// What passes between the part that keeps the server running and the screen.
pub struct Line {
    news: watch::Sender<Option<News>>,
    /// The person pressed Start again.
    pub start: Notify,
    /// The server on the address is not known to be one of this app's build and folders.
    unknown_server: AtomicBool,
}

/// The line of this app.
pub static LINE: LazyLock<Line> = LazyLock::new(Line::new);

impl Line {
    pub fn new() -> Self {
        Self {
            news: watch::channel(None).0,
            start: Notify::new(),
            unknown_server: AtomicBool::new(false),
        }
    }

    fn set(&self, news: Option<News>) {
        self.news.send_if_modified(|now| {
            let changed = *now != news;
            *now = news;
            changed
        });
    }

    pub fn clear(&self) {
        self.set(None);
    }

    /// Say what the app does; the person has nothing to do.
    pub fn say(&self, text: impl Into<String>) {
        self.set(Some(News {
            text: text.into(),
            start_again: false,
        }));
    }

    /// Say what the person can do before pressing Start again.
    pub fn ask(&self, text: impl Into<String>) {
        self.set(Some(News {
            text: text.into(),
            start_again: true,
        }));
    }

    /// Whether the server that answers from now on may take nothing: one that was just started and
    /// not compared yet, or one of another build or on other folders.
    pub fn hold(&self, hold: bool) {
        self.unknown_server.store(hold, Ordering::SeqCst);
    }

    /// Whether what a person decided waits, although a server may answer.
    pub fn holds(&self) -> bool {
        self.unknown_server.load(Ordering::SeqCst)
    }

    /// Whether the line waits for the person.
    pub fn asks(&self) -> bool {
        self.news.borrow().as_ref().is_some_and(|n| n.start_again)
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        let news = self.news.borrow();
        news.as_ref().map(|n| n.text.clone()).unwrap_or_default()
    }
}

#[component]
pub fn ServerLine() -> Element {
    let mut line = use_signal(|| None);
    use_future(move || async move {
        let mut news = LINE.news.subscribe();
        loop {
            let now = news.borrow_and_update().clone();
            line.set(now);
            if news.changed().await.is_err() {
                break;
            }
        }
    });
    let Some(News { text, start_again }) = line() else {
        return rsx! {};
    };
    rsx! {
        div { class: "server-line", role: "alert",
            span { "{text}" }
            if start_again {
                button {
                    class: "btn-edit-sm",
                    "data-control": CTRL_START,
                    onclick: move |_| LINE.start.notify_one(),
                    "Start again"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::click_harness::Mounted;

    fn line_alone() -> Element {
        rsx! {
            ServerLine {}
        }
    }

    #[tokio::test]
    async fn the_line_says_what_happens_and_its_button_asks_for_a_start() {
        LINE.say("It is starting.");
        let mut screen = Mounted::mount_app(line_alone);
        let html = screen
            .until("the line", |html| html.contains("It is starting."))
            .await;
        assert!(!html.contains("server-start"), "nothing to press: {html}");

        LINE.ask("Quit that program.");
        screen
            .until("the button", |html| {
                html.contains("Quit that program.") && html.contains("server-start")
            })
            .await;
        screen.click(CTRL_START);
        tokio::time::timeout(Duration::from_secs(5), LINE.start.notified())
            .await
            .expect("the press asks for a start");

        LINE.clear();
        screen
            .until("no line", |html| !html.contains("server-line"))
            .await;
    }
}
