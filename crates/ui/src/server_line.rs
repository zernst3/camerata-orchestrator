//! The line over every screen that says why there is no server and what to do.

use crate::cockpit::long_text::RuleWords;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use camerata_ui::app_folder::AppFolder;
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
    hold: Mutex<Hold>,
}

/// Whether what a person decided waits.
#[derive(Default)]
struct Hold {
    /// The server on the address is not known to be one of this app's build and folders.
    held: bool,
    /// A watch looks at the server. Without one nobody would let go of a hold again.
    watched: bool,
    /// How many requests did not reach a server.
    lost: u64,
}

/// A watch looks at the server for as long as this lives.
pub struct Watched<'a>(&'a Line);

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        self.0.held().watched = false;
    }
}

/// The line of this app.
pub static LINE: LazyLock<Line> = LazyLock::new(Line::new);

impl Line {
    pub fn new() -> Self {
        Self {
            news: watch::channel(None).0,
            start: Notify::new(),
            hold: Mutex::default(),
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

    fn held(&self) -> MutexGuard<'_, Hold> {
        self.hold.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the server that answers from now on may take nothing: the last one is gone and
    /// another may be on its address next, or this one was not compared yet, or it is one of another
    /// build or on other folders.
    pub fn hold(&self, hold: bool) {
        self.held().held = hold;
    }

    /// Whether what a person decided waits, although a server may answer.
    pub fn holds(&self) -> bool {
        self.held().held
    }

    pub fn watched(&self) -> Watched<'_> {
        self.held().watched = true;
        Watched(self)
    }

    /// A request did not reach the server: hold until the watch has looked again.
    pub fn lost_a_request(&self) {
        let mut hold = self.held();
        hold.lost += 1;
        hold.held |= hold.watched;
    }

    pub fn lost(&self) -> u64 {
        self.held().lost
    }

    /// The server was seen to be this app's. `lost` is [`Self::lost`] from before that look: a
    /// request that failed since says that it may be gone again.
    pub fn let_go(&self, lost: u64) {
        let mut hold = self.held();
        hold.held &= hold.lost != lost;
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

/// Why nothing is sent while [`Line::holds`].
pub const NOT_KNOWN: &str = "the app has no server yet that it knows to be its own";

/// Send `request`, which changes or reads what belongs to `folder`, or starts paid work in it, and
/// name the folder in it. Nothing goes to a server that is not known to be this app's: it may be one
/// of another build on the same address, or one the app has just started. `Err` says why no server
/// took it.
pub async fn sent(
    folder: &AppFolder,
    request: reqwest::RequestBuilder,
) -> Result<reqwest::Response, String> {
    let answer = try_sent(&crate::bff_base(), folder, request).await;
    answer.map_err(|why| match why {
        NotSent::Held => format!("{NOT_KNOWN}."),
        NotSent::Lost(e) => format!("the server could not be reached ({e})."),
    })
}

/// Why a request had no answer.
pub enum NotSent {
    /// Nothing was sent: [`Line::holds`].
    Held,
    Lost(reqwest::Error),
}

/// [`sent`] to the server on `base`, for a caller that tells the failures apart.
pub async fn try_sent(
    base: &str,
    folder: &AppFolder,
    request: reqwest::RequestBuilder,
) -> Result<reqwest::Response, NotSent> {
    if LINE.holds() {
        return Err(NotSent::Held);
    }
    let answer = async {
        folder.learn(base).await?;
        folder.named(request).send().await
    };
    answer.await.map_err(|e| {
        LINE.lost_a_request();
        NotSent::Lost(e)
    })
}

/// Why the server refused, from its answer: the routes do not all use the same field.
pub fn refusal(answer: &serde_json::Value) -> Option<&str> {
    ["reason", "error", "message"]
        .iter()
        .find_map(|field| answer[*field].as_str())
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
            span { RuleWords { text: text } }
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

    #[test]
    fn a_lost_request_holds_until_a_look_that_began_after_it() {
        let line = Line::new();
        line.lost_a_request();
        assert!(!line.holds(), "nobody would let go again");

        let watched = line.watched();
        let before = line.lost();
        line.lost_a_request();
        assert!(line.holds());
        line.let_go(before);
        assert!(line.holds(), "the look is older than the loss");
        line.let_go(line.lost());
        assert!(!line.holds());

        drop(watched);
        line.lost_a_request();
        assert!(!line.holds());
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
