#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Real-click tests of the Scheduler entry row of the Schedule health view (#794). The real
//! `ScheduleHealthView` is mounted over a stub server; the row's buttons and the dialog's are
//! clicked the way the owner clicks them, and the assertions read what went to the server and
//! what the screen shows. Nothing here reaches launchd or a LaunchAgents folder: the server is a
//! stub.

use std::sync::{Arc, Mutex};

use camerata_api_types::scheduler_entry::{
    launchd_did_not_answer, EntryState, SchedulerEntryView, DIALOG_AFTER_INTERVAL, DIALOG_COMMAND,
    DIALOG_INTRO, DIFFERS_SENTENCE, INSTALL_ROUTE, LAUNCHD_UNANSWERED_SENTENCE,
    NOT_INSTALLED_SENTENCE, NOT_LOADED_SENTENCE, NOT_MAC_SENTENCE, PROGRAM_GONE_SENTENCE,
    REMOVE_QUESTION, REMOVE_ROUTE, ROUTE,
};
use camerata_ui::platform::Call;
use dioxus::prelude::*;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::click_harness::Mounted;

const LABEL: &str = "com.cantusworks.camerata.scheduler";
const PATH: &str = "/Users/auditor/Library/LaunchAgents/com.cantusworks.camerata.scheduler.plist";
const PROGRAM: &str = "/Applications/Camerata.app/Contents/MacOS/camerata";
const LOG: &str = "/Users/auditor/Library/Logs/Camerata/schedule-run-due.log";
/// Why launchd could not be asked, in the made-up payload.
const LAUNCHCTL_TIMED_OUT: &str = "launchctl did not finish within 20 seconds";

fn entry_text(program: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n  \
         <key>Label</key>\n  <string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  \
         <array>\n    <string>{program}</string>\n    <string>schedule</string>\n    \
         <string>run-due</string>\n  </array>\n</dict>\n</plist>\n"
    )
}

fn view(state: EntryState) -> SchedulerEntryView {
    let install = entry_text(PROGRAM);
    let on_disk = match state {
        EntryState::NotMac | EntryState::NotInstalled => None,
        EntryState::Installed | EntryState::NotLoaded | EntryState::LaunchdUnanswered => {
            Some(install.clone())
        }
        EntryState::ProgramGone => Some(entry_text("/Users/auditor/old/camerata")),
        EntryState::Differs => Some(install.replace("run-due", "run-every")),
    };
    let mac = state != EntryState::NotMac;
    SchedulerEntryView {
        state,
        sentence: state.sentence(60),
        label: LABEL.to_string(),
        path: mac.then(|| PATH.to_string()),
        install_text: mac.then_some(install),
        cannot_build: None,
        on_disk_text: on_disk,
        read_error: None,
        launchd_error: (state == EntryState::LaunchdUnanswered)
            .then(|| launchd_did_not_answer(LAUNCHCTL_TIMED_OUT)),
        check_interval_minutes: 60,
        log_path: mac.then(|| LOG.to_string()),
    }
}

/// What the stub server holds and what it was sent.
struct Held {
    view: SchedulerEntryView,
    /// Every install and remove request, as (route, body).
    posts: Vec<(String, Value)>,
    /// The sentence the next install is refused with.
    refuse_install: Option<String>,
    refuse_remove: Option<String>,
    /// How long each install or removal takes to answer.
    delay: std::time::Duration,
}

async fn stub(start: SchedulerEntryView) -> (MockServer, Arc<Mutex<Held>>) {
    let server = MockServer::start().await;
    let held = Arc::new(Mutex::new(Held {
        view: start,
        posts: Vec::new(),
        refuse_install: None,
        refuse_remove: None,
        delay: std::time::Duration::ZERO,
    }));
    let h = held.clone();
    Mock::given(method("GET"))
        .and(path(ROUTE))
        .respond_with(move |_: &Request| {
            ResponseTemplate::new(200).set_body_json(h.lock().unwrap().view.clone())
        })
        .mount(&server)
        .await;
    let h = held.clone();
    Mock::given(method("POST"))
        .and(path(INSTALL_ROUTE))
        .respond_with(move |req: &Request| {
            let mut held = h.lock().unwrap();
            let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
            held.posts.push((INSTALL_ROUTE.to_string(), body));
            if let Some(error) = held.refuse_install.clone() {
                return ResponseTemplate::new(409)
                    .set_body_json(json!({ "error": error, "view": held.view }));
            }
            held.view = view(EntryState::Installed);
            ResponseTemplate::new(200)
                .set_body_json(held.view.clone())
                .set_delay(held.delay)
        })
        .mount(&server)
        .await;
    let h = held.clone();
    Mock::given(method("POST"))
        .and(path(REMOVE_ROUTE))
        .respond_with(move |req: &Request| {
            let mut held = h.lock().unwrap();
            let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
            held.posts.push((REMOVE_ROUTE.to_string(), body));
            if let Some(error) = held.refuse_remove.clone() {
                return ResponseTemplate::new(409)
                    .set_body_json(json!({ "error": error, "view": held.view }));
            }
            held.view = view(EntryState::NotInstalled);
            ResponseTemplate::new(200)
                .set_body_json(held.view.clone())
                .set_delay(held.delay)
        })
        .mount(&server)
        .await;
    (server, held)
}

fn health() -> Element {
    rsx! { super::ScheduleHealthView {} }
}

async fn open(server: &MockServer) -> (Mounted, camerata_test_env::EnvGuard) {
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = Mounted::mount_app(health);
    m.until("the Scheduler entry row", |h| {
        h.contains("Scheduler entry") && h.contains("scheduler-entry-status")
    })
    .await;
    (m, env)
}

fn html(m: &Mounted) -> String {
    dioxus_ssr::render(&m.vdom)
}

async fn click(m: &mut Mounted, mark: &str) {
    m.click(mark);
    m.pump(80).await;
}

fn posts(held: &Arc<Mutex<Held>>) -> Vec<(String, Value)> {
    held.lock().unwrap().posts.clone()
}

/// The text of the element marked `mark`, tags removed.
fn text_of(html: &str, mark: &str) -> String {
    let at = html
        .find(&format!("data-control=\"{mark}\""))
        .unwrap_or_else(|| panic!("no {mark} in {html}"));
    let start = at + html[at..].find('>').unwrap() + 1;
    let mut depth = 0usize;
    let mut out = String::new();
    let mut rest = &html[start..];
    while !rest.is_empty() {
        if rest.starts_with("</") {
            if depth == 0 {
                break;
            }
            depth -= 1;
            rest = &rest[rest.find('>').unwrap() + 1..];
        } else if rest.starts_with('<') {
            let end = rest.find('>').unwrap();
            if !rest[..end].ends_with('/') {
                depth += 1;
            }
            rest = &rest[end + 1..];
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        }
    }
    out
}

fn has_mark(html: &str, mark: &str) -> bool {
    html.contains(&format!("data-control=\"{mark}\""))
}

/// The page with its character references decoded (the renderer writes `<` as `&#60;`), so an
/// assertion can look for the entry's text as the owner reads it.
fn decoded(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';').filter(|e| *e <= 8);
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => name
                    .strip_prefix('#')
                    .and_then(|n| n.parse::<u32>().ok())
                    .and_then(char::from_u32),
            }?;
            Some((c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Whether the page shows `text` whole.
fn shows(html: &str, text: &str) -> bool {
    decoded(html).contains(text)
}

// ── Not installed and Install ───────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn not_installed_is_a_warning_with_one_install_button() {
    let (server, _held) = stub(view(EntryState::NotInstalled)).await;
    let (m, _env) = open(&server).await;
    let h = html(&m);
    assert_eq!(text_of(&h, "scheduler-entry-status"), "Warning");
    assert_eq!(
        text_of(&h, "scheduler-entry-sentence"),
        NOT_INSTALLED_SENTENCE
    );
    assert_eq!(
        text_of(&h, "scheduler-entry-install"),
        "Install scheduler entry"
    );
    for absent in [
        "scheduler-entry-show",
        "scheduler-entry-reinstall",
        "scheduler-entry-remove",
    ] {
        assert!(!has_mark(&h, absent), "{absent} is not offered");
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn install_opens_a_dialog_showing_everything_before_any_request_is_sent() {
    let (server, held) = stub(view(EntryState::NotInstalled)).await;
    let (mut m, _env) = open(&server).await;
    click(&mut m, "scheduler-entry-install").await;
    let h = html(&m);
    assert!(has_mark(&h, "scheduler-entry-dialog"), "{h}");
    assert!(h.contains(DIALOG_INTRO));
    assert_eq!(text_of(&h, "scheduler-entry-dialog-path"), PATH);
    assert_eq!(text_of(&h, "scheduler-entry-dialog-label"), LABEL);
    assert!(
        shows(&h, &entry_text(PROGRAM)),
        "the complete text is in the read-only box: {h}"
    );
    let text_box = h
        .split("<textarea")
        .nth(1)
        .expect("a text box")
        .split('>')
        .next()
        .unwrap()
        .to_string();
    assert!(text_box.contains("readonly"), "read-only: {text_box}");
    assert!(h.contains(DIALOG_COMMAND));
    assert!(h.contains(", every 60 minutes while you are logged in."));
    assert!(shows(&h, DIALOG_AFTER_INTERVAL));
    assert!(text_of(&h, "scheduler-entry-dialog-log").contains(LOG));
    assert!(has_mark(&h, "scheduler-entry-copy"));
    assert!(has_mark(&h, "scheduler-entry-confirm-install"));
    assert!(has_mark(&h, "scheduler-entry-cancel"));
    assert!(posts(&held).is_empty(), "nothing is sent before Install");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn install_sends_one_request_with_the_shown_text_and_the_row_reads_installed() {
    let (server, held) = stub(view(EntryState::NotInstalled)).await;
    let (mut m, _env) = open(&server).await;
    click(&mut m, "scheduler-entry-install").await;
    click(&mut m, "scheduler-entry-confirm-install").await;
    m.until("the row reads Installed", |h| {
        h.contains("Installed. Checks every 60 minutes and at login.")
    })
    .await;
    let sent = posts(&held);
    assert_eq!(sent.len(), 1, "one request: {sent:?}");
    assert_eq!(sent[0].0, INSTALL_ROUTE);
    assert_eq!(sent[0].1, json!({ "shown_text": entry_text(PROGRAM) }));
    let h = html(&m);
    assert_eq!(text_of(&h, "scheduler-entry-status"), "Pass");
    assert!(!has_mark(&h, "scheduler-entry-dialog"), "the dialog closed");
    assert!(has_mark(&h, "scheduler-entry-show"));
    assert!(has_mark(&h, "scheduler-entry-remove"));
    assert!(!has_mark(&h, "scheduler-entry-install"));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn cancel_closes_the_dialog_and_sends_nothing() {
    let (server, held) = stub(view(EntryState::NotInstalled)).await;
    let (mut m, _env) = open(&server).await;
    click(&mut m, "scheduler-entry-install").await;
    click(&mut m, "scheduler-entry-cancel").await;
    m.pump(150).await;
    assert!(!has_mark(&html(&m), "scheduler-entry-dialog"));
    assert!(posts(&held).is_empty());
    assert_eq!(
        text_of(&html(&m), "scheduler-entry-sentence"),
        NOT_INSTALLED_SENTENCE
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_failed_install_keeps_the_dialog_open_with_its_sentence() {
    let (server, held) = stub(view(EntryState::NotInstalled)).await;
    held.lock().unwrap().refuse_install =
        Some("Not installed: Bootstrap failed: 5: Input/output error.".into());
    let (mut m, _env) = open(&server).await;
    click(&mut m, "scheduler-entry-install").await;
    click(&mut m, "scheduler-entry-confirm-install").await;
    let h = m
        .until("the refusal shows", |h| {
            h.contains("scheduler-entry-dialog-error")
        })
        .await;
    assert_eq!(
        text_of(&h, "scheduler-entry-dialog-error"),
        "Not installed: Bootstrap failed: 5: Input/output error."
    );
    assert!(
        has_mark(&h, "scheduler-entry-dialog"),
        "the dialog stays open"
    );
    assert_eq!(
        text_of(&h, "scheduler-entry-sentence"),
        NOT_INSTALLED_SENTENCE,
        "the row still reads Not installed"
    );
    assert_eq!(posts(&held).len(), 1);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_entry_that_cannot_be_built_offers_no_install_and_says_why() {
    let mut v = view(EntryState::NotInstalled);
    v.install_text = None;
    v.cannot_build =
        Some("Camerata cannot find your home folder, so it cannot place the entry.".into());
    let (server, held) = stub(v).await;
    let (mut m, _env) = open(&server).await;
    let h = html(&m);
    assert_eq!(
        text_of(&h, "scheduler-entry-cannot-build"),
        "Camerata cannot find your home folder, so it cannot place the entry."
    );
    let install = h
        .split("<button")
        .find(|b| b.contains("data-control=\"scheduler-entry-install\""))
        .expect("the Install button");
    assert!(install.contains("disabled"), "Install is off: {install}");
    click(&mut m, "scheduler-entry-install").await;
    assert!(!has_mark(&html(&m), "scheduler-entry-dialog"));
    assert!(posts(&held).is_empty());
}

// ── Installed: Show entry and Remove ────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn show_entry_opens_the_file_as_it_is_on_disk_read_only_with_copy() {
    // The recording platform answers Copy; it is installed before anything asks for one.
    let platform = crate::click_harness::dialog();
    let (server, held) = stub(view(EntryState::Installed)).await;
    let (mut m, _env) = open(&server).await;
    let h = html(&m);
    assert_eq!(text_of(&h, "scheduler-entry-status"), "Pass");
    click(&mut m, "scheduler-entry-show").await;
    let h = html(&m);
    assert!(has_mark(&h, "scheduler-entry-dialog"));
    assert_eq!(text_of(&h, "scheduler-entry-dialog-path"), PATH);
    assert!(shows(&h, &entry_text(PROGRAM)));
    assert!(
        !has_mark(&h, "scheduler-entry-confirm-install"),
        "Show entry installs nothing"
    );
    m.click("scheduler-entry-copy");
    m.until("the dialog says that it copied", |h| {
        has_mark(h, "scheduler-entry-copied")
    })
    .await;
    assert!(
        platform.calls().iter().any(|c| matches!(
            c,
            Call::CopyText { text, .. } if *text == entry_text(PROGRAM)
        )),
        "Copy put the file's text on the clipboard"
    );
    click(&mut m, "scheduler-entry-close").await;
    assert!(!has_mark(&html(&m), "scheduler-entry-dialog"));
    assert!(posts(&held).is_empty(), "showing sends nothing");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn remove_asks_first_then_sends_one_request_and_the_row_reads_not_installed() {
    let (server, held) = stub(view(EntryState::Installed)).await;
    let (mut m, _env) = open(&server).await;
    click(&mut m, "scheduler-entry-remove").await;
    let h = html(&m);
    assert_eq!(
        text_of(&h, "scheduler-entry-remove-question"),
        REMOVE_QUESTION
    );
    click(&mut m, "scheduler-entry-remove-cancel").await;
    assert!(!has_mark(&html(&m), "scheduler-entry-remove-question"));
    assert!(posts(&held).is_empty(), "Cancel sends nothing");

    click(&mut m, "scheduler-entry-remove").await;
    click(&mut m, "scheduler-entry-remove-confirm").await;
    m.until("the row reads Not installed", |h| {
        h.contains(NOT_INSTALLED_SENTENCE)
    })
    .await;
    let sent = posts(&held);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, REMOVE_ROUTE);
    assert_eq!(
        sent[0].1,
        json!({ "confirmed": true }),
        "a confirmed JSON request, which a page elsewhere cannot send as a form post"
    );
    let h = html(&m);
    assert!(!has_mark(&h, "scheduler-entry-remove-question"));
    assert!(has_mark(&h, "scheduler-entry-install"));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_failed_remove_keeps_the_question_open_with_its_sentence() {
    let (server, held) = stub(view(EntryState::Installed)).await;
    held.lock().unwrap().refuse_remove =
        Some("Not removed: Boot-out failed: 1: Operation not permitted.".into());
    let (mut m, _env) = open(&server).await;
    click(&mut m, "scheduler-entry-remove").await;
    click(&mut m, "scheduler-entry-remove-confirm").await;
    let h = m
        .until("the refusal shows", |h| {
            h.contains("scheduler-entry-remove-error")
        })
        .await;
    assert_eq!(
        text_of(&h, "scheduler-entry-remove-error"),
        "Not removed: Boot-out failed: 1: Operation not permitted."
    );
    assert!(has_mark(&h, "scheduler-entry-remove-question"));
    assert_eq!(text_of(&h, "scheduler-entry-status"), "Pass");
}

// ── Out of date ─────────────────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_out_of_date_entry_is_blocked_with_show_reinstall_and_remove() {
    for (state, sentence) in [
        (EntryState::ProgramGone, PROGRAM_GONE_SENTENCE),
        (EntryState::Differs, DIFFERS_SENTENCE),
    ] {
        let (server, held) = stub(view(state)).await;
        let (mut m, _env) = open(&server).await;
        let h = html(&m);
        assert_eq!(text_of(&h, "scheduler-entry-status"), "Blocked");
        assert_eq!(text_of(&h, "scheduler-entry-sentence"), sentence);
        assert!(has_mark(&h, "scheduler-entry-show"));
        assert!(has_mark(&h, "scheduler-entry-reinstall"));
        assert!(has_mark(&h, "scheduler-entry-remove"));
        assert!(!has_mark(&h, "scheduler-entry-install"));

        // Show entry shows the file as it is, not what would be installed.
        click(&mut m, "scheduler-entry-show").await;
        let on_disk = view(state).on_disk_text.unwrap();
        assert!(shows(&html(&m), &on_disk));
        click(&mut m, "scheduler-entry-close").await;

        // Reinstall opens the install dialog with what would be installed; Install sends it.
        click(&mut m, "scheduler-entry-reinstall").await;
        let h = html(&m);
        assert!(h.contains(DIALOG_INTRO));
        assert!(shows(&h, &entry_text(PROGRAM)));
        assert!(posts(&held).is_empty());
        click(&mut m, "scheduler-entry-confirm-install").await;
        m.until("the row reads Installed", |h| {
            h.contains("Installed. Checks every 60 minutes and at login.")
        })
        .await;
        assert_eq!(
            posts(&held),
            vec![(
                INSTALL_ROUTE.to_string(),
                json!({ "shown_text": entry_text(PROGRAM) })
            )]
        );
    }
}

// ── launchd is not running the entry (#1002) ───────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_entry_launchd_is_not_running_is_blocked_and_reinstall_sends_the_shown_text() {
    let (server, held) = stub(view(EntryState::NotLoaded)).await;
    let (mut m, _env) = open(&server).await;
    let h = html(&m);
    assert_eq!(text_of(&h, "scheduler-entry-status"), "Blocked");
    assert_eq!(text_of(&h, "scheduler-entry-sentence"), NOT_LOADED_SENTENCE);
    assert!(has_mark(&h, "scheduler-entry-show"));
    assert!(has_mark(&h, "scheduler-entry-reinstall"));
    assert!(has_mark(&h, "scheduler-entry-remove"));
    assert!(!has_mark(&h, "scheduler-entry-install"));
    assert!(!has_mark(&h, "scheduler-entry-launchd-error"));

    // Reinstall opens the install dialog; nothing is sent until Install.
    click(&mut m, "scheduler-entry-reinstall").await;
    let h = html(&m);
    assert!(h.contains(DIALOG_INTRO));
    assert!(shows(&h, &entry_text(PROGRAM)));
    assert!(posts(&held).is_empty());
    click(&mut m, "scheduler-entry-confirm-install").await;
    m.until("the row reads Installed", |h| {
        h.contains("Installed. Checks every 60 minutes and at login.")
    })
    .await;
    assert_eq!(text_of(&html(&m), "scheduler-entry-status"), "Pass");
    assert_eq!(
        posts(&held),
        vec![(
            INSTALL_ROUTE.to_string(),
            json!({ "shown_text": entry_text(PROGRAM) })
        )]
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_launchd_that_cannot_be_asked_is_blocked_and_says_why_under_the_row() {
    let (server, _held) = stub(view(EntryState::LaunchdUnanswered)).await;
    let (m, _env) = open(&server).await;
    let h = html(&m);
    assert_eq!(text_of(&h, "scheduler-entry-status"), "Blocked");
    assert_eq!(
        text_of(&h, "scheduler-entry-sentence"),
        LAUNCHD_UNANSWERED_SENTENCE
    );
    assert_eq!(
        text_of(&h, "scheduler-entry-launchd-error"),
        launchd_did_not_answer(LAUNCHCTL_TIMED_OUT)
    );
    assert!(has_mark(&h, "scheduler-entry-reinstall"));
    assert!(has_mark(&h, "scheduler-entry-remove"));
}

// ── Not a Mac ───────────────────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn off_the_mac_the_row_says_so_with_no_button() {
    let (server, _held) = stub(view(EntryState::NotMac)).await;
    let (m, _env) = open(&server).await;
    let h = html(&m);
    assert_eq!(text_of(&h, "scheduler-entry-sentence"), NOT_MAC_SENTENCE);
    for absent in [
        "scheduler-entry-install",
        "scheduler-entry-show",
        "scheduler-entry-reinstall",
        "scheduler-entry-remove",
    ] {
        assert!(!has_mark(&h, absent), "{absent} is not offered");
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_server_that_does_not_answer_shows_a_sentence_and_check_again() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(ROUTE))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = Mounted::mount_app(health);
    let h = m
        .until("the load error", |h| {
            h.contains("scheduler-entry-load-error")
        })
        .await;
    assert_eq!(
        text_of(&h, "scheduler-entry-load-error"),
        "Camerata could not read the scheduler entry. Check again."
    );
    assert!(has_mark(&h, "scheduler-entry-retry"));
    assert!(
        !has_mark(&h, "scheduler-entry-install"),
        "nothing is offered on a guess"
    );
}

// ── Review round 2 ──────────────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_double_click_on_install_or_remove_sends_one_request() {
    let (server, held) = stub(view(EntryState::NotInstalled)).await;
    held.lock().unwrap().delay = std::time::Duration::from_millis(400);
    let (mut m, _env) = open(&server).await;
    click(&mut m, "scheduler-entry-install").await;
    m.click("scheduler-entry-confirm-install");
    m.click("scheduler-entry-confirm-install");
    m.until("the row reads Installed", |h| {
        h.contains("Installed. Checks every 60 minutes and at login.")
    })
    .await;
    assert_eq!(posts(&held).len(), 1, "{:?}", posts(&held));

    click(&mut m, "scheduler-entry-remove").await;
    m.click("scheduler-entry-remove-confirm");
    m.click("scheduler-entry-remove-confirm");
    m.until("the row reads Not installed", |h| {
        h.contains(NOT_INSTALLED_SENTENCE)
    })
    .await;
    assert_eq!(posts(&held).len(), 2, "{:?}", posts(&held));
}
