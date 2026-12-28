//! #800: what is on the old Queue's group headers alone, clicked through in a real browser: the
//! header's own buttons and the Option popover. They go with the old screens. What a header does
//! that the one table does too is in `one_table_groups.rs`.

use serde_json::json;

use super::support::{Seed, SeededProject, Stack};

/// The seed: the base project plus a saved inspection of one deviation rule (three sites), one
/// defect, and two rules with alternatives, one of which no finding violates. The app opens it as
/// it opens any saved inspection.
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
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

/// Open the saved inspection's Queue.
pub(super) fn open_saved_queue() -> Stack {
    let stack = Stack::open_app(QUEUE_CONTROLS);
    reach_saved_queue(&stack);
    stack
}

/// From the Projects home (the first load, or a reload), open the saved inspection's old Queue.
pub(super) fn reach_saved_queue(stack: &Stack) {
    stack.show_old_screens();
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    // The saved draft asks whether to carry on with it.
    stack.click("button", "Continue where you left off");
    stack.open_screen_meanwhile(&crate::support::INSPECTION);
    stack.open_queue_tab();
    stack.wait_for(
        "the deviation rule's header",
        "T.count('.queue-hdr[data-rule=\"API-1\"]') > 0",
    );
}

#[test]
fn the_header_says_its_rule_and_its_buttons() {
    let stack = open_saved_queue();
    let header = ".queue-hdr[data-rule=\"API-1\"]";
    stack.wait_text(header, "3 rows");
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
    stack.wait_for(
        "the focus back on the Option button",
        "document.activeElement.getAttribute('data-control') === 'queue-hdr-option'",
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
    stack.wait_for(
        "the view buttons with their counts",
        "T.all('.triage-switch .triage-tab').some(e => /\\d/.test(e.textContent))",
    );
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
    stack.wait_for("the Option button", &format!("T.has('{OPTION}', '')"));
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
fn the_popover_change_stages_an_override() {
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
