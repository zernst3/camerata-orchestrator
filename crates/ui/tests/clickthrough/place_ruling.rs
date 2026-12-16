//! #333: a closing ruling at a place, clicked through in the real app (review round 2, item 4).
//!
//! The clean seed's one place is `src/api/profile.rs:33`: SEC-AUTHZ-4 (Medium, `auth-05`) heads
//! it and carries SEC-NO-HARDCODED-SECRETS-1 (Low, `sec-07`).

use serde_json::{json, Value};

use super::support::{self, Seed, SeededProject, Stack};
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
        "[...document.querySelectorAll('.site-row[data-node=\"{}\"]')].find(r => \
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

// ── #1200: Confirmed on a held carrier that carries a merged duplicate ─────────────────────

#[allow(non_upper_case_globals)]
impl Seed {
    /// The clean client engagement, with the place's carrier (`auth-05`) rated Critical and
    /// held (an Engine Check No with no ruling since): the gate needs a ruling on it by name.
    pub const HeldCarrier: Seed = Seed::variant("clean").then(make_the_carrier_critical);
    /// The same, with the carrier left at its own Medium severity: held by the Engine Check
    /// only, so the server does not keep it out of a place decision as a critical row.
    pub const HeldMediumCarrier: Seed = Seed::variant("clean").then(hold_the_medium_carrier);
    /// The Medium held carrier with a third rule added at its place, and the place's Low rule
    /// already decided by name: the place decision has one rule to write, one that kept its own
    /// decision and the held head.
    pub const HeldHeadWithKeptRow: Seed = Seed::variant("clean").then(a_kept_row_beside_the_head);
    /// The issue's own case: a place with two critical rules, both held with no decision.
    pub const TwoCriticalPlace: Seed = Seed::variant("clean").then(add_two_critical_rules);
}

/// The snippet of the profile route, which the place's rows quote.
const PROFILE_SNIPPET: &str = "db.update_profile(body.user_id, body.fields).await?;";

fn add_finding(project: &SeededProject, rule: &str, line: u64, severity: &str) {
    let id = project.project;
    let added = project.post(
        &format!("/api/projects/{id}/added-findings"),
        &json!({
            "repo": "acme/portal",
            "path": "src/api/profile.rs",
            "line": line,
            "rule_id": rule,
            "severity": severity,
            "snippet": PROFILE_SNIPPET,
            "headline": format!("{rule} also matches the profile update"),
            "detail": "Added for the click-through: the same call breaks this rule too.",
            "kind": { "kind": "defect" },
            "reason": "the click-through needs a second rule at the place",
            "by": "zach"
        }),
    );
    assert!(added["key"].is_string(), "{added}");
}

fn a_kept_row_beside_the_head(project: &SeededProject) {
    hold_the_carrier(project, false);
    let id = project.project;
    add_finding(project, "SEC-NO-RAW-SQL-CONCAT-1", 33, "low");
    let model = Model::load();
    let (_, carried, _) = the_place(&model);
    let key = key_of_row(
        project.api,
        carried["rule_id"].as_str().unwrap(),
        carried["path"].as_str().unwrap(),
        carried["line"].as_u64().unwrap(),
    );
    let decided = project.post(
        &format!("/api/projects/{id}/decisions"),
        &json!({
            "scope": "site",
            "key": key,
            "state": "confirmed",
            "reason": "the seed is a placeholder but the call is real",
            "decided_by": "zach"
        }),
    );
    assert!(decided["decision"].is_object(), "{decided}");
}

fn add_two_critical_rules(project: &SeededProject) {
    let id = project.project;
    let answer = project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": true }),
    );
    assert_eq!(answer["project"]["client_engagement"], true, "{answer}");
    add_finding(project, "SEC-NO-RAW-SQL-CONCAT-1", 34, "critical");
    add_finding(project, "SEC-NO-HARDCODED-SECRETS-1", 34, "critical");
}

fn make_the_carrier_critical(project: &SeededProject) {
    hold_the_carrier(project, true);
}

fn hold_the_medium_carrier(project: &SeededProject) {
    hold_the_carrier(project, false);
}

/// The site key of the row of `rule` at `path:line`, from the review's own pages.
fn key_of_row(api: &str, rule: &str, path: &str, line: u64) -> String {
    let tree = support::get_json(&format!("{api}/review/tree"));
    let rule_node = format!("rule:{rule}");
    for sub in tree["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter(|n| n["parent"] == rule_node.as_str())
    {
        let id = sub["id"].as_str().unwrap();
        let page = support::get_json(&format!("{api}/review/sites?node={id}&limit=500"));
        if let Some(row) = page["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["path"] == path && r["line"] == line)
        {
            return row["site_key"].as_str().unwrap().to_string();
        }
    }
    panic!("no row of {rule} at {path}:{line}");
}

fn hold_the_carrier(project: &SeededProject, critical: bool) {
    let id = project.project;
    let answer = project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": true }),
    );
    assert_eq!(answer["project"]["client_engagement"], true, "{answer}");
    let model = Model::load();
    let (carrier, _, _) = the_place(&model);
    let key = key_of_row(
        project.api,
        carrier["rule_id"].as_str().unwrap(),
        carrier["path"].as_str().unwrap(),
        carrier["line"].as_u64().unwrap(),
    );
    if critical {
        let edited = project.post(
            &format!("/api/projects/{id}/edits"),
            &json!({
                "key": key,
                "field": "severity",
                "new": "critical",
                "reason": "the missing owner check reaches every profile",
                "by": "zach"
            }),
        );
        assert!(edited.is_object(), "{edited}");
    }
    // A severity edit is a decision of its own, so the carrier is held by the Engine Check
    // instead: its card is answered No with no correction, which the gate holds until the row is
    // ruled on.
    let encoded: String = key.bytes().map(|b| format!("%{b:02X}")).collect();
    project.post(
        &format!("/api/projects/{id}/review/engine-check/{encoded}"),
        &json!({ "right": false, "wrong": "not_a_real_issue", "by": "zach" }),
    );
}

/// #1200, the issue's steps 2 to 4: the held critical carrier takes a merged duplicate, then
/// Confirmed on the carrier writes its own ruling. Held drops to 0 and Export is no longer
/// blocked by that row.
#[test]
fn confirmed_on_a_held_carrier_that_carries_a_merged_duplicate_writes_its_own_ruling() {
    let model = Model::load();
    let stack = Stack::open(Seed::HeldCarrier);
    let (carrier, carried, place) = the_place(&model);
    assert_eq!(stack.strip().held, 1, "the critical carrier is held");
    assert_eq!(stack.gate_held().len(), 1, "the gate holds it");

    // Step 2: merge the duplicate (the carried rule at the place) into the carrier.
    // The merge candidates are the rows loaded in the tree: open the carrier's group first.
    let carrier_sub = open_the_rule_of(&stack, &carrier);
    let carried_sub = open_the_rule_of(&stack, &carried);
    stack.js(&format!(
        "[...document.querySelectorAll('.site-row[data-node=\"{}\"] .col-loc')].find(e => \
         e.textContent.includes({})).click()",
        token(&carried_sub),
        support::js_str(&place)
    ));
    stack.wait_for(
        "the pane of the duplicate",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&place)
        ),
    );
    stack.click(".site-detail-merge", "");
    stack.wait_for("the merge form", "T.count('.site-detail-merge-form') === 1");
    stack.type_into(".site-detail-merge-form .site-detail-input", "", &place);
    stack.click(".site-detail-candidate", &place);
    stack.wait_for("the pick", "T.count('.site-detail-candidate.picked') === 1");
    stack.type_into(
        ".site-detail-merge-form .queue-reason-input",
        "",
        "the same owner check",
    );
    stack.click(".site-detail-merge-form .queue-prompt-commit", "");
    stack.wait_for(
        "the merge on the row",
        "T.has('.site-row .col-dec', 'Merged into')",
    );

    // Step 3: the carrier, still held, shows the chip; Confirmed opens the place prompt.
    let (_, chip, _) = row_of_rule(&stack, &carrier_sub, &place);
    assert!(chip.contains("also match"), "{chip}");
    stack.js(&format!(
        "[...document.querySelectorAll('.site-row[data-node=\"{}\"] .col-loc')].find(e => \
         e.textContent.includes({})).click()",
        token(&carrier_sub),
        support::js_str(&place)
    ));
    stack.wait_for(
        "the pane of the carrier",
        "T.has('.site-detail .site-detail-label', 'Also matches at this place')",
    );
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("the place prompt", "T.count('.batch-sentence') === 1");

    // Step 4: the prompt says what will happen, a ruling on the carrier by name; a reason commits.
    let sentence = stack.text(".batch-sentence");
    assert!(
        !sentence.contains("writes no rule records") && sentence.contains("by name"),
        "{sentence}"
    );
    stack.type_into(
        ".queue-reason-prompt .queue-reason-input",
        "",
        "a real missing owner check",
    );
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");

    // One decision, on the carrier row by name; nothing is held and the export is on offer.
    stack.wait_for(
        "the export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    assert_eq!(stack.js("T.count('.export-blocked')").as_u64(), Some(0));
    assert_eq!(stack.strip().held, 0, "{:?}", stack.strip());
    assert!(stack.gate_held().is_empty());
    let decisions = stack.store("decisions");
    let confirmed: Vec<&Value> = decisions["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["state"] == "confirmed" && d["reason"] == "a real missing owner check")
        .collect();
    assert_eq!(confirmed.len(), 1, "{decisions}");
    assert_eq!(confirmed[0]["scope"], "site", "{}", confirmed[0]);
    stack.assert_no_model_calls();
}

/// The live (not revoked) records of `state` in the decisions store.
fn live_records(stack: &Stack, state: &str) -> Vec<Value> {
    stack.store("decisions")["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["state"] == state && d["revoked_at"].is_null())
        .cloned()
        .collect()
}

/// How many live Confirmed records are by name (site scope) and at a place.
fn confirmed_counts(stack: &Stack) -> (usize, usize) {
    let live = live_records(stack, "confirmed");
    let at_place = |d: &Value| {
        d["scope"]["node"]
            .as_str()
            .is_some_and(|n| n.starts_with("place:"))
    };
    (
        live.iter().filter(|d| d["scope"] == "site").count(),
        live.iter().filter(|d| at_place(d)).count(),
    )
}

/// Open the carrier's pane in the tree, press Confirmed, and wait for the place prompt.
fn press_confirmed_on_the_carrier(stack: &Stack, carrier: &Value, place: &str) {
    open_the_rule_of(stack, carrier);
    stack.click(".site-row .col-loc", place);
    stack.wait_for(
        "the pane of the carrier",
        "T.has('.site-detail .site-detail-label', 'Also matches at this place')",
    );
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("the place prompt", "T.count('.batch-sentence') === 1");
}

/// #1200 review: a held critical head with a ticked open rule at its place. Confirmed writes TWO
/// records (the open rule at the place and the head by name), the undo bar counts both, no
/// "Apply to them too" offer appears, and Undo takes both back.
#[test]
fn confirmed_on_a_held_head_with_an_open_rule_writes_two_records_and_undo_takes_back_both() {
    let model = Model::load();
    let stack = Stack::open(Seed::HeldCarrier);
    let (carrier, carried, place) = the_place(&model);
    assert_eq!(stack.strip().held, 1);
    let (site_before, place_before) = confirmed_counts(&stack);
    press_confirmed_on_the_carrier(&stack, &carrier, &place);
    let sentence = stack.text(".batch-sentence");
    assert!(
        sentence.contains(carried["rule_id"].as_str().unwrap())
            && sentence.contains(&format!(
                "It also writes a ruling on {} (critical, defect) by name, the ruling its hold needs.",
                carrier["rule_id"].as_str().unwrap()
            )),
        "{sentence}"
    );
    stack.type_into(
        ".queue-reason-prompt .queue-reason-input",
        "",
        "a real missing owner check",
    );
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    stack.wait_for(
        "the export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    stack.wait_for(
        "the held count to clear",
        "!/Held [1-9]/.test(T.text('.review-strip'))",
    );
    assert_eq!(stack.strip().held, 0);

    // Two live records: the head by name, and the place record for the open rule.
    let (site_after, place_after) = confirmed_counts(&stack);
    assert_eq!(
        (site_after - site_before, place_after - place_before),
        (2, 1),
        "the head by name and the open rule's own per-site record, under one place record"
    );
    assert!(
        stack.text(".tree-undo-dock").contains("2 rows confirmed."),
        "{}",
        stack.text(".tree-undo-dock")
    );
    assert_eq!(stack.js("T.count('#tree-apply-kept')").as_u64(), Some(0));

    // Undo takes back both records and the head is held again.
    stack.click(".tree-undo-dock .pane-undo-btn", "Undo");
    stack.wait_for("the undone dock", "T.has('.tree-undo-dock', 'Undone.')");
    stack.wait_for(
        "the head held again",
        "/Held 1/.test(T.text('.review-strip'))",
    );
    assert_eq!(confirmed_counts(&stack), (site_before, place_before));
    stack.assert_no_model_calls();
}

/// #1200 review: a NON-critical head held only by the Engine Check, ruled on by name, shows no
/// stray "Apply to them too" offer for the row just ruled on.
#[test]
fn confirmed_on_a_non_critical_held_head_shows_no_apply_to_them_too_offer() {
    let model = Model::load();
    let stack = Stack::open(Seed::HeldMediumCarrier);
    let (carrier, _, place) = the_place(&model);
    assert_eq!(stack.strip().held, 1);
    press_confirmed_on_the_carrier(&stack, &carrier, &place);
    stack.type_into(
        ".queue-reason-prompt .queue-reason-input",
        "",
        "a real missing owner check",
    );
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    stack.wait_for(
        "the export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    stack.wait_for(
        "the held count to clear",
        "!/Held [1-9]/.test(T.text('.review-strip'))",
    );
    assert_eq!(stack.strip().held, 0);
    assert_eq!(
        stack.js("T.count('#tree-apply-kept')").as_u64(),
        Some(0),
        "{} || {}",
        stack.text(".tree-undo-dock"),
        stack.store("decisions")
    );
    assert!(!stack.page_text().contains("Apply to them too"));
    stack.assert_no_model_calls();
}

/// #1200 review: the place has a third rule, and the Low rule was already decided by name. The
/// place decision writes the open rule and the head by name; the server lists the head and the
/// kept row as kept, and its apply action would write on both. No offer is made, and the head's
/// own named record is never replaced.
#[test]
fn confirmed_on_a_held_head_beside_a_kept_row_offers_nothing_and_keeps_the_named_record() {
    let model = Model::load();
    let stack = Stack::open(Seed::HeldHeadWithKeptRow);
    let (carrier, _, place) = the_place(&model);
    let head_key = key_of_row(
        &stack.api,
        carrier["rule_id"].as_str().unwrap(),
        carrier["path"].as_str().unwrap(),
        carrier["line"].as_u64().unwrap(),
    );
    press_confirmed_on_the_carrier(&stack, &carrier, &place);
    let typed = "a real missing owner check";
    stack.type_into(".queue-reason-prompt .queue-reason-input", "", typed);
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    stack.wait_for(
        "the export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    assert!(stack.gate_held().is_empty());
    assert_eq!(
        stack.js("T.count('#tree-apply-kept')").as_u64(),
        Some(0),
        "no Apply to them too offer: {}",
        stack.page_text()
    );
    assert!(!stack.page_text().contains("Apply to them too"));
    let mine: Vec<Value> = live_records(&stack, "confirmed")
        .into_iter()
        .filter(|d| d["key"] == head_key.as_str())
        .collect();
    assert_eq!(mine.len(), 1, "{mine:?}");
    assert_eq!(mine[0]["reason"], typed);
    assert!(mine[0]["replaces"].is_null(), "{}", mine[0]);
    stack.assert_no_model_calls();
}

/// #1200's own case: one place with two critical rules, both held with no decision. Confirmed on
/// the head writes its ruling by name (the other row is held too and waits for its own), Undo
/// takes it back, and after both rows are Confirmed the export is clear.
#[test]
fn confirmed_on_a_place_with_two_held_critical_rules_works_row_by_row_and_undoes() {
    let stack = Stack::open(Seed::TwoCriticalPlace);
    let place = "src/api/profile.rs:34";
    let rules = ["SEC-NO-RAW-SQL-CONCAT-1", "SEC-NO-HARDCODED-SECRETS-1"];
    let site = |rule: &str| json!({ "rule_id": rule, "path": "src/api/profile.rs", "line": 34 });
    assert_eq!(stack.gate_held().len(), 2, "both rules are held");
    let base = live_records(&stack, "confirmed").len();
    let keys_of = |stack: &Stack| -> std::collections::BTreeSet<String> {
        live_records(stack, "confirmed")
            .iter()
            .map(|d| d["key"].as_str().unwrap_or("").to_string())
            .collect()
    };
    let base_keys = keys_of(&stack);

    // The head is the rule whose row is not drawn as carried.
    let subs: Vec<(String, String)> = rules
        .iter()
        .map(|r| (r.to_string(), open_the_rule_of(&stack, &site(r))))
        .collect();
    let (head_rule, head_sub) = subs
        .iter()
        .find(|(_, sub)| !row_of_rule(&stack, sub, place).0)
        .cloned()
        .expect("one rule heads the place");
    let (other_rule, other_sub) = subs.iter().find(|(r, _)| *r != head_rule).cloned().unwrap();
    let click_row = |sub: &str| {
        stack.js(&format!(
            "[...document.querySelectorAll('.site-row[data-node=\"{}\"] .col-loc')].find(e => \
             e.textContent.includes({})).click()",
            token(sub),
            support::js_str(place)
        ));
    };

    // Confirmed on the head, then Undo: nothing is left.
    click_row(&head_sub);
    stack.wait_for(
        "the pane of the head",
        "T.has('.site-detail .site-detail-label', 'Also matches at this place')",
    );
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("the place prompt", "T.count('.batch-sentence') === 1");
    let sentence = stack.text(".batch-sentence");
    assert!(
        !sentence.contains("writes no rule records") && sentence.contains("by name"),
        "{sentence}"
    );
    stack.type_into(
        ".queue-reason-prompt .queue-reason-input",
        "",
        "a real owner check gap",
    );
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    stack.wait_for("one row released", "/Held 1/.test(T.text('.review-strip'))");
    assert_eq!(live_records(&stack, "confirmed").len(), base + 1);
    stack.click(".tree-undo-dock .pane-undo-btn", "Undo");
    stack.wait_for("the undone dock", "T.has('.tree-undo-dock', 'Undone.')");
    stack.wait_for("both held again", "/Held 2/.test(T.text('.review-strip'))");
    assert_eq!(live_records(&stack, "confirmed").len(), base);

    // Confirmed on the head again, then on the other row: both held rows are decided by name.
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("the place prompt", "T.count('.batch-sentence') === 1");
    stack.type_into(
        ".queue-reason-prompt .queue-reason-input",
        "",
        "a real owner check gap",
    );
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    stack.wait_for("one row released", "/Held 1/.test(T.text('.review-strip'))");
    click_row(&other_sub);
    stack.wait_for(
        "the pane of the other row",
        "!!document.querySelector('.site-detail') && /Carried by/.test(document.querySelector('.site-detail').innerText)",
    );
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    // A row with nothing else at its place is Confirmed at once, with no prompt.
    stack.wait_for(
        "the export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    assert!(stack.gate_held().is_empty());
    assert_eq!(live_records(&stack, "confirmed").len(), base + 2);
    let new_keys: Vec<String> = keys_of(&stack).difference(&base_keys).cloned().collect();
    assert_eq!(new_keys.len(), 2, "one record per rule: {new_keys:?}");
    let _ = (head_rule, other_rule);
    stack.assert_no_model_calls();
}
