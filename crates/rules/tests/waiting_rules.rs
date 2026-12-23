//! #1642: two kinds of waiting are reported as problems on every stack. Slow work done while the
//! user waits (`ARCH-SLOW-WORK-OUT-OF-REQUEST-1`) and calls that wait in line though they could
//! run together (`ARCH-PARALLEL-INDEPENDENT-1`). This file pins the shape the two rules need for
//! that; the text sent to the finder is pinned in the server crate
//! (`ai_audit/agent_finder/run/tests/waiting_rules.rs`).

use camerata_rules::{load_corpus, Rule, RuleKind, RuleSet, DEFAULT_CORPUS_PATH};

const SLOW: &str = "ARCH-SLOW-WORK-OUT-OF-REQUEST-1";
const PARALLEL: &str = "ARCH-PARALLEL-INDEPENDENT-1";

/// The options of the parallel rule that #1642 removed.
const REMOVED: [&str; 2] = [
    "concurrency-strategy-is-decided-case-by-case-at",
    "the-slower-independent-calls-are-fired-in-the-ba",
];

async fn corpus() -> RuleSet {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(DEFAULT_CORPUS_PATH);
    load_corpus(&dir).await.expect("the corpus loads strictly")
}

fn rule<'a>(set: &'a RuleSet, id: &str) -> &'a Rule {
    set.get_by_id(id)
        .unwrap_or_else(|| panic!("{id} must be in the corpus"))
}

fn default_directive(r: &Rule) -> &str {
    &r.resolved_option(None)
        .expect("the default resolves")
        .directive
}

fn assert_says(id: &str, text: &str, phrases: &[&str]) {
    for p in phrases {
        assert!(text.contains(p), "{id}: must say {p:?}: {text}");
    }
}

#[tokio::test]
async fn both_rules_call_the_waiting_state_a_problem_of_medium_at_most() {
    let set = corpus().await;
    for id in [SLOW, PARALLEL] {
        let r = rule(&set, id);
        assert_eq!(r.kind, Some(RuleKind::DefaultWithExceptions), "{id}");
        assert!(r.default_option.is_some(), "{id}: on by default");
        assert!(r.is_auto_recommended(), "{id}: arms");
        assert_eq!(r.inspectable, Some(true), "{id}");
        assert_eq!(r.max_severity.as_deref(), Some("medium"), "{id}");
        assert_eq!(
            r.min_severity, None,
            "{id}: a `low` floor does nothing, so it is not written"
        );
        assert!(
            !r.enforcement.is_ci_enforced(),
            "{id}: read by the finder, no checker"
        );
        assert!(
            r.summary.contains("no deterministic check"),
            "{id}: `qualifies` says how it is read: {}",
            r.summary
        );
        // One right state and one problem, each with a fix that leads out of the problem.
        assert_eq!(r.options.len(), 2, "{id}: {:?}", r.options);
        let default = r.resolved_option(None).unwrap();
        assert!(!default.violates, "{id}");
        assert_eq!(r.options.iter().filter(|o| o.violates).count(), 1, "{id}");
        for o in &r.options {
            assert!(
                o.remediation
                    .as_deref()
                    .is_some_and(|t| !t.trim().is_empty()),
                "{id}: {} has a fix",
                o.id
            );
            assert!(o.effort.is_some(), "{id}: {} has an effort", o.id);
        }
    }
}

#[tokio::test]
async fn both_rules_cite_only_pages_a_client_can_open() {
    let set = corpus().await;
    for id in [SLOW, PARALLEL] {
        let r = rule(&set, id);
        assert!(!r.sources.is_empty(), "{id}");
        for s in &r.sources {
            assert!(s.url.starts_with("https://"), "{id}: {}", s.url);
        }
    }
    let urls = |id: &str| -> String {
        rule(&set, id)
            .sources
            .iter()
            .map(|s| s.url.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_says(
        SLOW,
        &urls(SLOW),
        &[
            "nextjs.org",
            "supabase.com",
            "cloudflare/cloudflare-docs",
            "fastapi.tiangolo.com",
        ],
    );
    assert_says(PARALLEL, &urls(PARALLEL), &["developer.mozilla.org"]);
}

#[tokio::test]
async fn the_slow_work_rule_names_what_is_reported_and_what_is_not() {
    let set = corpus().await;
    let d = default_directive(rule(&set, SLOW)).to_string();
    // Reported.
    assert_says(
        SLOW,
        &d,
        &[
            "Sending email or messages",
            "processing an image or another file",
            "making a PDF or a report",
            "bulk import",
            "chain of calls to outside services",
        ],
    );
    // Not reported.
    assert_says(
        SLOW,
        &d,
        &[
            "a payment",
            "a sign in",
            "a search",
            "streamed",
            "short and fails safely",
            "ommand line tools",
            "scheduled jobs",
            "\"not determined\" and no fault is asserted",
        ],
    );
    // Rails work is reported here too, and no language is sent to a rule of its own.
    assert!(!d.contains("RUBY-RAILS"), "{d}");
}

#[tokio::test]
async fn the_slow_work_fix_names_each_platform_and_warns_about_forgotten_work() {
    let set = corpus().await;
    for o in &rule(&set, SLOW).options {
        let fix = o.remediation.as_deref().unwrap();
        assert_says(
            SLOW,
            fix,
            &[
                "queue",
                "scheduled job",
                "Next.js",
                "Supabase",
                "Cloudflare",
                "FastAPI",
                "serverless",
                "cut off",
            ],
        );
        // Next.js documents `after` as best effort and sends email to a background job, so the
        // fix must not offer `after` for email.
        assert_says(SLOW, fix, &["best effort"]);
    }
}

#[tokio::test]
async fn the_parallel_rule_covers_a_page_a_handler_and_a_loop_and_keeps_its_exceptions() {
    let set = corpus().await;
    let r = rule(&set, PARALLEL);
    assert_says(
        PARALLEL,
        default_directive(r),
        &[
            "A page or a request handler that somebody waits for runs calls over the network or to the database together",
            "a loop in such code that calls an outside service for each item in line",
            "two or more such calls that are awaited one after the other",
            "a later call that needs the result of an earlier one",
            "calls inside the same transaction",
            "What has to be true before the next step may run is never run together with that step",
            "always finishes before the calls it protects",
            "calls that share one database session or connection",
            "synchronous calls",
            "several writes that belong together",
            "whose order matters",
            "one that goes slowly on purpose to stay within a provider's rate limit",
            "one query for all rows and never many queries at once (SQL-DB-NPLUSONE-1)",
            "\"not determined\" and no fault is asserted",
        ],
    );
    // B1 of the pairs document (#1707): the fix never turns a query per row into many at once.
    for o in &r.options {
        // The text wraps its lines.
        let fix = o.remediation.as_deref().unwrap();
        assert_says(
            PARALLEL,
            &fix.split_whitespace().collect::<Vec<_>>().join(" "),
            &[
                "set a limit on the calls that run at once",
                "write one query for all rows",
                "Whatever has to be true before the next step runs stays in front: a check of the caller, of the input or of a limit",
                "Keep in line what needs the result of another call",
                "what shares a database session, connection or transaction",
            ],
        );
    }
    let problem = r.options.iter().find(|o| o.violates).unwrap();
    assert_eq!(
        problem.id, "independent-concurrent-calls-in-any-code-path-ar",
        "the id of `Sequential awaits by default` never changes, so a saved choice still reads"
    );
    for gone in REMOVED {
        assert!(r.options.iter().all(|o| o.id != gone), "{gone} is removed");
        assert_eq!(
            r.resolved_option(Some(gone)).map(|o| &o.id),
            r.resolved_option(None).map(|o| &o.id),
            "{gone} reads as no choice made: the rule's default, never another option"
        );
    }
}

/// The parallel rule leaves a query for each row to `SQL-DB-NPLUSONE-1`, so that one is offered to
/// every server stack: `api-layer` is armed by every language the parallel rule reaches.
#[tokio::test]
async fn the_query_for_each_row_rule_is_offered_to_every_server_stack() {
    let set = corpus().await;
    let r = rule(&set, "SQL-DB-NPLUSONE-1");
    assert_eq!(r.domain, "sql");
    for group in ["api-layer", "fullstack"] {
        assert!(r.extra_domains.iter().any(|d| d == group), "{group}");
    }
}

/// Work that is started and forgotten is part of the problem, not only of the advice.
#[tokio::test]
async fn forgotten_work_is_named_by_the_directive_and_by_the_problem() {
    let set = corpus().await;
    let r = rule(&set, SLOW);
    assert_says(
        SLOW,
        default_directive(r),
        &[
            "started and forgotten",
            "address a queue or a scheduler calls",
        ],
    );
    let problem = r.options.iter().find(|o| o.violates).unwrap();
    for text in [&problem.label, &problem.directive] {
        assert_says(SLOW, text, &["started and forgotten"]);
    }
}

/// Our own opinion hands over everything that has a rule of its own, and is low at most.
#[tokio::test]
async fn the_optimize_rule_hands_over_what_has_a_rule_of_its_own() {
    let set = corpus().await;
    let r = rule(&set, "SPIRIT-OPTIMIZE-1");
    assert_eq!(r.max_severity.as_deref(), Some("low"));
    for text in [default_directive(r), r.summary.as_str()] {
        for id in [
            PARALLEL,
            "SQL-DB-NPLUSONE-1",
            "SQL-DB-INDEX-1",
            "SQL-DB-INDEX-2",
            "ARCH-HOT-READ-CACHE-1",
        ] {
            assert!(set.get_by_id(id).is_some(), "{id} is in the library");
            assert!(text.contains(id), "{id}: {text}");
        }
        assert_says(
            "SPIRIT-OPTIMIZE-1",
            text,
            &["What has a rule of its own is reported there and not here"],
        );
    }
    // A query for each row is work that a loop repeats. It is handed over only when the project has
    // the other rule, so no place goes quiet.
    assert_says(
        "SPIRIT-OPTIMIZE-1",
        default_directive(r),
        &[
            "One database query for each row belongs to SQL-DB-NPLUSONE-1 and is pointed out here only when that convention isn't on this list",
        ],
    );
}

/// `qualifies` is read together with the directive, so it names the same condition.
#[tokio::test]
async fn the_optimize_rule_names_the_condition_of_its_handover_in_qualifies_too() {
    let set = corpus().await;
    let r = rule(&set, "SPIRIT-OPTIMIZE-1");
    assert_says("SPIRIT-OPTIMIZE-1", &r.summary, &["on this list"]);
}

/// The slow work rule reaches every server language (`api-layer`). The parallel rule reaches only
/// the languages whose publishers document a way to run calls together, and its fix names that
/// way for each of them. Java and Ruby are among them by the owner's decision of 2026-12-22.
#[tokio::test]
async fn the_parallel_rule_is_offered_only_where_its_fix_names_the_way() {
    let set = corpus().await;
    assert_eq!(rule(&set, SLOW).domain, "api-layer");
    let p = rule(&set, PARALLEL);
    assert_eq!(p.domain, "fullstack");
    assert_says(
        PARALLEL,
        default_directive(p),
        &["JavaScript, TypeScript, Python, Go, C#, Rust, Java and Ruby code and no other language"],
    );
    let ways = [
        ("python", "TaskGroup in an async Python function"),
        ("go", "errgroup in Go"),
        ("csharp", "Task.WhenAll in C#"),
        ("rust", "try_join! in Rust"),
        ("java", "CompletableFuture.allOf in Java"),
        ("ruby", "read with value, in Ruby"),
    ];
    assert_eq!(p.extra_domains, ways.map(|(domain, _)| domain.to_string()));
    for o in &p.options {
        // The text wraps its lines.
        let fix = o.remediation.as_deref().unwrap();
        let fix = fix.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(fix.contains("Promise.all in JavaScript"), "{fix}");
        for (domain, way) in ways {
            assert!(fix.contains(way), "{domain}: {fix}");
        }
    }
}
