//! #1193, step A9 (in part): after a real inspection the release gate holds the rows the run
//! could not clear alone, and the operator rules on each in the tree until the gate is clear and
//! **Export product** shows.
//!
//! A held row that shares its place with another rule opens the place question when it is
//! Confirmed (#1200, fixed by PR 1209). The question names the held rule, takes a typed reason and
//! commits, and the gate shrinks by that row. [`clear_the_gate_in_the_tree`] is that loop; the
//! export click-through reuses it to get to a clear gate the way the operator does.

use serde_json::Value;

use crate::full_app::INSPECTION;
use crate::node_chevron;
use crate::support::{get_json, js_str, Seed, Stack};

/// The clean seed, ready for an inspection started by a click.
const CLEAN_INSPECT: Seed = Seed::Clean.then(crate::support::ready_to_inspect);

/// Open the tree down to `node` (its category, rule and sub-group, from the tree the server
/// lists), opening only what is shut.
pub(super) fn open_to(stack: &Stack, nodes: &[Value], node: &str) {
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
        let chevron = node_chevron(&id);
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

/// Whether the server lists other rules under the row at `place` in `node`: what its detail shows as
/// "Also matches at this place".
fn carries_other_rules(stack: &Stack, node: &str, place: &str) -> bool {
    let page = get_json(&format!("{}/review/sites?node={node}&limit=500", stack.api));
    let row = page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| format!("{}:{}", r["path"].as_str().unwrap(), r["line"]) == place)
        .unwrap_or_else(|| panic!("{node} lists {place}"));
    row["carries"].as_array().is_some_and(|c| !c.is_empty())
}

/// What the Export panel says it holds: the number in "N held rows need a decision", 0 once the
/// panel is not blocked.
const BANNER_HELD: &str =
    r"(m => m ? +m[1] : 0)(/(\d+) held rows? needs? a decision/.exec(T.text('.export-blocked')))";

/// Open Review and decide every row the release gate holds, in the tree, as the operator does:
/// find the row, open its detail, press Confirmed, answer the place question when its place is
/// shared (it names the held rule and takes a typed reason) and wait for the Export panel to say
/// one row fewer is held. The loop ends when the gate is clear and **Export product** shows.
///
/// The run must have finished and left rows held.
pub fn clear_the_gate_in_the_tree(stack: &Stack) {
    stack.open_review();
    stack.wait_for(
        "the review to load",
        "!T.has('.review-shell', 'Loading the')",
    );
    stack.wait_for(
        "the Export panel to say what it holds",
        &format!("{BANNER_HELD} > 0"),
    );
    let mut remaining = stack.js(BANNER_HELD).as_u64().expect("a held count");
    let held_at_first = remaining;
    // A row that shares its place with another rule asks one question first (what the ruling
    // covers). The loop takes the first row the gate still holds each time, and the panel's count
    // must fall each time.
    let mut guard = 0u64;
    while let Some(row) = stack.gate_held().first().cloned() {
        guard += 1;
        assert!(
            guard <= held_at_first * 2,
            "the gate is not clearing: {row}"
        );
        let tree = get_json(&format!("{}/review/tree", stack.api));
        let nodes = tree["nodes"].as_array().expect("nodes").clone();
        let node = row["node_id"]
            .as_str()
            .expect("the held row names its node");
        let place = format!("{}:{}", row["path"].as_str().unwrap(), row["line"]);
        let shares_its_place = carries_other_rules(stack, node, &place);
        open_to(stack, &nodes, node);
        stack.wait_for("the sub-group's sites", "T.count('.site-row') > 0");
        stack.open_site_detail(&place);
        stack.wait_reads(
            &format!("the detail of {place} to say whether it shares its place"),
            "T.has('.site-detail', 'Also matches at this place')",
            shares_its_place,
        );
        stack.click("#site-detail-decide-confirmed", "Confirmed");
        if shares_its_place {
            stack.wait_for(
                "the place question",
                "T.count('.queue-reason-prompt') === 1",
            );
            let question = stack.text(".queue-reason-prompt");
            assert!(
                !question.contains("writes no rule records"),
                "the place question for {place} writes nothing: {question}"
            );
            assert!(
                question.contains(
                    row["rule_id"]
                        .as_str()
                        .expect("the held row names its rule")
                ),
                "the place question for {place} does not name the held rule: {question}"
            );
            stack.enter(
                ".queue-reason-prompt .queue-reason-input",
                "the credential literal is a real one and is rotated",
            );
            stack.wait_for(
                "the question to be committable",
                "!document.querySelector('.queue-prompt-commit').disabled",
            );
            stack.read_the_plan();
            stack.click(".queue-reason-prompt .queue-prompt-commit", "");
        }
        stack.wait_for_reporting(
            &format!("deciding {place} to release a row"),
            &format!("{BANNER_HELD} < {remaining}"),
            |s| format!("\nthe gate still holds {} rows", s.gate_held().len()),
        );
        remaining = stack.js(BANNER_HELD).as_u64().expect("a held count");
        if remaining > 0 {
            // Shut the sub-group again so the next place is not one of two with the same name.
            let chevron = node_chevron(node);
            stack.click(&chevron, "");
        }
    }
    stack.wait_for(
        "the gate to clear",
        "T.count('.export-clear .btn-run') === 1 && T.count('.export-blocked') === 0",
    );
    assert!(
        stack.gate_held().is_empty(),
        "the server agrees the gate is clear"
    );
}

#[test]
fn every_row_the_gate_holds_after_a_run_can_be_decided_in_the_tree_so_the_export_clears() {
    let stack = Stack::open_app(CLEAN_INSPECT);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    stack.inspect_with_limit("50");
    stack.start_and_finish();
    assert!(
        !stack.gate_held().is_empty(),
        "the run leaves rows for the operator to decide"
    );

    clear_the_gate_in_the_tree(&stack);

    assert!(
        stack.js_bool("T.count('.export-clear .btn-run') === 1"),
        "Export product is offered once the gate is clear"
    );
    stack.assert_no_model_calls();
}
