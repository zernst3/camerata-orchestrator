//! Each row has a conversation of its own: the real cards of the stacked view beside the real
//! chat, over a stub that keeps the conversations as the server does.

use camerata_api_types::row_chat::{ChatId, ChatRow, ExchangeId, RowAnswer, RowChat, RowExchange};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use super::test_support::{ask_mark, AskPage, AskStub, FOCUSED_MARK, PROJECT_ID};
use super::tests::{flat_findings, StackRoot};
use super::AskTarget;
use crate::chat::tests_router::RoutedResponder;
use crate::chat::{mark, CHAT_NEW_MARK, CHAT_OPEN_AGAIN_MARK};

pub(super) fn row(n: usize) -> AskTarget {
    AskTarget::of_finding(&flat_findings()[n])
}

/// The chat answers `text`, after `delay_ms`.
pub(super) async fn replies(stub: &AskStub, text: &str, delay_ms: u64) {
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(RoutedResponder {
            text: text.to_string(),
            delay_ms,
        })
        .with_priority(1)
        .mount(&stub.server)
        .await;
}

/// The stub keeps a conversation about `target` already, held on `inspection`.
pub(super) fn keeps(stub: &AskStub, target: &AskTarget, inspection: &str, answer: Option<&str>) {
    let row = ChatRow {
        key: target.site_key.clone(),
        rule_id: target.rule_id.clone(),
        path: target.path.clone(),
        ..ChatRow::default()
    };
    let exchange = RowExchange {
        id: ExchangeId("question-0".into()),
        question: "EARLIER-QUESTION".into(),
        asked_at: "2026-11-02T10:14:00Z".into(),
        inspection: inspection.into(),
        line_before: None,
        answer: answer.map(|text| RowAnswer {
            text: text.into(),
            ..RowAnswer::default()
        }),
    };
    stub.chats.0.lock().unwrap().kept.push(RowChat {
        id: ChatId("chat-0".into()),
        row,
        exchanges: vec![exchange],
    });
}

pub(super) async fn ask_on(page: &mut AskPage, target: &AskTarget) {
    page.click(&ask_mark(target)).await;
    page.settle_until("Project open: Acme review", 3000).await;
    page.settle(400).await;
}

/// The markup of the Ask button of `target`.
fn button_of(html: &str, target: &AskTarget) -> String {
    let at = html.find(&ask_mark(target)).expect("the row's button");
    let from = html[..at].rfind('<').expect("a tag");
    html[from..at].to_string()
}

macro_rules! bff {
    ($stub:expr) => {
        camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", $stub.server.uri())
    };
}

/// An answer that comes while the person is on another row goes to the row it was asked on: it is
/// not on the other one, does not ride with its next question, and is there on the way back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_late_answer_goes_to_the_row_it_was_asked_on() {
    const LATE: &str = "LATE-REPLY-ABOUT-ROW-A";
    let stub = AskStub::start().await;
    replies(&stub, LATE, 2500).await;
    let _env = bff!(stub);
    let (a, b) = (row(0), row(1));
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.ask_the_chat("Is row A reachable?").await;
    assert_eq!(stub.chat_posts().await.len(), 1, "row A's question");

    ask_on(&mut page, &b).await;
    page.settle(3500).await;
    let html = page.html();
    assert!(
        !html.contains(LATE) && !html.contains("Is row A reachable?"),
        "row A's conversation is on row B: {html}"
    );
    page.ask_the_chat("And row B?").await;
    let posts = stub.chat_posts().await;
    assert_eq!(posts.len(), 2, "row B's question went out: {posts:?}");
    assert_eq!(
        posts[1]["history"],
        serde_json::json!([]),
        "nothing of row A"
    );
    let system = posts[1]["system"].as_str().unwrap_or_default();
    assert!(system.contains(&format!("Rule: {}", b.rule_id)));

    ask_on(&mut page, &a).await;
    let html = page.html();
    assert!(
        html.contains("Is row A reachable?") && html.contains(LATE) && !html.contains("And row B?"),
        "row A's conversation is back: {html}"
    );
    let kept = stub.chats.0.lock().unwrap().of_path(&a.path);
    assert_eq!(kept, [("Is row A reachable?".into(), Some(LATE.into()))]);
}

/// After a restart a click on Ask brings the row's messages back and asks no model. The next
/// question goes on from there. The button of the row says it has a conversation.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_kept_conversation_is_back_and_costs_nothing_until_the_next_question() {
    let stub = AskStub::start().await;
    let (a, b) = (row(0), row(1));
    keeps(&stub, &a, "insp-1", Some("EARLIER-ANSWER"));
    let _env = bff!(stub);
    let mut page = AskPage::mount(StackRoot).await;
    page.settle_until("btn-ask-held", 3000).await;
    let html = page.html();
    let button = button_of(&html, &a);
    assert!(
        button.contains("btn-ask-held") && button.contains("1 question, on Nov 2"),
        "{button}"
    );
    assert!(!button_of(&html, &b).contains("btn-ask-held"));

    ask_on(&mut page, &a).await;
    let html = page.html();
    assert!(
        html.contains("EARLIER-QUESTION") && html.contains("EARLIER-ANSWER"),
        "{html}"
    );
    assert!(!html.contains("earlier inspection"), "{html}");
    assert!(
        stub.chat_posts().await.is_empty(),
        "nothing went to a model"
    );

    page.ask_the_chat("And now?").await;
    let posts = stub.chat_posts().await;
    let said: Vec<&str> = posts[0]["history"]
        .as_array()
        .expect("turns")
        .iter()
        .filter_map(|t| t["content"].as_str())
        .collect();
    assert_eq!(said, ["EARLIER-QUESTION", "EARLIER-ANSWER"]);
    let kept = stub.chats.0.lock().unwrap().of_path(&a.path);
    assert_eq!(kept.len(), 2, "one conversation goes on: {kept:?}");
}

/// A question whose answer never came is shown so, and can be asked again in its place.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_question_without_an_answer_can_be_asked_again() {
    let stub = AskStub::start().await;
    let a = row(0);
    keeps(&stub, &a, "insp-1", None);
    let _env = bff!(stub);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    assert!(page.html().contains("This question has no answer."));
    page.click(mark::ASK_AGAIN).await;
    page.settle(800).await;
    let posts = stub.chat_posts().await;
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0]["history"], serde_json::json!([]));
    assert!(!page.html().contains("This question has no answer."));
    let kept = stub.chats.0.lock().unwrap().of_path(&a.path);
    assert_eq!(kept.len(), 1, "asked once, not twice: {kept:?}");
    assert_eq!(kept[0].0, "EARLIER-QUESTION");
    assert!(kept[0].1.is_some(), "and answered: {kept:?}");
}

/// A model that fails leaves the question unanswered, with the reason; no error is kept as if it
/// were an answer.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_failed_answer_leaves_the_question_unanswered_with_the_reason() {
    let stub = AskStub::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(502).set_body_string("the model is down"))
        .with_priority(1)
        .mount(&stub.server)
        .await;
    let _env = bff!(stub);
    let a = row(0);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.ask_the_chat("Is row A reachable?").await;
    page.settle_until("the model is down", 3000).await;
    let html = page.html();
    assert!(
        html.contains("This question has no answer.") && html.contains("the model is down"),
        "{html}"
    );
    let kept = stub.chats.0.lock().unwrap().of_path(&a.path);
    assert_eq!(kept, [("Is row A reachable?".into(), None)]);
}

/// A conversation that cannot be written is said, and the person still gets the answer.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_question_that_cannot_be_saved_is_said_and_still_answered() {
    let stub = AskStub::start().await;
    stub.chats.0.lock().unwrap().full = true;
    replies(&stub, "THE-ANSWER", 0).await;
    let _env = bff!(stub);
    let (a, b) = (row(0), row(1));
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.ask_the_chat("Is row A reachable?").await;
    let said = |html: &str| {
        html.contains("The conversation could not be saved (the disk is full).")
            && html.contains("gone when the app closes")
            && html.contains("THE-ANSWER")
    };
    assert!(said(&page.html()), "{}", page.html());
    // It stays with its row while the app is open.
    ask_on(&mut page, &b).await;
    assert!(!page.html().contains("THE-ANSWER"));
    ask_on(&mut page, &a).await;
    assert!(said(&page.html()), "{}", page.html());
}

/// Another inspection finished while the chat was open on the row: the next question gets the
/// finding as it is now, under the key it has now, and a line says what was held earlier.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn after_another_inspection_the_next_question_gets_the_finding_as_it_is_now() {
    let stub = AskStub::start().await;
    let a = row(0);
    keeps(&stub, &a, "insp-1", Some("EARLIER-ANSWER"));
    let _env = bff!(stub);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    {
        let mut chats = stub.chats.0.lock().unwrap();
        chats.inspection = "insp-2".to_string();
        chats.moved = vec![(a.site_key.clone(), "acme/app\u{0}src/moved.rs\u{0}1".into())];
    }
    let now = serde_json::json!({ "text": "THE-FINDING-AS-IT-IS-NOW", "inspection": "insp-2" });
    Mock::given(method("GET"))
        .and(path(format!("/api/projects/{PROJECT_ID}/chat/finding")))
        .respond_with(ResponseTemplate::new(200).set_body_json(now))
        .with_priority(1)
        .mount(&stub.server)
        .await;
    page.ask_the_chat("And now?").await;
    let posts = stub.chat_posts().await;
    let told = posts[0]["history"][1]["content"].as_str();
    let told = told.unwrap_or_default();
    assert!(
        told.starts_with("EARLIER-ANSWER")
            && told.contains("The answers above were about an earlier inspection."),
        "the model is told as well: {told}"
    );
    let system = posts[0]["system"].as_str().unwrap_or_default();
    assert!(
        system.contains("THE-FINDING-AS-IT-IS-NOW") && !system.contains(FOCUSED_MARK),
        "the old finding was sent: {system}"
    );
    let keys = stub.focused_keys().await;
    assert_eq!(
        keys.last().map(String::as_str),
        Some("acme/app\u{0}src/moved.rs\u{0}1")
    );
    let html = page.html();
    let line = html.find("Up to here this was held on an earlier inspection");
    let line = line.unwrap_or_else(|| panic!("the line is there: {html}"));
    assert!(html.find("EARLIER-ANSWER") < Some(line) && Some(line) < html.find("And now?"));
}

/// The finding is gone: the conversation is read from the list and takes no question.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_conversation_about_a_finding_that_is_gone_is_read_from_the_list() {
    let stub = AskStub::start().await;
    let a = row(0);
    keeps(&stub, &a, "insp-0", Some("EARLIER-ANSWER"));
    stub.chats.0.lock().unwrap().gone = vec![a.site_key.clone()];
    let _env = bff!(stub);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &row(1)).await;
    page.settle_until("Conversations about rows (1)", 3000)
        .await;
    page.click(mark::TALKS).await;
    assert!(page
        .html()
        .contains("not found again in the latest inspection"));
    page.click("chat-talk-chat-0").await;
    page.settle(400).await;
    let html = page.html();
    assert!(html.contains("EARLIER-ANSWER"), "{html}");
    assert!(html.contains("could not be found again"), "{html}");
    page.ask_the_chat("And now?").await;
    assert!(
        stub.chat_posts().await.is_empty(),
        "nothing is sent about it"
    );
}

/// New chat on a row asks what becomes of the conversation; the general chat is apart from both.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_row_is_started_afresh_only_after_the_question_and_the_general_chat_is_apart() {
    let stub = AskStub::start().await;
    let a = row(0);
    keeps(&stub, &a, "insp-1", Some("EARLIER-ANSWER"));
    let _env = bff!(stub);
    let kept = || stub.chats.0.lock().unwrap().kept.len();
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.click(mark::TO_GENERAL).await;
    page.ask_the_chat("What does Camerata do?").await;
    let posts = stub.chat_posts().await;
    let system = posts[0]["system"].as_str().unwrap_or_default();
    assert!(
        !system.contains(FOCUSED_MARK),
        "the general chat has no row"
    );
    assert_eq!(posts[0]["history"], serde_json::json!([]));

    ask_on(&mut page, &a).await;
    page.click(CHAT_NEW_MARK).await;
    let html = page.html();
    assert!(html.contains("Start this row afresh?") && html.contains("EARLIER-ANSWER"));
    page.click(mark::AFRESH_CANCEL).await;
    assert!(page.html().contains("EARLIER-ANSWER"));

    page.click(CHAT_NEW_MARK).await;
    page.click(mark::AFRESH_KEEP).await;
    assert!(!page.html().contains("EARLIER-ANSWER"));
    page.ask_the_chat("From the start?").await;
    assert_eq!(kept(), 2, "the old one is in the list");
    page.click(CHAT_NEW_MARK).await;
    page.click(mark::AFRESH_DELETE).await;
    page.settle(400).await;
    assert!(!page.html().contains("From the start?"));
    assert_eq!(kept(), 1, "the one on screen is deleted");

    page.click(mark::TO_GENERAL).await;
    let html = page.html();
    assert!(
        html.contains("What does Camerata do?") && !html.contains("From the start?"),
        "{html}"
    );
}

/// A row's conversation that cannot be read is not taken for an empty one: nothing is sent, and
/// it can be read again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_conversation_that_cannot_be_read_blocks_the_question_until_it_is() {
    let stub = AskStub::start().await;
    let a = row(0);
    keeps(&stub, &a, "insp-1", Some("EARLIER-ANSWER"));
    let why = serde_json::json!({ "code": "chats_not_read", "message": "It is locked." });
    Mock::given(method("GET"))
        .and(path(format!("/api/projects/{PROJECT_ID}/chats/open")))
        .respond_with(ResponseTemplate::new(500).set_body_json(why))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&stub.server)
        .await;
    let _env = bff!(stub);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    assert!(page.html().contains("It is locked."), "{}", page.html());
    page.ask_the_chat("Is row A reachable?").await;
    assert!(stub.chat_posts().await.is_empty());
    page.click(CHAT_OPEN_AGAIN_MARK).await;
    page.settle(400).await;
    assert!(page.html().contains("EARLIER-ANSWER"), "{}", page.html());
}

/// What was looked up for an answer still stands below it when the conversation is opened again,
/// and a web address in that answer still cannot be pressed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_kept_answer_still_says_what_was_looked_at_and_has_no_link() {
    use camerata_api_types::chat_look_up::{LookUp, LookedAt, LookedUp, Place};
    let stub = AskStub::start().await;
    let a = row(0);
    let said = "See [this](https://example.com/x).";
    keeps(&stub, &a, "insp-1", Some(said));
    let found = LookedUp {
        look_up: LookUp::Find {
            name: "payload_of".into(),
        },
        refused: None,
        places: vec![Place {
            path: "src/job.rs".into(),
            from: 7,
            to: 7,
        }],
        more: false,
        text: String::new(),
    };
    let answer = stub.chats.0.lock().unwrap().kept[0].exchanges[0]
        .answer
        .clone();
    stub.chats.0.lock().unwrap().kept[0].exchanges[0].answer = Some(RowAnswer {
        looked_at: Some(LookedAt {
            commit: "abcdef0123456789".into(),
            look_ups: vec![(found, true)],
            ..LookedAt::default()
        }),
        ..answer.expect("an answer")
    });
    let _env = bff!(stub);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    let html = page.html();
    assert!(
        html.contains("Find payload_of: 1 line") && html.contains("src/job.rs:7"),
        "{html}"
    );
    assert!(
        html.contains("https://example.com/x") && !html.contains("href=\"https://example.com/x"),
        "{html}"
    );
}
