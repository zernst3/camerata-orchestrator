//! What a person reads and ticks once rules are proposed, before anything was inspected: the
//! numbers line, the box of a rule group, the Rules screen, the details of a rule and the lines
//! that say where a run is started.

use super::full_app::INSPECTION;
use super::support::{Screen, Seed, Stack};

/// The Rules screen.
const RULES: Screen = Screen {
    tab: "Rules",
    shows: (".h1", "Rules"),
    boot_reads: &[],
};

const NAME: &str = "Example Client Ltd rules";

#[test]
fn before_an_inspection_the_numbers_line_counts_files_found_and_names_no_findings() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.create_project(NAME, &INSPECTION);

    // The start screen sends nobody to the screen they are on.
    stack.wait_text(".history-empty", "No inspections yet.");
    let screen = stack.js_string("document.querySelector('.onboard').textContent");
    for sentence in [
        "Run one from the Inspection screen",
        "per run on the Inspection screen",
    ] {
        assert!(!screen.contains(sentence), "{sentence:?} is on it");
    }

    stack.propose_rules();
    stack.wait_text(".scan-summary", "files found");
    let line = stack.text(".scan-summary");
    assert!(!line.contains("finding"), "nothing was inspected: {line}");
    assert!(!line.contains("scanned"), "nothing was inspected: {line}");
    stack.press_inspect();
    stack.assert_no_model_calls();
}

/// Marks the first open group that holds at least two rules, and its first rule's box, for clicks.
const MARK_GROUP: &str = r#"(() => {
  const heads = [...document.querySelectorAll('tr.chorale-group-header')];
  const head = heads.find((h) => h.querySelector('input[type=checkbox]')
    && Number((h.textContent.match(/\((\d+)\)/) || [])[1]) >= 2);
  if (!head) { return false; }
  head.setAttribute('data-test', 'group-head');
  head.lastElementChild.setAttribute('data-test', 'group-name');
  head.querySelector('input[type=checkbox]').setAttribute('data-test', 'group-box');
  return true;
})()"#;

/// Marks the first rule row under the marked group.
const MARK_ROW: &str = r#"(() => {
  const head = document.querySelector("[data-test='group-head']");
  const row = head && head.nextElementSibling;
  const box = row && !row.classList.contains('chorale-group-header')
    && row.querySelector('input[type=checkbox]');
  if (!box) { return false; }
  box.setAttribute('data-test', 'rule-box');
  return true;
})()"#;

const GROUP: &str = "document.querySelector(\"[data-test='group-box']\")";

#[test]
fn the_box_of_a_rule_group_follows_each_rule_at_once() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.wait_for("a group of at least two rules", MARK_GROUP);

    // Every rule of the group ticked, whatever was ticked before.
    for _ in 0..2 {
        if !stack.js_bool(&format!("{GROUP}.checked && !{GROUP}.indeterminate")) {
            stack.click("[data-test='group-box']", "");
            stack.wait_frames(3);
        }
    }
    let all = format!("{GROUP}.checked && !{GROUP}.indeterminate");
    let partly = format!("!{GROUP}.checked && {GROUP}.indeterminate");
    stack.wait_for("the group to be ticked in full", &all);

    stack.click("[data-test='group-name']", "");
    stack.wait_for("the group's first rule", MARK_ROW);
    stack.click("[data-test='rule-box']", "");
    stack.wait_for("one rule off: the group ticked in part", &partly);
    stack.click("[data-test='rule-box']", "");
    stack.wait_for("every rule on again: the group ticked in full", &all);
    stack.click("[data-test='rule-box']", "");
    stack.wait_for("one rule off again: the group ticked in part", &partly);
    stack.assert_no_model_calls();
}

#[test]
fn the_rules_screen_says_why_it_is_empty_and_blames_no_filter() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.create_project(NAME, &INSPECTION);
    stack.propose_rules();
    stack.open_screen(&RULES);
    stack.wait_for(
        "the empty table of the project's rules to say why",
        "document.querySelector('.page-wide').textContent\
         .includes('No rules are saved to this project yet.')",
    );
    let page = stack.js_string("document.querySelector('.page-wide').textContent");
    assert!(
        !page.contains("No rows match the current filter"),
        "no filter is set"
    );
    stack.assert_no_model_calls();
}

#[test]
fn the_cross_that_closes_a_rules_details_stays_in_sight() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.wait_for("a group of at least two rules", MARK_GROUP);
    stack.click("[data-test='group-name']", "");
    stack.wait_for(
        "a rule to open",
        "(() => { const head = document.querySelector(\"[data-test='group-head']\"); \
         const cells = head.nextElementSibling.querySelectorAll('td'); \
         if (cells.length < 3) return false; \
         cells[2].setAttribute('data-test', 'rule-cell'); return true; })()",
    );
    stack.click("[data-test='rule-cell']", "");
    stack.wait_for(
        "the rule's details",
        "!!document.querySelector('.rule-modal .rule-modal-close')",
    );
    // A window too short for the text, scrolled to its end.
    stack.set_window(1000, 420);
    assert!(
        stack.js_bool(
            "(() => { const m = document.querySelector('.rule-modal'); \
             m.scrollTop = m.scrollHeight; return m.scrollTop > 60; })()"
        ),
        "the details are longer than the window"
    );
    // The message about the added folder can lie over the cross for its ten seconds.
    stack.wait_for(
        "the cross in sight at the end of the text",
        "(() => { const b = document.querySelector('.rule-modal-close'); \
         const r = b.getBoundingClientRect(); \
         return document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) === b; \
         })()",
    );
    stack.click(".rule-modal-close", "");
    stack.wait_for(
        "the details to close",
        "!document.querySelector('.rule-modal')",
    );
}
