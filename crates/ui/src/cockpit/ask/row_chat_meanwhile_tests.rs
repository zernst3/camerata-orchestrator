//! What a person does while a question about a row is on its way: leave the project, open another
//! one, delete the conversation. The question and its answer stay with their row and project.

use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use super::row_chat_tests::{ask_on, keeps, replies, row};
use super::test_support::{AskPage, AskStub, PROJECT_MARK, SOURCE_DELETED_MARK};
use super::tests::StackRoot;
use crate::chat::{mark, CHAT_NEW_MARK};

const QUESTION: &str = "Is row A reachable?";

fn bff(stub: &AskStub) -> camerata_test_env::EnvGuard {
    camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", stub.server.uri())
}

/// Every request that reached the model, the small ones before and after the answer included.
async fn model_calls(stub: &AskStub) -> usize {
    let seen = stub.server.received_requests().await.unwrap_or_default();
    let is_call = |r: &&wiremock::Request| r.url.path() == "/api/chat";
    seen.iter().filter(is_call).count()
}

fn kept_of(stub: &AskStub, path: &str) -> Vec<(String, Option<String>)> {
    stub.chats.0.lock().unwrap().of_path(path)
}

/// Another client's project is opened while the question is being saved. No model is asked, so
/// nothing of that project can go out or be saved under the row of this one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_question_is_not_asked_once_another_project_is_open() {
    let stub = AskStub::start().await;
    stub.chats.0.lock().unwrap().ask_takes = 1500;
    let _env = bff(&stub);
    let a = row(0);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.send(QUESTION).await;
    let other = serde_json::json!({
        "ok": true, "project_id": "proj-other", "project_name": "Other client",
        "client_engagement": true, "backend": "api",
        "scan_results_section": "RESULTS-OF-THE-OTHER-CLIENT\n"
    });
    Mock::given(method("GET"))
        .and(path("/api/projects/active/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(other))
        .up_to_n_times(4)
        .with_priority(1)
        .mount(&stub.server)
        .await;
    page.settle(2200).await;
    assert_eq!(model_calls(&stub).await, 0, "no model was asked");
    assert_eq!(kept_of(&stub, &a.path), [(QUESTION.into(), None)]);
    let html = page.html();
    assert!(
        html.contains("Another project was opened, so this question was not asked.")
            && html.contains("Ask again"),
        "{html}"
    );
}

/// The person goes to the projects home and comes back before the answer is there. The question
/// is still on its way: it is not called unanswered and is not asked twice.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_running_question_is_still_running_after_the_project_was_left() {
    const LATE: &str = "LATE-REPLY-ABOUT-ROW-A";
    let stub = AskStub::start().await;
    replies(&stub, LATE, 3000).await;
    let _env = bff(&stub);
    let a = row(0);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.ask_the_chat(QUESTION).await;
    assert_eq!(stub.chat_posts().await.len(), 1, "it is on its way");
    page.click(PROJECT_MARK).await;
    assert!(!page.html().contains(QUESTION), "{}", page.html());

    page.click(PROJECT_MARK).await;
    ask_on(&mut page, &a).await;
    let html = page.html();
    assert!(
        html.contains(QUESTION) && !html.contains("This question has no answer."),
        "{html}"
    );
    page.settle_until(LATE, 6000).await;
    assert!(page.html().contains(LATE), "{}", page.html());
    assert_eq!(stub.chat_posts().await.len(), 1, "asked and paid once");
    assert_eq!(
        kept_of(&stub, &a.path),
        [(QUESTION.into(), Some(LATE.into()))]
    );
}

/// "Delete it" right after Send, when the conversation has no name on the server yet.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_conversation_deleted_while_its_question_is_saved_stays_deleted() {
    let stub = AskStub::start().await;
    stub.chats.0.lock().unwrap().ask_takes = 1500;
    let _env = bff(&stub);
    let a = row(0);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.send(QUESTION).await;
    page.click(CHAT_NEW_MARK).await;
    page.click(mark::AFRESH_DELETE).await;
    page.settle(2200).await;
    assert_eq!(model_calls(&stub).await, 0, "no model was asked");
    assert_eq!(kept_of(&stub, &a.path), [], "nothing is left on the server");
    assert!(!page.html().contains(QUESTION), "{}", page.html());
}

/// The list of conversations is slow to read. The question does not wait for it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_question_does_not_wait_for_the_list_of_conversations() {
    let stub = AskStub::start().await;
    let _env = bff(&stub);
    let a = row(0);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    stub.chats.0.lock().unwrap().list_takes = 8000;
    page.ask_the_chat(QUESTION).await;
    page.settle(800).await;
    assert_eq!(stub.chat_posts().await.len(), 1, "it went out");
}

/// The answer is on disk and only its summary, which no person sees, could not be written.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_summary_that_cannot_be_saved_is_no_warning_about_the_answer() {
    let stub = AskStub::start().await;
    stub.chats.0.lock().unwrap().no_summaries = true;
    replies(&stub, "THE-ANSWER", 0).await;
    let _env = bff(&stub);
    let a = row(0);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.ask_the_chat(QUESTION).await;
    page.settle(600).await;
    assert_eq!(
        kept_of(&stub, &a.path),
        [(QUESTION.into(), Some("THE-ANSWER".into()))]
    );
    let html = page.html();
    assert!(
        html.contains("THE-ANSWER") && !html.contains("could not be saved"),
        "{html}"
    );
}

/// The key of the row can mean another one of several equal lines by now. The conversation is
/// shown, with the line it was asked about, until the next question.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_conversation_that_may_be_about_another_equal_line_says_which_line() {
    let stub = AskStub::start().await;
    let a = row(0);
    keeps(&stub, &a, "insp-0", Some("EARLIER-ANSWER"));
    stub.chats.0.lock().unwrap().other_place_than = Some(10);
    let _env = bff(&stub);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    let html = page.html();
    assert!(
        html.contains("EARLIER-ANSWER")
            && html.contains("The last question was asked about line 10."),
        "{html}"
    );
    page.ask_the_chat("And this one?").await;
    let html = page.html();
    assert!(html.contains("And this one?") && !html.contains("asked about line 10"));
}

/// Its answers can quote the code, so a conversation does not stay on screen after the source of
/// its repository is gone.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_conversation_leaves_the_screen_when_the_source_is_deleted() {
    let stub = AskStub::start().await;
    let a = row(0);
    keeps(&stub, &a, "insp-1", Some("AN-ANSWER-WITH-CODE"));
    let _env = bff(&stub);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    assert!(page.html().contains("AN-ANSWER-WITH-CODE"));
    page.click(SOURCE_DELETED_MARK).await;
    assert!(
        !page.html().contains("AN-ANSWER-WITH-CODE"),
        "{}",
        page.html()
    );
}

/// What stands in the compose box and was not sent, in the general chat and on a row, is there
/// again when the person comes back to the project.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn typed_texts_are_still_there_after_the_project_was_left() {
    let stub = AskStub::start().await;
    let _env = bff(&stub);
    let a = row(0);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.click(mark::TO_GENERAL).await;
    page.type_text("TYPED-IN-THE-GENERAL-CHAT").await;
    ask_on(&mut page, &a).await;
    page.type_text("TYPED-ON-ROW-A").await;
    page.click(PROJECT_MARK).await;
    let html = page.html();
    assert!(!html.contains("TYPED-"), "{html}");

    page.click(PROJECT_MARK).await;
    page.settle_until("TYPED-IN-THE-GENERAL-CHAT", 4000).await;
    let html = page.html();
    assert!(html.contains("TYPED-IN-THE-GENERAL-CHAT"), "{html}");
    ask_on(&mut page, &a).await;
    assert!(page.html().contains("TYPED-ON-ROW-A"), "{}", page.html());
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_text_of_the_general_chat_survives_the_deletion_of_a_source() {
    let stub = AskStub::start().await;
    let a = row(0);
    keeps(&stub, &a, "insp-1", Some("AN-ANSWER-WITH-CODE"));
    let _env = bff(&stub);
    let mut page = AskPage::mount(StackRoot).await;
    ask_on(&mut page, &a).await;
    page.click(mark::TO_GENERAL).await;
    page.type_text("TYPED-IN-THE-GENERAL-CHAT").await;
    ask_on(&mut page, &a).await;
    page.type_text("TYPED-ON-ROW-A").await;
    page.click(SOURCE_DELETED_MARK).await;
    let html = page.html();
    assert!(
        html.contains("TYPED-IN-THE-GENERAL-CHAT") && !html.contains("TYPED-ON-ROW-A"),
        "{html}"
    );
}
