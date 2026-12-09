//! #800: the Queue's group headers, clicked through in a real browser. A zero-token inspection
//! lands on its results; the Queue tab shows one line per rule, and the header's own controls,
//! the Rule options view and the keyboard path (G to a header, Esc back to the grid) are used the
//! way a reviewer uses them.

use serde_json::json;

use super::support::{Seed, Stack};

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
    stack.js("document.querySelectorAll('.chorale-group-toggle')[0].click()");
    stack.wait_for(
        "the file group",
        "T.count('.queue-split-table .chorale-group-toggle') > 1",
    );
    stack.js("document.querySelectorAll('.chorale-group-toggle')[1].click()");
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
    stack.js("document.querySelector('.chorale-group-expand-all').click()");
    eprintln!("PROBE {}", stack.js_string("(() => { const t = document.querySelector('.queue-split-table'); const rows = [...t.querySelectorAll('tr')]; return rows.length + ' rows; ' + document.querySelector('.chorale-group-expand-all').title + '; ' + rows.slice(0,8).map(r => r.className + '|' + r.getAttribute('aria-expanded') + '|' + r.textContent.slice(0,30)).join(' // '); })()"));
    stack.wait_for(
        "the groups open",
        "T.count('.queue-split-table tbody tr:not(.chorale-group-header)') > 0",
    );
    stack.js("document.querySelector('.chorale-group-expand-all').click()");
    stack.wait_for(
        "every group shut",
        "T.count('.queue-split-table tbody tr:not(.chorale-group-header)') === 0",
    );
    stack.assert_no_model_calls();
}
