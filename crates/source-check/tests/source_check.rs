//! Part A of the corpus freshness routine, end to end and with no real network: an injected
//! fetcher for the judging logic, and a local fake HTTP server (wiremock) for the real transport.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use camerata_rules::{bare_rule, RuleSet, RuleSource};
use camerata_source_check::{
    render_json, render_text, run_check, source_confidence, AcceptSpec, AcceptTarget,
    AnchorProblem, CheckConfig, DiffOp, FetchOutcome, Fetcher, HttpFetcher, LinkState,
    NetworkPolicy, SourceCheckReport, SourceHashes, DEFAULT_CHANGED_WINDOW_DAYS,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

// ---------------------------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------------------------

fn source(url: &str) -> RuleSource {
    RuleSource {
        url: url.to_string(),
        title: "t".to_string(),
        linter: None,
        relevance: None,
    }
}

fn rules(spec: &[(&str, &[&str])]) -> RuleSet {
    let mut set = RuleSet::default();
    for (id, urls) in spec {
        let mut r = bare_rule(id, "demo");
        r.sources = urls.iter().map(|u| source(u)).collect();
        set.push(r);
    }
    set
}

fn cfg(today: &str) -> CheckConfig {
    CheckConfig {
        today: today.to_string(),
        delay: Duration::ZERO,
        max_parallel_hosts: 4,
        repo_root: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    }
}

fn ok_page(body: &str) -> FetchOutcome {
    FetchOutcome::Ok {
        final_url: String::new(),
        redirected: false,
        body: Some(body.to_string()),
        truncated: false,
    }
}

/// Serves canned outcomes and counts how often each page was requested.
struct MapFetcher {
    pages: Mutex<HashMap<String, FetchOutcome>>,
    calls: Mutex<Vec<String>>,
}

impl MapFetcher {
    fn new(pages: &[(&str, FetchOutcome)]) -> Self {
        Self {
            pages: Mutex::new(
                pages
                    .iter()
                    .map(|(u, o)| (u.to_string(), o.clone()))
                    .collect(),
            ),
            calls: Mutex::new(Vec::new()),
        }
    }
    fn set(&self, url: &str, outcome: FetchOutcome) {
        self.pages.lock().unwrap().insert(url.to_string(), outcome);
    }
}

#[async_trait]
impl Fetcher for MapFetcher {
    async fn fetch(&self, url: &str, _want_body: bool) -> FetchOutcome {
        self.calls.lock().unwrap().push(url.to_string());
        self.pages
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .unwrap_or(FetchOutcome::Dead {
                detail: "HTTP 404".to_string(),
            })
    }
}

// ---------------------------------------------------------------------------------------------
// link status through the real transport (local fake server)
// ---------------------------------------------------------------------------------------------

fn http_fetcher(timeout_ms: u64) -> HttpFetcher {
    // The fake server is on 127.0.0.1, so the loopback relaxation is injected; every other
    // private range and every local NAME stays refused.
    HttpFetcher::with_policy(
        Duration::from_millis(timeout_ms),
        "camerata-source-check-test",
        NetworkPolicy::allow_loopback(),
    )
    .unwrap()
}

#[tokio::test]
async fn http_ok_redirected_dead_and_unreachable_are_told_apart() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/fine"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<h1 id=a>A</h1>text"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/old"))
        .respond_with(ResponseTemplate::new(301).insert_header("Location", "/fine"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/gone"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/removed"))
        .respond_with(ResponseTemplate::new(410))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/down"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/blocked"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(1500)))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/loop"))
        .respond_with(ResponseTemplate::new(302).insert_header("Location", "/loop"))
        .mount(&server)
        .await;

    let f = http_fetcher(400);
    let base = server.uri();

    match f.fetch(&format!("{base}/fine"), true).await {
        FetchOutcome::Ok {
            redirected, body, ..
        } => {
            assert!(!redirected);
            assert!(body.unwrap().contains("text"));
        }
        other => panic!("expected ok, got {other:?}"),
    }
    match f.fetch(&format!("{base}/old"), false).await {
        FetchOutcome::Ok {
            redirected,
            final_url,
            body,
            ..
        } => {
            assert!(redirected);
            assert_eq!(final_url, format!("{base}/fine"));
            assert!(body.is_none(), "body is dropped when not wanted");
        }
        other => panic!("expected redirected ok, got {other:?}"),
    }
    for p in ["/gone", "/removed"] {
        assert!(
            matches!(
                f.fetch(&format!("{base}{p}"), false).await,
                FetchOutcome::Dead { .. }
            ),
            "{p} should be dead"
        );
    }
    // A redirect loop is what login, consent and bot-wall pages do: no verdict on the page.
    match f.fetch(&format!("{base}/loop"), false).await {
        FetchOutcome::Unreachable { detail } => assert_eq!(detail, "too many redirects"),
        other => panic!("a redirect loop must be unreachable, got {other:?}"),
    }
    for p in ["/down", "/blocked", "/slow"] {
        assert!(
            matches!(
                f.fetch(&format!("{base}{p}"), false).await,
                FetchOutcome::Unreachable { .. }
            ),
            "{p} should be unreachable, not dead"
        );
    }
}

#[tokio::test]
async fn a_refused_connection_is_unreachable_never_dead() {
    // Bind to learn a free port, then drop the listener so nothing answers there.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let outcome = http_fetcher(500)
        .fetch(&format!("http://127.0.0.1:{port}/x"), false)
        .await;
    assert!(
        matches!(outcome, FetchOutcome::Unreachable { .. }),
        "got {outcome:?}"
    );
}

#[tokio::test]
async fn a_public_page_redirecting_to_a_local_or_private_target_is_refused_not_dead() {
    let server = MockServer::start().await;
    // The first hop (127.0.0.1, allowed by the injected test policy) bounces to places a public
    // page must never be able to send us.
    for (route, target) in [
        ("/to-localhost", "http://localhost:9/secret"),
        ("/to-metadata", "http://169.254.169.254/latest/meta-data/"),
        ("/to-private", "http://10.0.0.5/admin"),
        ("/to-file", "file:///etc/passwd"),
        ("/to-dotlocal", "http://printer.local/"),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(302).insert_header("Location", target))
            .mount(&server)
            .await;
    }
    let f = http_fetcher(500);
    for route in [
        "/to-localhost",
        "/to-metadata",
        "/to-private",
        "/to-file",
        "/to-dotlocal",
    ] {
        match f.fetch(&format!("{}{route}", server.uri()), true).await {
            FetchOutcome::Refused { detail } => {
                assert!(!detail.is_empty(), "{route} must say why");
            }
            other => panic!("{route}: expected refused, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn the_strict_default_refuses_a_loopback_url_before_any_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let strict =
        HttpFetcher::new(Duration::from_millis(500), "camerata-source-check-test").unwrap();
    let outcome = strict.fetch(&format!("{}/x", server.uri()), false).await;
    assert!(
        matches!(outcome, FetchOutcome::Refused { .. }),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn refused_urls_are_reported_apart_and_do_not_touch_the_sidecar() {
    let set = rules(&[("R-LOCAL", &["http://10.0.0.5/docs#sec"])]);
    let server_policy = HttpFetcher::new(Duration::from_millis(300), "t").unwrap();
    let (report, sidecar) = run_check(
        &set,
        &server_policy,
        &SourceHashes::default(),
        &cfg("2026-10-27"),
    )
    .await;
    assert_eq!(report.counts.refused, 1);
    assert_eq!(report.counts.dead, 0);
    assert_eq!(report.counts.unreachable, 0);
    assert_eq!(report.refused[0].state, LinkState::Refused);
    assert!(sidecar.entries.is_empty(), "no verdict, so no record");
    assert!(render_text(&report).contains("REFUSED BY THE NETWORK POLICY"));
}

#[tokio::test]
async fn a_body_cut_at_the_size_limit_is_flagged_truncated_and_never_hashed() {
    let server = MockServer::start().await;
    let big = format!("<h2 id=a>A</h2><p>{}</p>", "word ".repeat(2000));
    Mock::given(method("GET"))
        .and(path("/big"))
        .respond_with(ResponseTemplate::new(200).set_body_string(big))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/small"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<h2 id=a>A</h2><p>x</p>"))
        .mount(&server)
        .await;
    let f = http_fetcher(500).with_max_body_bytes(1000);
    match f.fetch(&format!("{}/big", server.uri()), true).await {
        FetchOutcome::Ok {
            truncated, body, ..
        } => {
            assert!(truncated);
            assert!(body.unwrap().len() <= 1000);
        }
        other => panic!("{other:?}"),
    }
    match f.fetch(&format!("{}/small", server.uri()), true).await {
        FetchOutcome::Ok { truncated, .. } => assert!(!truncated),
        other => panic!("{other:?}"),
    }

    // Through the checker: the cited section is not hashed and the sidecar gets no baseline.
    let url = format!("{}/big#a", server.uri());
    let set = rules(&[("R-BIG", &[url.as_str()])]);
    let (report, sidecar) = run_check(&set, &f, &SourceHashes::default(), &cfg("2026-10-27")).await;
    assert_eq!(report.counts.sections_checked, 1);
    assert_eq!(report.counts.sections_unverified, 1);
    assert_eq!(report.counts.sections_new_baseline, 0);
    assert_eq!(
        report.anchor_missing[0].reason,
        AnchorProblem::PageTruncated
    );
    assert!(sidecar.entries[&url].section_hash.is_none());
    assert!(
        sidecar.entries[&url].anchor_missing_since.is_none(),
        "truncation is not evidence the anchor vanished"
    );
    assert_eq!(
        report.unresolved(),
        vec!["1 cited section not checked (its page is over the size limit)".to_string()]
    );
}

#[tokio::test]
async fn the_request_carries_the_clear_user_agent() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/ua"))
        .and(wiremock::matchers::header(
            "user-agent",
            "camerata-source-check-test",
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let outcome = http_fetcher(500)
        .fetch(&format!("{}/ua", server.uri()), false)
        .await;
    assert!(matches!(outcome, FetchOutcome::Ok { .. }));
}

// ---------------------------------------------------------------------------------------------
// the report: link states, counts, no-source rules
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn report_counts_and_lists_cover_every_state() {
    let set = rules(&[
        ("R-OK", &["https://ok.example/a"]),
        ("R-MOVED", &["https://moved.example/a"]),
        (
            "R-DEAD",
            &["https://dead.example/a", "https://ok.example/a"],
        ),
        ("R-DOWN", &["https://down.example/a"]),
        ("R-NONE", &[]),
        ("R-INTERNAL", &["Cargo.toml", "src/lib.rs"]),
    ]);
    let fetcher = MapFetcher::new(&[
        ("https://ok.example/a", ok_page("fine")),
        (
            "https://moved.example/a",
            FetchOutcome::Ok {
                final_url: "https://moved.example/b".to_string(),
                redirected: true,
                body: None,
                truncated: false,
            },
        ),
        (
            "https://dead.example/a",
            FetchOutcome::Dead {
                detail: "HTTP 404".to_string(),
            },
        ),
        (
            "https://down.example/a",
            FetchOutcome::Unreachable {
                detail: "timed out".to_string(),
            },
        ),
    ]);
    let (report, _) = run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-10-27")).await;

    let c = &report.counts;
    assert_eq!(c.rules, 6);
    assert_eq!(c.rules_without_source, 1);
    assert_eq!(c.rules_internal_sources_only, 1);
    assert_eq!(c.web_urls, 4, "distinct cited web URLs");
    assert_eq!(c.internal_sources_skipped, 2);
    assert_eq!((c.ok, c.redirected, c.dead, c.unreachable), (1, 1, 1, 1));
    assert_eq!(
        c.ok + c.redirected + c.dead + c.unreachable + c.refused,
        c.web_urls,
        "the link counts add up to the cited URLs"
    );

    assert_eq!(report.checked_on, "2026-10-27");
    assert_eq!(report.dead.len(), 1);
    assert_eq!(report.dead[0].url, "https://dead.example/a");
    assert_eq!(report.dead[0].rules, vec!["R-DEAD"]);
    assert_eq!(
        report.redirected[0].final_url.as_deref(),
        Some("https://moved.example/b")
    );
    assert_eq!(report.unreachable[0].detail, "timed out");
    // The URL two rules cite is fetched once and lists both.
    let calls = fetcher.calls.lock().unwrap().clone();
    assert_eq!(
        calls
            .iter()
            .filter(|u| *u == "https://ok.example/a")
            .count(),
        1
    );

    assert_eq!(report.rules_without_source.len(), 1);
    assert_eq!(report.rules_without_source[0].id, "R-NONE");
    assert_eq!(report.rules_internal_sources_only[0].id, "R-INTERNAL");
}

/// Sonar closed its public rules website. Its old addresses still answer, with a notice and no rule.
#[tokio::test]
async fn a_page_of_a_closed_site_is_dead_although_it_answers() {
    const NOTICE: &str = "https://www.sonarsource.com/products/sonarqube/rules/";
    let moved_to = |to: &str| FetchOutcome::Ok {
        final_url: to.to_string(),
        redirected: true,
        body: None,
        truncated: false,
    };
    let cited = [
        // Redirected to the notice, answering in place and the notice itself, which is what
        // somebody would cite who follows the redirect.
        (
            "https://rules.sonarsource.com/csharp/RSPEC-1/",
            moved_to(NOTICE),
        ),
        ("https://Rules.SonarSource.com/java/RSPEC-2/", ok_page("")),
        (NOTICE, ok_page("")),
        // A cited address of any other site that ends at the notice.
        ("https://short.example/s1", moved_to(NOTICE)),
        // The publisher's other pages and a site whose name only looks alike still work.
        ("https://www.sonarsource.com/blog/a", ok_page("")),
        (
            "https://www.sonarsource.com/products/sonarqube/",
            ok_page(""),
        ),
        ("https://rules.sonarsource.com.example/a", ok_page("")),
        (
            "https://moved.example/a",
            moved_to("https://moved.example/b"),
        ),
    ];
    let urls: Vec<&str> = cited.iter().map(|(url, _)| *url).collect();
    let set = rules(&[("R-1", &urls)]);
    let (report, sidecar) = run_check(
        &set,
        &MapFetcher::new(&cited),
        &SourceHashes::default(),
        &cfg("2026-12-22"),
    )
    .await;

    let dead: Vec<&str> = report.dead.iter().map(|f| f.url.as_str()).collect();
    assert_eq!(
        dead,
        [
            "https://Rules.SonarSource.com/java/RSPEC-2/",
            "https://rules.sonarsource.com/csharp/RSPEC-1/",
            "https://short.example/s1",
            NOTICE,
        ]
    );
    let c = &report.counts;
    assert_eq!((c.ok, c.redirected, c.dead), (3, 1, 4));
    assert!(
        report
            .redirected
            .iter()
            .all(|f| f.url == "https://moved.example/a"),
        "the report never advises to cite the notice"
    );
    assert_eq!(sidecar.entries[NOTICE].link, LinkState::Dead);
    let text = render_text(&report);
    assert!(text.contains("DEAD LINKS (4)"), "{text}");
    assert!(text.contains("its publisher closed this site"), "{text}");
}

#[tokio::test]
async fn the_text_report_leads_with_counts_is_date_stamped_and_lists_the_findings() {
    let set = rules(&[("R-DEAD", &["https://dead.example/a"]), ("R-NONE", &[])]);
    let fetcher = MapFetcher::new(&[(
        "https://dead.example/a",
        FetchOutcome::Dead {
            detail: "HTTP 404".to_string(),
        },
    )]);
    let (report, _) = run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-10-27")).await;
    let text = render_text(&report);

    assert!(text.starts_with("CORPUS SOURCE CHECK, 2026-10-27"));
    let counts_at = text.find("Counts").unwrap();
    let dead_at = text.find("DEAD LINKS").unwrap();
    let none_at = text.find("RULES WITH NO SOURCE").unwrap();
    assert!(counts_at < dead_at && dead_at < none_at, "counts first");
    assert!(text.contains("https://dead.example/a"));
    assert!(text.contains("R-NONE"));
    assert!(
        !text.contains('\u{2014}'),
        "no em-dashes in user-facing text"
    );

    let json = render_json(&report).unwrap();
    let back: SourceCheckReport = serde_json::from_str(&json).unwrap();
    assert_eq!(back, report, "the JSON report round-trips");
}

// ---------------------------------------------------------------------------------------------
// sections: hash unchanged / changed (with diff) / baseline / anchor missing / sidecar round trip
// ---------------------------------------------------------------------------------------------

const PAGE_V1: &str = "<h1>Guide</h1><h2 id=idem>Idempotency</h2>\
    <p>Store the key. Reject duplicates within 24 hours. Return the first response.</p>\
    <h2 id=other>Other</h2><p>Unrelated text.</p>";

const PAGE_V2: &str = "<h1>Guide</h1><h2 id=idem>Idempotency</h2>\
    <p>Store the key. Reject duplicates within 72 hours. Return the first response.</p>\
    <h2 id=other>Other</h2><p>Unrelated text, edited.</p>";

#[tokio::test]
async fn section_hash_is_baselined_then_unchanged_then_changed_with_a_diff() {
    let url = "https://docs.example/guide#idem";
    let set = rules(&[("R-IDEM", &[url])]);
    let fetcher = MapFetcher::new(&[("https://docs.example/guide", ok_page(PAGE_V1))]);
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("hashes.json");

    // Run 1: first sight is a baseline, not a change.
    let (r1, s1) = run_check(
        &set,
        &fetcher,
        &SourceHashes::load(&sidecar).unwrap(),
        &cfg("2026-10-01"),
    )
    .await;
    assert_eq!(r1.counts.sections_new_baseline, 1);
    assert!(r1.changed.is_empty());
    s1.save(&sidecar).unwrap();

    // Run 2: same text (even re-wrapped in whitespace): unchanged.
    fetcher.set(
        "https://docs.example/guide",
        ok_page(
            &PAGE_V1
                .replace("<p>", "\n\n  <p>\n")
                .replace("</p>", "\n</p>"),
        ),
    );
    let (r2, s2) = run_check(
        &set,
        &fetcher,
        &SourceHashes::load(&sidecar).unwrap(),
        &cfg("2026-11-01"),
    )
    .await;
    assert_eq!(r2.counts.sections_unchanged, 1);
    assert_eq!(r2.counts.sections_changed, 0);
    assert!(r2.changed.is_empty());
    s2.save(&sidecar).unwrap();

    // Run 3: the cited section's text changed (the sibling section's edit is irrelevant).
    fetcher.set("https://docs.example/guide", ok_page(PAGE_V2));
    let (r3, s3) = run_check(
        &set,
        &fetcher,
        &SourceHashes::load(&sidecar).unwrap(),
        &cfg("2026-12-01"),
    )
    .await;
    assert_eq!(r3.counts.sections_changed, 1);
    let change = &r3.changed[0];
    assert_eq!(change.url, url);
    assert_ne!(change.old_hash, change.new_hash);
    let removed: Vec<_> = change
        .diff
        .iter()
        .filter(|d| d.op == DiffOp::Removed)
        .collect();
    let added: Vec<_> = change
        .diff
        .iter()
        .filter(|d| d.op == DiffOp::Added)
        .collect();
    assert_eq!(removed.len(), 1);
    assert_eq!(added.len(), 1);
    assert!(removed[0].text.contains("24 hours"));
    assert!(added[0].text.contains("72 hours"));
    assert!(render_text(&r3).contains("+ Reject duplicates within 72 hours."));
    assert_eq!(change.first_seen, "2026-12-01");
    let record = &s3.entries[url];
    assert_eq!(
        record.section_hash.as_deref(),
        Some(change.old_hash.as_str()),
        "the accepted baseline is untouched by an unreviewed change"
    );
    assert_eq!(
        record.pending.as_ref().map(|p| p.hash.as_str()),
        Some(change.new_hash.as_str())
    );
}

/// Run one check against the sidecar on disk, save the result, and return the report.
async fn run_and_save(
    set: &RuleSet,
    fetcher: &MapFetcher,
    sidecar: &std::path::Path,
    today: &str,
) -> SourceCheckReport {
    let (report, next) = run_check(
        set,
        fetcher,
        &SourceHashes::load(sidecar).unwrap(),
        &cfg(today),
    )
    .await;
    next.save(sidecar).unwrap();
    report
}

const GUIDE: &str = "https://docs.example/guide";
const CITED: &str = "https://docs.example/guide#idem";

/// A sidecar with the cited section baselined on PAGE_V1, then PAGE_V2 seen once (run on
/// 2026-12-01), so the change is pending.
async fn pending_change_fixture() -> (RuleSet, MapFetcher, tempfile::TempDir, std::path::PathBuf) {
    let set = rules(&[("R-IDEM", &[CITED])]);
    let fetcher = MapFetcher::new(&[(GUIDE, ok_page(PAGE_V1))]);
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("hashes.json");
    run_and_save(&set, &fetcher, &sidecar, "2026-10-01").await;
    fetcher.set(GUIDE, ok_page(PAGE_V2));
    let r = run_and_save(&set, &fetcher, &sidecar, "2026-12-01").await;
    assert_eq!(r.counts.sections_changed, 1);
    (set, fetcher, dir, sidecar)
}

#[tokio::test]
async fn a_change_stays_flagged_on_every_run_until_accepted() {
    let (set, fetcher, _dir, sidecar) = pending_change_fixture().await;
    let baseline = SourceHashes::load(&sidecar).unwrap().entries[CITED]
        .section_hash
        .clone();

    // Two more runs with the page unchanged since the first sighting: still changed, same diff
    // against the ORIGINAL accepted text, and the first-seen date does not move.
    for day in ["2027-01-05", "2027-02-09"] {
        let r = run_and_save(&set, &fetcher, &sidecar, day).await;
        assert_eq!(r.counts.sections_changed, 1, "run on {day}");
        assert_eq!(r.counts.sections_unchanged, 0);
        assert_eq!(r.changed[0].first_seen, "2026-12-01");
        assert!(r.changed[0]
            .diff
            .iter()
            .any(|d| d.op == DiffOp::Removed && d.text.contains("24 hours")));
        assert!(render_text(&r).contains("CHANGED SECTIONS, NOT YET REVIEWED"));
        assert_eq!(
            SourceHashes::load(&sidecar).unwrap().entries[CITED].section_hash,
            baseline,
            "the baseline never moves on its own"
        );
    }
}

#[tokio::test]
async fn a_change_stays_flagged_while_the_page_is_unreachable_or_the_anchor_is_gone() {
    let (set, fetcher, _dir, sidecar) = pending_change_fixture().await;

    fetcher.set(
        GUIDE,
        FetchOutcome::Unreachable {
            detail: "timed out".to_string(),
        },
    );
    let r = run_and_save(&set, &fetcher, &sidecar, "2027-01-05").await;
    assert_eq!(r.counts.unreachable, 1);
    assert_eq!(
        r.changed.len(),
        1,
        "still listed though the page did not answer"
    );
    assert!(r.changed[0].carried_over);
    // The counts add up: this one section is "unreviewed, not re-read", nothing else.
    assert_eq!(r.counts.sections_checked, 1);
    assert_eq!(r.counts.sections_pending_carried, 1);
    assert_eq!(r.counts.sections_changed, 0);
    assert!(render_text(&r).contains("carried over from an earlier run"));

    fetcher.set(GUIDE, ok_page("<h1>Rewritten</h1>"));
    let r = run_and_save(&set, &fetcher, &sidecar, "2027-02-05").await;
    assert_eq!(r.anchor_missing.len(), 1, "listed as a missing anchor too");
    assert_eq!(r.counts.sections_pending_carried, 1);
    assert_eq!(
        r.counts.sections_anchor_missing, 0,
        "counted once, as carried"
    );
    assert_eq!(
        r.unresolved(),
        vec!["1 cited section not found on its page".to_string()],
        "the pending change does not hide that the section is gone"
    );
    assert_eq!(r.changed.len(), 1);
    assert!(r.changed[0].carried_over);
    assert_eq!(
        SourceHashes::load(&sidecar).unwrap().entries[CITED]
            .anchor_missing_since
            .as_deref(),
        Some("2027-02-05")
    );
}

#[tokio::test]
async fn section_counts_always_add_up_to_the_cited_sections() {
    // One of each outcome across five cited sections.
    let set = rules(&[
        ("R-UNCHANGED", &["https://a.example/p#s"]),
        ("R-CHANGED", &["https://b.example/p#s"]),
        ("R-NEW", &["https://c.example/p#s"]),
        ("R-GONE", &["https://d.example/p#s"]),
        ("R-DOWN", &["https://e.example/p#s"]),
        ("R-PLAIN", &["https://f.example/p"]),
    ]);
    let page = |t: &str| ok_page(&format!("<h2 id=s>S</h2><p>{t}</p>"));
    let fetcher = MapFetcher::new(&[
        ("https://a.example/p", page("same.")),
        ("https://b.example/p", page("before.")),
        ("https://c.example/p", ok_page("<h2 id=other>x</h2>")),
        ("https://d.example/p", page("there.")),
        ("https://e.example/p", page("there.")),
        ("https://f.example/p", ok_page("plain")),
    ]);
    let (_, s1) = run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-10-01")).await;
    fetcher.set("https://b.example/p", page("after."));
    fetcher.set("https://c.example/p", page("now present."));
    fetcher.set("https://d.example/p", ok_page("<h2 id=other>x</h2>"));
    fetcher.set(
        "https://e.example/p",
        FetchOutcome::Unreachable {
            detail: "timed out".to_string(),
        },
    );
    let (r, _) = run_check(&set, &fetcher, &s1, &cfg("2026-11-01")).await;
    let c = &r.counts;
    assert_eq!(
        c.sections_checked, 5,
        "five cited anchors, the plain URL has none"
    );
    assert_eq!(
        c.sections_unchanged
            + c.sections_changed
            + c.sections_pending_carried
            + c.sections_new_baseline
            + c.sections_anchor_missing
            + c.sections_unverified,
        c.sections_checked
    );
    assert_eq!(c.sections_unchanged, 1);
    assert_eq!(c.sections_changed, 1);
    assert_eq!(
        c.sections_new_baseline, 1,
        "c had no anchor at the first run"
    );
    assert_eq!(c.sections_anchor_missing, 1);
    assert_eq!(
        c.sections_unverified, 1,
        "e is down and had nothing pending"
    );
}

#[tokio::test]
async fn a_further_change_updates_the_pending_text_but_not_the_baseline_or_first_seen() {
    let (set, fetcher, _dir, sidecar) = pending_change_fixture().await;
    let baseline = SourceHashes::load(&sidecar).unwrap().entries[CITED]
        .section_hash
        .clone();
    let v3 = PAGE_V2.replace("72 hours", "7 days");
    fetcher.set(GUIDE, ok_page(&v3));
    let r = run_and_save(&set, &fetcher, &sidecar, "2027-01-05").await;
    assert_eq!(r.changed.len(), 1);
    assert_eq!(r.changed[0].first_seen, "2026-12-01");
    assert!(r.changed[0]
        .diff
        .iter()
        .any(|d| d.op == DiffOp::Added && d.text.contains("7 days")));
    assert_eq!(
        SourceHashes::load(&sidecar).unwrap().entries[CITED].section_hash,
        baseline
    );
}

#[tokio::test]
async fn a_page_that_reverts_to_the_accepted_text_clears_the_flag() {
    let (set, fetcher, _dir, sidecar) = pending_change_fixture().await;
    fetcher.set(GUIDE, ok_page(PAGE_V1));
    let r = run_and_save(&set, &fetcher, &sidecar, "2027-01-05").await;
    assert_eq!(r.counts.sections_unchanged, 1);
    assert!(r.changed.is_empty());
    assert!(SourceHashes::load(&sidecar).unwrap().entries[CITED]
        .pending
        .is_none());
}

#[tokio::test]
async fn accepting_clears_the_flag_records_who_and_when_and_rebaselines() {
    let (set, fetcher, _dir, sidecar) = pending_change_fixture().await;

    let mut loaded = SourceHashes::load(&sidecar).unwrap();
    let done = loaded
        .accept(
            AcceptTarget::Urls(&[AcceptSpec::unpinned(CITED)]),
            "2027-01-02",
            "zach",
        )
        .unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].url, CITED);
    loaded.save(&sidecar).unwrap();

    let record = SourceHashes::load(&sidecar).unwrap().entries[CITED].clone();
    let acceptance = record.accepted.expect("who and when are recorded");
    assert_eq!(
        (acceptance.by.as_str(), acceptance.on.as_str()),
        ("zach", "2027-01-02")
    );
    assert!(record.pending.is_none());

    // The page still shows V2, which is now the accepted text: no longer a change.
    let r = run_and_save(&set, &fetcher, &sidecar, "2027-02-01").await;
    assert_eq!(r.counts.sections_unchanged, 1);
    assert!(r.changed.is_empty());

    // A change AFTER acceptance is flagged afresh against the newly accepted text.
    fetcher.set(GUIDE, ok_page(&PAGE_V2.replace("72 hours", "7 days")));
    let r = run_and_save(&set, &fetcher, &sidecar, "2027-03-01").await;
    assert_eq!(r.changed.len(), 1);
    assert_eq!(r.changed[0].first_seen, "2027-03-01");
    assert!(r.changed[0]
        .diff
        .iter()
        .any(|d| d.op == DiffOp::Removed && d.text.contains("72 hours")));
}

#[tokio::test]
async fn accept_all_clears_every_pending_change() {
    let set = rules(&[
        ("R-A", &["https://docs.example/guide#idem"]),
        ("R-B", &["https://other.example/p#sec"]),
    ]);
    let other_v1 = "<h2 id=sec>Sec</h2><p>One. Two.</p>";
    let other_v2 = "<h2 id=sec>Sec</h2><p>One. Three.</p>";
    let fetcher = MapFetcher::new(&[
        (GUIDE, ok_page(PAGE_V1)),
        ("https://other.example/p", ok_page(other_v1)),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("hashes.json");
    run_and_save(&set, &fetcher, &sidecar, "2026-10-01").await;
    fetcher.set(GUIDE, ok_page(PAGE_V2));
    fetcher.set("https://other.example/p", ok_page(other_v2));
    let r = run_and_save(&set, &fetcher, &sidecar, "2026-11-01").await;
    assert_eq!(r.counts.sections_changed, 2);

    let mut loaded = SourceHashes::load(&sidecar).unwrap();
    let done = loaded
        .accept(AcceptTarget::All, "2026-11-05", "zach")
        .unwrap();
    assert_eq!(done.len(), 2);
    loaded.save(&sidecar).unwrap();

    let r = run_and_save(&set, &fetcher, &sidecar, "2026-12-01").await;
    assert_eq!(r.counts.sections_changed, 0);
    assert_eq!(r.counts.sections_unchanged, 2);
}

#[tokio::test]
async fn editing_only_a_sibling_section_does_not_flag_the_cited_one() {
    let url = "https://docs.example/guide#idem";
    let set = rules(&[("R-IDEM", &[url])]);
    let fetcher = MapFetcher::new(&[("https://docs.example/guide", ok_page(PAGE_V1))]);
    let (_, s1) = run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-10-01")).await;
    let sibling_only = PAGE_V1.replace("Unrelated text.", "Unrelated text, edited.");
    fetcher.set("https://docs.example/guide", ok_page(&sibling_only));
    let (r2, _) = run_check(&set, &fetcher, &s1, &cfg("2026-11-01")).await;
    assert_eq!(r2.counts.sections_unchanged, 1);
    assert!(r2.changed.is_empty());
}

#[tokio::test]
async fn several_anchors_on_one_page_cost_one_request() {
    let set = rules(&[
        ("R-A", &["https://docs.example/guide#idem"]),
        ("R-B", &["https://docs.example/guide#other"]),
    ]);
    let fetcher = MapFetcher::new(&[("https://docs.example/guide", ok_page(PAGE_V1))]);
    let (report, sidecar) =
        run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-10-01")).await;
    assert_eq!(fetcher.calls.lock().unwrap().len(), 1);
    assert_eq!(report.counts.sections_new_baseline, 2);
    assert_eq!(sidecar.entries.len(), 2);
}

#[tokio::test]
async fn a_missing_anchor_is_reported_apart_and_keeps_the_old_baseline() {
    let url = "https://docs.example/guide#idem";
    let set = rules(&[("R-IDEM", &[url])]);
    let fetcher = MapFetcher::new(&[("https://docs.example/guide", ok_page(PAGE_V1))]);
    let (_, s1) = run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-10-01")).await;
    let baseline = s1.entries[url].section_hash.clone();
    assert!(baseline.is_some());

    fetcher.set("https://docs.example/guide", ok_page("<h1>Rewritten</h1>"));
    let (r2, s2) = run_check(&set, &fetcher, &s1, &cfg("2026-11-01")).await;
    assert_eq!(r2.counts.sections_anchor_missing, 1);
    assert_eq!(
        r2.counts.sections_changed, 0,
        "a missing anchor is not a change"
    );
    assert_eq!(r2.anchor_missing[0].url, url);
    assert_eq!(s2.entries[url].section_hash, baseline);
}

#[tokio::test]
async fn unreachable_leaves_the_last_known_record_and_dead_keeps_the_section_baseline() {
    let url = "https://docs.example/guide#idem";
    let set = rules(&[("R-IDEM", &[url])]);
    let fetcher = MapFetcher::new(&[("https://docs.example/guide", ok_page(PAGE_V1))]);
    let (_, s1) = run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-10-01")).await;

    fetcher.set(
        "https://docs.example/guide",
        FetchOutcome::Unreachable {
            detail: "timed out".to_string(),
        },
    );
    let (r2, s2) = run_check(&set, &fetcher, &s1, &cfg("2026-11-01")).await;
    assert_eq!(r2.counts.unreachable, 1);
    assert_eq!(r2.counts.dead, 0);
    assert_eq!(
        s2.entries[url], s1.entries[url],
        "unreachable changes nothing on record"
    );

    fetcher.set(
        "https://docs.example/guide",
        FetchOutcome::Dead {
            detail: "HTTP 404".to_string(),
        },
    );
    let (_, s3) = run_check(&set, &fetcher, &s2, &cfg("2026-12-01")).await;
    assert_eq!(s3.entries[url].link, LinkState::Dead);
    assert_eq!(s3.entries[url].section_hash, s1.entries[url].section_hash);
}

#[tokio::test]
async fn urls_no_longer_cited_are_dropped_from_the_sidecar() {
    let fetcher = MapFetcher::new(&[
        ("https://a.example/x", ok_page("a")),
        ("https://b.example/x", ok_page("b")),
    ]);
    let (_, s1) = run_check(
        &rules(&[("R", &["https://a.example/x", "https://b.example/x"])]),
        &fetcher,
        &SourceHashes::default(),
        &cfg("2026-10-01"),
    )
    .await;
    assert_eq!(s1.entries.len(), 2);
    let (_, s2) = run_check(
        &rules(&[("R", &["https://a.example/x"])]),
        &fetcher,
        &s1,
        &cfg("2026-11-01"),
    )
    .await;
    assert_eq!(
        s2.entries.keys().collect::<Vec<_>>(),
        vec!["https://a.example/x"]
    );
}

// ---------------------------------------------------------------------------------------------
// politeness
// ---------------------------------------------------------------------------------------------

/// Records the most requests ever in flight at once per host.
struct ConcurrencyProbe {
    in_flight: Mutex<BTreeMap<String, usize>>,
    max_per_host: Mutex<BTreeMap<String, usize>>,
    total: AtomicUsize,
}

#[async_trait]
impl Fetcher for ConcurrencyProbe {
    async fn fetch(&self, url: &str, _want_body: bool) -> FetchOutcome {
        let host = url.split('/').nth(2).unwrap().to_string();
        {
            let mut live = self.in_flight.lock().unwrap();
            let n = live.entry(host.clone()).or_default();
            *n += 1;
            let mut max = self.max_per_host.lock().unwrap();
            let m = max.entry(host.clone()).or_default();
            *m = (*m).max(*n);
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
        *self.in_flight.lock().unwrap().get_mut(&host).unwrap() -= 1;
        self.total.fetch_add(1, Ordering::SeqCst);
        ok_page("x")
    }
}

#[tokio::test]
async fn never_more_than_one_request_in_flight_per_host() {
    let mut spec: Vec<(String, Vec<String>)> = Vec::new();
    for host in ["a.example", "b.example", "c.example"] {
        for n in 0..5 {
            spec.push((
                format!("R-{host}-{n}"),
                vec![format!("https://{host}/page{n}")],
            ));
        }
    }
    let mut set = RuleSet::default();
    for (id, urls) in &spec {
        let mut r = bare_rule(id, "demo");
        r.sources = urls.iter().map(|u| source(u)).collect();
        set.push(r);
    }
    let probe = ConcurrencyProbe {
        in_flight: Mutex::new(BTreeMap::new()),
        max_per_host: Mutex::new(BTreeMap::new()),
        total: AtomicUsize::new(0),
    };
    let mut config = cfg("2026-10-01");
    config.delay = Duration::from_millis(2);
    run_check(&set, &probe, &SourceHashes::default(), &config).await;

    assert_eq!(probe.total.load(Ordering::SeqCst), 15);
    for (host, max) in probe.max_per_host.lock().unwrap().iter() {
        assert_eq!(*max, 1, "{host} saw overlapping requests");
    }
}

#[tokio::test]
async fn the_delay_between_requests_to_one_host_is_honoured() {
    let set = rules(&[(
        "R",
        &[
            "https://slow.example/1",
            "https://slow.example/2",
            "https://slow.example/3",
        ],
    )]);
    let fetcher = MapFetcher::new(&[
        ("https://slow.example/1", ok_page("1")),
        ("https://slow.example/2", ok_page("2")),
        ("https://slow.example/3", ok_page("3")),
    ]);
    let mut config = cfg("2026-10-01");
    config.delay = Duration::from_millis(60);
    let started = std::time::Instant::now();
    run_check(&set, &fetcher, &SourceHashes::default(), &config).await;
    assert!(
        started.elapsed() >= Duration::from_millis(120),
        "two gaps of 60ms between three requests to one host"
    );
}

// ---------------------------------------------------------------------------------------------
// the export seam
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn export_seam_lowers_confidence_for_dead_unreviewed_or_recently_accepted_sources_only() {
    let set = rules(&[
        ("R-FINE", &["https://fine.example/a"]),
        ("R-DEAD", &["https://dead.example/a"]),
        ("R-CHANGED", &["https://docs.example/guide#idem"]),
    ]);
    let fetcher = MapFetcher::new(&[
        ("https://fine.example/a", ok_page("fine")),
        (
            "https://dead.example/a",
            FetchOutcome::Dead {
                detail: "HTTP 404".to_string(),
            },
        ),
        ("https://docs.example/guide", ok_page(PAGE_V1)),
    ]);
    let (_, s1) = run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-09-01")).await;
    fetcher.set("https://docs.example/guide", ok_page(PAGE_V2));
    let (_, s2) = run_check(&set, &fetcher, &s1, &cfg("2026-10-20")).await;

    let get = |id: &str, today: &str| {
        source_confidence(
            set.get_by_id(id).unwrap(),
            &s2,
            today,
            DEFAULT_CHANGED_WINDOW_DAYS,
        )
    };

    let fine = get("R-FINE", "2026-10-27");
    assert!(!fine.lowered);
    assert_eq!(fine.line().as_deref(), Some("Source re-checked 2026-10-20"));

    let dead = get("R-DEAD", "2026-10-27");
    assert!(dead.lowered);
    assert!(dead.reasons[0].contains("dead"));

    let changed = get("R-CHANGED", "2026-10-27");
    assert!(changed.lowered);
    assert!(changed.reasons[0].contains("not yet reviewed"));
    // An unreviewed change lowers confidence however old it is: the window does not apply.
    assert!(get("R-CHANGED", "2030-01-01").lowered);

    // Once accepted, the window runs from the accept date, not from when the change was seen.
    let mut accepted = s2.clone();
    accepted
        .accept(AcceptTarget::All, "2026-12-01", "zach")
        .unwrap();
    let after = |today: &str| {
        source_confidence(
            set.get_by_id("R-CHANGED").unwrap(),
            &accepted,
            today,
            DEFAULT_CHANGED_WINDOW_DAYS,
        )
    };
    let soon = after("2027-01-15");
    assert!(soon.lowered, "44 days after accepting");
    assert!(soon.reasons[0].contains("accepted 2026-12-01"));
    assert!(!after("2027-03-15").lowered, "104 days after accepting");

    let mut never_checked = bare_rule("R-UNSEEN", "demo");
    never_checked.sources = vec![source("https://never-checked.example/a")];
    let unseen = source_confidence(
        &never_checked,
        &s2,
        "2026-10-27",
        DEFAULT_CHANGED_WINDOW_DAYS,
    );
    assert!(!unseen.lowered, "no record means no claim either way");
    assert_eq!(unseen.line(), None);
}

#[tokio::test]
async fn a_vanished_anchor_lowers_confidence_until_it_returns() {
    let set = rules(&[("R-IDEM", &[CITED])]);
    let fetcher = MapFetcher::new(&[(GUIDE, ok_page(PAGE_V1))]);
    let (_, s1) = run_check(&set, &fetcher, &SourceHashes::default(), &cfg("2026-10-01")).await;
    let rule = set.get_by_id("R-IDEM").unwrap();
    let conf =
        |s: &SourceHashes| source_confidence(rule, s, "2026-10-27", DEFAULT_CHANGED_WINDOW_DAYS);
    assert!(!conf(&s1).lowered);

    fetcher.set(GUIDE, ok_page("<h1>Rewritten</h1>"));
    let (_, s2) = run_check(&set, &fetcher, &s1, &cfg("2026-10-10")).await;
    let gone = conf(&s2);
    assert!(gone.lowered);
    assert!(gone.reasons[0].contains("anchor not found since 2026-10-10"));

    // Still missing on a later run: the "since" date does not move.
    let (_, s3) = run_check(&set, &fetcher, &s2, &cfg("2026-10-20")).await;
    assert_eq!(
        s3.entries[CITED].anchor_missing_since.as_deref(),
        Some("2026-10-10")
    );

    // The anchor comes back: the flag clears.
    fetcher.set(GUIDE, ok_page(PAGE_V1));
    let (_, s4) = run_check(&set, &fetcher, &s3, &cfg("2026-10-25")).await;
    assert!(!conf(&s4).lowered);
    assert!(s4.entries[CITED].anchor_missing_since.is_none());
}

#[tokio::test]
async fn an_unreadable_accepted_date_counts_as_lowered_not_as_aged_out() {
    let (set, _fetcher, _dir, sidecar) = pending_change_fixture().await;
    let mut loaded = SourceHashes::load(&sidecar).unwrap();
    loaded
        .accept(AcceptTarget::All, "2026-12-02", "zach")
        .unwrap();
    loaded
        .entries
        .get_mut(CITED)
        .unwrap()
        .accepted
        .as_mut()
        .unwrap()
        .on = "garbled".to_string();
    let conf = source_confidence(
        set.get_by_id("R-IDEM").unwrap(),
        &loaded,
        "2030-01-01",
        DEFAULT_CHANGED_WINDOW_DAYS,
    );
    assert!(conf.lowered);
    assert!(conf.reasons[0].contains("unreadable date"));
}

// ---------------------------------------------------------------------------------------------
// the strict verdict: every cited source answered, or a list of what did not
// ---------------------------------------------------------------------------------------------

/// A local server with a healthy page, a page with one section, a moved page, a page that is gone and a page whose
/// address now lands on the site's home page.
async fn link_server() -> MockServer {
    let server = MockServer::start().await;
    for (route, response) in [
        ("/", ResponseTemplate::new(200)),
        ("/fine", ResponseTemplate::new(200)),
        (
            "/sections",
            ResponseTemplate::new(200).set_body_string("<h2 id=kept>Kept</h2><p>x</p>"),
        ),
        (
            "/moved",
            ResponseTemplate::new(301).insert_header("Location", "/fine"),
        ),
        ("/gone", ResponseTemplate::new(404)),
        (
            "/vanished",
            ResponseTemplate::new(302).insert_header("Location", "/"),
        ),
        ("/down", ResponseTemplate::new(503)),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(response)
            .mount(&server)
            .await;
    }
    server
}

/// Run the check over one rule per source, through the real transport.
async fn check_urls(urls: &[&str]) -> SourceCheckReport {
    let ids: Vec<String> = (0..urls.len()).map(|n| format!("R-{n}")).collect();
    let mut set = RuleSet::default();
    for (id, url) in ids.iter().zip(urls) {
        let mut rule = bare_rule(id, "demo");
        rule.sources = vec![source(url)];
        set.push(rule);
    }
    run_check(
        &set,
        &http_fetcher(2000),
        &SourceHashes::default(),
        &cfg("2026-12-22"),
    )
    .await
    .0
}

#[tokio::test]
async fn working_and_moved_links_and_present_documents_leave_nothing_unresolved() {
    let server = link_server().await;
    let base = server.uri();
    let report = check_urls(&[
        &format!("{base}/fine"),
        &format!("{base}/moved"),
        &format!("{base}/"),
        "Cargo.toml",
    ])
    .await;
    assert_eq!(report.unresolved(), Vec::<String>::new());
    assert_eq!(report.counts.redirected, 1, "a moved link is still listed");
}

#[tokio::test]
async fn a_dead_link_is_unresolved() {
    let server = link_server().await;
    let report = check_urls(&[&format!("{}/gone", server.uri())]).await;
    assert_eq!(report.unresolved(), vec!["1 dead link".to_string()]);
}

#[tokio::test]
async fn a_cited_section_that_is_gone_from_a_page_that_answers_is_unresolved() {
    let server = link_server().await;
    let base = server.uri();
    let report = check_urls(&[
        &format!("{base}/sections#kept"),
        &format!("{base}/sections#removed"),
        // A removed page that redirects somewhere other than the home page ends here too.
        &format!("{base}/moved#removed"),
    ])
    .await;
    assert_eq!(report.counts.dead, 0, "every page answered");
    let missing: Vec<&str> = report
        .anchor_missing
        .iter()
        .map(|m| m.url.as_str())
        .collect();
    assert_eq!(
        missing,
        vec![
            format!("{base}/moved#removed"),
            format!("{base}/sections#removed")
        ]
    );
    assert_eq!(
        report.unresolved(),
        vec!["2 cited sections not found on their page".to_string()]
    );
}

#[tokio::test]
async fn links_that_gave_no_verdict_are_unresolved_but_never_called_dead() {
    // A run that reached almost nothing must not read as "zero dead links".
    let server = link_server().await;
    let report = check_urls(&[&format!("{}/down", server.uri()), "http://10.0.0.5/x"]).await;
    assert_eq!(report.counts.dead, 0);
    assert_eq!(
        report.unresolved(),
        vec!["2 links with no verdict (unreachable or refused)".to_string()]
    );
}

#[tokio::test]
async fn a_link_that_lands_on_the_home_page_is_flagged_as_probably_gone() {
    let server = link_server().await;
    let report = check_urls(&[&format!("{}/vanished", server.uri())]).await;
    assert_eq!(report.counts.redirected, 1);
    assert_eq!(report.counts.redirected_to_home, 1);
    assert!(
        report.redirected[0].detail.contains("home page"),
        "{:?}",
        report.redirected[0]
    );
    assert_eq!(
        report.unresolved(),
        vec!["1 link that lands on a home page".to_string()]
    );
    assert!(render_text(&report).contains("home page"));
}

#[tokio::test]
async fn a_cited_repository_document_must_exist_inside_the_repository() {
    let report = check_urls(&[
        "Cargo.toml",
        "src/lib.rs#some-heading",
        "docs/NO_SUCH_FILE.md",
        "../source-check/Cargo.toml",
        "/etc/hostname",
        "src",
    ])
    .await;
    let missing: Vec<&str> = report
        .missing_documents
        .iter()
        .map(|f| f.url.as_str())
        .collect();
    assert_eq!(
        missing,
        vec![
            "../source-check/Cargo.toml",
            "/etc/hostname",
            "docs/NO_SUCH_FILE.md",
            "src"
        ],
        "only a file inside the repository counts"
    );
    assert_eq!(report.missing_documents[2].rules, vec!["R-2"]);
    assert_eq!(report.counts.internal_sources_missing, 4);
    assert_eq!(
        report.unresolved(),
        vec!["4 cited repository documents that do not exist".to_string()]
    );
    let text = render_text(&report);
    assert!(text.contains("REPOSITORY DOCUMENTS NOT FOUND"), "{text}");
    assert!(text.contains("docs/NO_SUCH_FILE.md"), "{text}");
}
