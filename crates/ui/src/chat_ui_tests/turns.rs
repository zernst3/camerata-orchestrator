//! #1136 part 2, mounted: the real `ChatBubble` against the stub server. A finished turn is
//! summarized once on the Chat router model, the next question carries the earlier turns as
//! summaries and the last two whole, and the panel lists the same earlier-turns source as the
//! directory.

use super::*;

/// The posts that are summary calls (the router's and the answering calls are separate).
async fn summary_posts(stub: &Stub) -> Vec<serde_json::Value> {
    stub.requests_to("POST", "/api/chat")
        .await
        .into_iter()
        .filter(crate::chat::tests_router::is_summary_post)
        .collect()
}

async fn ask(page: &mut Page, text: &str) {
    ask_by(page, text, false).await;
}

/// Ask on the send path the test names: the Send button or Enter.
async fn ask_by(page: &mut Page, text: &str, by_button: bool) {
    page.type_text(text).await;
    if by_button {
        page.click_send().await;
    } else {
        page.press_enter().await;
    }
    // The answer, then the summary call that follows it.
    page.settle(700).await;
}

/// FOUR QUESTIONS on a seeded project: one summary post per finished turn (Chat router model,
/// the project's id, no history), the fourth answer carries the last two exchanges whole and the
/// first turn as its summary only, and the panel lists "Earlier turns of this chat (2)" (none
/// before the third turn).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_finished_turn_is_summarized_once_and_the_panel_lists_the_earlier_turns() {
    let stub = Stub::start("api", None).await;
    stub.registry_ok().await;
    stub.project(false, true).await;
    stub.chat_replies("ANSWER-TEXT").await;
    let _env = bff!(stub);
    let mut page = Page::mount(true, None).await;
    page.click_fab().await;
    page.settle_until("Project open: Faktura Test", 5000).await;
    ask(&mut page, "marker-q1 what is the first thing").await;
    ask(&mut page, "marker-q2 and the second").await;
    page.click_see_more().await;
    assert!(
        !page.html().contains("Earlier turns of this chat"),
        "two turns ride whole: no earlier-turns source yet"
    );
    ask(&mut page, "marker-q3 and the third").await;
    ask(&mut page, "marker-q4 and the fourth").await;
    let html = page.html();
    assert!(
        html.contains("Earlier turns of this chat (2)"),
        "the panel lists the earlier turns like the directory does; {html}"
    );

    let summaries = summary_posts(&stub).await;
    assert_eq!(summaries.len(), 4, "one summary call per finished turn");
    for s in &summaries {
        assert_eq!(s["model"], "claude-haiku-5-5", "the Chat router model: {s}");
        assert_eq!(s["project_id"], "proj-16", "{s}");
        assert_eq!(s["history"], serde_json::json!([]), "{s}");
    }
    let answers = stub.chat_posts().await;
    assert_eq!(answers.len(), 4, "{answers:?}");
    let fourth = &answers[3];
    assert_eq!(
        fourth["history"].as_array().unwrap().len(),
        4,
        "the last two exchanges ride whole: {fourth}"
    );
    let system = fourth["system"].as_str().unwrap();
    assert!(system.contains("EARLIER TURNS OF THIS CHAT"), "{system}");
    assert!(
        system.contains("- turn:1: ANSWER-TEXT"),
        "the summary rides: {system}"
    );
    assert!(
        !system.contains("marker-q1"),
        "the first turn is not in whole: {system}"
    );
}

/// A FAILED REPLY is not worth a summary call: the fixed rule stands in and no summary post goes
/// out.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failed_reply_makes_no_summary_call() {
    let stub = Stub::start("api", None).await;
    stub.registry_ok().await;
    stub.project(false, true).await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(500).set_body_string("model down"))
        .with_priority(1)
        .mount(&stub.server)
        .await;
    let _env = bff!(stub);
    let mut page = Page::mount(true, None).await;
    page.click_fab().await;
    page.settle_until("Project open: Faktura Test", 5000).await;
    ask(&mut page, "marker-q1 will this fail").await;
    assert!(
        summary_posts(&stub).await.is_empty(),
        "no summary call for a failed reply"
    );
}

/// LEAVING THE PROJECT while the summary call is out: the late summary lands on nothing, the
/// conversation stays cleared and the next question from the home screen carries no history.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_summary_that_returns_after_the_chat_was_cleared_stores_nothing() {
    let stub = Stub::start("api", None).await;
    stub.registry_ok().await;
    stub.project(false, true).await;
    stub.chat_replies_after("LATE-ANSWER", 1200).await;
    let _env = bff!(stub);
    let mut page = Page::mount(true, None).await;
    page.click_fab().await;
    page.settle_until("Project open: Faktura Test", 5000).await;
    page.type_text("marker-q1 slow one").await;
    page.press_enter().await;
    page.settle_until("LATE-ANSWER", 6000).await;
    // The answer is shown; its summary call is now in flight. Leave the project.
    page.set_project_open(false).await;
    page.settle(2500).await;
    let html = page.html();
    assert!(!html.contains("LATE-ANSWER"), "{html}");
    assert!(html.contains(NO_PROJECT_LINE), "{html}");
    page.type_text("Anything else?").await;
    page.press_enter().await;
    let posts = stub.chat_posts().await;
    let last = posts.last().unwrap();
    assert_eq!(last["history"], serde_json::json!([]), "{last}");
    assert!(last["project_id"].is_null());
}

/// THE REAL TAG. Three questions on a seeded project, then the context fetch starts failing, then
/// a fourth question: that request names no project, so every `/api/chat` post of it (router,
/// answer) has a null project, no history and none of the earlier turns anywhere. This holds
/// only because the chat tags each answer with the project it ran under. `by_button` picks the
/// send path (the Send button or Enter).
async fn a_project_chat_whose_context_stops_loading_sends_none_of_its_turns(by_button: bool) {
    let stub = Stub::start("api", None).await;
    stub.registry_ok().await;
    stub.project(false, true).await;
    stub.chat_replies("earlier-answer-marker").await;
    let _env = bff!(stub);
    let mut page = Page::mount(true, None).await;
    page.click_fab().await;
    page.settle_until("Project open: Faktura Test", 5000).await;
    for q in ["earlier-q1 first", "earlier-q2 second", "earlier-q3 third"] {
        ask_by(&mut page, q, by_button).await;
    }
    let before = stub.requests_to("POST", "/api/chat").await.len();
    // From now on the context endpoint fails (the later mock wins by priority).
    Mock::given(method("GET"))
        .and(path("/api/projects/active/context"))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .mount(&stub.server)
        .await;
    ask_by(&mut page, "the fourth question", by_button).await;
    let posts: Vec<serde_json::Value> = stub
        .requests_to("POST", "/api/chat")
        .await
        .into_iter()
        .skip(before)
        .collect();
    assert!(
        posts.iter().any(|b| b["prompt"] == "the fourth question"),
        "the fourth question was sent: {posts:?}"
    );
    for b in &posts {
        assert!(b["project_id"].is_null(), "names no project: {b}");
        assert_eq!(b["history"], serde_json::json!([]), "no history: {b}");
        // The summary call that follows the fourth answer holds that turn's own question and
        // answer by design, so only the answer marker is allowed there; no earlier question may
        // ride any call.
        let summary = crate::chat::tests_router::is_summary_post(b);
        for field in ["system", "prompt"] {
            let text = b[field].as_str().unwrap_or_default();
            assert!(
                !text.contains("earlier-q"),
                "an earlier question rode the request in {field}: {b}"
            );
            assert!(
                summary || !text.contains("earlier-answer-marker"),
                "an earlier answer rode the request in {field}: {b}"
            );
        }
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failed_context_sends_none_of_the_projects_turns_by_enter() {
    a_project_chat_whose_context_stops_loading_sends_none_of_its_turns(false).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failed_context_sends_none_of_the_projects_turns_by_the_button() {
    a_project_chat_whose_context_stops_loading_sends_none_of_its_turns(true).await;
}
