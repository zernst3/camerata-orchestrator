use super::*;
use crate::click_harness::{dialog, Mounted};
use crate::cockpit::rule_reader::{provide_rule_reader, RuleReaderWindow, RULE_REF};
use crate::delivery_notice::click_support::escaped;
use camerata_ui::platform::Call;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const LAST: &str = "The very last sentence of it all.";

fn long(of: &str) -> String {
    let middle = format!("A sentence about {of} that is here to be long enough. ").repeat(30);
    format!("The first sentence of {of}. {middle}It belongs to ARCH-NO-PAN-STORAGE-1. {LAST}")
}

/// What stands between the first tag that carries `mark` and the end of that tag.
fn tag<'a>(html: &'a str, mark: &str) -> &'a str {
    let at = html
        .find(mark)
        .unwrap_or_else(|| panic!("no {mark}: {html}"));
    let start = html[..at].rfind('<').expect("a tag");
    let end = at + html[at..].find('>').expect("its end");
    &html[start..end]
}

fn is_closed(html: &str) -> bool {
    tag(html, "class=\"long-rest\"").contains("hidden")
}

const NEXT: &str = "next";
const ALONE: &str = "alone";

fn two_texts() -> Element {
    let mut of = use_signal(|| "one");
    rsx! {
        button { "data-control": NEXT, onclick: move |_| of.set("two"), "Next" }
        p { LongText { text: long(of()) } }
    }
}

#[tokio::test]
async fn a_long_text_opens_closes_and_starts_closed_for_the_next_one() {
    let mut page = Mounted::mount_app(two_texts);
    let html = page.html();
    assert!(html.contains("The first sentence of one."), "{html}");
    assert!(is_closed(&html), "{html}");
    assert!(html.contains("Show all "), "{html}");
    assert!(
        html.contains(LAST),
        "closed, the whole text is there: {html}"
    );

    page.click(LONG_TOGGLE);
    page.pump(20).await;
    let html = page.html();
    assert!(!is_closed(&html), "{html}");
    assert!(html.contains(SHOW_LESS), "{html}");
    assert!(tag(&html, LONG_TOGGLE).contains("aria-expanded=\"true\""));

    // The reviewer moves to the next row while it is open.
    page.click(NEXT);
    page.pump(20).await;
    let html = page.html();
    assert!(html.contains("The first sentence of two."), "{html}");
    assert!(is_closed(&html), "{html}");

    page.click(LONG_TOGGLE);
    page.pump(20).await;
    page.click(LONG_TOGGLE);
    page.pump(20).await;
    assert!(is_closed(&page.html()));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn copy_takes_the_whole_text_while_it_is_closed() {
    let mut page = Mounted::mount_app(two_texts);
    let platform = dialog();
    page.click(LONG_COPY);
    page.pump(50).await;
    let html = page.html();
    assert!(is_closed(&html), "{html}");
    let whole = long("one");
    assert!(
        platform
            .calls()
            .iter()
            .any(|call| matches!(call, Call::CopyText { text, .. } if *text == whole)),
        "the text was not copied whole"
    );
    // The word belongs to the text it was said for.
    page.click(NEXT);
    page.pump(20).await;
    assert!(!page.html().contains("Copied"), "{}", page.html());
}

fn short_text() -> Element {
    rsx! { span { id: ALONE, LongText { text: "Short enough to read." } } }
}

#[test]
fn a_short_text_gets_no_button_and_no_element_of_its_own() {
    let html = Mounted::mount_app(short_text).html();
    assert!(html.contains(">Short enough to read.</span>"), "{html}");
    assert!(!html.contains(LONG_TOGGLE), "{html}");
}

fn one_endless_word() -> Element {
    rsx! { LongText { text: "x".repeat(5000) } }
}

#[tokio::test]
async fn an_endless_word_goes_on_where_it_was_cut() {
    let mut page = Mounted::mount_app(one_endless_word);
    assert!(tag(&page.html(), "class=\"long-more\"").contains("hidden"));
    assert!(page.html().contains('\u{2026}'));
    page.click(LONG_TOGGLE);
    page.pump(20).await;
    let html = page.html();
    assert!(
        !tag(&html, "class=\"long-more\"").contains("hidden"),
        "{html}"
    );
    assert!(!html.contains('\u{2026}'), "{html}");
    // Cut after some, and the rest right behind it: no letter is lost.
    let in_a_row = |part: &str| part.chars().take_while(|c| *c == 'x').count();
    let runs: usize = html.split('>').map(in_a_row).sum();
    assert_eq!(runs, 5000, "{html}");
}

fn files() -> Element {
    let items: Vec<String> = (0..40).map(|i| format!("src/part_{i:02}.rs")).collect();
    rsx! { LongList { items } }
}

#[tokio::test]
async fn a_long_list_shows_a_few_lines_and_then_all() {
    let mut page = Mounted::mount_app(files);
    let hidden = |html: &str| html.matches("role=\"listitem\" hidden").count();
    let html = page.html();
    assert_eq!(hidden(&html), 35, "{html}");
    assert!(html.contains("Show all 40"), "{html}");
    page.click(LONG_TOGGLE);
    page.pump(20).await;
    assert_eq!(hidden(&page.html()), 0, "{}", page.html());
}

fn page_with_a_rule_id() -> Element {
    crate::cockpit::esc::provide_esc_layers();
    provide_rule_reader();
    rsx! {
        p { LongText { text: "It belongs to ARCH-NO-PAN-STORAGE-1 alone." } }
        RuleReaderWindow {}
    }
}

/// An id opens its rule, a link in that rule opens the next one, and Back goes back one at a time.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_id_in_a_text_opens_that_rule() {
    let server = MockServer::start().await;
    let rule = |id: &str, title: &str, directive: &str| {
        serde_json::json!({ "id": id, "title": title, "kind": "prose",
            "options": [{ "id": "only", "label": "Only", "directive": directive }] })
    };
    Mock::given(method("GET"))
        .and(path("/api/corpus-rules"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!([rule(
                "ARCH-NO-PAN-STORAGE-1",
                "Card numbers stay away",
                "See SEC-NOT-THERE-9."
            ),])),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut page = Mounted::mount_app(page_with_a_rule_id);
    assert!(!page.html().contains("data-overlay"), "{}", page.html());
    page.click(RULE_REF);
    until(&mut page, "Card numbers stay away").await;
    // The link in the window is the newest one on the page.
    page.click_nth_last(RULE_REF, 0);
    until(
        &mut page,
        &escaped(crate::cockpit::rule_reader::NOT_IN_LIBRARY),
    )
    .await;
    page.click(crate::cockpit::overlay::OVERLAY_BACK);
    until(&mut page, "Card numbers stay away").await;
    page.click(crate::cockpit::overlay::OVERLAY_BACK);
    page.pump(50).await;
    assert!(!page.html().contains("data-overlay"), "{}", page.html());
}

async fn until(page: &mut Mounted, text: &str) {
    for _ in 0..100 {
        page.pump(30).await;
        if page.html().contains(text) {
            return;
        }
    }
    panic!("no {text:?}: {}", page.html());
}

/// What the tests of other screens read a folded text with.
#[test]
fn the_words_of_a_page_are_read_as_if_every_text_were_open() {
    fn page() -> Element {
        rsx! {
            h3 { "Title" }
            p { "Why: " LongText { text: long("one") } }
        }
    }
    let mut vdom = VirtualDom::new(page);
    vdom.rebuild_in_place();
    assert_eq!(
        words_shown(&dioxus_ssr::render(&vdom)),
        format!("Title Why: {}", long("one"))
    );
}
