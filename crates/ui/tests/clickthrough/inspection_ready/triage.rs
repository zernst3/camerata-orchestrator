//! #1193, step A8 (in part): triage in the Review tree after a real inspection. The operator runs
//! the inspection, opens Review, opens the tree down to a rule's sub-group, opens a site and
//! decides it five ways: keep (Confirmed), ignore, tech debt, false positive and merge a
//! duplicate into another site. At each decision the screen reads the decision on the site's
//! detail, the strip's counts move by exactly one, and the server's decision file holds the
//! record with its reason.
//!
//! The rows are found from what the inspection produced (the tree and sites the server lists),
//! never from fixture ids typed here: the run adds rows to the seeded review.

use serde_json::Value;

use crate::full_app::INSPECTION;
use crate::open_node;
use crate::support::{get_json, js_str, Seed, Stack, Strip};

/// The rule whose sub-group the test triages.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

/// The hold on a critical or high with no decision (#1133): deciding the row is what clears it, so
/// the row is one the reviewer decides in the tree like any other. Rows held for any other reason
/// are left alone.
const MAJOR_HOLD: &str = "critical_without_decision";

/// One site the test decides, as the server lists it.
pub(super) struct Row {
    pub(super) place: String,
    key: String,
    pub(super) state: Option<&'static str>,
    /// Held as a critical with no decision: deciding it takes it off the strip's Held count.
    held: bool,
}

/// The state a server row is in, in the strip's vocabulary (`None` is undecided).
fn state_of(row: &Value) -> Option<&'static str> {
    let state = &row["decision"]["state"];
    match state.as_str() {
        Some("confirmed") => Some("confirmed"),
        Some("ignored") => Some("ignored"),
        Some("false_positive") => Some("false_positive"),
        Some("tech_debt_later") => Some("tech_debt_later"),
        Some(other) => panic!("a state the test does not know: {other}"),
        None if state.get("merged_into").is_some() => Some("merged"),
        None => None,
    }
}

/// The sub-group node of `RULE` the inspection made, and the rows the reviewer can decide in it
/// (rows held for another reason and merged rows are left alone).
pub(super) fn decidable_rows(stack: &Stack) -> (String, Vec<Row>) {
    let tree = get_json(&format!("{}/review/tree", stack.api));
    let subgroup = tree["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|n| n["id"].as_str())
        .find(|id| id.starts_with(&format!("sub:{RULE}/")))
        .unwrap_or_else(|| panic!("the inspection made no sub-group for {RULE}"))
        .to_string();
    let page = get_json(&format!(
        "{}/review/sites?node={subgroup}&limit=500",
        stack.api
    ));
    let mut rows: Vec<Row> = page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter(|r| r["held"].is_null() || r["held"] == MAJOR_HOLD)
        .map(|r| Row {
            place: format!("{}:{}", r["path"].as_str().unwrap(), r["line"]),
            key: r["site_key"].as_str().unwrap().to_string(),
            state: state_of(r),
            held: !r["held"].is_null(),
        })
        .filter(|r| r.state != Some("merged"))
        .collect();
    // The undecided rows come first, so the first decisions are the first ones made on a row.
    rows.sort_by_key(|r| r.state.is_some());
    (subgroup, rows)
}

/// Open the tree down to `subgroup` with a click on each chevron and wait for its rows.
pub(super) fn open_tree(stack: &Stack, subgroup: &str, sites: usize) {
    for node in [
        "cat:security".to_string(),
        format!("rule:{RULE}"),
        subgroup.to_string(),
    ] {
        open_node(stack, &node);
    }
    stack.wait_for(
        "the sub-group's sites",
        &format!("T.count('.site-row') >= {sites}"),
    );
}

/// Put the cursor on the site at `place` and wait for its detail.
fn open_site_row(stack: &Stack, place: &str) {
    stack.open_site_detail(place);
}

/// The strip after `row` moved to `to`: the bucket moves by one and, for a held row, so does Held.
fn shifted(expected: &mut Strip, row: &Row, to: &str) {
    expected.shift(row.state, to);
    if row.held {
        expected.held -= 1;
    }
}

/// The newest record of the decisions file.
fn last_decision(stack: &Stack) -> Value {
    stack.store("decisions")["decisions"]
        .as_array()
        .and_then(|d| d.last())
        .cloned()
        .expect("a decision on file")
}

#[test]
fn keep_ignore_tech_debt_false_positive_and_merge_a_duplicate_each_show_and_are_kept() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_preflight();
    stack.start_and_finish();

    stack.open_review();
    stack.wait_for(
        "the review to load",
        "!T.has('.review-shell', 'Loading the')",
    );
    stack.wait_for("the strip", "T.has('.review-strip', 'Undecided')");

    let (subgroup, rows) = decidable_rows(&stack);
    assert!(
        rows.len() >= 6,
        "the sub-group has the six decidable rows the test needs: {:?}",
        rows.iter().map(|r| &r.place).collect::<Vec<_>>()
    );
    let (keep, ignore, debt, fp, source, target) =
        (&rows[0], &rows[1], &rows[2], &rows[3], &rows[4], &rows[5]);
    let mut expected = stack.strip();
    open_tree(&stack, &subgroup, rows.len());

    // The tree shows each site's place and its decision column.
    for row in [keep, ignore, debt, fp, source, target] {
        stack.wait_text(".site-row .col-loc", &row.place);
    }

    // Keep: one click on Confirmed, no reason asked.
    open_site_row(&stack, &keep.place);
    stack.click("#site-detail-decide-confirmed", "Confirmed");
    shifted(&mut expected, keep, "confirmed");
    stack.assert_shell_counts(&expected);
    let rec = last_decision(&stack);
    assert_eq!(rec["state"], "confirmed", "{rec}");
    assert_eq!(rec["scope"], "site", "{rec}");

    // Ignore and false positive ask why, and the reason is kept with the record. Tech debt does
    // not ask: it is filed to be worked later, so the decision is made at once.
    let decisions: [(&Row, &str, &str, &str, Option<&str>); 3] = [
        (
            ignore,
            "site-detail-decide-ignored",
            "Ignored",
            "ignored",
            Some("the file is generated"),
        ),
        (
            debt,
            "site-detail-decide-tech-debt",
            "Tech debt",
            "tech_debt_later",
            None,
        ),
        (
            fp,
            "site-detail-decide-false-positive",
            "False positive",
            "false_positive",
            Some("the value is parsed to a number before it reaches the query"),
        ),
    ];
    for (row, button, label, state, reason) in decisions {
        open_site_row(&stack, &row.place);
        stack.click(&format!("#{button}"), label);
        if let Some(reason) = reason {
            stack.wait_for(
                "the reason prompt",
                "T.count('.queue-reason-input') === 1 && T.has('.queue-reason-prompt', 'required')",
            );
            stack.enter(".queue-reason-input", reason);
            stack.read_the_plan();
            stack.click(".queue-prompt-commit", "");
        }
        shifted(&mut expected, row, state);
        stack.assert_shell_counts(&expected);
        // The decision is counted by now, so a question it had asked would be on the page.
        if reason.is_none() {
            stack.wait_reads(
                &format!("{label} to ask no reason"),
                "T.count('.queue-reason-input')",
                0,
            );
        }
        let rec = last_decision(&stack);
        assert_eq!(rec["state"], state, "{} {rec}", row.place);
        assert_eq!(rec["reason"], reason.unwrap_or(""), "{} {rec}", row.place);
        assert_eq!(rec["scope"], "site", "{} {rec}", row.place);
    }

    // Merge a duplicate: the source is merged into the target, said why, and stays in the tree.
    open_site_row(&stack, &source.place);
    let listed = get_json(&format!(
        "{}/review/sites?node={subgroup}&limit=500",
        stack.api
    ));
    let rows_before = listed["rows"].as_array().expect("rows").len() as u64;
    stack.wait_reads(
        "the tree to show every row of the sub-group",
        "T.count('.site-row')",
        rows_before,
    );
    stack.click(".site-detail-merge", "");
    stack.wait_for("the merge form", "T.count('.site-detail-merge-form') === 1");
    stack.enter(".site-detail-merge-form .site-detail-input", &target.place);
    stack.click(".site-detail-candidate", &target.place);
    stack.wait_for("the pick", "T.count('.site-detail-candidate.picked') === 1");
    let reason = "the same query is built twice, one site covers both";
    stack.enter(".site-detail-merge-form .queue-reason-input", reason);
    stack.click(".site-detail-merge-form .queue-prompt-commit", "");
    stack.wait_for(
        "the merge on the row",
        &format!(
            "T.find('.site-row', {}).querySelector('.col-dec').textContent.includes('Merged into')",
            js_str(&source.place)
        ),
    );
    shifted(&mut expected, source, "merged");
    stack.assert_shell_counts(&expected);
    assert_eq!(
        stack.js("T.count('.site-row')").as_u64().unwrap(),
        rows_before,
        "no row left the tree"
    );
    let rec = last_decision(&stack);
    assert_eq!(rec["state"]["merged_into"], target.key.as_str(), "{rec}");
    assert_eq!(rec["reason"], reason, "{rec}");

    // The palette's filter narrows the lines as the operator types, and Esc closes it without a
    // write. The app saves its draft by itself after a decision, and once more, the same, when the
    // tree was read again: that second one may still come, so what is stored is compared too. The review timer
    // writes its own part of it as time goes by.
    let saved = || get_json(&format!("{}/api/onboard/draft", stack.server));
    let but_the_timer = || {
        let mut draft = saved();
        draft["review_log"].take();
        draft
    };
    stack.wait_on_state(
        "the merge in the saved draft",
        || saved()["review_log"]["review_rows"][&source.key].is_object(),
        || "it is not in it".to_string(),
    );
    let stored = (but_the_timer(), stack.store("decisions"));
    let mark = stack.mark();
    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    let all_lines = stack.js("T.count('.pal-row')").as_u64().unwrap();
    stack.enter(".pal-input", "needed");
    stack.wait_for("one line", "T.count('.pal-row') === 1");
    assert!(
        stack.text(".pal-row").contains("needs a decision"),
        "{}",
        stack.text(".pal-row")
    );
    assert!(
        all_lines > 1,
        "the palette lists more than one line before it is filtered"
    );
    stack.key("Escape");
    stack.wait_for("the palette to close", "T.count('.pal-overlay') === 0");
    let writes: Vec<String> = stack
        .requests_since(mark)
        .iter()
        .filter(|r| r.method != "GET" && r.path() != "/api/onboard/draft")
        .map(|r| format!("{} {}", r.method, r.target))
        .collect();
    assert!(writes.is_empty(), "the palette sends no write: {writes:?}");
    assert!(
        stored == (but_the_timer(), stack.store("decisions")),
        "the draft and the decisions are as they were before the palette"
    );

    stack.assert_no_model_calls();
}
