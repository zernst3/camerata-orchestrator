//! #892: the resume refusal of #576 on the real panel, in CI. The whole-app click-through
//! (`crates/ui/tests/clickthrough_resume_refusal.rs`) needs Chrome and runs on the Mac; this test
//! proves the same refusal from the same seeded run with no browser.
//!
//! The run is written by the server's own code (`camerata_server::test_support::resume_refusal`):
//! a cockpit run its spend limit stopped, whose one stored reply cannot be priced. Its row is the
//! server's own listing of it and its plan is the server's own preview of the resume, in the body
//! `GET /api/inspections/:id/plan` sends. The panel is wired the way the scan screen wires it
//! (`on_saved_plan` in `scan/onboard.rs`): "Run what remains" fetches the plan through
//! [`resume_plan`]. The test clicks like a person and reads what the panel shows.

use super::*;
use crate::cockpit::scan::resume_plan;
use camerata_server::test_support::resume_refusal::{seed_unpriced_run, LIMIT_USD};
use dioxus::dioxus_core::{ElementId, Mutation};
use std::cell::RefCell;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// The project the seeded run was started in.
const PROJECT: &str = "project-1";

thread_local! {
    static ROWS: RefCell<Vec<SavedInspection>> = const { RefCell::new(Vec::new()) };
    /// Every run the panel asked to resume.
    static RESUMED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The real panel, with the scan screen's plan fetch. A resume it asks for is counted and sent,
/// so a Start that should not start shows in both.
fn panel() -> Element {
    let saved = ROWS.with(|r| r.borrow().clone());
    let mut plan = use_signal(|| Option::<(String, ResumePlanView)>::None);
    rsx! {
        SavedInspectionsPanel {
            saved,
            plan: plan(),
            on_plan: EventHandler::new(move |run_id: String| {
                spawn(async move {
                    let shown = match resume_plan(&run_id).await {
                        Ok(shown) => shown,
                        Err(why) => ResumePlanView {
                            refusal: Some(why),
                            ..ResumePlanView::default()
                        },
                    };
                    plan.set(Some((run_id, shown)));
                });
            }),
            on_resume: EventHandler::new(|run_id: String| {
                RESUMED.with(|r| r.borrow_mut().push(run_id.clone()));
                spawn(async move {
                    let _ = crate::cockpit::scan::resume_start(&AppFolder::default(), &run_id).await;
                });
            }),
        }
    }
}

/// A git clone of `acme/portal` with one commit, as a cockpit run reads it.
fn clone_of_the_repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a clone folder");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dir.path())
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Acme developer")
            .env("GIT_AUTHOR_EMAIL", "developer@example.com")
            .env("GIT_COMMITTER_NAME", "Acme developer")
            .env("GIT_COMMITTER_EMAIL", "developer@example.com")
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(dir.path().join("app.py"), "print('hello')\n").expect("a file");
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "one"]);
    dir
}

/// Pump the virtual DOM for `ms`; the click listeners its edits created.
async fn pump(vdom: &mut VirtualDom, ms: u64, clicks: &mut Vec<ElementId>) {
    let until = tokio::time::Instant::now() + Duration::from_millis(ms);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        take_clicks(&vdom.render_immediate_to_vec().edits, clicks);
    }
}

fn take_clicks(edits: &[Mutation], clicks: &mut Vec<ElementId>) {
    for edit in edits {
        if let Mutation::NewEventListener { name, id } = edit {
            if name == "click" {
                clicks.push(*id);
            }
        }
    }
}

fn click(vdom: &mut VirtualDom, id: ElementId) {
    use std::any::Any;
    use std::rc::Rc;
    let data: Box<dyn Any> = Box::new(dioxus::html::SerializedMouseData::default());
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
}

/// The element of `html` that carries `marker`, from its opening `<` to the end of its tag.
fn tag_with<'a>(html: &'a str, marker: &str) -> &'a str {
    let at = html
        .find(marker)
        .unwrap_or_else(|| panic!("nothing carries {marker}: {html}"));
    let start = html[..at].rfind('<').expect("an opening tag");
    let end = at + html[at..].find('>').expect("the end of the tag");
    &html[start..=end]
}

/// A seeded run its spend limit cannot count: "Run what remains" shows the server's refusal word
/// for word, and Start is there but switched off (`aria-disabled`, so it keeps focus and hover),
/// its title the refusal and its description the refusal line. Pressing every control the panel
/// then has asks for no resume and sends none.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_run_its_spend_limit_cannot_count_shows_the_refusal_and_a_switched_off_start() {
    let state = tempfile::tempdir().expect("a state folder");
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let clone = clone_of_the_repository();
    let id = seed_unpriced_run(PROJECT, "acme/portal", clone.path())
        .await
        .expect("the seeded run");

    // The row, as the server lists the project's saved inspections.
    let listed = camerata_server::run_store::list_inspections_in(
        &camerata_server::run_store::runs_dir(),
        |record| record.project_id.as_deref() == Some(PROJECT),
    );
    let rows: Vec<SavedInspection> =
        serde_json::from_value(serde_json::to_value(&listed).expect("the listing serializes"))
            .expect("the panel reads the server's rows");
    ROWS.with(|r| *r.borrow_mut() = rows);
    RESUMED.with(|r| r.borrow_mut().clear());

    // The plan, as `GET /api/inspections/:id/plan` sends it: the preview and the saved limit.
    let mut plan = serde_json::to_value(
        camerata_server::run_store::preview_resume(&id).expect("the server's preview"),
    )
    .expect("the preview serializes");
    plan["saved_limit_usd"] = serde_json::json!(LIMIT_USD);
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/inspections/{id}/plan")))
        .respond_with(ResponseTemplate::new(200).set_body_json(&plan))
        .mount(&server)
        .await;
    // A resume that should not be sent would be answered, so the test sees it, not a failure.
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"job_id": "j1"})))
        .mount(&server)
        .await;
    let _bff = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

    let mut vdom = VirtualDom::new(panel);
    let mut clicks = Vec::new();
    take_clicks(&vdom.rebuild_to_vec().edits, &mut clicks);
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("This inspection did not finish"), "{html}");
    assert!(
        html.contains("the spend limit stopped the run; 4 parts did not run"),
        "{html}"
    );
    assert_eq!(
        clicks.len(),
        1,
        "only Run what remains is clickable: {html}"
    );

    // Run what remains: the plan, and the refusal word for word.
    click(&mut vdom, clicks[0]);
    pump(&mut vdom, 500, &mut clicks).await;
    let html = dioxus_ssr::render(&vdom);
    let line = format!(
        "Cannot resume now: Run {id} cannot be resumed under its spend limit of $5.00: 1 stored \
         reply recorded no cost, and vendor/unpriced has no list price to price its tokens from, \
         so the limit cannot count what the run already spent. Nothing was sent to a model. Start \
         the inspection again to run it under a limit."
    );
    let described = format!("scan-resume-refusal-{id}");
    let said = tag_with(&html, &format!("id=\"{described}\""));
    assert!(said.contains("scan-resume-refusal"), "{said}");
    assert!(
        html.contains(&format!("id=\"{described}\" class=\"onboard-gate-b scan-resume-refusal\" role=\"alert\">{line}</p>")),
        "the refusal, word for word:\n{html}"
    );

    // Start is there, switched off, and says why on hover and on focus.
    let start = tag_with(&html, "scan-resume-start-refused");
    assert!(start.contains("aria-disabled=\"true\""), "{start}");
    assert!(start.contains(&format!("title=\"{line}\"")), "{start}");
    assert!(
        start.contains(&format!("aria-describedby=\"{described}\"")),
        "{start}"
    );
    assert!(
        html.contains("Start: run only these parts</button>"),
        "{html}"
    );
    assert!(
        !html.contains("scan-resume-confirm"),
        "no live Start on a refused plan: {html}"
    );

    // Press everything the panel has: nothing is resumed and no resume is sent.
    let all = clicks.clone();
    for id in all {
        click(&mut vdom, id);
    }
    pump(&mut vdom, 300, &mut clicks).await;
    assert_eq!(RESUMED.with(|r| r.borrow().clone()), Vec::<String>::new());
    let sent: Vec<String> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|r| format!("{} {}", r.method, r.url.path()))
        .collect();
    assert!(
        sent.iter()
            .all(|r| r == &format!("GET /api/inspections/{id}/plan")),
        "only the plan was asked for: {sent:?}"
    );
}

/// #1124: the offer for a run whose remaining cost is not known. The row is the server's own
/// listing of the seeded run, and the offer reads "the cost of finishing it is not known", with
/// no dollar figure in it, never "$0.00 more".
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_unpriced_saved_run_offers_not_known_and_never_a_dollar_figure() {
    let state = tempfile::tempdir().expect("a state folder");
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let clone = clone_of_the_repository();
    seed_unpriced_run(PROJECT, "acme/portal", clone.path())
        .await
        .expect("the seeded run");

    let listed = camerata_server::run_store::list_inspections_in(
        &camerata_server::run_store::runs_dir(),
        |record| record.project_id.as_deref() == Some(PROJECT),
    );
    let rows: Vec<SavedInspection> =
        serde_json::from_value(serde_json::to_value(&listed).expect("the listing serializes"))
            .expect("the panel reads the server's rows");
    assert_eq!(rows.len(), 1, "one saved run: {rows:?}");
    ROWS.with(|r| *r.borrow_mut() = rows);

    let mut vdom = VirtualDom::new(panel);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("This inspection did not finish"), "{html}");
    assert!(
        !html.contains("$0.00"),
        "an unknown cost is never $0.00: {html}"
    );
    assert!(
        html.contains("the cost of finishing it is not known"),
        "{html}"
    );
}
