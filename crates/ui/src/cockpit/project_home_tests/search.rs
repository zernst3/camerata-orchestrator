//! The search box and the count over the project list (#1252), typed into and pressed in the real
//! page.

use super::*;
use crate::click_harness::Mounted;
use crate::cockpit::projects_home::{ProjectSearch, CLEAR_PROJECT_SEARCH, PROJECT_SEARCH};
use crate::cockpit::viewer::FOCUS_LOG;

const BOX: &str = "aria-label=\"Search projects\"";

/// The window: the Projects home until a project is open, with the search above both.
/// The way back from the page that stands in for a project.
const BACK: &str = "back-to-projects";

fn window() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    use_context_provider(|| ProjectSearch(Signal::new(String::new())));
    let mut screen = use_context_provider(|| Signal::new(CockpitScreen::Projects));
    rsx! {
        match screen() {
            CockpitScreen::Projects => rsx! { ProjectsHome {} },
            CockpitScreen::InProject => rsx! {
                p { "A project is open" }
                button {
                    "data-control": BACK,
                    onclick: move |_| screen.set(CockpitScreen::Projects),
                    "Projects"
                }
            },
        }
    }
}

/// A server with projects of these names, `p-0` and on.
async fn projects(names: &[&str]) -> MockServer {
    let server = MockServer::start().await;
    let list: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(n, name)| serde_json::json!({ "id": format!("p-{n}"), "name": name, "repos": [] }))
        .collect();
    for (at, verb, body) in [
        ("/api/projects", "GET", serde_json::json!(list)),
        ("/api/onboard/draft", "GET", serde_json::Value::Null),
        (
            "/api/projects/active",
            "POST",
            serde_json::json!({ "ok": true }),
        ),
    ] {
        Mock::given(method(verb))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    server
}

const THREE: [&str; 3] = ["Beacon", "Acme Portal", "Acme Shop"];

async fn open(names: &[&str]) -> (Mounted, MockServer, camerata_test_env::EnvGuard) {
    let server = projects(names).await;
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(window);
    page.until("the list", |html| !html.contains("Loading projects"))
        .await;
    (page, server, env)
}

async fn search(page: &mut Mounted, text: &str) -> String {
    page.type_text(PROJECT_SEARCH, text);
    page.pump(50).await;
    dioxus_ssr::render(&page.vdom)
}

/// The names on the cards, from the top.
fn cards(html: &str) -> Vec<String> {
    html.split("class=\"pg-card-name\"")
        .skip(1)
        .map(|rest| {
            let text = rest.split_once('>').expect("a tag").1;
            text.split_once('<').expect("its end").0.to_string()
        })
        .collect()
}

fn count(html: &str) -> &str {
    let rest = html.split("data-test=\"project-count\"").nth(1);
    let rest = rest
        .expect("the count line")
        .split_once('>')
        .expect("a tag");
    rest.1.split_once('<').expect("its end").0
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_home_counts_its_projects_with_the_right_plural() {
    for (names, line) in [(&THREE[..], "3 projects"), (&THREE[..1], "1 project")] {
        let (page, _server, _env) = open(names).await;
        assert_eq!(count(&dioxus_ssr::render(&page.vdom)), line);
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_search_box_while_loading_or_with_no_projects() {
    let server = projects(&[]).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(window);
    let first = dioxus_ssr::render(&page.vdom);
    assert!(first.contains("Loading projects\u{2026}"), "{first}");
    assert!(!first.contains(BOX) && !first.contains("project-count"));
    let none = page
        .until("the empty home", |html| {
            html.contains("No projects yet. Create one below to begin.")
        })
        .await;
    assert!(!none.contains(BOX) && !none.contains("project-count"));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn search_filters_by_name_ignoring_case_and_outer_spaces() {
    let (mut page, _server, _env) = open(&THREE).await;
    assert_eq!(
        cards(&search(&mut page, "  ACME ").await),
        ["Acme Portal", "Acme Shop"]
    );
    assert_eq!(cards(&search(&mut page, "shop").await), ["Acme Shop"]);
    assert_eq!(cards(&search(&mut page, "   ").await), THREE);
    assert_eq!(cards(&search(&mut page, "").await), THREE);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_filtered_list_says_showing_m_of_n() {
    let (mut page, _server, _env) = open(&THREE).await;
    let html = search(&mut page, "portal").await;
    assert_eq!(count(&html), "Showing 1 of 3 projects");
    // A text that hides nothing is no filter to speak of.
    assert_eq!(count(&search(&mut page, "a").await), "3 projects");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_match_shows_the_sentence_and_clear_search_restores_all() {
    let (mut page, _server, _env) = open(&THREE).await;
    let html = search(&mut page, "<b>acme").await;
    assert!(cards(&html).is_empty());
    let said = html.replace("&#34;", "\"").replace("&quot;", "\"");
    assert!(
        said.contains("No projects match \"&#60;b&#62;acme\".")
            || said.contains("No projects match \"&lt;b&gt;acme\"."),
        "{said}"
    );
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    page.click(CLEAR_PROJECT_SEARCH);
    page.pump(50).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert_eq!(cards(&html), THREE);
    assert!(!html.contains("No projects match"));
    assert_eq!(FOCUS_LOG.with(|l| l.borrow().clone()), [PROJECT_SEARCH]);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_in_the_search_box_clears_it() {
    let (mut page, _server, _env) = open(&THREE).await;
    assert_eq!(cards(&search(&mut page, "shop").await), ["Acme Shop"]);
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    page.press_in(PROJECT_SEARCH, Key::Escape);
    page.pump(50).await;
    assert_eq!(cards(&dioxus_ssr::render(&page.vdom)), THREE);
    assert_eq!(FOCUS_LOG.with(|l| l.borrow().clone()), [PROJECT_SEARCH]);
    // With the box empty it does nothing.
    page.press_in(PROJECT_SEARCH, Key::Escape);
    page.pump(50).await;
    assert_eq!(cards(&dioxus_ssr::render(&page.vdom)), THREE);
    assert_eq!(FOCUS_LOG.with(|l| l.borrow().len()), 1);
}

/// The first card of the filtered list is the second of the whole one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_on_a_filtered_card_opens_that_project() {
    let (mut page, server, _env) = open(&THREE).await;
    // Armed for another project before the search: its confirm is not on this card.
    page.click_nth_last("remove-from-list", 2);
    page.pump(50).await;
    let html = search(&mut page, "portal").await;
    assert_eq!(cards(&html), ["Acme Portal"]);
    assert!(!html.contains("Confirm remove"), "{html}");
    page.click("open-project");
    page.until("the project", |html| html.contains("A project is open"))
        .await;
    let sent = server.received_requests().await.expect("the requests");
    let opened: Vec<serde_json::Value> = sent
        .iter()
        .filter(|r| r.url.path() == "/api/projects/active")
        .map(|r| r.body_json().expect("json"))
        .collect();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0]["id"], "p-1", "{opened:?}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_search_text_survives_opening_a_project_and_coming_back() {
    let (mut page, _server, _env) = open(&THREE).await;
    search(&mut page, "portal").await;
    page.click("open-project");
    page.until("the project", |html| html.contains("A project is open"))
        .await;
    page.click(BACK);
    let html = page
        .until("the list again", |html| html.contains("pg-card-name"))
        .await;
    assert_eq!(cards(&html), ["Acme Portal"]);
    assert_eq!(count(&html), "Showing 1 of 3 projects");
    assert!(html.contains("value=\"portal\""), "{html}");
}
