//! #798 and #799, clicked through in the real app.
//!
//! #798: a fresh decision on a row that shows a stale decision names the decision it replaces:
//! the record keeps the link, the undo dock says so, and the detail reads the earlier decision
//! and its reason in full.
//!
//! #799: nothing that arrives or leaves after the reviewer's own round trip moves a control the
//! pointer is on. Each test measures the controls of the pane before the press and once the
//! reload that follows it has landed, and asserts that none of them moved: the detail's undo bar
//! and its notice arriving, the dock and the offer a group decision leaves arriving, and the held
//! line, the stale edit line and the stale decision line leaving.

use super::support::{self, Seed, Stack};
use super::{moved_place, node_path_of, open_subgroup, token, Model};

/// The rule of the moved rows in the `Moved` seed.
const SQL_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

/// The reason the stale decision of the `Moved` seed carries.
const STALE_REASON: &str = "the status comes straight from the query string";

/// Open the one sub-group of the SQL rule.
fn open_sql_subgroup(stack: &Stack) {
    open_subgroup(
        stack,
        "cat:security",
        &format!("rule:{SQL_RULE}"),
        &format!("sub:{SQL_RULE}/0"),
        1,
    );
}

/// The pane's controls a pointer can be on, each with the top of its box, in one read: the Code
/// door in the head, the Headline's edit button, every decision button, and the first site row
/// of the table. A reviewer reads the pane from the top of the page; scrolled down, the browser
/// would anchor the content and hide a move, so every ancestor is scrolled to the top first.
fn tops(stack: &Stack) -> String {
    stack.settle(stack.mark(), &[]);
    stack.js_string(
        "(() => {
            for (let e = document.querySelector('.site-detail-actions'); e; e = e.parentElement) e.scrollTop = 0;
            window.scrollTo(0, 0);
            const at = (name, el) => name + '=' + (el ? Math.round(el.getBoundingClientRect().top) : 'gone');
            const parts = [
                at('code', document.querySelector('.site-detail-doors button')),
                at('headline-edit', document.querySelector('.site-detail-edit')),
            ];
            for (const b of document.querySelectorAll('.site-detail-actions .pane-dispose')) parts.push(at(b.id || b.textContent, b));
            parts.push(at('first-row', document.querySelector('.site-row')));
            // What a failure prints beside the tops: every ancestor's children, with their tops
            // and heights, so a move can be traced to the element that caused it.
            const layout = [];
            for (let e = document.querySelector('.site-detail-actions'); e && e.parentElement; e = e.parentElement) {
                layout.push([...e.parentElement.children].map(k => (k === e ? '*' : '') + k.tagName.toLowerCase() + '.' + k.className + ' ' + Math.round(k.getBoundingClientRect().top) + '+' + Math.round(k.getBoundingClientRect().height)).join(' | '));
            }
            return parts.join(' ') + '\n' + layout.join('\n');
        })()",
    )
}

/// Assert that every control is where it was. Only the first line of each reading (the tops) is
/// compared; the rest is the layout around them, printed when they differ.
fn assert_unmoved(what: &str, before: &str, after: &str) {
    let first = |s: &str| s.lines().next().unwrap_or_default().to_string();
    assert_eq!(
        first(after),
        first(before),
        "{what} moved a control under the pointer:\nbefore {before}\n\nafter  {after}"
    );
}

/// The month and day (`MM-DD`) of a record's `decided_at`, as the app prints it.
fn month_day(record: &serde_json::Value) -> String {
    let at = record["decided_at"].as_str().expect("decided_at");
    at[5..10].to_string()
}

/// #798 and #799: Confirmed on a moved row that shows a stale Confirmed. The new record names the
/// stale one it replaces; the dock says so and the detail reads the earlier decision with its
/// reason. The dock arriving above the columns and the stale decision's words and buttons leaving
/// the decision line move nothing the pointer is on.
#[test]
fn a_fresh_decision_on_a_moved_row_names_the_one_it_replaces_and_moves_nothing() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let decided = moved_place(&model, "sql-03");
    open_sql_subgroup(&stack);
    stack.click(".site-row .col-loc", &decided);
    stack.wait_for(
        "the stale decision",
        "T.count('.site-detail-decision .site-detail-line-action') === 2",
    );
    let stale = stack.store("decisions")["decisions"]
        .as_array()
        .expect("decisions")
        .iter()
        .rev()
        .find(|d| d["reason"] == STALE_REASON)
        .cloned()
        .expect("the seed's stale decision");
    let before_count = stack.store("decisions")["decisions"]
        .as_array()
        .expect("decisions")
        .len();
    let before = tops(&stack);

    stack.click("#site-detail-decide-confirmed", "Confirmed");
    let date = month_day(&stale);
    stack.wait_for(
        "the dock to say what the decision replaced",
        &format!(
            "T.has('.tree-undo-dock', {})",
            support::js_str(&format!("It replaces the earlier Confirmed of {date}."))
        ),
    );
    // The reload after the write: the row's stale chip goes and the detail reads what it
    // replaced.
    stack.wait_for(
        "the stale decision to leave",
        "T.count('.site-detail-decision .site-detail-line-action') === 0",
    );
    stack.wait_for(
        "the replaces line",
        "T.count('.site-detail-replaces') === 1",
    );
    assert_unmoved(
        "the dock arriving and the stale decision leaving",
        &before,
        &tops(&stack),
    );

    // The record names the stale one; the stale one is still in the file with its reason.
    let decisions = stack.store("decisions");
    let all = decisions["decisions"].as_array().expect("decisions");
    assert_eq!(all.len(), before_count + 1, "one record was written");
    let fresh = all.last().expect("the new record");
    assert_eq!(fresh["state"], "confirmed", "{fresh}");
    assert_eq!(fresh["replaces"], stale["id"], "{fresh}");
    assert!(
        all.iter()
            .any(|d| d["id"] == stale["id"] && d["reason"] == STALE_REASON),
        "the earlier decision and its reason stay in the history"
    );
    assert_eq!(
        stack.text(".site-detail-replaces"),
        format!("Replaces the earlier Confirmed of {date}: {STALE_REASON}.")
    );
    stack.assert_no_model_calls();
}

/// #799: Reapply on a stale edit. The detail's undo bar arrives first in the pane (above the
/// head with its Code door) and the stale edit line leaves on the reload: neither moves a
/// control.
#[test]
fn the_detail_undo_bar_arriving_and_the_stale_edit_leaving_move_nothing() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let edited = moved_place(&model, "sql-04");
    open_sql_subgroup(&stack);
    stack.click(".site-row .col-loc", &edited);
    stack.wait_for("the stale edit", "T.count('.site-detail-stale') === 1");
    let before = tops(&stack);

    stack.click(".site-detail-stale .site-detail-line-action", "Reapply");
    stack.wait_for(
        "the live undo bar",
        "T.count('.site-detail-undo .pane-undo-btn:not([disabled])') === 1",
    );
    stack.wait_for(
        "the stale line to go",
        "T.count('.site-detail-stale') === 0",
    );
    stack.wait_for(
        "the row's stale chip to go",
        "T.count('.site-row .mark-stale') === 1",
    );
    assert_unmoved(
        "the undo bar arriving and the stale edit leaving",
        &before,
        &tops(&stack),
    );
    stack.assert_no_model_calls();
}

/// #799: Discard on a stale edit. The notice that says what happened arrives, and the stale edit
/// line leaves: neither moves a control.
#[test]
fn the_detail_notice_arriving_moves_nothing() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let edited = moved_place(&model, "sql-04");
    open_sql_subgroup(&stack);
    stack.click(".site-row .col-loc", &edited);
    stack.wait_for("the stale edit", "T.count('.site-detail-stale') === 1");
    let before = tops(&stack);

    stack.click(".site-detail-stale .site-detail-line-action", "Discard");
    stack.wait_for(
        "the notice",
        "T.has('.site-detail-notice', 'Stale edit discarded.')",
    );
    stack.wait_for(
        "the stale line to go",
        "T.count('.site-detail-stale') === 0",
    );
    stack.wait_for(
        "the row's stale chip to go",
        "T.count('.site-row .mark-stale') === 1",
    );
    assert_unmoved(
        "the notice arriving and the stale edit leaving",
        &before,
        &tops(&stack),
    );
    stack.assert_no_model_calls();
}

/// #799: Confirm all on a sub-group where four rows kept their own decision. The dock and the
/// offer to apply the group decision to those rows arrive above both columns once the write
/// returns: the table and the detail stay where they were.
#[test]
fn the_kept_offer_arriving_after_a_group_decision_moves_nothing() {
    let stack = Stack::open(Seed::Base);
    let subgroup = format!("sub:{SQL_RULE}/0");
    open_subgroup(
        &stack,
        "cat:security",
        &format!("rule:{SQL_RULE}"),
        &subgroup,
        13,
    );
    stack.click(
        &format!(".tree-node[data-node=\"{}\"] .tree-label", token(&subgroup)),
        "",
    );
    stack.click(".tree-right .pane-dispose", "Confirm all");
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
    assert!(
        stack
            .text(".batch-sentence")
            .contains("4 rows kept their own decision."),
        "{}",
        stack.text(".batch-sentence")
    );
    stack.type_into(
        ".queue-reason-input",
        "",
        "every query here concatenates a request value into the SQL text",
    );
    let table = |stack: &Stack| {
        stack.settle(stack.mark(), &[]);
        stack.js_string(&format!(
            "(() => {{ for (let e = document.querySelector('.tree-left'); e; e = e.parentElement) e.scrollTop = 0; window.scrollTo(0, 0); const t = e => e ? Math.round(e.getBoundingClientRect().top) : 'gone'; return [t(document.querySelector('.tree-left')), t(document.querySelector('.tree-node[data-node=\"{}\"] .tree-label')), t(document.querySelector('.site-row'))].join(); }})()",
            token(&subgroup)
        ))
    };
    let before = table(&stack);

    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_for("the undo bar", "T.has('.tree-undo-dock', 'Undo')");
    stack.wait_for("the offer", "T.count('.tree-kept-offer') === 1");
    assert!(
        stack
            .text(".tree-kept-offer")
            .contains("The group decision did not change them."),
        "{}",
        stack.text(".tree-kept-offer")
    );
    assert_unmoved(
        "the dock and the kept offer arriving",
        &before,
        &table(&stack),
    );

    // The rows that need a name are listed over the table when the reviewer asks to apply it, and
    // that moves nothing and decides nothing. The press under the names does.
    let records = |stack: &Stack| {
        stack.store("decisions")["decisions"]
            .as_array()
            .expect("decisions")
            .len()
    };
    let stored = records(&stack);
    stack.click("#tree-apply-kept", "Apply to them too");
    stack.wait_for(
        "the names",
        "T.count('.tree-kept-names [data-control=\"batch-major\"] li') > 0",
    );
    assert_unmoved("the names", &before, &table(&stack));
    assert_eq!(records(&stack), stored, "nothing is decided yet");
    stack.click("#tree-apply-kept-named", "Replace");
    stack.wait_for_store("the rows decided too", "decisions", |held| {
        held["decisions"].as_array().expect("decisions").len() > stored
    });
    stack.wait_for("the offer to go", "T.count('.tree-kept-offer') === 0");
    stack.assert_no_model_calls();
}

/// #799: Confirmed on a critical row the gate holds for want of a decision. The held line leaves
/// on the reload after the write: the decision buttons below it stay where they were. The dock
/// is already there from a decision on another row, so only the held line's leaving is measured.
#[test]
fn the_held_line_leaving_after_a_decision_moves_nothing() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let rule = "SEC-NO-HARDCODED-SECRETS-1";
    let (first, second) = (model.site("sec-02"), model.site("sec-01"));
    let place =
        |site: &serde_json::Value| format!("{}:{}", site["path"].as_str().unwrap(), site["line"]);
    let (category, rule_node, subgroup, rows) = node_path_of(
        &stack,
        rule,
        second["path"].as_str().unwrap(),
        second["line"].as_u64().unwrap(),
    );
    open_subgroup(&stack, &category, &rule_node, &subgroup, rows);

    // A decision on another row first, so the dock is up before the measured press.
    stack.click(".site-row .col-loc", &place(first));
    stack.wait_for("the held line", "T.count('.site-detail-held') === 1");
    stack.click("#site-detail-decide-confirmed", "Confirmed");
    stack.wait_for("the dock", "T.has('.tree-undo-dock', 'Undo')");
    stack.wait_for(
        "the first row's held line to go",
        "T.count('.site-detail-held') === 0",
    );

    stack.click(".site-row .col-loc", &place(second));
    stack.wait_for(
        "the second row",
        &format!(
            "T.has('.site-detail-where', {})",
            support::js_str(&place(second))
        ),
    );
    stack.wait_for("the held line", "T.count('.site-detail-held') === 1");
    assert!(
        stack
            .text(".site-detail-held")
            .starts_with("Held from export:"),
        "{}",
        stack.text(".site-detail-held")
    );
    let before = tops(&stack);

    stack.click("#site-detail-decide-confirmed", "Confirmed");
    stack.wait_for("the held line to go", "T.count('.site-detail-held') === 0");
    stack.wait_for(
        "the dock to name the second decision",
        "T.has('.tree-undo-dock', 'confirmed')",
    );
    assert_unmoved("the held line leaving", &before, &tops(&stack));
    stack.assert_no_model_calls();
}

/// #799: the reload that follows a decision keeps the site table and the pane on the page. It
/// used to empty the open sub-group's rows until the new page came in: the table gave way to
/// "Loading sites" and the pane to "Select a site", the page grew shorter, the browser pulled a
/// scrolled view back up and every control moved, if only for a moment. The final layout reads
/// the same either way, so this watches the page while the reload runs.
#[test]
fn the_reload_after_a_decision_keeps_the_table_and_the_pane_on_the_page() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let decided = moved_place(&model, "sql-03");
    open_sql_subgroup(&stack);
    stack.click(".site-row .col-loc", &decided);
    stack.wait_for(
        "the stale decision",
        "T.count('.site-detail-decision .site-detail-line-action') === 2",
    );
    stack.settle(stack.mark(), &[]);
    // Note every table, site row and pane taken off the page, and every loading or empty line put on it,
    // from here on.
    stack.js(
        "(() => {
            window.__left = [];
            const named = (n, sel) => n.nodeType === 1 && (n.matches(sel) || n.querySelector(sel));
            new MutationObserver(ms => {
                for (const m of ms) {
                    for (const n of m.removedNodes) {
                        if (named(n, '.review-table')) window.__left.push('the review table left');
                        if (named(n, '.site-row')) window.__left.push('a site row left the open group');
                        if (named(n, '.site-detail')) window.__left.push('the pane left');
                    }
                    for (const n of m.addedNodes) {
                        if (named(n, '.sites-loading')) window.__left.push('a loading line came: ' + n.textContent);
                        if (named(n, '.pane-empty')) window.__left.push('an empty pane came: ' + n.textContent);
                    }
                }
            }).observe(document.querySelector('.app-root'), { childList: true, subtree: true });
            return 1;
        })()",
    );

    stack.click("#site-detail-decide-confirmed", "Confirmed");
    // The reload after the write: the stale decision leaves and the detail reads what the
    // decision replaced.
    stack.wait_for(
        "the stale decision to leave",
        "T.count('.site-detail-decision .site-detail-line-action') === 0",
    );
    stack.wait_for(
        "the replaces line",
        "T.count('.site-detail-replaces') === 1",
    );
    stack.settle(stack.mark(), &[]);
    assert_eq!(
        stack.js_string("window.__left.join('; ')"),
        "",
        "the reload after the decision took the table or the pane off the page"
    );
    stack.assert_no_model_calls();
}
