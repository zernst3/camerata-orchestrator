use std::cell::RefCell;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;
use crate::cockpit::project_editors::{
    BRIEF, CANCEL_LEARNING, EDITED_LEARNING, LEARNING, SAVE_BRIEF, SAVE_LEARNING, TYPED_SINCE,
};
use crate::cockpit::rules::{ImportRulesetForm, IMPORT_RULESET, RULESET_TO_IMPORT};
use crate::cockpit::scan_exclusions::{
    ScanExclusionsEditor, CHANGED_ELSEWHERE, EXCLUSIONS_SAVE_ID, EXCLUSIONS_TEXT_ID,
};

const TYPED: &str = "typed";
const AWAY: &str = "away";
const STORE: &str = "store";
const STORE_TRIMMED: &str = "store-trimmed";
const OTHER: &str = "other";

thread_local! {
    /// What the server has, for the form to open with.
    static SAVED: RefCell<String> = const { RefCell::new(String::new()) };
}

#[component]
fn Form(project: String) -> Element {
    let field = use_field(&project, "brief", || SAVED.with(|s| s.borrow().clone()));
    let mut text = field.text;
    rsx! {
        input { "data-control": TYPED, value: "{text}", oninput: move |e| text.set(e.value()) }
        button {
            "data-control": STORE,
            onclick: move |_| {
                let now = text.peek().clone();
                SAVED.with(|s| s.borrow_mut().clone_from(&now));
                field.stored(now);
            },
        }
        button {
            "data-control": STORE_TRIMMED,
            onclick: move |_| {
                let sent = text.peek().clone();
                let kept = sent.trim().to_string();
                save(&kept);
                field.stored_as(&sent, kept);
            },
        }
        NotSavedLine { when: field.is_unsaved() }
        p { "over {field.saved}" }
    }
}

fn window() -> Element {
    use_context_provider(FormSessions::default);
    let mut away = use_signal(|| false);
    let mut project = use_signal(|| "p1");
    rsx! {
        button { "data-control": AWAY, onclick: move |_| away.toggle() }
        button {
            "data-control": OTHER,
            onclick: move |_| project.set(if project() == "p1" { "p2" } else { "p1" }),
        }
        if !away() {
            for p in [project()] {
                Form { key: "{p}", project: p }
            }
        }
    }
}

fn holds(page: &Mounted, text: &str) -> bool {
    page.html().contains(&format!("value=\"{text}\""))
}

fn save(text: &str) {
    SAVED.with(|s| *s.borrow_mut() = text.to_string());
}

#[tokio::test(flavor = "current_thread")]
async fn what_was_typed_into_a_form_stays_for_its_project_until_it_is_saved() {
    save("the first");
    let mut page = Mounted::mount_app(window);
    page.type_text(TYPED, "half a sen");
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    assert!(holds(&page, "half a sen"), "{}", page.html());
    page.click(OTHER);
    page.pump(20).await;
    assert!(holds(&page, "the first"), "{}", page.html());
    page.click(OTHER);
    page.pump(20).await;
    assert!(holds(&page, "half a sen"), "{}", page.html());

    page.click(STORE);
    page.pump(20).await;
    save("changed on another screen");
    page.click(AWAY);
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    assert!(
        holds(&page, "changed on another screen"),
        "a form that is as it was saved shows what is saved now: {}",
        page.html()
    );
}

/// Review 2 of group C, must-fix 3: a kept value looked like the one in use.
#[tokio::test(flavor = "current_thread")]
async fn what_is_kept_and_not_saved_says_so_until_it_is_saved() {
    save("3");
    let mut page = Mounted::mount_app(window);
    assert!(!page.html().contains(NOT_SAVED), "{}", page.html());
    page.type_text(TYPED, "7");
    page.pump(20).await;
    for _ in 0..2 {
        page.click(AWAY);
        page.pump(20).await;
    }
    assert!(holds(&page, "7"), "{}", page.html());
    assert!(page.html().contains(NOT_SAVED), "{}", page.html());
    page.type_text(TYPED, "3");
    page.pump(20).await;
    assert!(!page.html().contains(NOT_SAVED), "typed back by hand");
    page.type_text(TYPED, "7");
    page.click(STORE);
    page.pump(20).await;
    assert!(!page.html().contains(NOT_SAVED), "{}", page.html());
}

/// A value that is stored without the blanks around it is saved all the same, and it follows what
/// is saved later.
#[tokio::test(flavor = "current_thread")]
async fn a_value_stored_without_its_blanks_is_a_saved_one() {
    save("a model");
    let mut page = Mounted::mount_app(window);
    page.type_text(TYPED, " a better model ");
    page.pump(20).await;
    page.click(STORE_TRIMMED);
    page.pump(20).await;
    assert!(holds(&page, "a better model"), "{}", page.html());
    assert!(!page.html().contains(NOT_SAVED), "{}", page.html());
    save("another window's");
    for _ in 0..2 {
        page.click(AWAY);
        page.pump(20).await;
    }
    assert!(holds(&page, "another window&#39;s"), "{}", page.html());
}

/// A save that names what it was typed over must not name a newer list nobody has seen.
#[tokio::test(flavor = "current_thread")]
async fn typing_keeps_what_it_was_typed_over() {
    save("old");
    let mut page = Mounted::mount_app(window);
    page.type_text(TYPED, "old and mine");
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    save("old and theirs");
    page.click(AWAY);
    page.pump(20).await;
    assert!(holds(&page, "old and mine"), "{}", page.html());
    assert!(page.html().contains("over old<"), "{}", page.html());
}

fn inspection_with_excluded_files() -> Element {
    use_context_provider(FormSessions::default);
    let mut away = use_signal(|| false);
    rsx! {
        button { "data-control": AWAY, onclick: move |_| away.toggle() }
        if !away() {
            ScanExclusionsEditor {
                project_id: "p1",
                initial: SAVED.with(|s| s.borrow().lines().map(str::to_string).collect::<Vec<_>>()),
            }
        }
    }
}

fn a_page_that_does_not_show_the_list() -> Element {
    use_context_provider(FormSessions::default);
    let mut away = use_signal(|| false);
    let unsaved = use_unsaved("p1", &[crate::cockpit::settings_overlay::EXCLUSIONS_FORM]);
    rsx! {
        button { "data-control": AWAY, onclick: move |_| away.toggle() }
        if away() {
            p { if unsaved { "The page: a change" } else { "The page: no change" } }
        } else {
            ScanExclusionsEditor {
                project_id: "p1",
                initial: SAVED.with(|s| s.borrow().lines().map(str::to_string).collect::<Vec<_>>()),
            }
        }
    }
}

/// Review of "nothing false": a line break after the last pattern made the page speak of a change
/// that the form did not know. The page asks what the form asks.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_page_calls_only_that_a_change_which_the_form_calls_one() {
    save("app/a\napp/b");
    let mut page = Mounted::mount_app(a_page_that_does_not_show_the_list);
    for (typed, is_change) in [
        ("app/a\napp/b\n", false),
        ("\n  app/a  \n\napp/b", false),
        ("app/a", true),
        ("", true),
        ("app/a\napp/b", false),
    ] {
        page.type_text(EXCLUSIONS_TEXT_ID, typed);
        page.pump(20).await;
        assert_eq!(page.html().contains(NOT_SAVED), is_change, "{typed:?}");
        page.click(AWAY);
        page.pump(20).await;
        let says = page.html().contains("The page: a change");
        assert_eq!(says, is_change, "{typed:?}");
        page.click(AWAY);
        page.pump(20).await;
    }
    // Only an empty line was typed: the list that changed meanwhile is the one that shows.
    page.type_text(EXCLUSIONS_TEXT_ID, "app/a\napp/b\n");
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    save("app/a\napp/agreed");
    page.click(AWAY);
    page.pump(20).await;
    let html = page.html();
    assert!(html.contains("app/agreed"), "{html}");
    assert!(!html.contains(NOT_SAVED), "{html}");
}

/// The list grew on another screen while a pattern was half typed here. The typing is still there,
/// the editor says that the list changed, and a save names the old list, so the server refuses it
/// and the agreed file is not dropped.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn half_a_list_of_excluded_files_never_drops_what_was_agreed_meanwhile() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/scan-exclusions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": false,
            "message": "The list changed since you opened it.",
            "current": ["app/a", "app/agreed"],
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    save("app/a");
    let mut page = Mounted::mount_app(inspection_with_excluded_files);
    page.type_text(EXCLUSIONS_TEXT_ID, "app/a\napp/mine");
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    save("app/a\napp/agreed");
    page.click(AWAY);
    page.pump(20).await;
    let html = page.html();
    assert!(html.contains("app/mine"), "{html}");
    assert!(html.contains(CHANGED_ELSEWHERE), "{html}");

    page.click(EXCLUSIONS_SAVE_ID);
    page.until("the refusal", |html| html.contains("since you opened it"))
        .await;
    let sent = server.received_requests().await.unwrap_or_default();
    let save = sent.iter().find(|r| r.method.as_str() == "POST");
    let body: serde_json::Value =
        serde_json::from_slice(&save.expect("a save").body).expect("a body");
    assert_eq!(body["based_on"], json!(["app/a"]), "{body}");
    assert!(page.html().contains("app/mine"), "{}", page.html());
}

fn a_ruleset_to_import() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(FormSessions::default);
    let refresh = use_signal(|| 0_u32);
    rsx! { ImportRulesetForm { project_id: "p1", repos: Vec::<String>::new(), refresh } }
}

fn a_ruleset_and_away() -> Element {
    let mut away = use_signal(|| false);
    use_context_provider(FormSessions::default);
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0_u32);
    rsx! {
        button { "data-control": AWAY, onclick: move |_| away.toggle() }
        if !away() {
            ImportRulesetForm { project_id: "p1", repos: Vec::<String>::new(), refresh }
        }
        for toast in toasts.read().iter() {
            p { "Toast: {toast.message}" }
        }
    }
}

/// A ruleset that was imported after the form was left does not wait there to be imported again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_import_that_ends_after_the_form_was_left_empties_it() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "ok": true }))
                .set_delay(std::time::Duration::from_millis(300)),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(a_ruleset_and_away);
    page.type_text(RULESET_TO_IMPORT, "the first one");
    page.pump(20).await;
    page.click(IMPORT_RULESET);
    page.pump(50).await;
    page.click(AWAY);
    page.until("the answer", |html| {
        html.contains("Toast: Ruleset imported")
    })
    .await;
    page.click(AWAY);
    page.pump(20).await;
    assert!(!holds(&page, "the first one"), "{}", page.html());
}

/// What was pasted between the press and the answer is not the ruleset that was imported.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_import_empties_its_field_only_of_what_it_took() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "ok": true }))
                .set_delay(std::time::Duration::from_millis(300)),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(a_ruleset_to_import);
    for (since, left) in [(None, ""), (Some("the next one"), "the next one")] {
        page.type_text(RULESET_TO_IMPORT, "the first one");
        page.pump(20).await;
        page.click(IMPORT_RULESET);
        page.pump(50).await;
        if let Some(text) = since {
            page.type_text(RULESET_TO_IMPORT, text);
        }
        page.pump(600).await;
        assert!(holds(&page, left), "{}", page.html());
        assert!(!holds(&page, "the first one"), "{}", page.html());
    }
}

/// The product brief of a project the server has as [`SAVED`], and a screen beside it.
fn brief_and_away() -> Element {
    use_context_provider(FormSessions::default);
    use_context_provider(crate::cockpit::tree::WritesOut::default);
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0_u32);
    let mut away = use_signal(|| false);
    let project: crate::cockpit::ProjectView = serde_json::from_value(json!({
        "id": "p1", "name": "Hearth", "repos": [],
        "product_brief": SAVED.with(|s| s.borrow().clone()),
    }))
    .unwrap();
    rsx! {
        button { "data-control": AWAY, onclick: move |_| away.toggle() }
        if !away() {
            crate::cockpit::ProductBriefEditor { project, refresh }
        }
        p { "read again {refresh}" }
        for toast in toasts.read().iter() {
            p { "Toast: {toast.message}" }
        }
    }
}

/// Review 3: the form was left between **Save** and the answer, and the saved value said "Not saved
/// yet." for good. A refused one still says it, and a toast tells the person.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_form_that_is_left_before_the_answer_is_saved_all_the_same() {
    for (is_taken, says) in [
        (true, "Toast: Product brief saved."),
        (false, "Toast: Could not save the brief."),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(if is_taken { 200 } else { 500 })
                    .set_body_json(json!({ "ok": is_taken }))
                    .set_delay(std::time::Duration::from_millis(300)),
            )
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        save("");
        let mut page = Mounted::mount_app(brief_and_away);
        page.type_text(BRIEF, "for small shops");
        page.pump(20).await;
        assert!(page.html().contains(NOT_SAVED), "{}", page.html());
        page.click(SAVE_BRIEF);
        page.pump(50).await;
        page.click(AWAY);
        page.pump(20).await;
        assert!(!page.html().contains(SAVE_BRIEF), "{}", page.html());
        page.until("the answer", |html| html.contains(says)).await;
        let again = format!("read again {}", u8::from(is_taken));
        assert!(page.html().contains(&again), "{}", page.html());
        if is_taken {
            save("for small shops");
        }
        page.click(AWAY);
        page.pump(20).await;
        assert!(holds(&page, "for small shops"), "{}", page.html());
        assert_eq!(
            page.html().contains(NOT_SAVED),
            !is_taken,
            "{}",
            page.html()
        );
    }
}

/// A learning of a project, which the page reads again once it is saved, and the messages of the
/// window.
fn a_learning() -> Element {
    use_context_provider(FormSessions::default);
    use_context_provider(crate::cockpit::tree::WritesOut::default);
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0_u32);
    let text = if refresh() == 0 {
        "as it was"
    } else {
        "as it is read again"
    };
    let project: crate::cockpit::ProjectView = serde_json::from_value(json!({
        "id": "p1", "name": "Hearth", "repos": [],
        "memory": [{ "id": "m1", "kind": "decision", "text": text, "status": "approved" }],
    }))
    .unwrap();
    rsx! {
        crate::cockpit::MemoryEditor { project, refresh }
        for toast in toasts.read().iter() {
            p { "Toast: {toast.message}" }
        }
    }
}

/// Opens the learning, saves `text` and types `since` before the server has answered.
async fn change_the_learning(is_taken: bool, text: &str, since: Option<&str>) -> Mounted {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/memory/m1"))
        .respond_with(
            ResponseTemplate::new(if is_taken { 200 } else { 500 })
                .set_body_json(json!({ "ok": is_taken }))
                .set_delay(std::time::Duration::from_millis(300)),
        )
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(a_learning);
    page.click(LEARNING);
    page.pump(20).await;
    page.type_text(EDITED_LEARNING, text);
    page.pump(20).await;
    page.click(SAVE_LEARNING);
    page.pump(50).await;
    if let Some(since) = since {
        page.type_text(EDITED_LEARNING, since);
    }
    page.pump(600).await;
    page
}

/// Review 3 of "Nothing false": the entry was opened again before the answer and showed the text of
/// before. A second **Save** would have put that back over the new one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_learning_opened_again_during_its_save_shows_what_was_sent() {
    for is_taken in [true, false] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(if is_taken { 200 } else { 500 })
                    .set_body_json(json!({ "ok": is_taken }))
                    .set_delay(std::time::Duration::from_millis(300)),
            )
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount_app(a_learning);
        page.click(LEARNING);
        page.pump(20).await;
        page.type_text(EDITED_LEARNING, "said better");
        page.pump(20).await;
        page.click(SAVE_LEARNING);
        page.click(CANCEL_LEARNING);
        page.pump(20).await;
        assert!(!page.html().contains(SAVE_LEARNING), "{}", page.html());
        page.click(LEARNING);
        page.pump(20).await;
        assert!(holds(&page, "said better"), "{}", page.html());

        page.pump(600).await;
        let html = page.html();
        if is_taken {
            assert!(!html.contains(SAVE_LEARNING), "{html}");
            assert!(!html.contains("Toast:"), "{html}");
        } else {
            assert!(holds(&page, "said better"), "{html}");
            assert!(html.contains("Toast: Could not save the entry."), "{html}");
            page.click(CANCEL_LEARNING);
            page.pump(20).await;
        }
        // What was sent stands in for the list only until the answer is known and read.
        page.click(LEARNING);
        page.pump(20).await;
        let now = ["as it was", "as it is read again"][usize::from(is_taken)];
        assert!(holds(&page, now), "{}", page.html());
    }
}

/// Review 1 of "Navigation learnings": the form was closed, then the server refused, and what was
/// written was gone.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_learning_refused_after_its_form_was_closed_opens_with_what_was_written() {
    for is_saved_again in [false, true] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(500).set_delay(std::time::Duration::from_millis(300)),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount_app(a_learning);
        page.click(LEARNING);
        page.pump(20).await;
        assert!(!page.html().contains(NOT_SAVED), "{}", page.html());
        page.type_text(EDITED_LEARNING, "said better");
        page.pump(20).await;
        page.click(SAVE_LEARNING);
        page.click(CANCEL_LEARNING);
        page.until("the refusal", |h| h.contains("Could not save the entry."))
            .await;
        page.click(LEARNING);
        page.pump(20).await;
        assert!(holds(&page, "said better"), "{}", page.html());
        assert!(page.html().contains(NOT_SAVED), "{}", page.html());
        // Closed once it was seen, or saved after all: from then on the list counts.
        let now = if is_saved_again {
            page.click(SAVE_LEARNING);
            page.until("the form goes", |h| !h.contains(SAVE_LEARNING))
                .await;
            page.pump(50).await;
            "as it is read again"
        } else {
            page.click(CANCEL_LEARNING);
            page.pump(20).await;
            "as it was"
        };
        page.click(LEARNING);
        page.pump(20).await;
        assert!(holds(&page, now), "{}", page.html());
        assert!(!page.html().contains(NOT_SAVED), "{}", page.html());
    }
}

/// Review 1 of "Nothing false", later point 3: the refusal was said, and no test noticed it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_learning_that_was_not_saved_stays_in_its_form_and_says_so() {
    let page = change_the_learning(false, "said better", None).await;
    let html = page.html();
    assert!(html.contains("Toast: Could not save the entry."), "{html}");
    assert!(holds(&page, "said better"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_saved_learning_closes_its_form_only_when_nothing_was_typed_since() {
    let page = change_the_learning(true, "said better", None).await;
    assert!(!page.html().contains(SAVE_LEARNING), "{}", page.html());
    assert!(!page.html().contains("Toast:"), "{}", page.html());

    let page = change_the_learning(true, "said better", Some("said better still")).await;
    let html = page.html();
    assert!(holds(&page, "said better still"), "{html}");
    assert!(
        html.contains(&format!("Toast: {TYPED_SINCE}")),
        "the form that stays open says why: {html}"
    );
}

/// How far two colours (`#rrggbb`) are apart, as WCAG counts it: 1 to 21.
fn contrast(a: &str, b: &str) -> f64 {
    let light = |hex: &str| -> f64 {
        [(1, 0.2126), (3, 0.7152), (5, 0.0722)]
            .iter()
            .map(|(at, share)| {
                let c = u8::from_str_radix(&hex[*at..at + 2], 16).expect("a colour");
                let c = f64::from(c) / 255.0;
                let c = if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                };
                c * share
            })
            .sum()
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The value of `name` after `start` in the stylesheet.
fn css(start: &str, name: &str) -> &'static str {
    let css = crate::style::GLOBAL_CSS;
    let block = &css[css.find(start).expect(start)..];
    let block = &block[..block.find('}').expect("its end")];
    let at = block.find(name).expect(name) + name.len();
    block[at..].trim_start_matches([':', ' ']).get(..7).unwrap()
}

/// Review 3: these lines were dark red on a nearly black page, which is hard to read.
#[test]
fn the_lines_that_something_is_not_saved_can_be_read() {
    assert!((contrast("#ffffff", "#000000") - 21.0).abs() < 0.01);
    for line in ["\n.form-not-saved {", "\n.onboard-save-error {"] {
        let ratio = contrast(css(line, " color"), css(":root", "--paper"));
        assert!(ratio >= 4.5, "{line}: {ratio:.1} to 1");
    }
}
