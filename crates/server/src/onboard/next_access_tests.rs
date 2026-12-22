//! JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 through the report (#1698): one Fix for each app with all its
//! places, one row where another rule reports the same place and nothing on an incomplete read.

use std::collections::{BTreeSet, HashSet};

use super::{audit_architectural, Finding, ScanReport};
use crate::review_tree::{collapse_identical, mark_located, places_for, FixIndex, ToolMap};

const RULE: &str = camerata_checks::next_access_checker::RULE_NEXT_ACCESS;

const PACKAGE: &str =
    r#"{ "dependencies": { "next": "16.0.0", "next-auth": "5.0.0", "@prisma/client": "6.0.0" } }"#;
const AUTH: &str =
    "import NextAuth from 'next-auth';\nexport const { auth } = NextAuth({ providers: [] });\n";
const PROXY: &str = "import { NextResponse } from 'next/server';\nimport { auth } from '@/auth';\nexport async function proxy(request) {\n  if (!(await auth())) return NextResponse.redirect(new URL('/login', request.url));\n  return NextResponse.next();\n}\n";
const DB: &str =
    "import { PrismaClient } from '@prisma/client';\nexport const db = new PrismaClient();\n";
/// Two actions four lines apart, and a third further down.
const ACTIONS: &str = "'use server';\nimport { db } from '@/lib/db';\nexport async function addInvoice(data) {\n  await db.invoice.create({ data });\n}\n\nexport async function dropInvoice(id) {\n  await db.invoice.delete({ where: { id } });\n}\n";
const PAGE: &str = "import { db } from '@/lib/db';\nimport { addInvoice, dropInvoice } from './actions';\nexport default async function Page() {\n  const rows = await db.invoice.findMany();\n  return <form action={addInvoice} data-drop={dropInvoice}>{rows.length}</form>;\n}\n";

/// A faulty app in folder `root` (`""` or `"apps/web/"`).
fn app(root: &str) -> Vec<(String, String)> {
    [
        ("package.json", PACKAGE),
        ("auth.ts", AUTH),
        ("proxy.ts", PROXY),
        ("lib/db.ts", DB),
        ("app/invoices/page.tsx", PAGE),
        ("app/invoices/actions.ts", ACTIONS),
    ]
    .iter()
    .map(|(p, t)| (format!("{root}{p}"), (*t).to_string()))
    .collect()
}

/// The rows of the check and `extra`, through the same steps as an inspection.
fn report(files: &[(String, String)], extra: Vec<Finding>) -> ScanReport {
    let armed: HashSet<&str> = [RULE].into_iter().collect();
    let mut rows = audit_architectural("acme/app", files, &armed);
    rows.extend(extra);
    mark_located(&mut rows, files);
    let mut report = crate::release_gate::test_scan_report();
    report.findings = collapse_identical(rows, &ToolMap::builtin()).rows;
    report.assign_site_keys();
    report.attach_tree();
    crate::tool_row_groups::settle_tool_causes(&mut report, None);
    report
}

fn places(report: &ScanReport) -> Vec<String> {
    let mut out: Vec<String> = report
        .findings
        .iter()
        .filter(|f| f.rule_id == RULE)
        .map(|f| format!("{}:{}", f.path, f.line))
        .collect();
    out.sort();
    out
}

fn fixes(report: &ScanReport, under: &str) -> BTreeSet<String> {
    let index = FixIndex::new(report.tree.as_ref(), &report.findings);
    report
        .findings
        .iter()
        .filter(|f| f.rule_id == RULE && f.path.starts_with(under))
        .map(|f| index.fix_id_of(f))
        .collect()
}

#[test]
fn one_app_is_one_fix_with_every_place() {
    let report = report(&app(""), Vec::new());
    assert_eq!(
        places(&report),
        [
            "app/invoices/actions.ts:4",
            "app/invoices/actions.ts:8",
            "app/invoices/page.tsx:4"
        ],
        "two places a few lines apart stay two places"
    );
    let ids = fixes(&report, "");
    assert_eq!(ids.len(), 1, "one finding for the app: {ids:?}");
    assert!(!ids.contains(""));
    for f in &report.findings {
        assert_eq!(f.severity, "high");
        assert!(f.located, "{f:?}");
    }
}

#[test]
fn two_apps_of_one_repository_are_two_fixes() {
    let mut files = app("apps/web/");
    files.extend(app("apps/shop/"));
    let mut report = report(&files, Vec::new());
    assert_eq!(places(&report).len(), 6);
    let (web, shop) = (fixes(&report, "apps/web/"), fixes(&report, "apps/shop/"));
    assert_eq!((web.len(), shop.len()), (1, 1), "{web:?} {shop:?}");
    assert_ne!(web, shop);
    // The step runs again after a review: nothing may move.
    crate::tool_row_groups::settle_tool_causes(&mut report, None);
    assert_eq!(fixes(&report, "apps/web/"), web);
    assert_eq!(fixes(&report, "apps/shop/"), shop);
}

#[test]
fn another_rule_at_the_same_place_is_one_row_that_names_both() {
    for other in [
        "ARCH-SERVER-AUTHZ-1",
        "ARCH-FETCH-THEN-AUTHORIZE-1",
        "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
    ] {
        let extra = Finding {
            repo: "acme/app".to_string(),
            path: "app/invoices/page.tsx".to_string(),
            line: 4,
            rule_id: other.to_string(),
            severity: "high".to_string(),
            snippet: "const rows = await db.invoice.findMany();".to_string(),
            detail: "The page returns every invoice to whoever asks.".to_string(),
            kind: Some(camerata_api_types::audit::FindingKind::Defect),
            ..Finding::default()
        };
        let report = report(&app(""), vec![extra]);
        let nodes = places_for(report.tree.as_ref(), &report.findings);
        let at: Vec<_> = nodes
            .iter()
            .filter(|p| p.path == "app/invoices/page.tsx" && p.line == 4)
            .collect();
        assert_eq!(at.len(), 1, "one row: {nodes:#?}");
        assert!(at[0].rules.iter().any(|r| r == RULE), "{:?}", at[0].rules);
        assert!(at[0].rules.iter().any(|r| r == other), "{:?}", at[0].rules);
        assert_eq!(places(&report).len(), 3, "the other places keep their rows");
    }
}

#[test]
fn an_incomplete_read_reports_nothing_because_the_check_may_be_in_a_file_that_was_dropped() {
    use super::architectural::{is_withheld_on_incomplete_scan, withhold_on_incomplete_scan};
    let armed: HashSet<&str> = [RULE, "UI-UTC-DATES-1"].into_iter().collect();
    let kept = withhold_on_incomplete_scan(&armed, true);
    assert_eq!(kept, ["UI-UTC-DATES-1"].into_iter().collect());
    assert!(is_withheld_on_incomplete_scan(RULE));
    assert_eq!(withhold_on_incomplete_scan(&armed, false), armed);
}

#[test]
fn a_place_that_could_not_be_followed_is_a_not_determined_row_and_no_problem() {
    let mut files = app("");
    files.retain(|(p, _)| p != "lib/db.ts" && !p.ends_with("actions.ts"));
    for (_, text) in files.iter_mut().filter(|(p, _)| p.ends_with("page.tsx")) {
        *text = "import { listInvoices } from '@/lib/invoices';\nexport default async function Page() {\n  return <p>{(await listInvoices()).length}</p>;\n}\n".to_string();
    }
    let report = report(&files, Vec::new());
    assert_eq!(report.findings.len(), 1, "{:#?}", report.findings);
    let row = &report.findings[0];
    assert!(matches!(
        row.kind,
        Some(camerata_api_types::audit::FindingKind::NotAssessed(_))
    ));
    assert!(
        row.detail.contains("Not determined for 1 place"),
        "{}",
        row.detail
    );
    assert!(row.detail.contains("`@/lib/invoices`"), "{}", row.detail);
    assert!(!crate::review_tree::is_place_row(row), "it is no problem");
}
