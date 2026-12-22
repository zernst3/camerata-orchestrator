//! #800: the Queue's group headers, clicked through in a real browser. A zero-token inspection
//! lands on its results; the Queue tab shows one line per rule, and the header's own controls,
//! the Rule options view and the keyboard path (G to a header, Esc back to the grid) are used the
//! way a reviewer uses them.

use serde_json::json;

use super::support::{Seed, SeededProject, Stack};

/// Open the seeded project, run the zero-token inspection and open the Queue kind tab.
fn open_queue() -> Stack {
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.open_project("Acme Portal", &super::full_app::INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([disabled])')",
    );
    stack.click("#preflight-start", "Start inspection");
    stack.wait_for(
        "the results' Queue tab",
        "T.all('.kind-tab').some(e => e.textContent.includes('Queue'))",
    );
    stack.click(".kind-tab", "Queue");
    stack
}

/// The id of the focused element, or "" when nothing is.
fn focused(stack: &Stack) -> String {
    stack.js_string("document.activeElement ? document.activeElement.id : ''")
}

#[test]
fn the_queue_shows_one_header_line_per_rule_with_its_controls() {
    let stack = open_queue();
    stack.wait_for("a rule header", "T.count('.queue-hdr') > 0");
    // The header is the rule id button, the sentence slot and the count, on one line, and the
    // old workarounds are gone: no bar above the table, no hidden grouping column.
    assert!(stack.js_bool(
        "!!document.querySelector('.queue-hdr > button.queue-hdr-rule[title^=\"Everything this inspection knows about\"]')"
    ));
    assert!(stack.js_bool("!!document.querySelector('.queue-hdr > .queue-hdr-count')"));
    assert!(stack.js_bool("T.count('.deviation-bulk-bar, .deviation-bulk-group') === 0"));
    // One line: the header's height is one control's, whatever the window.
    assert!(
        stack.js_bool("document.querySelector('.queue-hdr').getBoundingClientRect().height < 48"),
        "the header does not wrap"
    );
    // This seed has no rule with alternatives, so there is no Rule options view to open.
    assert!(stack.js_bool("T.count('[data-control=\"rule-options-tab\"]') === 0"));
    stack.assert_no_model_calls();
}

#[test]
fn g_goes_to_the_rules_header_and_esc_comes_back_to_the_grid() {
    let stack = open_queue();
    stack.wait_for("a rule header", "T.count('.queue-hdr') > 0");
    // Open the first group and put the cursor on its first row, as a reviewer does.
    // The rule's group opens onto its file's group, which opens onto the rows.
    stack.click(
        "tr.chorale-group-header[aria-level=\"1\"] .chorale-group-toggle",
        "",
    );
    stack.wait_for(
        "the file group",
        "T.count('.queue-split-table .chorale-group-toggle') > 1",
    );
    stack.click(
        "tr.chorale-group-header[aria-level=\"2\"] .chorale-group-toggle",
        "",
    );
    stack.wait_for(
        "a data row",
        "T.count('.queue-split-table tbody tr:not(.chorale-group-header)') > 0",
    );
    stack.click(
        ".queue-split-table tbody tr:not(.chorale-group-header) td:nth-child(3)",
        "",
    );
    stack.key("g");
    stack.wait_for(
        "the focus on the header's rule id",
        "document.activeElement && document.activeElement.id.startsWith('queue-hdr-rule-')",
    );
    // The rule the cursor was in: the first group, opened above.
    assert_eq!(focused(&stack), "queue-hdr-rule-SEC-NO-HARDCODED-SECRETS-1");
    stack.key("Escape");
    stack.wait_for(
        "the focus back on the grid",
        "document.activeElement && /^chorale-scroll-.*-kb$/.test(document.activeElement.id)",
    );
    assert!(!focused(&stack).starts_with("queue-hdr-rule-"));
    stack.assert_no_model_calls();
}

#[test]
fn collapse_all_closes_every_group_and_expand_all_opens_them() {
    let stack = open_queue();
    stack.wait_for("a rule header", "T.count('.queue-hdr') > 0");
    stack.js("[...document.querySelectorAll('.chorale-group-expand-all')].filter(e => e.getBoundingClientRect().y >= 0)[0].click()");
    stack.wait_for(
        "the groups open",
        "T.count('.queue-split-table tr.chorale-group-header[aria-expanded=\"true\"]') > 0",
    );
    assert_eq!(
        stack.js_string("[...document.querySelectorAll('.chorale-group-expand-all')].filter(e => e.getBoundingClientRect().y >= 0)[0].title"),
        "Collapse all groups"
    );
    stack.js("[...document.querySelectorAll('.chorale-group-expand-all')].filter(e => e.getBoundingClientRect().y >= 0)[0].click()");
    stack.wait_for(
        "every group shut",
        "T.count('.queue-split-table tr.chorale-group-header[aria-expanded=\"true\"]') === 0",
    );
    stack.assert_no_model_calls();
}

// ── The moved controls, on a seeded inspection that has them ─────────────────────────────────
//
// The zero-token inspection above finds only defects and no rule with alternatives, so the
// header's rule-level buttons, the Option popover and the Rule options view are driven on a
// saved inspection: the project's onboarding draft is written with a report that holds one
// deviation rule (three sites), one defect, and two rules with alternatives, one of which no
// finding violates. The app opens it as it opens any saved inspection.

/// The seed: the base project plus a saved inspection with the controls above.
pub const QUEUE_CONTROLS: Seed = Seed::variant("base").then(save_the_inspection);

fn save_the_inspection(project: &SeededProject) {
    // The deviation rows are medium: the header's Confirm all is a group action, and a group
    // action leaves a major row (critical or high) for a decision of its own (#1133).
    let deviation = |line: u32| {
        json!({
            "repo": "acme/portal", "path": "src/api.rs", "line": line, "rule_id": "API-1",
            "severity": "medium", "snippet": format!("route at {line}"), "detail": "A route.",
            "status": "active", "kind": "deviation", "deviating_sites": 3,
            "assessed_sites": 40, "convention_label": "URI versioning"
        })
    };
    let rule = |id: &str, title: &str| {
        json!({
            "id": id, "title": title, "kind": "semantic",
            "options": [
                {"id": "versioned", "label": "URI-versioned endpoints", "directive": "d", "why": ""},
                {"id": "header", "label": "Header-versioned", "directive": "d", "why": ""},
            ],
        })
    };
    let recommendation = |evidence: serde_json::Value| {
        json!({
            "repo": "", "recommended_option_id": "versioned",
            "recommendation_reasoning": "Most endpoints already do.", "hallucinated": false,
            "operator_chosen": false, "evidence": evidence, "applicable": true,
        })
    };
    let report = json!({
        "files_scanned": 12, "gated": false, "repos": ["acme/portal"],
        "findings": [
            deviation(10), deviation(20), deviation(30),
            {
                "repo": "acme/portal", "path": "src/db.rs", "line": 5, "rule_id": "SQL-1",
                "severity": "high", "snippet": "format!(\"select {x}\")", "detail": "Concatenated SQL.",
                "status": "active", "kind": "defect"
            },
        ],
        "proposed_rules": [rule("API-1", "Version the API"), rule("CLEAN-1", "A rule nothing violates")],
        "recommendations": {
            "API-1": recommendation(serde_json::Value::Null),
            "CLEAN-1": recommendation(json!("src/api/v1.rs:3")),
        },
    });
    project.post(
        "/api/onboard/draft",
        &json!({ "scan": report, "audit": report }),
    );
}

/// Open the saved inspection's Queue.
fn open_saved_queue() -> Stack {
    open_queue_of(Stack::open_app(QUEUE_CONTROLS))
}

/// Open the Queue of the saved inspection in `stack`, from the Projects home.
fn open_queue_of(stack: Stack) -> Stack {
    go_to_the_saved_queue(&stack);
    stack
}

/// From the Projects home to the Queue of the saved inspection, in the window `stack` is in.
pub fn go_to_the_saved_queue(stack: &Stack) {
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    // The saved draft asks whether to carry on with it.
    stack.click("button", "Continue where you left off");
    stack.wait_for(
        "the saved inspection's Queue tab",
        "T.all('.kind-tab').some(e => e.textContent.includes('Queue'))",
    );
    stack.click(".kind-tab", "Queue");
    stack.wait_for(
        "the deviation rule's header",
        "T.count('.queue-hdr[data-rule=\"API-1\"]') > 0",
    );
}

#[test]
fn the_header_says_its_rule_and_its_buttons() {
    let stack = open_saved_queue();
    let header = ".queue-hdr[data-rule=\"API-1\"]";
    let text = stack.text(header);
    for want in [
        "API-1",
        "3 rows",
        "Review stacked",
        "Confirm all 3",
        "False positive all 3",
        "Option: URI-versioned endpoints",
    ] {
        assert!(text.contains(want), "the header says {want:?}: {text}");
    }
    stack.assert_no_model_calls();
}

#[test]
fn the_option_popover_opens_unclipped_and_esc_and_the_backdrop_close_it() {
    let stack = open_saved_queue();
    click_option(&stack);
    stack.wait_for("the popover", "T.count('.queue-opt-pop') > 0");
    assert!(
        stack.js_bool(
            "(() => { const s = document.querySelector('.queue-opt-pop select'); const r = s.getBoundingClientRect(); const at = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2); return at === s; })()"
        ),
        "the open popover is not clipped: its Change select is the topmost element at its centre"
    );
    // Opening it moved the keyboard inside: the Change select has the focus.
    stack.wait_for(
        "the focus in the popover",
        "document.activeElement && document.activeElement.closest('.queue-opt-pop') !== null",
    );
    stack.key("Escape");
    stack.wait_for("the popover closed", "T.count('.queue-opt-pop') === 0");
    assert!(
        stack.js_bool("document.activeElement.getAttribute('data-control') === 'queue-hdr-option'")
    );
    // Esc took the backdrop away with the popover, so the next press reaches the page. (After a
    // real Esc, headless Chrome stops producing frames, which the harness's `click` waits for;
    // a bare press still lands, so this one is `press_at`.)
    assert_eq!(stack.js("T.count('.queue-opt-backdrop')").as_u64(), Some(0));
    let (x, y) = centre_of(&stack, OPTION);
    stack.press_at(x, y);
    stack.wait_for("the popover open again", "T.count('.queue-opt-pop') > 0");
}

const OPTION: &str = "[data-control=\"queue-hdr-option\"][data-rule=\"API-1\"]";

/// The page point at the middle of the first element matching `selector`.
fn centre_of(stack: &Stack, selector: &str) -> (f64, f64) {
    let at = stack.js_string(&format!(
        "(() => {{ const r = document.querySelector('{}').getBoundingClientRect(); return (r.x + r.width / 2) + ',' + (r.y + r.height / 2); }})()",
        selector.replace('\'', "\\'")
    ));
    let (x, y) = at.split_once(',').expect("a point");
    (x.parse().expect("x"), y.parse().expect("y"))
}

/// A real click outside the popover lands on the backdrop (nothing above it catches the press),
/// closes the popover and does nothing else.
#[test]
fn a_real_click_outside_the_option_popover_closes_it_and_acts_on_nothing_else() {
    let stack = open_saved_queue();
    let counts_before = stack.js_string(
        "[...document.querySelectorAll('.triage-switch .triage-tab')].map(e => e.textContent.trim()).join('|')",
    );
    click_option(&stack);
    stack.wait_for("the popover", "T.count('.queue-opt-pop') > 0");
    // A point outside the popover: just under the triage switch.
    let at = stack.js_string(
        "(() => { const r = document.querySelector('.triage-switch').getBoundingClientRect(); return (r.x + 10) + ',' + (r.bottom + 20); })()",
    );
    let (x, y) = at.split_once(',').expect("a point");
    let (x, y): (f64, f64) = (x.parse().expect("x"), y.parse().expect("y"));
    let top = stack.js_string(&format!(
        "(() => {{ const e = document.elementFromPoint({x}, {y}); return e && e.classList.contains('queue-opt-backdrop') ? 'backdrop' : (e ? e.outerHTML.slice(0, 120) : 'nothing'); }})()"
    ));
    assert_eq!(top, "backdrop", "what a click there would land on: {top}");
    stack.press_at(x, y);
    stack.wait_for("the popover closed", "T.count('.queue-opt-pop') === 0");
    assert_eq!(stack.js("T.count('.queue-opt-backdrop')").as_u64(), Some(0));
    let counts_after = stack.js_string(
        "[...document.querySelectorAll('.triage-switch .triage-tab')].map(e => e.textContent.trim()).join('|')",
    );
    assert_eq!(counts_before, counts_after, "nothing else acted");
    stack.assert_no_model_calls();
}

/// A header near the bottom of the window opens its popover upward: the popover lies inside the
/// viewport and its Change select is the topmost element at its centre.
#[test]
fn the_popover_opens_upward_for_a_header_near_the_bottom_of_the_window() {
    let stack = open_saved_queue();
    // Give the scroll box room to put the button at the bottom, then scroll it there.
    let gap = stack.js_string(
        "(() => { const b = document.querySelector('[data-control=\"queue-hdr-option\"][data-rule=\"API-1\"]'); let n = b.parentElement; while (n && !(n.scrollHeight > n.clientHeight + 1 && /(auto|scroll)/.test(getComputedStyle(n).overflowY))) n = n.parentElement; const holder = n || document.scrollingElement; const spacer = document.createElement('div'); spacer.style.height = '3000px'; (n || document.body).appendChild(spacer); b.scrollIntoView({ block: 'end' }); const r = b.getBoundingClientRect(); return String(window.innerHeight - r.bottom); })()",
    );
    let gap: f64 = gap.parse().expect("a number");
    assert!(
        gap < 120.0,
        "the button sits near the bottom of the window ({gap} px under it)"
    );
    let (x, y) = centre_of(&stack, OPTION);
    stack.press_at(x, y);
    stack.wait_for("the popover", "T.count('.queue-opt-pop') > 0");
    assert!(
        stack.js_bool(
            "(() => { const p = document.querySelector('.queue-opt-pop').getBoundingClientRect(); return p.top >= 0 && p.bottom <= window.innerHeight + 1; })()"
        ),
        "the popover lies inside the window"
    );
    assert!(
        stack.js_bool(
            "(() => { const s = document.querySelector('.queue-opt-pop select'); const r = s.getBoundingClientRect(); return document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2) === s; })()"
        ),
        "the Change select is the topmost element at its centre"
    );
}

#[test]
fn the_popover_change_and_the_rule_options_view_stage_overrides() {
    let stack = open_saved_queue();
    click_option(&stack);
    stack.wait_for("the popover", "T.count('.queue-opt-pop') > 0");
    stack.js(
        "(() => { const s = document.querySelector('.queue-opt-pop select'); s.value = 'header'; s.dispatchEvent(new Event('change', { bubbles: true })); })()",
    );
    stack.wait_for(
        "the staged override's re-run bar",
        "document.body.innerText.includes('Re-run inspection for 1 changed rule')",
    );
    stack.js("document.querySelector('.queue-opt-backdrop').click()");
    // The Rule options view lists both rules, the one nothing violates included, and its
    // Change stages another override.
    stack.click("[data-control=\"rule-options-tab\"]", "");
    stack.wait_for(
        "the view",
        "T.count('[data-control=\"rule-options-view\"]') > 0",
    );
    let view = stack.text("[data-control=\"rule-options-view\"]");
    assert!(view.contains("API-1") && view.contains("CLEAN-1"), "{view}");
    stack.js(
        "(() => { const s = document.querySelector('[data-control=\"rule-options-change\"][data-rule=\"CLEAN-1\"]'); s.value = 'header'; s.dispatchEvent(new Event('change', { bubbles: true })); })()",
    );
    stack.wait_for(
        "two changed rules",
        "document.body.innerText.includes('Re-run inspection for 2 changed rules')",
    );
    // Only one view button is lit while the view is open.
    let lit = stack.js_string(
        "[...document.querySelectorAll('.triage-switch .triage-tab.active')].map(e => e.textContent.trim()).join(' | ')",
    );
    assert_eq!(
        lit.matches('|').count(),
        0,
        "one view button lit, not: {lit}"
    );
}

/// The Rule options table has a fixed row height (virtual scrolling assumes it), so a rule with
/// evidence must not draw a taller row: the evidence is its own one-line column.
#[test]
fn an_evidenced_rule_option_row_is_as_tall_as_one_without_evidence() {
    let stack = open_saved_queue();
    stack.click("[data-control=\"rule-options-tab\"]", "");
    stack.wait_for(
        "the view",
        "T.count('[data-control=\"rule-options-view\"]') > 0",
    );
    let row = |rule: &str| {
        format!(
            "(() => {{ const v = document.querySelector('[data-control=\"rule-options-view\"]'); const r = [...v.querySelectorAll('tr')].find(t => t.querySelector('td') && t.textContent.includes('{rule}')); return r ? String(r.getBoundingClientRect().height) : 'none'; }})()"
        )
    };
    let api = stack.js_string(&row("API-1"));
    let clean = stack.js_string(&row("CLEAN-1"));
    assert_ne!(api, "none", "the API-1 row is drawn");
    // Equal to the pixel: Chrome reports a row's height at a fractional offset to half a pixel.
    let (api_h, clean_h): (f64, f64) = (api.parse().unwrap(), clean.parse().unwrap());
    assert!(
        (api_h - clean_h).abs() < 1.0,
        "CLEAN-1 (with evidence, {clean_h}) is as tall as API-1 ({api_h})"
    );
    assert!(
        stack.js_bool(
            "(() => { const e = [...document.querySelectorAll('.rule-options-evidence')].find(x => x.textContent === 'src/api/v1.rs:3'); if (!e) return false; e.scrollIntoView({ block: 'center' }); const r = e.getBoundingClientRect(); const at = document.elementFromPoint(r.x + Math.min(r.width / 2, 20), r.y + r.height / 2); return !!at && (at === e || e.contains(at)); })()"
        ),
        "the evidence text is visible at its own point: {}",
        stack.page_text()
    );
}

#[test]
fn false_positive_all_asks_for_a_reason_before_anything_moves() {
    let stack = open_saved_queue();
    stack.click(
        "[data-control=\"queue-hdr-false-positive-all\"]:not([disabled])",
        "",
    );
    stack.wait_for("the reason prompt", "T.count('textarea') > 0");
    stack.assert_no_model_calls();
}

#[test]
fn review_stacked_opens_the_stack_and_esc_closes_it() {
    let stack = open_saved_queue();
    stack.click("[data-control=\"queue-hdr-stack\"]", "");
    stack.wait_for("the stacked view", "T.count('.sk-panel') > 0");
    stack.key("Escape");
    stack.wait_for("the stacked view closed", "T.count('.sk-panel') === 0");
}

#[test]
fn confirm_all_on_the_header_moves_the_rules_rows_out_of_unresolved() {
    let stack = open_saved_queue();
    confirm_all(&stack);
    stack.assert_no_model_calls();
}

/// The decision store answers late: the reviewer's first possible **Confirm all** is stored and
/// stays on the screen, never undone by that answer.
#[test]
fn confirm_all_is_kept_and_stored_when_the_decision_store_answers_late() {
    let late = std::time::Duration::from_secs(2);
    let stack = open_queue_of(Stack::open_app_holding(QUEUE_CONTROLS, "/decisions", late));
    confirm_all(&stack);
    stack.wait_for_store("the three decisions", "decisions", |held| {
        held["decisions"].as_array().is_some_and(|all| {
            all.iter()
                .filter(|d| {
                    d["state"] == "confirmed"
                        && d["key"].as_str().is_some_and(|k| k.contains("src/api.rs"))
                })
                .count()
                == 3
        })
    });
    assert!(
        stack.js_bool("document.body.innerText.includes('Confirmed 3')"),
        "the decisions stay on the screen: {}",
        stack.page_text()
    );
    stack.assert_no_model_calls();
}

/// #1394: the active project's read lands late (here 8 seconds, as on the loaded test container),
/// so the results screen draws before the app knows the project's id. The release gate must still
/// be read for the project once the id is known, so that Confirm all (off until the gate has
/// answered) comes on and works.
#[test]
fn confirm_all_works_when_the_active_project_read_lands_late() {
    let stack = open_queue_of(Stack::open_app_holding_first(
        QUEUE_CONTROLS,
        "projects/active",
        std::time::Duration::from_secs(8),
    ));
    confirm_all(&stack);
    stack.assert_no_model_calls();
}

/// Press **Confirm all** on the API-1 header, once the release gate has answered (the button is
/// off until then), and wait for its three rows to be in Confirmed.
fn confirm_all(stack: &Stack) {
    stack.click(
        "[data-control=\"queue-hdr-confirm-all\"]:not([disabled])",
        "",
    );
    stack.wait_for(
        "the rule's rows left Unresolved",
        "T.count('.queue-hdr[data-rule=\"API-1\"]') === 0",
    );
    // They are in Confirmed, and the button that undoes it is up.
    assert!(
        stack.js_bool("document.body.innerText.includes('Confirmed 3')"),
        "the Confirmed view counts the three rows: {}",
        stack.page_text()
    );
}

/// Click the API-1 header's Option button. The button is scrolled into view first, and what sits
/// at its centre is named when it is not the button, so a covered control fails with a reason.
fn click_option(stack: &Stack) {
    let sel = "[data-control=\"queue-hdr-option\"][data-rule=\"API-1\"]";
    stack.wait_for(
        "the Option button",
        "T.count('[data-control=\"queue-hdr-option\"][data-rule=\"API-1\"]') > 0",
    );
    let top = stack.js_string(
        "(() => { const b = document.querySelector('[data-control=\"queue-hdr-option\"][data-rule=\"API-1\"]'); b.scrollIntoView({ block: 'center' }); const r = b.getBoundingClientRect(); const at = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2); return at === b || b.contains(at) ? 'button' : (at ? at.outerHTML.slice(0, 160) : 'nothing'); })()",
    );
    assert_eq!(top, "button", "the Option button is covered by: {top}");
    eprintln!("click_option: the button is on top, pressing it");
    stack.click(sel, "");
    eprintln!("click_option: pressed");
}
