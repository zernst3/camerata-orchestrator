//! Regenerates the flagship demo files under `sample-report/` from the REAL report
//! pipeline (`report_export::build_report_json` -> `report_export::compile_pdf` /
//! `xlsx_export::build_workbook`, the exact embedded template + workbook serializer shipped
//! in the binary) — never hand-typed. As of the product-export pass (2026-07-27), this also
//! emits `camerata-sample-audit-findings.xlsx` (the real workbook) and
//! `camerata-sample-audit.zip` (the real PDF + real xlsx + a README.txt, zipped the same way
//! `POST /api/projects/:id/product-export` does — the zip-assembly glue itself is inlined
//! here rather than calling the server's private handler helpers, but the PDF and xlsx BYTES
//! inside it are the exact same serializer output a live export would produce).
//!
//! Why this exists (2026-07-26 audit-report-refinements pass, "demo honesty" north star):
//! the sample PDF used to be materially nicer than what the serializer could actually
//! produce — several sample strings were unreachable by the real code (fabricated
//! candidate/exclusion counts that didn't reconcile, hand-written category labels the
//! scorecard's `category_for` fallback could never emit, a hand-written narrative while
//! `is_override` claimed `false`). This test closes that gap the other direction: instead of
//! hand-editing `sample-report/data.json` to look nicer, it builds a realistic
//! `onboard::ScanReport` fixture (hand-constructed, like the unit tests in
//! `report_export.rs` — NOT run through the real scanner; only the SERIALIZER + COMPILER are
//! "real" here) and runs it through the exact same code path a live export uses. Whatever
//! comes out — narrative wording, category names, the "N further rules verified clean"
//! line, the reconciled candidate/exclusion counts — is provably reproducible by the code
//! next to it, not an aspirational hand-edit.
//!
//! `#[ignore]`d: this WRITES files into the repo (`sample-report/data.json` +
//! `sample-report/camerata-sample-audit.pdf`) rather than asserting anything, so it must not
//! run as part of the normal `cargo test` gate. Run explicitly:
//!
//!   cargo test -p camerata-server --test generate_sample_report -- --ignored --nocapture
//!
//! After running this, regenerate the preview PNGs from `sample-report/audit_report.typ`
//! (which must be kept byte-identical to `crates/server/templates/audit_report.typ` — see
//! that file's own header) via:
//!
//!   typst compile sample-report/audit_report.typ "sample-report/page-{p}.png" --ppi 130

use std::collections::HashMap;
use std::path::Path;

use camerata_server::decisions::{
    DecisionCtx, DecisionState, DecisionStore, NewDecisionReq, Scope,
};
use camerata_server::dep_audit::DEP_AUDIT_RULE_ID;
use camerata_server::onboard::{
    AuditedRef, CoverageNote, Finding, LanguageVolume, ScanProvenance, ScanReport,
};
use camerata_server::report_export::{self, DispositionWire, ReportOptions, ReviewedReport};
use camerata_server::xlsx_export;

fn finding(rule_id: &str, repo: &str, path: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: severity.to_string(),
        ..Finding::default()
    }
}

/// The two repositories of the sample.
const PORTAL: &str = "harbor-portal";
const EDGE: &str = "harbor-edge-functions";
/// The project the sample's decisions are recorded under (the store is in memory).
const PROJECT: &str = "harbor-sample";
/// The open storage bucket: the high the PO approved as Confirmed in the public sample.
const STORAGE_RULE: &str = "SUPABASE-STORAGE-PUBLIC-BUCKET-1";
/// The filename stem of the sample package.
const STEM: &str = "camerata-sample-audit";

/// The sample inspection as the app holds it before an export: the hand-built report and the
/// store its reviewer's decisions are recorded in.
struct Sample {
    report: ScanReport,
    decisions: DecisionStore,
}

/// The sample's ten findings, hand-built like the report_export unit tests' `report_with()`
/// helper and NOT run through the real scanner.
fn sample_findings() -> Vec<Finding> {
    // ── 6 real (non-FP) code findings, hitting all four matrix buckets ──────────────────
    let mut rls_enabled = finding(
        "SUPABASE-RLS-ENABLED-1",
        PORTAL,
        "supabase/migrations/20240301_init.sql",
        14,
        "critical",
    );
    rls_enabled.effort = Some("low".to_string());
    rls_enabled.confidence = Some("high".to_string());
    // Detector-supplied placeholder binding (Fix 1): a real scan's RLS checker sets this via
    // `arch_violation_to_finding`; the fixture sets it explicitly so the remediation names the
    // actual object ("ALTER TABLE profiles ...") instead of the generic fallback.
    rls_enabled.captures =
        std::collections::BTreeMap::from([("table".to_string(), "profiles".to_string())]);
    rls_enabled.snippet = "create table public.profiles (\n  id uuid primary key references auth.users,\n  full_name text,\n  email text,\n  phone text\n);".to_string();
    // Item 1: `detail`'s FIRST SENTENCE is the punchy, defect-first headline the report's
    // serializer mechanically lifts out (`defect_headline`) — the owner's own target voice
    // ("profiles table has no RLS: all member PII publicly readable and writable with the
    // anon key.") — with the remainder of the paragraph supplying the supporting evidence.
    rls_enabled.detail = "The profiles table has no RLS: all member PII is publicly readable and writable with the anon key. No migration in the timeline ever enables Row Level Security on it, verified by replaying supabase/migrations in order. The anon (public) API key ships in the frontend bundle, so this is exploitable by anyone on the internet with no authentication. No evidence of RLS in the repository is not the same as RLS being disabled in production; confirm against the live database before remediation, since dashboard changes are not visible in the repository.".to_string();

    let mut key_service_role = finding(
        "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
        PORTAL,
        "apps/web/.env.production",
        6,
        "critical",
    );
    key_service_role.effort = Some("low".to_string());
    key_service_role.confidence = Some("high".to_string());
    key_service_role.snippet =
        "NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY=sb_secret_[redacted]".to_string();
    key_service_role.detail = "The service_role key is shipped to every browser: it bypasses all Row Level Security and grants full read and write access to every table. A service_role secret is assigned to a NEXT_PUBLIC_ environment variable, which Next.js inlines into the client bundle at build time. Anyone who opens browser developer tools obtains this key. Rotate it immediately, remove it from client-delivered code, and move privileged operations to a server-side route.".to_string();

    let mut auth_edge_jwt = finding(
        "SUPABASE-AUTH-EDGE-JWT-1",
        EDGE,
        "supabase/config.toml",
        22,
        "high",
    );
    auth_edge_jwt.effort = Some("medium".to_string());
    auth_edge_jwt.confidence = Some("needs-review".to_string());
    auth_edge_jwt.captures = std::collections::BTreeMap::from([(
        "function-name".to_string(),
        "charge-membership".to_string(),
    )]);
    auth_edge_jwt.snippet = "[functions.charge-membership]\nverify_jwt = false".to_string();
    auth_edge_jwt.detail = "The charge-membership edge function has JWT verification disabled: any anonymous caller on the internet can invoke the payment path. Its body does not perform its own authorization check either. Re-enable verify_jwt, or add an explicit authenticated-user check inside the handler before any privileged work.".to_string();

    let mut storage_public = finding(
        "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
        PORTAL,
        "supabase/migrations/20240412_storage.sql",
        3,
        "high",
    );
    // Judgment call: effort is "low" (not "medium") here — flipping `public = true` to
    // `false` plus adding an owner-scoped storage policy is a same-day, scoped fix. This
    // puts all 3 do-now items (this bucket + the two RLS/key criticals) in the "If you only
    // do three things this week" box together, matching the blast-radius sentence below,
    // which draws on all three.
    storage_public.effort = Some("low".to_string());
    storage_public.confidence = Some("high".to_string());
    storage_public.captures =
        std::collections::BTreeMap::from([("bucket".to_string(), "member-documents".to_string())]);
    storage_public.snippet = "insert into storage.buckets (id, name, public)\nvalues ('member-documents', 'member-documents', true);".to_string();
    storage_public.detail = "The member-documents storage bucket is public: every uploaded document is downloadable by anyone with, or guessing, the URL. No authentication and no access policy gate object retrieval. If this bucket holds private member documents, make it private and add owner-scoped access policies.".to_string();

    let mut rls_permissive = finding(
        "SUPABASE-RLS-PERMISSIVE-TRUE-1",
        PORTAL,
        "supabase/migrations/20240520_policies.sql",
        31,
        "medium",
    );
    rls_permissive.effort = Some("low".to_string());
    // `high`, not `needs-review`: a `using (true)` policy is unambiguous (it literally grants
    // every caller access), so the calibrator would not flag it debatable. This also keeps it
    // in the `plan` action bucket rather than the informational appendix — `is_informational`
    // §2c correctly diverts any needs-review finding at <= medium severity, and this fixture
    // is the sole `plan` item, so leaving it needs-review empties the plan bucket + the 2-D
    // grid's plan row. `auth_edge_jwt` (high, needs-review) still exercises the "needs client
    // confirmation" voice. (This was a latent fixture drift vs the Bug-4 informational rule
    // that shipped after the sample was last regenerated; the is_informational code is correct.)
    rls_permissive.confidence = Some("high".to_string());
    rls_permissive.captures =
        std::collections::BTreeMap::from([("table".to_string(), "messages".to_string())]);
    rls_permissive.snippet =
        "create policy \"messages are readable\"\n  on public.messages for select\n  using (true);"
            .to_string();
    rls_permissive.detail = "The messages table's read policy grants access to everyone: using (true) lets every anon and authenticated caller read every row. If messages are meant to be private between members, scope the policy to the owning user, for example using (auth.uid() = sender_id).".to_string();

    // Long, real-looking path (a Next.js route group directory) — exercises the M8 path-wrap
    // hardening in situ rather than just in a unit test.
    let mut auth_getsession = finding(
        "SUPABASE-AUTH-GETSESSION-SERVER-1",
        PORTAL,
        "apps/web/app/(dashboard)/settings/billing/components/UpdatePaymentMethodForm.tsx",
        112,
        "high",
    );
    auth_getsession.effort = Some("medium".to_string());
    auth_getsession.confidence = Some("high".to_string());
    auth_getsession.snippet =
        "const { data: { session } } = await supabase.auth.getSession()".to_string();
    auth_getsession.detail = "The billing settings page trusts an unverified session cookie: a forged cookie could impersonate any user at this layer. Server-side code reads getSession(), which returns the client's unverified cookie JWT rather than validating it against the auth server.".to_string();

    // ── 3 findings dispositioned FalsePositive (excluded, counted once in methodology) ──
    let fp_sql = finding(
        "SEC-NO-RAW-SQL-CONCAT-1",
        PORTAL,
        "scripts/report.rs",
        40,
        "critical",
    );
    let fp_secret = finding(
        "SEC-NO-HARDCODED-SECRETS-1",
        EDGE,
        "supabase/functions/_shared/config.ts",
        5,
        "critical",
    );
    let fp_url = finding(
        "ARCH-NO-SECRETS-IN-URL-1",
        PORTAL,
        "apps/web/lib/analytics.ts",
        18,
        "critical",
    );

    // ── 1 dependency finding (carved into its own §7 lane, not counted in curated_total) ──
    let mut dep_next = finding(DEP_AUDIT_RULE_ID, PORTAL, "package-lock.json", 0, "medium");
    dep_next.snippet = "next@14.1.0".to_string();
    dep_next.detail =
        "Next.js SSRF via image optimization (GHSA-fr5h-rqp8-mj6g). Fixed in 14.1.1.".to_string();

    let all_findings = vec![
        rls_enabled.clone(),
        key_service_role.clone(),
        auth_edge_jwt,
        storage_public,
        rls_permissive.clone(),
        auth_getsession.clone(),
        fp_sql,
        fp_secret,
        fp_url,
        dep_next,
    ];
    // M1 (demo honesty): every count on the page is DERIVED from this same array by the real
    // serializer — 10 reviewed, 3 excluded as false positives, 6 real code findings + 1
    // dependency advisory make up the remaining 7. Nothing is hand-typed independently.
    assert_eq!(all_findings.len(), 10);
    all_findings
}

/// The reviewer's decisions on the sample, each as `(rule id, state, reason)`.
///
/// Item 4 (never fabricate a client decision): this fixture represents a realistic
/// PRE-ENGAGEMENT external inspection of an OSS-style repo. There is no client yet to have
/// confirmed anything, so no decision carries a client's confirmation; the false positives are
/// the auditor's own triage call.
///
/// The release gate refuses a major problem (critical or high, #1133) with no decision of its
/// own, so the sample's two critical problems and its open high problems carry the auditor's own
/// confirmation (not a client's). The other high, the getSession row, carries the auditor's
/// proposed Ignored, which is a decision.
fn sample_decisions() -> Vec<(&'static str, DecisionState, &'static str)> {
    const CONFIRMED: &str = "read in person against the repository and confirmed";
    vec![
        (
            "SEC-NO-RAW-SQL-CONCAT-1",
            DecisionState::FalsePositive,
            "internal reporting script, not a user-facing query path",
        ),
        (
            "SEC-NO-HARDCODED-SECRETS-1",
            DecisionState::FalsePositive,
            "test fixture constant, not a live credential",
        ),
        (
            "ARCH-NO-SECRETS-IN-URL-1",
            DecisionState::FalsePositive,
            "the token in the URL is a public, non-secret analytics write-key",
        ),
        (
            "SUPABASE-RLS-ENABLED-1",
            DecisionState::Confirmed,
            CONFIRMED,
        ),
        (
            "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
            DecisionState::Confirmed,
            CONFIRMED,
        ),
        (
            "SUPABASE-AUTH-EDGE-JWT-1",
            DecisionState::Confirmed,
            CONFIRMED,
        ),
        (STORAGE_RULE, DecisionState::Confirmed, CONFIRMED),
        // The auditor's OWN proposed rationale, never invented client dialogue ("team
        // confirmed..."). No client conversation has happened yet, so the row renders as "Needs
        // client confirmation (auditor's proposed rationale: ...)", not as an accepted decision.
        (
            "SUPABASE-AUTH-GETSESSION-SERVER-1",
            DecisionState::Ignored,
            "this looks like a defense-in-depth redirect only; primary authorization appears to \
             run through RLS at the data layer, but that has not been confirmed with the client \
             yet",
        ),
    ]
}

/// Records the reviewer's decisions on `findings` in `store`, each through
/// `DecisionStore::record_site`: the record the app's decide action writes
/// (`POST /api/projects/:id/decisions`), so the release gate sees the sample's decisions exactly
/// as it sees a reviewer's. Never a disposition set by hand.
fn record_sample_decisions(store: &DecisionStore, findings: &[Finding], left_out: Option<&str>) {
    for (rule, state, reason) in sample_decisions() {
        if left_out == Some(rule) {
            continue;
        }
        let request = NewDecisionReq {
            seen_severity: None,
            scope: Scope::Site,
            key: report_export::finding_key(&fn_by_rule(findings, rule)),
            state,
            reason: reason.to_string(),
            decided_by: String::new(),
            needed_me: None,
            sample_verdict: None,
            except: Vec::new(),
            seen_decision: None,
            seen_members: None,
            run_id: String::new(),
            decided_at: String::new(),
            ruling_scope: None,
            replaces: None,
        };
        store
            .record_site(
                PROJECT,
                &request,
                DecisionCtx {
                    run_id: "sample",
                    engine_version: "0.4.0",
                    now: "2026-07-26T16:00:00Z",
                },
            )
            .unwrap_or_else(|e| panic!("the decision on {rule} is recorded: {e}"));
    }
}

/// The sample report: two repos of a Supabase-backed portal.
fn sample_report(all_findings: Vec<Finding>) -> ScanReport {
    // ── What's healthy: 22 audited rules, 6 have real findings -> 16 healthy, exercising ──
    // the S6 cap (10 shown + "6 further rules verified clean").
    let audited_rule_ids = vec![
        "SUPABASE-RLS-ENABLED-1",
        "SUPABASE-RLS-PERMISSIVE-TRUE-1",
        "SUPABASE-RLS-NO-POLICY-1",
        "SUPABASE-RLS-USER-METADATA-1",
        "SUPABASE-RLS-VIEW-INVOKER-1",
        "SUPABASE-RLS-INITPLAN-1",
        "SUPABASE-AUTH-EDGE-JWT-1",
        "SUPABASE-AUTH-GETSESSION-SERVER-1",
        "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
        "SUPABASE-AUTH-USERS-EXPOSED-1",
        "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
        "SEC-NO-SECRET-FILE-1",
        "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
        "SUPABASE-STORAGE-OBJECT-POLICY-1",
        "SEC-NO-HARDCODED-SECRETS-1",
        "SEC-NO-RAW-SQL-CONCAT-1",
        "ARCH-NO-SECRETS-IN-URL-1",
        "SEC-NO-PRIVATE-KEY-1",
        "SEC-NO-DISABLED-TLS-1",
        "SEC-NO-UNSAFE-DESERIALIZATION-1",
        "SUPABASE-FUNC-SEARCH-PATH-1",
        "SUPABASE-STORAGE-SIGNED-URL-1",
    ];
    assert_eq!(audited_rule_ids.len(), 22);

    ScanReport {
        run_id: None,
        tree: None,
        discarded: Vec::new(),
 repos_not_inspected: Vec::new(),
 recommendations_by_repo: Vec::new(),
 conventions: Vec::new(),
 patterns_across_services: Default::default(),
 system_map: None,
 architecture_review: None,
 app_server: None,
 app_database: None,
 volume_by_repo: Default::default(),
        repos: vec![PORTAL.to_string(), EDGE.to_string()],
        stacks: Vec::new(),
        files_scanned: 214,
        test_file_count: 0,
        files_excluded: 1188,
        excluded_noise_lines: Some(96_400),
        code_chars: 486_203,
        code_lines: 18_700,
        code_lines_by_language: vec![
            LanguageVolume {
                language: "TypeScript".to_string(),
                lines: 14_500,
            },
            LanguageVolume {
                language: "SQL".to_string(),
                lines: 2_800,
            },
            LanguageVolume {
                language: "JavaScript".to_string(),
                lines: 1_400,
            },
        ],
        excluded_mechanical_rules: Vec::new(),
        findings: all_findings,
        proposed_rules: Vec::new(),
        gated: false,
        blocked: false,
        ai_blocked_reason: None,
        ai_error: None,
        message: None,
        actual_usage: None,
        deep: None,
        coverage_notes: vec![
            CoverageNote { tool_failed: false,
 repo: None,
                tool: "osv-scanner".to_string(),
                message: "The dependency check covers the npm ecosystem via package-lock.json. No manifest was found for other ecosystems.".to_string(),
            },
            CoverageNote { tool_failed: false,
 repo: None,
                tool: "osv-scanner".to_string(),
                message: "Advisory data reflects the inspection timestamp; re-run before the remediation is reviewed.".to_string(),
            },
        ],
        provenance: ScanProvenance { group_review_model: None,
            audited_refs: vec![
                AuditedRef {
                    repo: PORTAL.to_string(),
                    sha: Some("a1b2c3d4e5f60718293a4b5c6d7e8f9012345678".to_string()),
                    branch: Some("main".to_string()),
                    dirty: false,
                    ..AuditedRef::default()
                },
                AuditedRef {
                    repo: EDGE.to_string(),
                    sha: Some("9f8e7d6c5b4a39281706f5e4d3c2b1a098765432".to_string()),
                    branch: Some("main".to_string()),
                    dirty: true,
                    ..AuditedRef::default()
                },
            ],
            audit_model: Some("anthropic/claude-opus-5".to_string()),
            calibration_model: Some("anthropic/claude-sonnet-5".to_string()),
            clone_judge_model: None,
            mode: "parallel".to_string(),
            thorough: false,
            deep: false,
            rules_fingerprint: "sample-fixture".to_string(),
            audited_rule_ids: audited_rule_ids.into_iter().map(String::from).collect(),
            camerata_version: "0.4.0".to_string(),
            osv_scanner_version: Some("1.9.0".to_string()),
            vulnerability_data: None,
            started_at: "2026-07-26T15:30:00Z".to_string(),
            finished_at: "2026-07-26T15:42:00Z".to_string(),
            model_sessions: Vec::new(),
            scanned_with: None,
            inspection_started_at: None, batch_highlight_budget_seconds: None,
        },
        recommendations: std::collections::HashMap::new(),
        failed_passes: Vec::new(),
        ledger: camerata_server::scan_ledger::ScanLedger::new(),
        ai_call_map: Default::default(),
    }
}

/// The sample with every decision of its reviewer.
fn sample() -> Sample {
    sample_deciding(None)
}

/// The sample with every decision of its reviewer but the one on `left_out` (a rule id).
fn sample_deciding(left_out: Option<&str>) -> Sample {
    let findings = sample_findings();
    let decisions = DecisionStore::new();
    record_sample_decisions(&decisions, &findings, left_out);
    Sample {
        report: sample_report(findings),
        decisions,
    }
}

/// The sample as the export reads it: the sealed report with the decisions in the store, through
/// the overlay the app's export route applies (`apply_overlay`).
fn reviewed(sample: &Sample) -> ReviewedReport {
    report_export::apply_overlay(
        &sample.report.clone().seal(),
        &sample.decisions.list(PROJECT),
        &[],
        &[],
    )
}

/// The real bundled rule corpus, so citations, domains and titles resolve for real.
async fn corpus() -> camerata_rules::RuleSet {
    let corpus_path = camerata_rules::corpus_path();
    let (corpus, corpus_errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
    assert!(
        corpus_errors.is_empty(),
        "corpus must load cleanly: {corpus_errors:?}"
    );
    corpus
}

fn options() -> ReportOptions {
    // No `executive_summary_override` — the narrative shown is `default_narrative`'s REAL
    // output, not hand-written prose (this is the S7 self-consistency fix: the old sample
    // had `is_override: false` while showing hand-written narrative text).
    ReportOptions {
        client_name: "Harbor Community Foundation".to_string(),
        project_title: "Harbor Member Portal".to_string(),
        prepared_by: "Zachary Ernst".to_string(),
        executive_summary_override: None,
        // The sample demonstrates the BRANDED cover for the practice (Cantus Works), so a
        // prospective buyer sees the real deliverable. Camerata-the-instrument is never on the
        // cover — it appears only in the Methodology provenance ("Scanned with Camerata v..").
        // Set explicitly here because this test calls `build_report_json` directly, bypassing the
        // HTTP boundary where `apply_env_defaults` would read CAMERATA_REPORT_BRAND. The neutral
        // no-brand fallback is covered by report_export unit tests, not this fixture.
        brand: "Cantus Works".to_string(),
        ..Default::default()
    }
}

#[tokio::test]
#[ignore = "writes sample-report/ fixtures on demand; not part of the normal test gate"]
async fn regenerate_sample_report() {
    let sample = sample();
    let corpus = corpus().await;
    let opts = options();

    let json = report_export::build_report_json(&reviewed(&sample), Some(&corpus), &opts);

    // Sanity: the reconciliation M1 was fixing.
    //
    // curated_total is 5, not 6: `SUPABASE-AUTH-EDGE-JWT-1` carries
    // `confidence = "needs-review"`, and a needs-review finding is now HELD FOR REVIEW at any
    // severity (`report_export::is_held_for_review`) rather than counted in the signed, curated
    // action tiers — you do not sign off a finding you yourself flagged as needing a human call.
    // The Sep-2026 fixture predated that routing and expected 6; the move curated -> held keeps
    // the reconciliation whole (see below). Reconfirmed on the 2026-10-20 sample regen (W27).
    assert_eq!(json.methodology.candidates_reviewed, 10);
    assert_eq!(json.methodology.excluded_false_positive, 3);
    // The auditor confirmed the needs-review AUTH-EDGE-JWT row (the release gate wants it decided),
    // so it is curated again and nothing is held.
    assert_eq!(json.executive_summary.curated_total, 6);
    assert_eq!(json.executive_summary.held_for_review, 0);
    assert_eq!(json.dependency_snapshot.rows.len(), 1);
    // The reconciliation invariant, asserted whole so a future drift names itself:
    // candidates_reviewed == curated + held + false_positive + dependency_advisories.
    assert_eq!(
        json.methodology.candidates_reviewed,
        json.executive_summary.curated_total
            + json.executive_summary.held_for_review
            + json.methodology.excluded_false_positive
            + json.executive_summary.dependency_advisories
    );
    assert!(!json.executive_summary.is_override);

    // ═══ Write sample-report/data.json (pretty, reproducible byte-for-byte from this test) ═══
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sample-report");
    let data_json = serde_json::to_string_pretty(&json).expect("serialize AuditReportJson");
    std::fs::write(repo_root.join("data.json"), data_json + "\n")
        .expect("write sample-report/data.json");

    // ═══ Build the REAL Excel workbook (the xlsx sibling of the PDF, same data pass) ═══
    let xlsx = xlsx_export::build_workbook(&reviewed(&sample), Some(&corpus), &opts)
        .expect("build_workbook must succeed for the sample fixture");
    assert_eq!(
        &xlsx[0..2],
        b"PK",
        "the workbook must be a valid xlsx (zip) container"
    );
    std::fs::write(repo_root.join("camerata-sample-audit-findings.xlsx"), &xlsx)
        .expect("write sample-report/camerata-sample-audit-findings.xlsx");
    // Sanity-check the xlsx structure: it must open as a zip and carry a workbook.xml with
    // the sheets the product export promises (never just "non-empty bytes").
    {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(xlsx.clone()))
            .expect("the generated xlsx must be a valid zip archive");
        let mut workbook_xml = String::new();
        {
            use std::io::Read;
            archive
                .by_name("xl/workbook.xml")
                .expect("xlsx must contain xl/workbook.xml")
                .read_to_string(&mut workbook_xml)
                .expect("xl/workbook.xml must be readable UTF-8");
        }
        for expected in [
            "name=\"Start here\"",
            "name=\"All problems\"",
            "name=\"Dependencies\"",
            "name=\"Ruled out\"",
            "name=\"Rules checked\"",
        ] {
            assert!(
                workbook_xml.contains(expected),
                "sample workbook missing expected sheet {expected}: {workbook_xml}"
            );
        }
    }
    eprintln!(
        "regenerate_sample_report: wrote {} bytes to sample-report/camerata-sample-audit-findings.xlsx",
        xlsx.len()
    );

    // ═══ Build + write the REAL json/inspection.json (machine-readable sibling of the xlsx) ═══
    // Same reviewed sample and `corpus` inputs as the xlsx above, plus the ALREADY-BUILT
    // `json` (`AuditReportJson`) for provenance/summary reuse — see
    // `xlsx_export::build_findings_export`'s doc comment. Both a standalone file (for Zach
    // to eyeball) and the zip entry below come from this one call.
    let findings_export = xlsx_export::build_findings_export(
        &reviewed(&sample),
        Some(&corpus),
        &json,
        &std::collections::HashMap::new(),
    );
    assert_eq!(
        findings_export.findings.len(),
        6,
        "json/inspection.json must carry exactly the 6 non-FP code findings (matches curated_total)"
    );
    let findings_json_bytes =
        serde_json::to_vec_pretty(&findings_export).expect("serialize json/inspection.json");
    std::fs::write(
        repo_root.join("camerata-sample-audit-findings.json"),
        &findings_json_bytes,
    )
    .expect("write sample-report/camerata-sample-audit-findings.json");
    eprintln!(
        "regenerate_sample_report: wrote {} bytes to \
         sample-report/camerata-sample-audit-findings.json",
        findings_json_bytes.len()
    );

    // ═══ Compile the REAL embedded template against it and write the PDF ═══
    if !typst_on_path() {
        eprintln!(
            "regenerate_sample_report: typst not on PATH, wrote data.json + the xlsx but \
             skipped the PDF compile and the zip"
        );
        return;
    }
    // The sample ships through the SAME assembly and the SAME release path as a real export
    // (`build_product_package` then `release`), so the fixture mirrors the deliverable exactly:
    // csv/*, json/*, manifest.json, and the release gate's checks. Only the filename stem differs.
    let package = camerata_server::release_gate::build_product_package_with_stem(
        &reviewed(&sample),
        Some(&corpus),
        &opts,
        "camerata-sample-audit",
    )
    .await
    .expect("the sample package must assemble (typst is on PATH)");
    let pdf = package.pdf.clone();
    std::fs::write(repo_root.join("camerata-sample-audit.pdf"), &pdf)
        .expect("write sample-report/camerata-sample-audit.pdf");
    eprintln!(
        "regenerate_sample_report: wrote {} bytes to sample-report/camerata-sample-audit.pdf",
        pdf.len()
    );
    let zip_bytes = camerata_server::release_gate::release(package)
        .unwrap_or_else(|e| panic!("the sample product zip was refused: {e}"))
        .bytes;
    assert_eq!(
        &zip_bytes[0..2],
        b"PK",
        "the product-export zip itself must be a valid zip"
    );
    std::fs::write(repo_root.join("camerata-sample-audit.zip"), &zip_bytes)
        .expect("write sample-report/camerata-sample-audit.zip");
    eprintln!(
        "regenerate_sample_report: wrote {} bytes to sample-report/camerata-sample-audit.zip",
        zip_bytes.len()
    );
}

/// The sample package as the app's export route builds and releases it: the assembly (which
/// runs the gate's checks of the data) and then the release gate. `Err` is the refusal.
async fn sample_release(
    sample: &Sample,
) -> Result<camerata_server::release_gate::ReleasedZip, String> {
    let package = camerata_server::release_gate::build_product_package_with_stem(
        &reviewed(sample),
        Some(&corpus().await),
        &options(),
        STEM,
    )
    .await
    .map_err(|e| e.to_string())?;
    camerata_server::release_gate::release(package).map_err(|e| e.to_string())
}

/// The site key of the sample's open storage bucket.
fn storage_key() -> String {
    report_export::finding_key(&fn_by_rule(&sample_findings(), STORAGE_RULE))
}

/// PO condition 2 (public sample): the open storage bucket's Confirmed is recorded through the
/// decision store, the record the app's decide action writes (`POST /api/projects/:id/decisions`
/// calls `DecisionStore::record_site`), not a disposition set by hand.
#[test]
fn the_open_storage_bucket_is_decided_through_the_decision_store() {
    let sample = sample();
    let key = storage_key();
    let records: Vec<_> = sample
        .decisions
        .active(PROJECT)
        .into_iter()
        .filter(|d| d.key == key)
        .collect();
    assert_eq!(
        records.len(),
        1,
        "one decision in the store for the open storage bucket: {records:?}"
    );
    assert_eq!(
        records[0].state,
        camerata_server::decisions::DecisionState::Confirmed
    );
}

/// PO condition 2: the release gate passes the sample because of that decision. Without it the
/// gate refuses the sample and names the open storage bucket.
#[tokio::test]
async fn the_release_gate_passes_the_sample_because_of_the_storage_decision() {
    let without = sample_deciding(Some(STORAGE_RULE));
    let why = sample_release(&without)
        .await
        .expect_err("without the storage decision the sample is refused");
    assert!(
        why.contains("supabase/migrations/20240412_storage.sql"),
        "the refusal names the open storage bucket: {why}"
    );
    assert!(why.contains("(1 problem)"), "and nothing else: {why}");

    sample_release(&sample())
        .await
        .unwrap_or_else(|e| panic!("with the decision the sample clears the gate: {e}"));
}

/// PO condition 1: the exported sample still counts the open storage bucket as a major problem
/// (high) and lists it, in the PDF, the counts and the workbook. It is not downgraded, hidden or
/// moved out of the major count.
#[tokio::test]
async fn the_exported_sample_counts_the_open_storage_bucket_as_a_major_problem_and_lists_it() {
    let released = sample_release(&sample())
        .await
        .unwrap_or_else(|e| panic!("the sample clears the gate: {e}"));
    let entries =
        camerata_server::release_gate::read_zip_entries(&released.bytes).expect("the zip reads");
    let entry = |suffix: &str| -> &Vec<u8> {
        entries
            .iter()
            .find(|(name, _)| name.ends_with(suffix))
            .map(|(_, bytes)| bytes)
            .unwrap_or_else(|| panic!("the package holds {suffix}: {:?}", entries.keys()))
    };

    // The counts, as json/inspection.json carries them (the PDF prints the same object, which
    // the gate's own count reconciliation checks): two critical and three high problems.
    let inspection: serde_json::Value =
        serde_json::from_slice(entry("json/inspection.json")).expect("inspection.json is JSON");
    let by_severity = &inspection["counts"]["problems"]["by_severity"];
    assert_eq!(by_severity["critical"], 2, "{by_severity}");
    assert_eq!(by_severity["high"], 3, "{by_severity}");

    // Listed as a high, in the action tier, in json/inspection.json.
    let rows: Vec<&serde_json::Value> = inspection["findings"]
        .as_array()
        .expect("the findings")
        .iter()
        .filter(|row| row["rule_id"] == STORAGE_RULE)
        .collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["severity"], "high", "{}", rows[0]);
    assert_eq!(rows[0]["bucket"], "do_now", "{}", rows[0]);

    // Listed in the PDF.
    let pdf = pdf_extract::extract_text_from_mem(entry(".pdf")).expect("the PDF reads");
    let pdf = pdf.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        pdf.contains("member-documents storage bucket is public"),
        "the PDF lists the open storage bucket: {pdf}"
    );

    // Listed as a high on the workbook's All problems sheet.
    let grid = camerata_server::release_gate::xlsx_sheet_grid(entry(".xlsx"), "All problems")
        .expect("the All problems sheet");
    let row = grid
        .iter()
        .find(|row| row.iter().any(|cell| cell.contains("20240412_storage.sql")))
        .unwrap_or_else(|| panic!("the workbook lists the open storage bucket: {grid:?}"));
    assert!(
        row.iter().any(|cell| cell.eq_ignore_ascii_case("high")),
        "as a high: {row:?}"
    );
}

/// Where the saved copy of the sample lives.
const SAVED_COPY: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/count_surfaces/sample_inspection.json"
);

/// The saved copy as this generator writes it: the report, and the decisions in the store as the
/// export reads them (`decisions::wire_dispositions`), keyed in order.
fn saved_copy_of(sample: &Sample) -> String {
    let dispositions: std::collections::BTreeMap<String, serde_json::Value> =
        camerata_server::decisions::wire_dispositions(&sample.decisions.active(PROJECT))
            .into_iter()
            .map(|(key, wire)| {
                (
                    key,
                    serde_json::json!({
                        "state": wire.state,
                        "reason": wire.reason,
                        "bucket": wire.bucket,
                        "confirmed_by_client": wire.confirmed_by_client,
                    }),
                )
            })
            .collect();
    let saved = serde_json::json!({ "report": sample.report, "dispositions": dispositions });
    serde_json::to_string_pretty(&saved).expect("the saved copy serializes") + "\n"
}

/// The saved copy the count golden and the wording guard read
/// (`tests/fixtures/count_surfaces/sample_inspection.json`) is this generator's sample: the same
/// report, and the dispositions the export reads from the decision store
/// (`decisions::wire_dispositions`). So a word the guard finds in the saved copy is a word the
/// generator writes, and a fix to one is a fix to both.
///
/// To write the saved copy again from the generator, run this test with
/// `CAMERATA_WRITE_SAMPLE_INSPECTION=1`. It refuses to write when the `CI` variable is set, so a
/// stray variable in CI cannot make it pass. A change that moves a count then rewrites the count
/// golden with its own switch.
#[test]
fn the_saved_copy_is_the_generators_sample() {
    let sample = sample();
    if std::env::var_os("CAMERATA_WRITE_SAMPLE_INSPECTION").is_some() {
        assert!(
            std::env::var_os("CI").is_none(),
            "CAMERATA_WRITE_SAMPLE_INSPECTION is set in CI: the saved copy is never written there"
        );
        std::fs::write(SAVED_COPY, saved_copy_of(&sample)).expect("write the saved copy");
    }
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(SAVED_COPY).expect("the saved copy reads"))
            .expect("the saved copy is JSON");

    let saved_report: ScanReport =
        serde_json::from_value(saved["report"].clone()).expect("the saved report loads");
    assert_eq!(
        serde_json::to_value(&saved_report).expect("the saved report serializes"),
        serde_json::to_value(&sample.report).expect("the sample report serializes"),
        "the saved report is the generator's report"
    );

    let saved_dispositions: HashMap<String, DispositionWire> =
        serde_json::from_value(saved["dispositions"].clone()).expect("the saved dispositions");
    assert_eq!(
        saved_dispositions,
        camerata_server::decisions::wire_dispositions(&sample.decisions.active(PROJECT)),
        "the saved dispositions are the decisions in the generator's store"
    );
}

fn fn_by_rule(findings: &[Finding], rule_id: &str) -> Finding {
    findings
        .iter()
        .find(|f| f.rule_id == rule_id)
        .unwrap_or_else(|| panic!("fixture must contain a finding for {rule_id}"))
        .clone()
}

fn typst_on_path() -> bool {
    camerata_test_env::typst_on_path()
}
