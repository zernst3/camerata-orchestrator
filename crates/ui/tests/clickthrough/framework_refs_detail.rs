//! #762: the Framework references block in the finding detail, clicked through in the real app.
//!
//! The clean seed runs on the rule library of #488's click-through, in which two rules carry
//! framework mappings (test data only). The reviewer opens a site of each mapped rule and of an
//! unmapped rule in the Tree, reads the block (or its absence), then presses Export and finds the
//! same lines in the row's Framework references cell on All problems. Each place opened holds one
//! rule, where the block (per finding) and the cell (per place) agree line for line; a place two
//! mapped rules flag is pinned by `review_view/framework_refs_place_tests.rs` in the server.

use super::framework_refs::{
    mapped_rules, DISCLAIMER, HTML_LABEL, HTML_RULE, SQL_LABELS, SQL_RULE,
};
use super::support::{self, Seed, Stack};
use super::{export_zip, node_path_of, open_subgroup, workbook_sheet_rows, Model};

/// A rule of the seed with no mapping.
const PLAIN_RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";

/// Open `site` (a fixture id) of `rule` in the Tree, so the detail pane shows it. Its place.
fn open(stack: &Stack, model: &Model, rule: &str, site: &str) -> (String, String, u64) {
    let s = model.site(site);
    let (path, line) = (
        s["path"].as_str().unwrap().to_string(),
        s["line"].as_u64().unwrap(),
    );
    let (category, rule_node, subgroup, rows) = node_path_of(stack, rule, &path, line);
    open_subgroup(stack, &category, &rule_node, &subgroup, rows);
    let place = format!("{path}:{line}");
    stack.click(".site-row .col-loc", &place);
    stack.wait_for(
        "the detail pane",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&place)
        ),
    );
    (place, path, line)
}

/// Wait until the block the pane draws holds exactly `lines`, in order, and `notes`, as the
/// reviewer reads them. The pane before it may hold a block too, so its lines are waited for.
fn wait_block(stack: &Stack, what: &str, lines: &[&str], notes: &[&str]) {
    let read = |selector: &str| {
        format!("[...document.querySelectorAll('.site-detail {selector}')].map(e => e.textContent)")
    };
    stack.wait_reads(
        what,
        &format!(
            "JSON.stringify([{}, {}])",
            read(".framework-refs-item"),
            read(".framework-refs-note")
        ),
        serde_json::json!([lines, notes]).to_string(),
    );
}

/// The Framework references cell of the All problems row at `path`:`line` of `rule`.
fn exported_cell(rows: &[Vec<String>], rule: &str, path: &str, line: u64) -> String {
    let header_at = rows
        .iter()
        .position(|r| r.iter().any(|c| c == "Framework references"))
        .expect("All problems has the Framework references column");
    let header = &rows[header_at];
    let col = |name: &str| {
        header
            .iter()
            .position(|c| c == name)
            .unwrap_or_else(|| panic!("All problems has {name}: {header:?}"))
    };
    let (refs, rule_ids) = (col("Framework references"), col("Rule ids"));
    let at = format!("{path}:{line}");
    let line_text = line.to_string();
    let matching: Vec<&Vec<String>> = rows[header_at + 1..]
        .iter()
        .filter(|r| r.get(rule_ids).is_some_and(|c| c.contains(rule)))
        .filter(|r| {
            r.iter().any(|c| c.contains(&at))
                || (r.iter().any(|c| c == path) && r.contains(&line_text))
        })
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "one All problems row for {rule} at {at}: {:?}",
        &rows[header_at..]
    );
    matching[0].get(refs).cloned().unwrap_or_default()
}

#[test]
fn the_finding_detail_shows_what_the_exported_framework_references_cell_holds() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean.with_rules(mapped_rules));
    let clean = model.clean_strip();
    stack.assert_shell_counts(&clean);
    let mut opened = Vec::new();

    // A site of the SQL rule: three lines in the package's order and the disclaimer once.
    let (_, path, line) = open(&stack, &model, SQL_RULE, "sql-05");
    stack.wait_for(
        "the block",
        "T.count('.site-detail [data-framework-refs]') === 1",
    );
    assert!(stack
        .text(".site-detail [data-framework-refs] .site-detail-label")
        .contains("Framework references"));
    wait_block(
        &stack,
        "the lines in order and the disclaimer once",
        &SQL_LABELS,
        &[DISCLAIMER],
    );
    // Text only: nothing in the block can be pressed or followed.
    assert_eq!(
        stack.js("T.count('.site-detail [data-framework-refs] button, .site-detail [data-framework-refs] a, .site-detail [data-framework-refs] input, .site-detail [data-framework-refs] textarea')"),
        0
    );
    opened.push((SQL_RULE, path, line, SQL_LABELS.map(String::from).to_vec()));

    // A site of the HTML rule: its one line.
    let (_, path, line) = open(&stack, &model, HTML_RULE, "html-01");
    stack.wait_for(
        "the block",
        "T.count('.site-detail [data-framework-refs]') === 1",
    );
    wait_block(
        &stack,
        "its one line and the disclaimer",
        &[HTML_LABEL],
        &[DISCLAIMER],
    );
    opened.push((HTML_RULE, path, line, vec![HTML_LABEL.to_string()]));

    // A site of an unmapped rule: no block, no heading, no "none".
    let first_plain = model
        .sites()
        .into_iter()
        .find(|s| s["rule_id"] == PLAIN_RULE)
        .and_then(|s| s["id"].as_str())
        .expect("a site of the unmapped rule")
        .to_string();
    let (_, path, line) = open(&stack, &model, PLAIN_RULE, &first_plain);
    stack.wait_reads(
        "no block in the pane of an unmapped rule",
        "T.count('.site-detail [data-framework-refs]')",
        0,
    );
    assert!(!stack.text(".site-detail").contains("Framework references"));
    opened.push((PLAIN_RULE, path, line, Vec::new()));

    // The export: each opened site's All problems cell holds exactly the lines the pane showed.
    let zip_bytes = export_zip(&stack);
    let rows = workbook_sheet_rows(&zip_bytes, "All problems");
    for (rule, path, line, lines) in &opened {
        let cell = exported_cell(&rows, rule, path, *line);
        assert_eq!(&cell, &lines.join("\n"), "{rule} at {path}:{line}");
    }
    // Every line the pane showed passes the wording contract and the client text style.
    for text in opened
        .iter()
        .flat_map(|o| o.3.iter())
        .chain(std::iter::once(&DISCLAIMER.to_string()))
    {
        let problems = camerata_server::framework_refs::app_text_problems(text);
        assert!(problems.is_empty(), "{text:?}: {problems:?}");
    }

    stack.assert_shell_counts(&clean);
    stack.assert_no_model_calls();
}
