//! The inspections the client package text check exports (#1223): one of everything the package
//! can print, with every count at `n`, so the same sentences are read with 1 and with several.
//!
//! The rows are made up. Nothing here comes from a real inspection.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::audit::{
    ConventionObservedKind, DeviationKind, FindingKind, NoConventionKind, NotAssessedKind,
    NotAssessedReason, ObservedOptionUsage, StandardSource,
};
use camerata_server::dep_audit::{ADVISORY_CAPTURE, DEP_AUDIT_RULE_ID};
use camerata_server::onboard::{
    AuditedRef, CoverageNote, Finding, LanguageVolume, MergedLocation, RepoVolume, ScanProvenance,
    ScanReport,
};
use camerata_server::report_export::{finding_key, DispositionWire};
use camerata_server::scan_ledger::{
    AuditedDependencyFile, ClassSearch, EvidenceCheck, FileCapHit, IncrementalCarry, RuleTier,
    ScanInputFacts, ScanLedger, SecretOnlyTotals, SkipReason, SkippedFile, SkippedTotals,
    UnrecognizedTypeCount,
};
use camerata_server::xlsx_export::tickets::INLINE_SITES;

pub const WEB: &str = "acme/web";
pub const API: &str = "acme/api";

const SECRET_RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";
const SQL_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const URL_RULE: &str = "ARCH-NO-SECRETS-IN-URL-1";
const TLS_RULE: &str = "SEC-NO-DISABLED-TLS-1";
const DESERIALIZE_RULE: &str = "SEC-NO-UNSAFE-DESERIALIZATION-1";
const PRIVATE_KEY_RULE: &str = "SEC-NO-PRIVATE-KEY-1";
const SECRET_FILE_RULE: &str = "SEC-NO-SECRET-FILE-1";
const REDIRECT_RULE: &str = "SEC-NO-OPEN-REDIRECT-1";
const VERSION_RULE: &str = "API-VERSIONING-1";
const PAGING_RULE: &str = "API-PAGINATION-1";
const AUTHZ_RULE: &str = "ARCH-SERVER-AUTHZ-1";
const UNFINISHED_RULE: &str = "ARCH-FETCH-THEN-AUTHORIZE-1";

/// Every rule [`everything`] was checked against.
const CHECKED_RULES: [&str; 12] = [
    SECRET_RULE,
    SQL_RULE,
    URL_RULE,
    TLS_RULE,
    DESERIALIZE_RULE,
    PRIVATE_KEY_RULE,
    SECRET_FILE_RULE,
    REDIRECT_RULE,
    PAGING_RULE,
    VERSION_RULE,
    AUTHZ_RULE,
    UNFINISHED_RULE,
];

/// The fix text of the third real fault: a tagged template, and a short name in running text.
pub const TAGGED_TEMPLATE_FIX: &str =
    "Pass the values as parameters: ``await sql`select id, title from posts where id = ${id}` ``. \
     Read `DATABASE_URL` from the environment and rename `openPool` after that.";

/// An inspection and what its reviewer decided.
pub struct Inspection {
    pub report: ScanReport,
    pub dispositions: HashMap<String, DispositionWire>,
}

fn row(repo: &str, rule: &str, path: String, line: usize, severity: &str) -> Finding {
    Finding {
        repo: repo.to_string(),
        snippet: format!("const value{line} = load(input)"),
        detail: "The handler trusts what the caller sent. Nothing checks it before it is used."
            .to_string(),
        path,
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        effort: Some("low".to_string()),
        confidence: Some("high".to_string()),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }
}

/// `n` more places of one row, each in a file of its own.
fn more_places(repo: &str, rule: &str, name: &str, n: usize) -> Vec<MergedLocation> {
    (0..n)
        .map(|k| {
            let path = format!("src/{name}_{k}.ts");
            MergedLocation::site(repo, &path, 7, rule, "const client = load()", false)
        })
        .collect()
}

fn decided(state: &str, reason: &str) -> DispositionWire {
    DispositionWire {
        state: state.to_string(),
        reason: reason.to_string(),
        confirmed_by_client: state == "Ignored",
        ..DispositionWire::default()
    }
}

/// The rows of one repo, `n` of each kind, with the reviewer's decisions.
fn rows_of(repo: &str, n: usize, out: &mut Inspection) {
    let mut add = |f: Finding, state: Option<(&str, &str)>| {
        if let Some((state, reason)) = state {
            out.dispositions
                .insert(finding_key(&f), decided(state, reason));
        }
        out.report.findings.push(f);
    };
    let confirmed = Some(("Confirmed", "read in person"));
    for i in 0..n {
        let line = 10 + 10 * i;
        // One problem at each severity, each its own fix, and one place more folded into the
        // critical one.
        let mut critical = row(
            repo,
            SECRET_RULE,
            format!("src/keys{i}.ts"),
            line,
            "critical",
        );
        critical.also_locations = more_places(repo, SECRET_RULE, &format!("more{i}"), n);
        add(critical, confirmed);
        let mut high = row(repo, SQL_RULE, format!("src/query{i}.ts"), line, "high");
        high.fix_specific = Some(TAGGED_TEMPLATE_FIX.to_string());
        high.effort = Some("medium".to_string());
        add(high, confirmed);
        let mut medium = row(repo, URL_RULE, format!("src/link{i}.ts"), line, "medium");
        medium.effort = Some("high".to_string());
        add(medium, None);
        let mut low = row(repo, TLS_RULE, format!("src/client{i}.ts"), line, "low");
        low.effort = None;
        add(low, None);
        // Ruled out after review, and accepted as risk.
        add(
            row(
                repo,
                DESERIALIZE_RULE,
                format!("src/parse{i}.ts"),
                line,
                "high",
            ),
            Some(("FalsePositive", "the input is a file the team ships")),
        );
        add(
            row(
                repo,
                PRIVATE_KEY_RULE,
                format!("src/test_key{i}.ts"),
                line,
                "medium",
            ),
            Some(("Ignored", "a key the test suite makes for itself")),
        );
        let mut departure = row(repo, PAGING_RULE, format!("src/list{i}.ts"), line, "medium");
        departure.kind = Some(FindingKind::Deviation(DeviationKind {
            deviating_sites: n,
            assessed_sites: Some(4 * n),
            convention_option_id: Some("cursor".to_string()),
            convention_label: "cursor pagination".to_string(),
            standard_source: Some(StandardSource::Observed),
            differs_from_default: None,
            following_sites: Some(3 * n),
        }));
        add(departure, None);
        let mut advisory = row(
            repo,
            DEP_AUDIT_RULE_ID,
            "package-lock.json".into(),
            0,
            "medium",
        );
        advisory.kind = Some(FindingKind::Defect);
        advisory.snippet = format!("left-pad{i}@1.2.{i}");
        advisory.detail =
            format!("left-pad{i} reads past the end of its input (GHSA-test-{i}). Fixed in 2.0.0.");
        advisory.captures =
            BTreeMap::from([(ADVISORY_CAPTURE.to_string(), format!("GHSA-test-{i}"))]);
        add(advisory, None);
    }
    // One fix with `n` more places than its ticket lists.
    for i in 0..INLINE_SITES + n {
        let mut place = row(repo, REDIRECT_RULE, format!("src/go{i}.ts"), 7, "low");
        place.snippet = "redirect(input)".to_string();
        add(place, None);
    }
    let mut observed = row(repo, VERSION_RULE, String::new(), 0, "low");
    observed.detail = "Every endpoint carries its version in the path.".to_string();
    observed.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "path".to_string(),
        convention_label: "version in the path".to_string(),
        standard_source: Some(StandardSource::Observed),
        differs_from_default: None,
    }));
    add(observed, None);
    let mut none_adopted = row(repo, AUTHZ_RULE, String::new(), 0, "low");
    none_adopted.detail = "The checks sit in several places and no habit leads.".to_string();
    none_adopted.kind = Some(FindingKind::NoConvention(NoConventionKind {
        observed_options: vec![
            ObservedOptionUsage {
                option_id: "server".to_string(),
                label: "checked on the server".to_string(),
                sites: Some(n),
            },
            ObservedOptionUsage {
                option_id: "client".to_string(),
                label: "checked in the browser".to_string(),
                sites: Some(n),
            },
        ],
        left_to_client: false,
    }));
    add(none_adopted, None);
    add(unfinished(repo, UNFINISHED_RULE), None);
}

/// The row of a rule that could not be completed in `repo`.
fn unfinished(repo: &str, rule: &str) -> Finding {
    let mut unfinished = row(repo, rule, String::new(), 0, "low");
    unfinished.detail = "The rule could not be completed.".to_string();
    unfinished.kind = Some(FindingKind::NotAssessed(NotAssessedKind {
        reason: NotAssessedReason::ModelDeclined,
        reason_detail: "the model gave no answer for this rule".to_string(),
    }));
    unfinished
}

/// Every reason a file is not read, `n` files each.
fn input_facts(repos: &[&str], n: usize) -> ScanInputFacts {
    let reasons = [
        SkipReason::Oversize,
        SkipReason::BeyondFileCap,
        SkipReason::NotText,
        SkipReason::ExcludedByAgreement,
        SkipReason::LongLine,
        SkipReason::TooDeeplyNested,
        SkipReason::Generated,
        SkipReason::GeneratedUnsearched,
        SkipReason::NotInspectedType,
        SkipReason::NotInspectedVersionsOnly,
        SkipReason::SmartContract,
        SkipReason::UnrecognizedType,
        SkipReason::BinaryFile,
        SkipReason::CompiledBuild,
        SkipReason::Symlink,
        SkipReason::NameNotText,
    ];
    let search = ClassSearch {
        files: 2 * n,
        searched: n,
    };
    ScanInputFacts {
        files_scanned: n,
        files_excluded: n,
        code_chars: 400,
        skipped_files: reasons
            .iter()
            .flat_map(|reason| {
                (0..n).map(move |i| SkippedFile {
                    repo: WEB.to_string(),
                    path: format!("skipped/{reason:?}{i}"),
                    reason: *reason,
                    bytes: Some(2_000_000),
                })
            })
            .collect(),
        skipped_beyond_cap_total: n,
        skipped_totals: SkippedTotals {
            oversize: n,
            beyond_file_cap: n,
            not_text: n,
            excluded_by_agreement: n,
            long_line: n,
            too_deeply_nested: n,
            generated: n,
            generated_unsearched: n,
            not_inspected_type: n,
            not_inspected_versions_only: n,
            smart_contract: n,
            unrecognized_type: n,
            binary_file: n,
            compiled_build: n,
            symlink: n,
            name_not_text: n,
            excluded_never_read: n,
            secret_search_ran: true,
            secret_searched: n,
            secret_over_ceiling: n,
            secret_oversize_not_text: n,
            secret_over_budget: n,
            secret_only: SecretOnlyTotals {
                generated: search,
                vendored: search,
                lockfile: search,
                ran: true,
                reference_files: n,
            },
        },
        file_cap_hits: repos
            .iter()
            .map(|repo| FileCapHit {
                repo: (*repo).to_string(),
                not_scanned: n,
                limit: 20_000,
            })
            .collect(),
        unrecognized_types: vec![UnrecognizedTypeCount {
            repo: WEB.to_string(),
            extension: ".zzz".to_string(),
            files: n,
            binary: false,
            compiled: false,
        }],
        ..ScanInputFacts::default()
    }
}

fn ledger_of(repos: &[&str], n: usize) -> ScanLedger {
    let mut ledger = ScanLedger::new();
    for repo in repos {
        for rule in [
            SECRET_RULE,
            SQL_RULE,
            URL_RULE,
            TLS_RULE,
            DESERIALIZE_RULE,
            PRIVATE_KEY_RULE,
            REDIRECT_RULE,
            PAGING_RULE,
            VERSION_RULE,
            AUTHZ_RULE,
        ] {
            ledger.record_rule(repo, rule, RuleTier::Semantic, true, None, n, n);
        }
        // Clean, and checked against part of the changed files only.
        ledger.record_rule(repo, SECRET_FILE_RULE, RuleTier::Semantic, true, None, n, 0);
        ledger.note_scope_subset(SECRET_FILE_RULE, repo, n - 1, n, "language", true);
    }
    ledger.record_input(input_facts(repos, n));
    ledger.record_evidence_check(EvidenceCheck {
        checked: n,
        verified: n,
        site_checked: n,
        site_exempt: n,
        site_verified: n,
        ..EvidenceCheck::default()
    });
    ledger.add_client_suppressions(n);
    ledger.record_audited_dependency_files(
        (0..n)
            .map(|i| AuditedDependencyFile {
                repo: WEB.to_string(),
                path: format!("vendor/lib{i}/package-lock.json"),
                vendored: true,
            })
            .collect(),
    );
    ledger.record_incremental(IncrementalCarry {
        changed: n + 1,
        carried_files: n,
        carried_findings: n,
        prior_sha: Some("0123456789abcdef".to_string()),
        importers_read: n,
    });
    ledger
}

fn empty_report(repos: &[&str], n: usize) -> ScanReport {
    let mut report = ScanReport::gated(&repos.iter().map(ToString::to_string).collect::<Vec<_>>());
    report.gated = false;
    report.message = None;
    report.files_scanned = n;
    report.files_excluded = n;
    report.code_chars = 400;
    report.code_lines = n;
    report.code_lines_by_language = vec![LanguageVolume {
        language: "TypeScript".to_string(),
        lines: n,
    }];
    report.volume_by_repo = repos
        .iter()
        .map(|repo| RepoVolume {
            repo: (*repo).to_string(),
            files: n,
            lines: n,
        })
        .collect();
    report.provenance = ScanProvenance {
        audited_refs: repos
            .iter()
            .map(|repo| AuditedRef {
                repo: (*repo).to_string(),
                sha: Some("abcdef1234567890abcdef1234567890abcdef12".to_string()),
                branch: Some("main".to_string()),
                ..AuditedRef::default()
            })
            .collect(),
        audit_model: Some("acme-scan-model".to_string()),
        calibration_model: Some("acme-scan-model".to_string()),
        osv_scanner_version: Some("1.9.0".to_string()),
        camerata_version: "0.0.0-test".to_string(),
        started_at: "2026-10-21T00:00:00Z".to_string(),
        finished_at: "2026-10-21T00:05:00Z".to_string(),
        ..report.provenance.clone()
    };
    report
}

/// One of everything the package can hold in each of `repos`, every count at `n`.
pub fn everything(repos: &[&str], n: usize) -> Inspection {
    let mut out = Inspection {
        report: empty_report(repos, n),
        dispositions: HashMap::new(),
    };
    for repo in repos {
        rows_of(repo, n, &mut out);
    }
    out.report.ledger = ledger_of(repos, n);
    out.report.provenance.audited_rule_ids =
        CHECKED_RULES.iter().map(ToString::to_string).collect();
    out.report.coverage_notes = vec![CoverageNote {
        tool: "osv-scanner".to_string(),
        message: format!(
            "{} (no lockfile covers them): tools/package.json.",
            camerata_server::dep_audit::MANIFESTS_UNAUDITED
        ),
        repo: Some(WEB.to_string()),
        tool_failed: false,
    }];
    out
}

/// The smoke test of #1223: a project with exactly one problem, a medium one.
pub fn one_problem() -> Inspection {
    let mut out = Inspection {
        report: empty_report(&[WEB], 1),
        dispositions: HashMap::new(),
    };
    out.report.findings = vec![row(WEB, SQL_RULE, "src/query.ts".to_string(), 12, "medium")];
    out.report.provenance.audited_rule_ids = vec![SQL_RULE.to_string()];
    out.report
        .ledger
        .record_rule(WEB, SQL_RULE, RuleTier::Semantic, true, None, 1, 1);
    out
}

/// Two repos and `found + 2` rules, when a pass failed in the second repo: each of the first
/// `found` rules has one problem in the first repo and could not be completed in the second, one
/// rule could not be completed in the second and found nothing, and one is clean.
pub fn a_pass_failed_in_one_repo(found: usize) -> Inspection {
    let mut out = Inspection {
        report: empty_report(&[WEB, API], 1),
        dispositions: HashMap::new(),
    };
    let both = &[SQL_RULE, TLS_RULE][..found];
    let mut rules = both.to_vec();
    rules.extend([UNFINISHED_RULE, SECRET_RULE]);
    out.report.provenance.audited_rule_ids = rules.iter().map(ToString::to_string).collect();
    for rule in both {
        let path = format!("src/{}.ts", rule.to_lowercase());
        out.report.findings.push(row(WEB, rule, path, 12, "medium"));
        out.report.findings.push(unfinished(API, rule));
    }
    out.report.findings.push(unfinished(API, UNFINISHED_RULE));
    for rule in rules {
        let found_here = usize::from(both.contains(&rule));
        let ledger = &mut out.report.ledger;
        ledger.record_rule(WEB, rule, RuleTier::Semantic, true, None, 1, found_here);
        ledger.record_rule(API, rule, RuleTier::Semantic, true, None, 1, 0);
    }
    out
}

/// A project whose only fix that is due first is a dependency upgrade, from a run whose ledger
/// does not say which rule ran on which repo.
pub fn only_a_dependency_is_due_first() -> Inspection {
    let mut out = one_problem();
    out.report.ledger = ScanLedger::new();
    let mut advisory = row(
        WEB,
        DEP_AUDIT_RULE_ID,
        "package-lock.json".into(),
        0,
        "critical",
    );
    advisory.snippet = "left-pad@1.2.0".to_string();
    advisory.detail =
        "left-pad reads past the end of its input (GHSA-test-9). Fixed in 2.0.0.".to_string();
    advisory.captures = BTreeMap::from([(ADVISORY_CAPTURE.to_string(), "GHSA-test-9".into())]);
    let key = finding_key(&advisory);
    out.report.findings.push(advisory);
    out.dispositions
        .insert(key, decided("Confirmed", "read in person"));
    out
}

const COUNT_SURFACES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/count_surfaces");

/// The public sample's inspection, as `tests/generate_sample_report.rs` saves it.
pub fn saved_sample() -> Inspection {
    let text = std::fs::read_to_string(format!("{COUNT_SURFACES}/sample_inspection.json"))
        .expect("the saved sample inspection");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("the saved sample is JSON");
    Inspection {
        report: serde_json::from_value(doc["report"].clone()).expect("the report reads"),
        dispositions: serde_json::from_value(doc["dispositions"].clone())
            .expect("the dispositions read"),
    }
}
