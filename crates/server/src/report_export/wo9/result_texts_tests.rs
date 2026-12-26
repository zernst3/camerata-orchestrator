//! What a person reads about a row, from the saved inspection to the review screen's rows and to
//! the client and the internal package. Each test follows one text the whole way.

use std::collections::BTreeMap;

use super::support::*;
use crate::onboard::{Finding, ScanReport, SealedReport};
use crate::release_gate::{read_zip_entries, release_internal, xlsx_strings};
use crate::report_export::{apply_overlay, ReportOptions, ReviewedReport};
use crate::review_view::test_support::{compose, row, Stores};
use camerata_api_types::review_view::{SiteRow, TreeView};

/// `report` as the review and the export read it from the store.
fn loaded(mut report: ScanReport) -> SealedReport {
    crate::conventions::upgrade(&mut report);
    report.seal()
}

fn saved(rows: Vec<Finding>) -> ScanReport {
    let mut report = crate::release_gate::test_scan_report();
    report.findings = rows;
    report.normalize_loaded();
    report
}

fn tree_of(reviewed: &ReviewedReport) -> TreeView {
    compose(reviewed, &Stores::default(), |c| c.tree())
}

/// The review screen's row at `path`.
fn screen_row(reviewed: &ReviewedReport, path: &str) -> SiteRow {
    compose(reviewed, &Stores::default(), |c| {
        c.tree()
            .nodes
            .iter()
            .filter_map(|n| c.sites_page(&n.id, None, 500))
            .flat_map(|page| page.rows)
            .find(|r| r.path == path)
    })
    .unwrap_or_else(|| panic!("no row at {path}"))
}

fn internal_options() -> ReportOptions {
    ReportOptions {
        internal: true,
        ..client_options()
    }
}

/// Every text of a package but its PDF: the PDF's data, the workbook's strings, the other files.
fn texts(data: &str, entries: &BTreeMap<String, Vec<u8>>) -> String {
    let mut text = data.to_string();
    for (name, bytes) in entries {
        if name.ends_with(".xlsx") {
            text.push_str(&xlsx_strings(bytes).expect("strings").join("\n"));
        } else if !name.ends_with(".pdf") {
            text.push_str(&String::from_utf8_lossy(bytes));
        }
    }
    text
}

fn client_text(reviewed: &ReviewedReport) -> String {
    let data = package_of(reviewed, &client_options()).data_json.clone();
    texts(&data, &released_entries(reviewed, &client_options()))
}

fn internal_entries(reviewed: &ReviewedReport) -> BTreeMap<String, Vec<u8>> {
    let zip = release_internal(package_of(reviewed, &internal_options()))
        .expect("an internal package clears")
        .bytes;
    read_zip_entries(&zip).expect("zip")
}

fn internal_text(reviewed: &ReviewedReport) -> String {
    texts("", &internal_entries(reviewed))
}

fn workbook_text(entries: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let (_, bytes) = entries
        .iter()
        .find(|(n, _)| n.ends_with(".xlsx"))
        .expect("a workbook");
    xlsx_strings(bytes).expect("strings")
}

/// The rows with a decision each, so the client package is not held.
fn decided(sealed: &SealedReport) -> ReviewedReport {
    let records: Vec<_> = sealed
        .findings
        .iter()
        .enumerate()
        .map(|(i, f)| {
            decision(
                &format!("dec-{i:06}"),
                &f.site_key,
                camerata_api_types::decisions::DecisionState::Confirmed,
                "read in person",
            )
        })
        .collect();
    apply_overlay(sealed, &records, &[], &[])
}

// ── a linter's row ─────────────────────────────────────────────────────────────────────────

const MESSAGE: &str = "Unexpected any. Specify a different type";
const CODE: &str = "const total: any = load(cart);";

/// A linter's row that waits for a reader, from the linter's output through the join.
fn linter_report() -> ScanReport {
    let lint = Finding {
        path: "src/cart.ts".to_string(),
        line: 2,
        rule_id: "no-explicit-any".to_string(),
        severity: "low".to_string(),
        snippet: MESSAGE.to_string(),
        detail: format!("{MESSAGE} (found by eslint during this inspection)."),
        preview: true,
        preview_tool: Some("eslint".to_string()),
        needs_review: true,
        confidence: Some("needs-review".to_string()),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..sql_row("src/cart.ts", 2)
    };
    let mut report = saved(vec![sql_row("src/a.rs", 10)]);
    let files = vec![(
        "src/cart.ts".to_string(),
        format!("import {{ load }} from './load';\n{CODE}\n"),
    )];
    crate::join_repo_previews(&mut report, vec![lint], None, None, &files, None);
    report.normalize_loaded();
    report
}

#[test]
fn a_linter_row_shows_its_code_and_who_found_it_on_the_screen_and_in_the_package() {
    let sealed = loaded(linter_report());
    let reviewed = decided(&sealed);
    let shown = screen_row(&reviewed, "src/cart.ts");
    assert_eq!(shown.snippet, CODE);
    assert_eq!(shown.found_by, "eslint");
    assert!(
        shown.possible_false_positive.is_none(),
        "no model reported it: {:?}",
        shown.possible_false_positive
    );
    let package = package_of(&reviewed, &client_options());
    let data = serde_json::to_value(&package.report_json).expect("the PDF data");
    let snippets = values_of(&data, "snippet");
    assert!(snippets.iter().any(|s| s == CODE), "{snippets:?}");
    assert!(!snippets.iter().any(|s| s == MESSAGE), "{snippets:?}");
    let cells = workbook_text(&released_entries(&reviewed, &client_options()));
    assert!(cells.iter().any(|c| c == CODE));
    assert!(!cells.iter().any(|c| c == MESSAGE), "the message as code");
    let internal = workbook_text(&internal_entries(&apply_overlay(&sealed, &[], &[], &[])));
    let term = camerata_api_types::review::FpReason::ModelOnly.label();
    let doubts: Vec<_> = internal
        .iter()
        .filter(|c| c.contains(term) && c.as_str() != term)
        .collect();
    assert!(doubts.is_empty(), "{doubts:?}");
}

/// An inspection saved before the line of code was kept has no code to show, and says nothing
/// where the code would stand. Its key does not change, so its decisions stay.
#[test]
fn an_older_linter_row_shows_no_code_and_keeps_its_key() {
    let mut report = linter_report();
    let key = |r: &ScanReport| {
        let f = r.findings.iter().find(|f| f.preview_tool.is_some());
        f.expect("the linter's row").site_key.clone()
    };
    let before = key(&report);
    for f in &mut report.findings {
        f.captures
            .remove(camerata_api_types::snippet::CODE_LINE_CAPTURE);
    }
    report.normalize_loaded();
    assert_eq!(key(&report), before);
    let reviewed = decided(&loaded(report));
    assert_eq!(screen_row(&reviewed, "src/cart.ts").snippet, "");
    let cells = workbook_text(&released_entries(&reviewed, &client_options()));
    assert!(!cells.iter().any(|c| c == MESSAGE), "the message as code");
}

/// Every text under the key `name`, at any depth.
fn values_of(doc: &serde_json::Value, name: &str) -> Vec<String> {
    match doc {
        serde_json::Value::Object(map) => map
            .iter()
            .flat_map(|(k, v)| match v.as_str() {
                Some(text) if k == name => vec![text.to_string()],
                _ => values_of(v, name),
            })
            .collect(),
        serde_json::Value::Array(items) => items.iter().flat_map(|v| values_of(v, name)).collect(),
        _ => Vec::new(),
    }
}

/// Who found a row is said once, for every kind of producer.
#[test]
fn the_screen_says_who_found_each_kind_of_row() {
    let by_hand = |f: &mut Finding| {
        f.captures.insert(
            crate::report_export::overlay::PROVENANCE_CAPTURE.to_string(),
            crate::report_export::overlay::REVIEWER_PROVENANCE.to_string(),
        );
    };
    let mut added = sql_row("src/added.rs", 5);
    by_hand(&mut added);
    let own = Finding {
        preview: true,
        preview_tool: Some(crate::onboard::ARCH_PREVIEW_TOOL.to_string()),
        ..layering_row("src/own.rs", 6)
    };
    let model = Finding {
        confidence: Some("high".to_string()),
        ..layering_row("src/model.rs", 7)
    };
    let reviewed = apply_overlay(&loaded(saved(vec![added, own, model])), &[], &[], &[]);
    let said = |path: &str| screen_row(&reviewed, path).found_by;
    assert_eq!(said("src/added.rs"), "the reviewer");
    assert_eq!(said("src/own.rs"), "a fixed check");
    assert_eq!(said("src/model.rs"), "the AI reviewer");
}

// ── a problem nobody settled ───────────────────────────────────────────────────────────────

const OLD_HEADLINE: &str = "A problem seen outside its part was not settled";

/// Two such rows as an older inspection saved them.
fn unsettled(path: &str, what: &str) -> Finding {
    Finding {
        rule_id: "AI-OPEN-QUESTION".to_string(),
        path: path.to_string(),
        line: 0,
        snippet: OLD_HEADLINE.to_string(),
        detail: format!(
            "{OLD_HEADLINE} \u{2014} {what} No later step settled it, so it needs a decision."
        ),
        ..sql_row(path, 0)
    }
}

#[test]
fn a_saved_unsettled_problem_is_headed_by_the_problem_on_the_screen_and_in_the_package() {
    let sealed = loaded(saved(vec![
        unsettled("src/refund.ts", "The refund route does not check the role."),
        unsettled(
            "src/export.ts",
            "The export writes every customer's address.",
        ),
    ]));
    let reviewed = decided(&sealed);
    let shown = screen_row(&reviewed, "src/refund.ts");
    assert_eq!(shown.headline, "The refund route does not check the role");
    assert!(shown.detail.contains("no later step settled it"));
    assert_eq!(shown.snippet, "", "a stand-in is no code");
    let text = client_text(&reviewed);
    assert!(text.contains("The refund route does not check the role"));
    assert!(text.contains("The export writes every customer's address"));
    assert!(!text.contains(OLD_HEADLINE));
    assert!(!internal_text(&apply_overlay(&sealed, &[], &[], &[])).contains(OLD_HEADLINE));
}

// ── internal words ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_review_flag_reads_in_words_on_the_screen_and_on_the_review_groups_sheet() {
    let mut flagged = sql_row("src/a.rs", 10);
    flagged.captures.insert(
        crate::review_flags::REVIEW_FLAGS_CAPTURE.to_string(),
        "[\"fix_ungrounded\"]".to_string(),
    );
    let mut report = saved(vec![flagged, sql_row("src/b.rs", 20)]);
    let tree = report.tree.as_mut().expect("a tree");
    let node = &mut tree.nodes[1];
    node.flags = vec!["summary_count_mismatch".to_string()];
    let id = node.id.clone();
    let reviewed = apply_overlay(&loaded(report), &[], &[], &[]);
    let view = tree_of(&reviewed);
    let node = view.nodes.iter().find(|n| n.id == id).expect("the node");
    assert!(!node.flags.is_empty());
    let row_flags = screen_row(&reviewed, "src/a.rs").review_flags;
    assert!(!row_flags.is_empty());
    for flag in node.flags.iter().chain(&row_flags) {
        assert!(!flag.contains('_'), "{flag}");
    }
    let cells = workbook_text(&internal_entries(&reviewed));
    assert!(
        !cells.iter().any(|c| c.contains("summary_count_mismatch")),
        "the workbook shows the internal name"
    );
    assert!(cells.iter().any(|c| c.contains(node.flags[0].as_str())));
}

/// The group reviewer's triage and the review levels, on both workbooks.
#[test]
fn the_workbooks_say_the_triage_and_the_review_level_in_words() {
    use camerata_api_types::review::{EscalationReason, EscalationState, OutlierReason};
    let mut triaged = sql_row("src/a.rs", 10);
    triaged.review.escalation_state = EscalationState::BelowTheLine;
    triaged.review.escalation_reason = Some(EscalationReason::RuleMisfit);
    triaged.review.outlier_reason = Some(OutlierReason::DifferentConstruct);
    let sealed = loaded(saved(vec![triaged, sql_row("src/b.rs", 20)]));
    let internal = workbook_text(&internal_entries(&apply_overlay(&sealed, &[], &[], &[])));
    let client = workbook_text(&released_entries(&decided(&sealed), &client_options()));
    for name in [
        "below_the_line",
        "rule_misfit",
        "different_construct",
        "engine_verified",
        "personally_reviewed",
    ] {
        for cells in [&internal, &client] {
            assert!(!cells.iter().any(|c| c.contains(name)), "{name}");
        }
    }
    assert!(internal.iter().any(|c| c == "different construct"));
    assert!(client.iter().any(|c| c == "Reviewed in person"));
}

// ── a Fix by name ──────────────────────────────────────────────────────────────────────────

#[test]
fn a_fix_is_named_with_its_code_beside_it() {
    // Two rules at one place and one more place each: two Fixes that share a place.
    let sealed = loaded(saved(vec![
        sql_row("src/shared.rs", 10),
        layering_row("src/shared.rs", 10),
        sql_row("src/a.rs", 20),
        layering_row("src/b.rs", 30),
    ]));
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    let view = tree_of(&reviewed);
    let tree = sealed.tree.as_ref().expect("a tree");
    assert_eq!(tree.fixes.len(), 2);
    let cells = workbook_text(&internal_entries(&reviewed));
    for fix in &tree.fixes {
        let name = view.fix_names.get(&fix.node_id()).expect("a name");
        assert!(!name.is_empty() && !name.contains(&fix.id), "{name}");
        assert_ne!(name, "No shared cause found", "a name that says nothing");
        let code_alone = format!("1 place with Fix {}", fix.id);
        assert!(!cells.iter().any(|c| c.contains(&code_alone)));
        let with_name = format!("({})", fix.id);
        assert!(
            cells
                .iter()
                .any(|c| c.starts_with("1 place with ") && c.contains(&with_name)),
            "{cells:?}"
        );
    }
}

// ── carried by a dependency ────────────────────────────────────────────────────────────────

#[test]
fn a_row_carried_by_a_dependency_names_the_package() {
    let dependency = Finding {
        snippet: "@acme/ui@4.17.20".to_string(),
        severity: "high".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..dependency_row()
    };
    // Another rule at the same file and line, carried by the dependency.
    let beside = Finding {
        needs_review: true,
        confidence: Some("needs-review".to_string()),
        ..layering_row("package.json", 1)
    };
    let sealed = loaded(saved(vec![dependency, beside]));
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    let rows: Vec<SiteRow> = compose(&reviewed, &Stores::default(), |c| {
        let mut rows = Vec::new();
        for n in c.tree().nodes {
            rows.extend(
                c.sites_page(&n.id, None, 500)
                    .into_iter()
                    .flat_map(|p| p.rows),
            );
        }
        rows
    });
    let carried = rows
        .iter()
        .find(|r| r.carried_by.is_some())
        .expect("a carried row");
    let by = carried.carried_by.as_ref().expect("its carrier");
    assert_eq!(by.rule_id, crate::dep_audit::DEP_AUDIT_RULE_ID);
    assert_eq!(carried.carried_by_package, "@acme/ui 4.17.20");
    let carrier = rows.iter().find(|r| r.site_key == by.site_key).expect("it");
    assert_eq!(
        carrier.carried_by_package, "",
        "nothing carries the carrier"
    );
}

/// A carrier that is no dependency has no package to name.
#[test]
fn a_row_carried_by_another_rule_names_no_package() {
    let sealed = loaded(saved(vec![
        row("SEC-A", "src/a.rs", 10, "high"),
        row("SEC-B", "src/a.rs", 10, "low"),
    ]));
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    let page = compose(&reviewed, &Stores::default(), |c| {
        c.sites_page("rule:SEC-B", None, 500).expect("a page")
    });
    assert!(page.rows[0].carried_by.is_some());
    assert_eq!(page.rows[0].carried_by_package, "");
}

// ── the older ending ───────────────────────────────────────────────────────────────────────

#[test]
fn a_saved_remark_with_the_older_ending_reads_in_todays_words_everywhere() {
    let older = "Zero violations were observed this scan.";
    let remark = Finding {
        path: "src/app.ts".to_string(),
        line: 4,
        rule_id: "ARCH-CURSOR-PAGINATION-1".to_string(),
        severity: "info".to_string(),
        snippet: "Cursor pages".to_string(),
        detail: format!(
            "The codebase consistently follows \"Cursor pages\" for ARCH-CURSOR-PAGINATION-1. {older}"
        ),
        kind: Some(camerata_api_types::audit::FindingKind::ConventionObserved(
            serde_json::from_value(serde_json::json!({
                "convention_option_id": "cursor", "convention_label": "Cursor pages"
            }))
            .expect("a convention"),
        )),
        ..sql_row("src/app.ts", 4)
    };
    let sealed = loaded(saved(vec![remark, sql_row("src/a.rs", 10)]));
    let reviewed = decided(&sealed);
    let shown = screen_row(&reviewed, "src/app.ts");
    assert!(!shown.detail.contains("scan"), "{}", shown.detail);
    assert!(!client_text(&reviewed).contains(older));
    assert!(!internal_text(&reviewed).contains(older));
}

// ── a linter's rule that takes over a problem ──────────────────────────────────────────────

/// Our own check and a linter report one line, and the join keeps one row for both. When the
/// reviewer rules out our own rule, the linter's rule gets an open row at that line. The code
/// there is the host's, so the row shows it on the screen, in the workbook and in the data.
#[test]
fn a_linters_rule_that_takes_over_a_problem_keeps_the_code_of_the_line() {
    use camerata_api_types::decisions::{DecisionState, RulingScope};
    let line = "cursor.execute(\"select * from t where id = \" + key)";
    let own = Finding {
        path: "src/query.py".to_string(),
        line: 1,
        snippet: line.to_string(),
        ..sql_row("src/query.py", 1)
    };
    let ruff = Finding {
        rule_id: "S608".to_string(),
        snippet: "Possible SQL injection through string-based query construction".to_string(),
        detail: "Possible SQL injection (found by ruff during this inspection).".to_string(),
        preview: true,
        preview_tool: Some("ruff".to_string()),
        ..own.clone()
    };
    let mut report = saved(vec![own]);
    let files = vec![("src/query.py".to_string(), format!("{line}\n"))];
    crate::join_repo_previews(&mut report, vec![ruff], None, None, &files, None);
    assert_eq!(report.findings.len(), 1, "one row for both");
    report.normalize_loaded();
    let sealed = loaded(report);
    for scope in [Some(RulingScope::ThisRule), None] {
        let mut out = decision(
            "dec-000001",
            &key_at(&sealed, "src/query.py"),
            DecisionState::FalsePositive,
            "the key is a constant",
        );
        out.ruling_scope = scope;
        let reviewed = apply_overlay(&sealed, &[out], &[], &[]);
        let shown = compose(&reviewed, &Stores::default(), |c| {
            c.tree()
                .nodes
                .iter()
                .filter_map(|n| c.sites_page(&n.id, None, 500))
                .flat_map(|page| page.rows)
                .find(|r| r.rule_id == "S608")
        })
        .unwrap_or_else(|| panic!("{scope:?}: no open row of the linter's rule"));
        assert_eq!(shown.snippet, line, "{scope:?}: the review screen");
        let entries = internal_entries(&reviewed);
        let doc: serde_json::Value =
            serde_json::from_slice(&entries["json/inspection.json"]).expect("json");
        assert!(
            values_of(&doc, "snippet").iter().any(|s| s == line),
            "{scope:?}: json/inspection.json"
        );
        assert!(
            workbook_text(&entries).iter().any(|c| c == line),
            "{scope:?}: the workbook"
        );
    }
}

/// A headline the reviewer wrote takes the place of the first sentence of a saved row, and that
/// sentence was the problem. The whole old text stands beside it, so the problem is still said.
#[test]
fn an_edited_headline_of_a_saved_unsettled_problem_does_not_hide_the_problem() {
    let what = "The refund route does not check the role.";
    let sealed = loaded(saved(vec![unsettled("src/refund.ts", what)]));
    let edit = edit_of(
        1,
        &row_at(&sealed, "src/refund.ts"),
        camerata_api_types::edits::EditField::Headline,
        "Refunds are open",
    );
    let decided = decision(
        "dec-000001",
        &key_at(&sealed, "src/refund.ts"),
        camerata_api_types::decisions::DecisionState::Confirmed,
        "read in person",
    );
    let reviewed = apply_overlay(&sealed, &[decided], &[edit], &[]);
    let shown = screen_row(&reviewed, "src/refund.ts");
    assert_eq!(shown.headline, "Refunds are open");
    assert!(shown.detail.contains(what), "{}", shown.detail);
    let entries = released_entries(&reviewed, &client_options());
    for name in [
        "json/inspection.json",
        "json/all-findings.json",
        "csv/all-findings.csv",
    ] {
        let text = String::from_utf8_lossy(&entries[name]);
        assert!(text.contains(what), "{name}");
    }
    assert!(workbook_text(&entries).iter().any(|c| c.contains(what)));
}

// ── a reason the client reads ──────────────────────────────────────────────────────────────

/// The reason of a false positive and of an accepted risk the client confirmed is printed in the
/// client package in the package's own punctuation. The record keeps what was typed.
#[test]
fn a_reason_with_a_long_dash_does_not_stop_the_client_package() {
    use camerata_api_types::decisions::{ClientAck, DecisionState};
    let typed = |of: &str| format!("{of} \u{2014} see the ticket, 2020\u{2013}2026");
    let sealed = loaded(saved(vec![
        sql_row("src/a.rs", 10),
        layering_row("src/b.rs", 20),
        dependency_row(),
        sql_row("src/d.rs", 40),
    ]));
    let ruled = |n: usize, path: &str, state: DecisionState, of: &str| {
        decision(
            &format!("dec-{n:06}"),
            &key_at(&sealed, path),
            state,
            &typed(of),
        )
    };
    let accepted = |n: usize, path: &str, of: &str| {
        let mut d = ruled(n, path, DecisionState::Ignored, of);
        d.confirmed_by_client = Some(ClientAck {
            by: "Client".to_string(),
            at: NOW.to_string(),
            note: String::new(),
        });
        d
    };
    let records = [
        ruled(1, "src/a.rs", DecisionState::FalsePositive, "A test helper"),
        accepted(2, "src/b.rs", "An internal tool"),
        accepted(3, "package.json", "Not reachable"),
        ruled(4, "src/d.rs", DecisionState::Ignored, "Planned"),
    ];
    let reviewed = apply_overlay(&sealed, &records, &[], &[]);
    let text = client_text(&reviewed);
    for of in [
        "A test helper",
        "An internal tool",
        "Not reachable",
        "Planned",
    ] {
        assert!(!text.contains(&typed(of)), "{of}: printed as typed");
    }
    for of in ["A test helper", "An internal tool", "Not reachable"] {
        let plain = crate::client_text::plain(&typed(of)).into_owned();
        assert!(text.contains(&plain), "{of}: the reason is missing");
    }
    let kept = |of: &str| reviewed.records().iter().any(|d| d.reason == typed(of));
    assert!(kept("A test helper") && kept("An internal tool"));
}

/// A reason with a certificate word and a long dash: the reviewer accepts it as typed, the file
/// prints it with a comma, and nothing is reported any more.
#[test]
fn an_accepted_reason_with_a_word_and_a_dash_leaves_no_warning() {
    let typed = "The helper is compliant \u{2014} see the ticket at src/a.rs:0";
    let sealed = loaded(saved(vec![sql_row("src/a.rs", 10)]));
    let ruled = decision(
        "dec-000001",
        &key_at(&sealed, "src/a.rs"),
        camerata_api_types::decisions::DecisionState::FalsePositive,
        typed,
    );
    let accepted = crate::edits::ClientText {
        shown: typed.to_string(),
        new: None,
        accepted: true,
        by: "reviewer".to_string(),
        at: "2026-12-26T10:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
    };
    for (records, warned) in [(vec![], true), (vec![accepted], false)] {
        let reviewed = apply_overlay(&sealed, std::slice::from_ref(&ruled), &[], &[])
            .with_client_texts(&records);
        assert_eq!(
            !crate::client_wording::words_to_change(&reviewed).is_empty(),
            warned
        );
        let released = crate::release_gate::release(package_of(&reviewed, &client_options()))
            .unwrap_or_else(|e| panic!("the package must clear the gate: {e}"));
        let left: Vec<_> = released.report.warnings().collect();
        assert_eq!(!left.is_empty(), warned, "{left:?}");
        let text = client_text(&reviewed);
        assert!(text.contains("compliant, see the ticket at src/a.rs (whole file)"));
    }
}

/// The name a reviewer gives a rule group is printed on every sheet that names the group.
#[test]
fn a_rule_group_named_with_a_long_dash_does_not_stop_the_client_package() {
    let sealed = loaded(saved(vec![
        sql_row("src/a.rs", 10),
        sql_row("src/b.rs", 20),
    ]));
    let edit = edit_of(
        1,
        &row_at(&sealed, "src/a.rs"),
        camerata_api_types::edits::EditField::Subgroup,
        "Query helpers \u{2014} raw SQL, 2 \u{d7} 3",
    );
    let reviewed = apply_overlay(&sealed, &[], &[edit], &[]);
    assert_eq!(reviewed.applied_edits().len(), 1);
    let text = client_text(&reviewed);
    assert!(text.contains("Query helpers, raw SQL, 2 by 3"));
}

/// A split saved before a name of nothing but a dash was refused leaves its place where it was: a
/// group without a name would print an empty Fix.
#[test]
fn an_older_split_into_a_group_named_with_only_a_dash_moves_nothing() {
    let sealed = loaded(saved(vec![
        sql_row("src/a.rs", 10),
        sql_row("src/b.rs", 20),
    ]));
    let groups = |r: &ReviewedReport| -> Vec<(String, String, Vec<String>)> {
        let nodes = &r.report().tree.as_ref().expect("a tree").nodes;
        nodes
            .iter()
            .map(|n| (n.id.clone(), n.label.clone(), n.members.clone()))
            .collect()
    };
    let edit = edit_of(
        1,
        &row_at(&sealed, "src/a.rs"),
        camerata_api_types::edits::EditField::Subgroup,
        "\u{2014}",
    );
    let reviewed = apply_overlay(&sealed, &[], &[edit], &[]);
    assert_eq!(
        groups(&reviewed),
        groups(&apply_overlay(&sealed, &[], &[], &[]))
    );
    assert_eq!(reviewed.applied_edits().len(), 0);
}

/// What is typed for the export itself: the client, the project, the preparer, the brand and the
/// summary. The project keeps what was typed.
#[test]
fn the_texts_of_the_export_window_may_hold_a_long_dash() {
    let sealed = loaded(saved(vec![sql_row("src/a.rs", 10)]));
    let mut project = crate::project::ProjectStore::new()
        .create("Portal", vec!["acme/portal".to_string()])
        .expect("a project");
    project.client_name = "Smith\u{2013}Jones".to_string();
    project.client_engagement = true;
    let mut options = ReportOptions {
        project_title: "Portal \u{2014} quarter review".to_string(),
        prepared_by: "Example \u{2014} Reviews".to_string(),
        brand: "Example \u{d7} Studio".to_string(),
        executive_summary_override: Some("One finding \u{2014} raw SQL.".to_string()),
        ..ReportOptions::default()
    };
    crate::prepare_export_options(&mut options, &project, &sealed);
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    let data = package_of(&reviewed, &options).data_json.clone();
    let text = texts(&data, &released_entries(&reviewed, &options));
    for printed in [
        "Smith-Jones",
        "Portal - quarter review",
        "Example - Reviews",
        "Example x Studio",
        "One finding, raw SQL.",
    ] {
        assert!(text.contains(printed), "{printed}");
    }
    assert_eq!(project.client_name, "Smith\u{2013}Jones");
}
