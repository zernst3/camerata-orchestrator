//! #1513: the run goes on, and keeps reporting, while the results are not on screen. The real
//! results screen is mounted below a shell that takes it off and puts it back, as going to another
//! tab does, over a stub server whose job moves on with every poll.

use super::*;
use dioxus::dioxus_core::ScopeId;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// Whether the results are on screen, and which scan they show.
#[derive(Clone, Copy)]
struct Shell {
    shown: Signal<bool>,
    scan: Signal<Option<ScanReportView>>,
    job: Signal<Option<String>>,
}

fn scan_of(repo: &str) -> ScanReportView {
    serde_json::from_value(json!({
        "repos": [repo], "files_scanned": 1, "findings": [], "proposed_rules": [], "gated": false
    }))
    .expect("a scan")
}

/// What the app holds above every screen, and one screen that can go away.
fn shell() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let scan = use_context_provider(|| Signal::new(Some(scan_of("acme/api"))));
    use_context_provider(|| Signal::new(CockpitView::Onboard));
    let job = use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    use_run_session();
    let shell = use_context_provider(|| Shell {
        shown: Signal::new(true),
        scan,
        job,
    });
    let on_screen = if (shell.shown)() { scan() } else { None };
    rsx! {
        if let Some(report) = on_screen {
            for report in [report] {
                ScanResults { key: "{report.repos.join(\",\")}", report }
            }
        } else {
            p { "Another screen" }
        }
    }
}

/// A job that runs, one part further at every poll, until it is told to end.
#[derive(Clone)]
struct Job {
    polls: Arc<AtomicUsize>,
    ends: Arc<AtomicBool>,
    end: Value,
}

impl Respond for Job {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let done = self.polls.fetch_add(1, Ordering::SeqCst) + 1;
        ResponseTemplate::new(200).set_body_json(if self.ends.load(Ordering::SeqCst) {
            self.end.clone()
        } else {
            json!({
                "job": { "status": "running", "done": done, "total": 40, "findings": [] },
                "idle_ms": null, "cancel_requested": false
            })
        })
    }
}

fn report(run: &str) -> Value {
    json!({
        "repos": ["acme/api"], "files_scanned": 1, "findings": [], "proposed_rules": [],
        "gated": false, "run_id": run
    })
}

fn checkpoint() -> Value {
    json!({
        "approved_usd": 1.0, "spent_usd": 0.9, "projected_usd": 1.6, "pieces_done": 3,
        "pieces_left": 4, "stopped": true, "new_estimate_usd": 1.6, "difference_usd": 0.6,
        "stopped_before": "agent finder", "reserve_usd": 0.1
    })
}

fn ended(status: &str, report: Value, message: Option<&str>, checkpoint: Value) -> Value {
    json!({
        "job": {
            "status": status, "done": 7, "total": 7, "findings": [], "report": report,
            "message": message, "cost_checkpoint": checkpoint
        },
        "idle_ms": null, "cancel_requested": false
    })
}

struct Mounted {
    vdom: VirtualDom,
    server: MockServer,
    job: Job,
    _env: camerata_test_env::EnvGuard,
}

impl Mounted {
    /// The shell on screen over a server whose saved draft holds `draft_audit` and whose job ends
    /// as `end`.
    async fn new(draft_audit: Value, end: Value) -> Self {
        // Too slow to finish in a test: the draft never holds what the session does.
        let slow = ResponseTemplate::new(200)
            .set_body_json(json!({ "ok": true }))
            .set_delay(Duration::from_secs(60));
        Self::with_saves(draft_audit, end, slow).await
    }

    /// [`Self::new`], over a server that answers every save of the draft with `save`.
    async fn with_saves(draft_audit: Value, end: Value, save: ResponseTemplate) -> Self {
        let server = MockServer::start().await;
        let job = Job {
            polls: Arc::default(),
            ends: Arc::default(),
            end,
        };
        for (verb, route, answer) in [
            (
                "GET",
                "/api/onboard/draft",
                ResponseTemplate::new(200).set_body_json(json!({
                    "scan": scan_of("acme/api"), "audit": draft_audit
                })),
            ),
            ("POST", "/api/onboard/draft", save),
            ("GET", "/api/projects/active", ResponseTemplate::new(404)),
        ] {
            Mock::given(method(verb))
                .and(path(route))
                .respond_with(answer)
                .mount(&server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path("/api/onboard/audit/job/job-9"))
            .respond_with(job.clone())
            .mount(&server)
            .await;
        // Resuming a saved run answers with the same job, slowly enough for a second press.
        Mock::given(method("POST"))
            .and(path("/api/inspections/run-1/resume"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "ok": true, "job_id": "job-9" }))
                    .set_delay(Duration::from_millis(200)),
            )
            .mount(&server)
            .await;
        let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut vdom = VirtualDom::new(shell);
        vdom.rebuild_in_place();
        Self {
            vdom,
            server,
            job,
            _env: env,
        }
    }

    fn context<T: Clone + 'static>(&self) -> T {
        (ScopeId::APP.0..ScopeId::APP.0 + 60)
            .find_map(|id| {
                self.vdom
                    .in_scope(ScopeId(id), || dioxus::prelude::try_consume_context::<T>())
            })
            .expect("the shell provides this context")
    }

    fn on_shell(&mut self, act: impl FnOnce(Shell)) {
        let shell = self.context::<Shell>();
        self.vdom.in_runtime(|| act(shell));
    }

    fn show(&mut self, on: bool) {
        self.on_shell(|mut s| s.shown.set(on));
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.vdom)
    }

    async fn pump(&mut self, ms: u64) {
        let until = tokio::time::Instant::now() + Duration::from_millis(ms);
        while tokio::time::Instant::now() < until {
            let _ =
                tokio::time::timeout(Duration::from_millis(10), self.vdom.wait_for_work()).await;
            let _ = self.vdom.render_immediate_to_vec();
        }
    }

    /// Run the page until `holds`, or fail after ten seconds with what was on screen.
    async fn until(&mut self, what: &str, holds: impl Fn(&Self) -> bool) {
        for _ in 0..200 {
            if holds(self) {
                return;
            }
            self.pump(50).await;
        }
        panic!("never came: {what}: {}", self.html());
    }

    /// How many requests of this kind the server saw.
    async fn asked(&self, verb: &str, route: &str) -> usize {
        let seen = self.server.received_requests().await.unwrap_or_default();
        seen.iter()
            .filter(|r| r.method.as_str() == verb && r.url.path() == route)
            .count()
    }

    fn polls(&self) -> usize {
        self.job.polls.load(Ordering::SeqCst)
    }
}

/// The parts done the progress line shows.
fn parts_done(html: &str) -> Option<usize> {
    let label = html.split("job-progress-label\">").nth(1)?;
    let digits: String = label
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_run_goes_on_while_the_results_are_off_screen_and_its_pause_is_still_offered() {
    let mut m = Mounted::new(
        Value::Null,
        ended("done", report("run-1"), None, checkpoint()),
    )
    .await;
    m.on_shell(|mut s| s.job.set(Some("job-9".to_string())));
    m.until("the progress of the running job", |m| {
        parts_done(&m.html()).is_some()
    })
    .await;
    let before = parts_done(&m.html()).expect("shown just now");

    // Another screen: the job is still polled.
    m.show(false);
    m.until("the other screen", |m| m.html().contains("Another screen"))
        .await;
    let left_at = m.polls();
    m.until("two more polls with the results off screen", |m| {
        m.polls() >= left_at + 2
    })
    .await;

    // Back: the progress is there at once, further on than it was.
    m.show(true);
    m.pump(100).await;
    let back = parts_done(&m.html()).expect("the progress shows without waiting for a poll");
    assert!(back > before, "{back} is not further than {before}");

    // The run pauses at its spend limit while the results are off screen.
    m.show(false);
    m.pump(50).await;
    m.job.ends.store(true, Ordering::SeqCst);
    m.until("the end of the job", |m| {
        m.vdom
            .in_runtime(|| m.context::<Shell>().job.peek().is_none())
    })
    .await;
    m.show(true);
    m.until("the pause", |m| {
        m.html().contains("Approve and continue") && m.html().contains("Paused before going over")
    })
    .await;
    // Exactly one poll loop: it stopped with the job.
    let ended_at = m.polls();
    m.pump(2_000).await;
    assert_eq!(m.polls(), ended_at, "nothing polls an ended job");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_failure_while_the_results_are_off_screen_is_shown_on_the_way_back() {
    let end = ended(
        "failed",
        Value::Null,
        Some("the model answered nothing"),
        Value::Null,
    );
    let mut m = Mounted::new(Value::Null, end).await;
    m.on_shell(|mut s| s.job.set(Some("job-9".to_string())));
    m.until("the first poll", |m| m.polls() > 0).await;
    m.show(false);
    m.pump(50).await;
    m.job.ends.store(true, Ordering::SeqCst);
    m.until("the end of the job", |m| {
        m.vdom
            .in_runtime(|| m.context::<Shell>().job.peek().is_none())
    })
    .await;
    m.show(true);
    m.until("the reason", |m| {
        m.html().contains("the model answered nothing")
    })
    .await;
}

/// The saved draft can be older than the run: a report that landed while the results were off
/// screen is not in it yet. The restore must not put the older inspection back over it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_older_saved_draft_never_replaces_the_report_a_run_just_brought() {
    let mut m = Mounted::new(
        report("run-old"),
        ended("done", report("run-new"), None, Value::Null),
    )
    .await;
    let session = m.context::<RunSession>();
    let run_on_screen = move |m: &Mounted| {
        m.vdom.in_runtime(|| {
            session
                .report
                .peek()
                .as_ref()
                .and_then(|a| a.run_id.clone())
        })
    };
    m.until("the saved inspection", |m| {
        run_on_screen(m).as_deref() == Some("run-old")
    })
    .await;
    m.on_shell(|mut s| s.job.set(Some("job-9".to_string())));
    m.show(false);
    m.pump(50).await;
    m.job.ends.store(true, Ordering::SeqCst);
    m.show(true);
    m.until("the new inspection", |m| {
        run_on_screen(m).as_deref() == Some("run-new")
    })
    .await;
    // The page has read the draft again by now, and the new report stays.
    m.pump(800).await;
    assert_eq!(run_on_screen(&m).as_deref(), Some("run-new"));
}

/// Another scan starts clean, and the choices of the run stay with the scan they were made for.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_run_choices_stay_for_the_same_scan_and_start_over_for_another() {
    let mut m = Mounted::new(report("run-1"), Value::Null).await;
    let session = m.context::<RunSession>();
    m.until("the saved inspection", |m| {
        m.vdom.in_runtime(|| session.report.peek().is_some())
    })
    .await;
    m.vdom.in_runtime(|| {
        let mut s = session;
        s.spend_limit.set("12.5".to_string());
        s.full_run.set(true);
        s.failure.set(Some("an earlier failure".to_string()));
    });
    m.show(false);
    m.pump(50).await;
    m.show(true);
    m.pump(100).await;
    let html = m.html();
    assert!(html.contains("value=\"12.5\""), "{html}");
    assert!(html.contains("an earlier failure"), "{html}");

    m.on_shell(|mut s| s.scan.set(Some(scan_of("acme/web"))));
    m.pump(100).await;
    let html = m.html();
    assert!(!html.contains("value=\"12.5\""), "{html}");
    assert!(!html.contains("an earlier failure"), "{html}");
    m.vdom.in_runtime(|| {
        assert!(session.report.peek().is_none(), "another scan's report");
        assert!(!*session.full_run.peek());
    });
}

/// Saved inspections starts a job before any results screen exists. It is followed at once, and
/// how it ended waits for the results that then come up.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_job_started_before_any_results_is_followed_and_its_end_kept_for_them() {
    let end = ended(
        "failed",
        Value::Null,
        Some("no model answered"),
        Value::Null,
    );
    let mut m = Mounted::new(report("run-old"), end).await;
    m.until("the saved inspection", |m| {
        let session = m.context::<RunSession>();
        m.vdom.in_runtime(|| session.report.peek().is_some())
    })
    .await;
    // Start over: the scan and everything of its run go.
    m.on_shell(|mut s| s.scan.set(None));
    m.pump(100).await;
    let session = m.context::<RunSession>();
    assert!(m.vdom.in_runtime(|| session.report.peek().is_none()));

    m.job.ends.store(true, Ordering::SeqCst);
    m.on_shell(|mut s| s.job.set(Some("job-9".to_string())));
    m.until("the end of the job", |m| {
        m.vdom.in_runtime(|| session.failure.peek().is_some())
    })
    .await;
    m.on_shell(|mut s| s.scan.set(Some(scan_of("acme/api"))));
    m.until("the reason", |m| m.html().contains("no model answered"))
        .await;
}

/// A save the server refused holds nothing: the older draft it left behind must not replace the
/// report on the way back, and the page must not say it was saved.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_save_never_brings_the_older_inspection_back() {
    let mut m = Mounted::with_saves(
        report("run-old"),
        ended("done", report("run-new"), None, Value::Null),
        ResponseTemplate::new(507),
    )
    .await;
    let session = m.context::<RunSession>();
    let run = move |m: &Mounted| {
        m.vdom.in_runtime(|| {
            let shown = session.report.peek();
            shown.as_ref().and_then(|a| a.run_id.clone())
        })
    };
    m.until("the saved inspection", |m| {
        run(m).as_deref() == Some("run-old")
    })
    .await;
    m.job.ends.store(true, Ordering::SeqCst);
    m.on_shell(|mut s| s.job.set(Some("job-9".to_string())));
    m.until("the new inspection", |m| {
        run(m).as_deref() == Some("run-new")
    })
    .await;
    let before = m.asked("POST", "/api/onboard/draft").await;
    m.pump(800).await;
    assert!(
        m.asked("POST", "/api/onboard/draft").await >= before.max(1),
        "a save was tried and refused"
    );
    assert!(
        !m.html().to_lowercase().contains("auto-saved"),
        "{}",
        m.html()
    );

    m.show(false);
    m.pump(50).await;
    m.show(true);
    m.pump(800).await;
    assert_eq!(run(&m).as_deref(), Some("run-new"));
}

/// Two presses before the page has redrawn are two events: one run is resumed, once.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_double_press_resumes_once() {
    let mut m = Mounted::new(
        report("run-1"),
        ended("done", report("run-1"), None, Value::Null),
    )
    .await;
    let session = m.context::<RunSession>();
    m.vdom.in_runtime(|| {
        session.resume("run-1".to_string(), None);
        session.resume("run-1".to_string(), None);
    });
    m.until("the first poll", |m| m.polls() > 0).await;
    m.pump(500).await;
    assert_eq!(m.asked("POST", "/api/inspections/run-1/resume").await, 1);
    m.job.ends.store(true, Ordering::SeqCst);
    m.until("the end of the job", |m| {
        m.vdom.in_runtime(|| !*session.running.peek())
    })
    .await;
}

/// Real size: 13 repositories and 8,500 findings land while another screen shows. All of them
/// are there on the way back, the draft is read once for it and nothing polls an ended job.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_run_of_13_repositories_and_8500_findings_is_all_there_on_the_way_back() {
    let repos: Vec<String> = (1..=13).map(|n| format!("acme/service-{n}")).collect();
    let findings: Vec<Value> = (0..8_500)
        .map(|n| {
            json!({
                "rule_id": format!("ARCH-RULE-{}", n % 40), "repo": repos[n % 13],
                "path": format!("src/module_{}/file_{n}.rs", n % 200), "line": n + 1,
                "severity": "medium", "detail": "A made-up finding.", "snippet": "let x = 1;"
            })
        })
        .collect();
    let mut big = report("run-big");
    big["repos"] = json!(repos);
    big["findings"] = json!(findings);
    let mut m = Mounted::new(Value::Null, ended("done", big, None, Value::Null)).await;
    let session = m.context::<RunSession>();
    m.on_shell(|mut s| {
        let mut scan = scan_of("acme/service-1");
        scan.repos = (1..=13).map(|n| format!("acme/service-{n}")).collect();
        s.scan.set(Some(scan));
    });
    m.pump(200).await;
    m.show(false);
    m.pump(50).await;
    m.job.ends.store(true, Ordering::SeqCst);
    m.on_shell(|mut s| s.job.set(Some("job-9".to_string())));
    m.until("the end of the job", |m| {
        m.vdom.in_runtime(|| session.report.peek().is_some())
    })
    .await;
    let (polls, drafts) = (m.polls(), m.asked("GET", "/api/onboard/draft").await);
    m.show(true);
    // The page is large here: wait for its one read of the draft, then for a second one.
    for _ in 0..200 {
        if m.asked("GET", "/api/onboard/draft").await > drafts {
            break;
        }
        m.pump(50).await;
    }
    m.pump(500).await;
    let there = m
        .vdom
        .in_runtime(|| session.report.peek().as_ref().map(|a| a.findings.len()));
    assert_eq!(there, Some(8_500));
    assert_eq!(m.polls(), polls, "an ended job is not polled");
    assert_eq!(m.asked("GET", "/api/onboard/draft").await, drafts + 1);
}
