//! The PDF of a small app with something of every point in it, read back from its pages. Set
//! `CAMERATA_RENDER_OUT` to a file path to keep the PDF for a look.

use super::*;
use crate::onboard::{CoverageNote, RepoStack};

fn app() -> (ScanReport, HashMap<String, DispositionWire>) {
    let mut rows = vec![
        row(
            "SUPABASE-RLS-ENABLED-1",
            "supabase/schema.sql",
            12,
            "critical",
            "The members table has no row level security",
        ),
        row(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "src/search.ts",
            8,
            "critical",
            "The search is callable by anybody and builds its SQL from the input",
        ),
        row(
            "SEC-NO-HARDCODED-SECRETS-1",
            "src/db.ts",
            2,
            "critical",
            "The database password is written in the code",
        ),
        Finding {
            needs_review: true,
            ..row(
                "AI-OPEN-QUESTION",
                "src/refund.ts",
                0,
                "critical",
                "The refund job may run twice",
            )
        },
        row(
            "ARCH-SERVER-AUTHZ-1",
            "src/admin.ts",
            31,
            "high",
            "Any signed-in user can open the admin list",
        ),
    ];
    rows.extend((1..=3).map(|n| {
        row(
            "SEC-SESSION-COOKIE-FLAGS-1",
            "src/session.ts",
            n * 10,
            "medium",
            "The session cookie is sent without the secure flag",
        )
    }));
    for r in &mut rows {
        r.effort = (r.rule_id != "SEC-NO-HARDCODED-SECRETS-1").then(|| "medium".to_string());
    }
    let mut report = report_of(rows);
    report.stacks = vec![RepoStack {
        repo: "acme/shop".to_string(),
        languages: vec!["TypeScript".to_string()],
        frameworks: vec!["Next.js".to_string()],
        ..RepoStack::default()
    }];
    report.coverage_notes = vec![CoverageNote {
        tool: "eslint".to_string(),
        message: "eslint could not run `no-floating-promises`".to_string(),
        tool_failed: true,
        ..CoverageNote::default()
    }];
    let mut decisions = decided(
        &report,
        |f| f.severity == "critical" && !f.needs_review,
        &wire("Confirmed", "read it"),
    );
    decisions.extend(decided(
        &report,
        |f| f.path == "src/admin.ts",
        &wire("Ignored", "Only two people know the address"),
    ));
    (report, decisions)
}

#[tokio::test]
async fn the_first_pages_say_how_serious_it_is_and_hold_no_raw_lines() {
    let (report, decisions) = app();
    let (entries, json) = written_with_the_library(report, &decisions).await;
    agrees(&entries, &json);
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let pdf = crate::report_export::compile_pdf(&json).await.unwrap();
    if let Ok(out) = std::env::var("CAMERATA_RENDER_OUT") {
        std::fs::write(out, &pdf).expect("write the PDF");
    }
    let pages: Vec<String> = pdf_extract::extract_text_from_mem_by_pages(&pdf)
        .unwrap()
        .iter()
        .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let at = |words: &str| {
        pages
            .iter()
            .position(|p| p.contains(words))
            .unwrap_or_else(|| panic!("no page says {words:?}: {pages:#?}"))
    };
    let summary = at("The code has critical problems: 3 critical tasks are open");
    assert_eq!(summary, at("did not test the live app"));
    assert_eq!(summary, at("Some of the checks were not done in full"));
    assert!(at("The eslint static-analysis checks did not fully run") > summary);
    let whole = pages.join(" ");
    for wrong in ["per place", "review budget", "Until you confirm"] {
        assert!(!whole.contains(wrong), "{wrong}");
    }
    assert!(whole.contains("All critical work: roughly"), "{whole}");
    assert!(
        pages[0].contains("may share it as it sees fit"),
        "{}",
        pages[0]
    );
}
