//! #333: a closing ruling at a place, clicked through in the real app (review round 2, item 4).
//!
//! The clean seed's one place is `src/api/profile.rs:33`: SEC-AUTHZ-4 (Medium, `auth-05`) heads
//! it and carries SEC-NO-HARDCODED-SECRETS-1 (Low, `sec-07`).

use serde_json::Value;

use super::support::{self, Seed, Stack};
use super::{export_zip, node_path_of, open_subgroup, token, Model};

/// The place's two rows as the seed holds them: (carrier, carried, "path:line").
fn the_place(model: &Model) -> (Value, Value, String) {
    let carrier = model.site("auth-05").clone();
    let carried = model.site("sec-07").clone();
    let place = format!(
        "{}:{}",
        carrier["path"].as_str().unwrap(),
        carrier["line"].as_u64().unwrap()
    );
    (carrier, carried, place)
}

/// Open the carrier's pane in the tree and start a False positive on it: the place prompt opens.
fn start_a_false_positive_on_the_carrier(stack: &Stack, carrier: &Value, place: &str) {
    open_the_rule_of(stack, carrier);
    stack.click(".site-row .col-loc", place);
    stack.wait_for(
        "the pane of the carrier",
        "T.has('.site-detail .site-detail-label', 'Also matches at this place')",
    );
    stack.click(".site-detail-actions .pane-dispose", "False positive");
    stack.wait_for("the place prompt", "T.count('.batch-sentence') === 1");
}

/// Open the sub-group of `site`'s rule in the tree (its category, rule and sub-group). Returns the
/// sub-group's node id.
fn open_the_rule_of(stack: &Stack, site: &Value) -> String {
    let (path, line) = (
        site["path"].as_str().unwrap(),
        site["line"].as_u64().unwrap(),
    );
    let (cat, rule_node, sub, rows) =
        node_path_of(stack, site["rule_id"].as_str().unwrap(), path, line);
    open_subgroup(stack, &cat, &rule_node, &sub, rows);
    sub
}

/// The tree's row of `site`'s rule at the place, its sub-group open: whether it is drawn as
/// carried, and what its "+N also match" chip and Decision cell say.
fn row_of_rule(stack: &Stack, sub: &str, place: &str) -> (bool, String, String) {
    let row = format!(
        "[...document.querySelectorAll('.site-row')].find(r => \
         r.querySelector('.site-loc[data-node=\"{}\"]') && \
         (r.querySelector('.col-loc')||{{textContent:''}}).textContent.includes({}))",
        token(sub),
        support::js_str(place)
    );
    stack.wait_for("the rule's row at the place", &format!("!!({row})"));
    let carried = stack.js_bool(&format!("({row}).classList.contains('row-carried')"));
    let chip = stack.js_string(&format!(
        "(({row}).querySelector('.mark-also')||{{textContent:''}}).textContent"
    ));
    let decision = stack.js_string(&format!(
        "(({row}).querySelector('.col-dec')||{{textContent:''}}).textContent"
    ));
    (carried, chip, decision)
}

/// The latest place record in the decisions store.
fn last_place_record(stack: &Stack) -> Value {
    let decisions = stack.store("decisions");
    decisions["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|d| {
            d["scope"]["node"]
                .as_str()
                .is_some_and(|n| n.starts_with("place:"))
        })
        .cloned()
        .expect("a place record")
}

/// "Only this rule here": the question is asked, the carrier alone is ruled out, the carried rule
/// is promoted to head the place, and the tree says so before and after a reload. The gate accepts
/// the package, and its decisions file names the row the ruling was made at.
#[test]
fn a_false_positive_on_the_carrier_rules_out_only_its_rule_and_promotes_the_next() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    let mut expected = model.clean_strip();
    let (carrier, carried, place) = the_place(&model);
    let carrier_rule = carrier["rule_id"].as_str().unwrap();
    let carried_rule = carried["rule_id"].as_str().unwrap();

    start_a_false_positive_on_the_carrier(&stack, &carrier, &place);
    // The one question, "only this rule" picked first, and the whole place offered (Medium).
    assert_eq!(
        stack.js("T.count('[data-test=ruling-question]')"),
        1,
        "the ruling question is asked"
    );
    assert!(stack
        .text("[data-test=ruling-question] legend")
        .contains("What are you ruling out?"));
    assert!(stack.js_bool("document.querySelector('[data-test=ruling-this-rule]').checked"));
    assert_eq!(stack.js("T.count('[data-test=ruling-whole-place]')"), 1);
    let sentence = stack.text(".batch-sentence");
    assert!(
        sentence.contains(&format!(
            "This writes 1 rule record at this place: {carrier_rule}"
        )) && sentence.contains(&format!(
            "Still open, each as a problem of its own: {carried_rule}"
        )),
        "{sentence}"
    );
    let reason = "the caller is checked one layer up";
    stack.type_into(".queue-reason-prompt .queue-reason-input", "", reason);
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    expected.shift(None, "false_positive");
    stack.assert_shell_counts(&expected);

    let node = last_place_record(&stack);
    assert_eq!(node["ruling_scope"], "this_rule", "{node}");
    assert_eq!(
        node["applies_to"].as_array().unwrap().len(),
        1,
        "only the carrier's rule: {node}"
    );

    // The promoted head: the carried rule now heads the place (it is drawn as no one's carried
    // row) and is still open.
    let check_the_promoted_row = |when: &str, sub: &str| {
        let (was_carried, _, decision) = row_of_rule(&stack, sub, &place);
        assert!(
            !was_carried,
            "{when}: the promoted rule heads its place, it is not carried"
        );
        assert!(
            !decision.contains("False positive"),
            "{when}: the promoted rule is still open: {decision}"
        );
    };
    let carried_sub = open_the_rule_of(&stack, &carried);
    check_the_promoted_row("after the ruling", &carried_sub);

    // After a reload the tree reads the same from the server: the promoted rule heads the place,
    // and the ruled-out carrier carries nothing.
    stack.reload();
    let carrier_sub = open_the_rule_of(&stack, &carrier);
    let carried_sub = open_the_rule_of(&stack, &carried);
    check_the_promoted_row("after a reload", &carried_sub);
    let (_, chip, decision) = row_of_rule(&stack, &carrier_sub, &place);
    assert_eq!(chip, "", "the ruled-out carrier carries nothing");
    assert!(decision.contains("False positive"), "{decision}");

    // The gate accepts the package; the decisions file names the row the ruling was made at.
    let zip_bytes = export_zip(&stack);
    let decisions = zip_json(&zip_bytes, "json/decisions.json");
    let record = decisions["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["scope"] == "node" && d["ruling_scope"] == "this_rule")
        .cloned()
        .expect("the place record in the package");
    let carrier_site = site_id_in(&zip_bytes, carrier_rule, &place);
    assert_eq!(record["carrier"], carrier_site, "{record}");
    stack.assert_no_model_calls();
}

/// "Nothing is wrong at this place, for any rule": both rules close with one ruling, and the tree
/// reads both as ruled out after a reload. The gate accepts the package.
#[test]
fn the_whole_place_pick_closes_every_rule_at_a_medium_place() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    let mut expected = model.clean_strip();
    let (carrier, carried, place) = the_place(&model);
    let carrier_rule = carrier["rule_id"].as_str().unwrap();
    let carried_rule = carried["rule_id"].as_str().unwrap();

    start_a_false_positive_on_the_carrier(&stack, &carrier, &place);
    stack.click("[data-test=ruling-whole-place]", "");
    stack.wait_for(
        "the whole-place plan",
        "T.has('.batch-sentence', 'This writes 2 rule records at this place')",
    );
    let sentence = stack.text(".batch-sentence");
    assert!(
        sentence.contains(carrier_rule) && sentence.contains(carried_rule),
        "{sentence}"
    );
    // The label is drawn in capitals (`text-transform`), which `innerText` reads as drawn.
    assert!(stack
        .page_text()
        .to_lowercase()
        .contains("why is this code not a problem at all?"));
    let reason = "the whole handler is test scaffolding";
    stack.type_into(".queue-reason-prompt .queue-reason-input", "", reason);
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    expected.shift(None, "false_positive");
    expected.shift(None, "false_positive");
    stack.assert_shell_counts(&expected);

    let node = last_place_record(&stack);
    assert_eq!(node["ruling_scope"], "whole_place", "{node}");
    assert_eq!(node["applies_to"].as_array().unwrap().len(), 2, "{node}");

    stack.reload();
    let subs = [
        open_the_rule_of(&stack, &carrier),
        open_the_rule_of(&stack, &carried),
    ];
    for (site, sub) in [&carrier, &carried].into_iter().zip(&subs) {
        let (_, _, decision) = row_of_rule(&stack, sub, &place);
        assert!(
            decision.contains("False positive"),
            "after a reload, {}: {decision}",
            site["rule_id"]
        );
    }

    let zip_bytes = export_zip(&stack);
    let decisions = zip_json(&zip_bytes, "json/decisions.json");
    let record = decisions["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["scope"] == "node" && d["ruling_scope"] == "whole_place")
        .cloned()
        .expect("the place record in the package");
    assert_eq!(
        record["carrier"],
        site_id_in(&zip_bytes, carrier_rule, &place),
        "{record}"
    );
    stack.assert_no_model_calls();
}

/// A JSON file of the export zip.
fn zip_json(zip_bytes: &[u8], name: &str) -> Value {
    use std::io::Read;
    let mut outer = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).unwrap();
    let mut data = String::new();
    outer
        .by_name(name)
        .unwrap_or_else(|e| panic!("{name} is in the package: {e}"))
        .read_to_string(&mut data)
        .unwrap();
    serde_json::from_str(&data).unwrap()
}

/// The package's site id of the row of `rule` at `place` ("path:line"), from its rows or its
/// false positives.
fn site_id_in(zip_bytes: &[u8], rule: &str, place: &str) -> String {
    let rows_of = |v: Value| -> Vec<Value> {
        match v {
            Value::Array(rows) => rows,
            other => other["findings"].as_array().cloned().unwrap_or_default(),
        }
    };
    rows_of(zip_json(zip_bytes, "json/inspection.json"))
        .into_iter()
        .chain(rows_of(zip_json(zip_bytes, "json/false-positives.json")))
        .find(|r| {
            r["rule_id"] == rule
                && format!("{}:{}", r["path"].as_str().unwrap_or(""), r["line"]) == place
        })
        .and_then(|r| r["site_id"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("the package has no row of {rule} at {place}"))
}
