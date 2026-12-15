//! #1193, step A9 (in part): after a real inspection the release gate holds the rows the run
//! could not clear alone, and the operator rules on each in the tree until the gate is clear and
//! **Export product** shows.
//!
//! This click-through fails today (the issue named in the PR): a held row that carries another
//! rule opens a place question that writes no record and cannot be committed, and the held row
//! can be decided nowhere else in the tree, so the export stays blocked. It lives in its own file,
//! and its own commit, so the other click-throughs of the step land green.

use serde_json::Value;

use crate::full_app::INSPECTION;
use crate::support::{get_json, js_str, Seed, Stack};
use crate::token;

/// The clean seed, ready for an inspection started by a click.
const CLEAN_INSPECT: Seed = Seed::Clean.then(crate::support::ready_to_inspect);

/// Open the tree down to `node` (its category, rule and sub-group, from the tree the server
/// lists), opening only what is shut.
fn open_to(stack: &Stack, nodes: &[Value], node: &str) {
    let mut chain = vec![node.to_string()];
    while let Some(parent) = nodes
        .iter()
        .find(|n| n["id"] == chain.last().unwrap().as_str())
        .and_then(|n| n["parent"].as_str())
    {
        chain.push(parent.to_string());
    }
    chain.reverse();
    for id in chain {
        let chevron = format!(".tree-node[data-node=\"{}\"] .tree-chevron", token(&id));
        stack.wait_for(
            &format!("the node {id}"),
            &format!("!!document.querySelector({})", js_str(&chevron)),
        );
        if !stack.js_bool(&format!(
            "document.querySelector({}).getAttribute('aria-expanded') === 'true'",
            js_str(&chevron)
        )) {
            stack.click(&chevron, "");
        }
    }
}

#[test]
fn every_row_the_gate_holds_after_a_run_can_be_decided_in_the_tree_so_the_export_clears() {
    let stack = Stack::open_app(CLEAN_INSPECT);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    stack.inspect_with_limit("50");
    stack.start_and_finish();
    let held = stack.gate_held();
    assert!(
        !held.is_empty(),
        "the run leaves rows for the operator to decide"
    );
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.wait_for(
        "the review to load",
        "!T.has('.review-shell', 'Loading the')",
    );

    // The operator rules on each held row in the tree, by name, and the gate clears.
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.wait_for(
        "the review to load",
        "!T.has('.review-shell', 'Loading the')",
    );
    // A row that shares its place with another rule asks one question first (what the ruling
    // covers); a held rule is left out of it and is decided alone on its own row. So the loop
    // takes the first row the gate still holds each time, and the gate must shrink each time.
    let mut remaining = held.len();
    let mut guard = 0;
    while let Some(row) = stack.gate_held().first().cloned() {
        guard += 1;
        assert!(guard <= held.len() * 2, "the gate is not clearing: {row}");
        let tree = get_json(&format!("{}/review/tree", stack.api));
        let nodes = tree["nodes"].as_array().expect("nodes").clone();
        let node = row["node_id"]
            .as_str()
            .expect("the held row names its node");
        open_to(&stack, &nodes, node);
        let place = format!("{}:{}", row["path"].as_str().unwrap(), row["line"]);
        stack.wait_for("the sub-group's sites", "T.count('.site-row') > 0");
        stack.click(".site-row .col-loc", &place);
        stack.wait_for(
            "the detail pane",
            &format!(
                "T.has('.site-detail .site-detail-where', {})",
                js_str(&place)
            ),
        );
        let shares_its_place = stack.js_bool("T.has('.site-detail', 'Also matches at this place')");
        stack.click("#site-detail-decide-confirmed", "Confirmed");
        if shares_its_place {
            stack.wait_for(
                "the place question",
                "T.count('.queue-reason-prompt') === 1",
            );
            assert!(
                !stack.js_bool("document.querySelector('.queue-prompt-commit').disabled"),
                "the place question for {place} cannot be committed, so the row stays held: {}",
                stack.text(".queue-reason-prompt")
            );
            stack.type_into(
                ".queue-reason-prompt .queue-reason-input",
                "",
                "the credential literal is a real one and is rotated",
            );
            stack.click(".queue-reason-prompt .queue-prompt-commit", "");
        }
        let start = std::time::Instant::now();
        while stack.gate_held().len() >= remaining {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(20),
                "deciding {place} did not release a row; the gate still holds {}",
                stack.gate_held().len()
            );
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        remaining = stack.gate_held().len();
        // Shut the sub-group again so the next place is not one of two with the same name.
        let chevron = format!(".tree-node[data-node=\"{}\"] .tree-chevron", token(node));
        stack.click(&chevron, "");
    }
    stack.wait_for(
        "the gate to clear",
        "T.count('.export-clear .btn-run') === 1 && T.count('.export-blocked') === 0",
    );
    assert!(
        stack.gate_held().is_empty(),
        "the server agrees the gate is clear"
    );

    assert!(
        stack.js_bool("T.count('.export-clear .btn-run') === 1"),
        "Export product is offered once the gate is clear"
    );
    stack.assert_no_model_calls();
}
