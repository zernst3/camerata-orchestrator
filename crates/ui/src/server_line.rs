//! The line over every screen that says why there is no server and what to do.

use std::sync::LazyLock;

use dioxus::prelude::*;
use tokio::sync::watch;

/// What the line says; `None` draws none.
pub type Line = watch::Sender<Option<String>>;

/// The line of this app.
pub static LINE: LazyLock<Line> = LazyLock::new(|| watch::channel(None).0);

#[component]
pub fn ServerLine() -> Element {
    let mut line = use_signal(|| None);
    use_future(move || async move {
        let mut news = LINE.subscribe();
        loop {
            let now = news.borrow_and_update().clone();
            line.set(now);
            if news.changed().await.is_err() {
                break;
            }
        }
    });
    let Some(text) = line() else {
        return rsx! {};
    };
    rsx! {
        div { class: "server-line", role: "alert", "{text}" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::click_harness::Mounted;

    fn line_alone() -> Element {
        rsx! {
            ServerLine {}
        }
    }

    #[tokio::test]
    async fn the_line_shows_while_there_is_something_to_say() {
        LINE.send_replace(Some("node uses the address.".to_string()));
        let mut screen = Mounted::mount_app(line_alone);
        screen
            .until("the line", |html| {
                html.contains("node uses the address.") && html.contains("alert")
            })
            .await;
        LINE.send_replace(None);
        screen
            .until("no line", |html| !html.contains("server-line"))
            .await;
    }
}
