//! #1714: in the saved inspection's Review tab the Headline column was 67px wide, so a finding
//! whose headline is its rule's own text was 330px tall and one finding filled the window.
//!
//! The table is measured in the whole app, inside the Inspection page: that page has a width
//! limit of its own, which the lane shown alone (the other table tests) does not have.

use super::open_subgroup;
use super::review_one_table::{
    at_width, handle_in, header_width_in, scrolls_sideways_js, wait_width,
};
use super::review_queue_parity::{reach_review, PARITY};
use super::support::{js_str, Stack};

/// A deterministic rule's own text, as every finding of it carries it for a headline.
const RULE_TEXT: &str = "Every request to another service sets a timeout and checks the \
    verification of its certificate, so that one slow or impersonated service cannot hold the \
    whole application or read what is sent to it during an ordinary working day";

/// What is wrong with the rows and the group rows, as JSON, with [`RULE_TEXT`] put into every
/// headline for one script call and taken out again. Empty is the passing answer.
const ROOM_PROBLEMS: &str = r#"(() => {
  const bad = [];
  const box = document.querySelector('.review-table').getBoundingClientRect();
  const rows = [...document.querySelectorAll('.review-table .site-row')];
  const texts = rows.map(tr => tr.querySelector('.site-headline')).filter(Boolean).map(h => {
    const w = document.createTreeWalker(h, NodeFilter.SHOW_TEXT);
    return w.nextNode();
  });
  const saved = texts.map(t => t.data);
  texts.forEach(t => { t.data = RULE_TEXT; });
  for (const t of texts) {
    const h = t.parentElement.closest('.col-headline');
    const line = parseFloat(getComputedStyle(h).lineHeight);
    const at = h.getBoundingClientRect();
    if (at.height > 2 * line + 1) bad.push('a headline is ' + Math.round(at.height / line) + ' lines tall');
    if (at.width < 110) bad.push('Headline has ' + Math.round(at.width) + 'px for its text');
    for (const m of t.data.matchAll(/\S+/g)) {
      const r = document.createRange();
      r.setStart(t, m.index); r.setEnd(t, m.index + m[0].length);
      if (new Set([...r.getClientRects()].map(c => Math.round(c.top))).size > 1) bad.push('broken word ' + m[0]);
    }
  }
  // A row with several marker chips is as tall as its chips, which always show whole (#1137).
  for (const tr of rows.filter(r => r.querySelectorAll('.mark-cell > *').length < 2)) {
    const tall = tr.getBoundingClientRect().height;
    if (tall > 44) bad.push('a row is ' + Math.round(tall) + 'px tall');
  }
  texts.forEach((t, i) => { t.data = saved[i]; });
  for (const c of document.querySelectorAll('.review-table .tree-counts')) {
    const r = c.getBoundingClientRect();
    if (r.right > box.right + 1 || c.scrollWidth > c.clientWidth + 1) bad.push('counts cut: ' + c.textContent.trim());
  }
  return JSON.stringify([...new Set(bad)]);
})()"#;

/// The rows that show whole once the first one is scrolled to the top of the table.
const ROWS_ON_SCREEN: &str = r#"(() => {
  const first = document.querySelector('.review-table .site-row');
  let sc = first.parentElement;
  while (sc && !['auto', 'scroll'].includes(getComputedStyle(sc).overflowY)) sc = sc.parentElement;
  sc.scrollIntoView({ block: 'center' });
  const head = document.querySelector('.review-table thead').getBoundingClientRect().height;
  sc.scrollTop += first.getBoundingClientRect().top - sc.getBoundingClientRect().top - head;
  return String([...document.querySelectorAll('.review-table .site-row')].filter(tr => {
    const r = tr.getBoundingClientRect();
    const seen = y => { const e = document.elementFromPoint(r.left + r.width / 2, y); return e && tr.contains(e); };
    return seen(r.top + 2) && seen(r.bottom - 2);
  }).length);
})()"#;

#[test]
fn a_rules_own_text_as_the_headline_leaves_ten_rows_on_screen_on_a_laptop() {
    let stack = Stack::open_app(PARITY);
    reach_review(&stack);
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    open_subgroup(
        &stack,
        "cat:injection",
        &format!("rule:{rule}"),
        &format!("sub:{rule}/0"),
        1,
    );
    let problems = ROOM_PROBLEMS.replace("RULE_TEXT", &js_str(RULE_TEXT));
    let mut wrong = Vec::new();
    for width in [1280, 1440, 1920] {
        at_width(&stack, width);
        let found = stack.js_string(&problems);
        if found != "[]" {
            wrong.push(format!("{width}: {found}"));
        }
        if stack.js_string(&scrolls_sideways_js(".review-table")) != "false" {
            wrong.push(format!("{width}: the table scrolls sideways"));
        }
        let rows: usize = stack.js_string(ROWS_ON_SCREEN).parse().expect("a count");
        if rows < 10 {
            wrong.push(format!("{width}: {rows} rows on screen"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // The whole headline of a row is its hover, and its pane says it.
    let first = ".review-table .site-row .site-headline";
    let headline = stack.js_string(&format!("document.querySelector('{first}').title"));
    assert!(!headline.is_empty(), "the hover has the headline");
    stack.click(".review-table .site-row .col-loc", "");
    stack.wait_for(
        "the whole headline in the pane",
        &format!("T.has('.tree-right', {})", js_str(&headline)),
    );

    // A column dragged wider than the room scrolls the table inside its box: the page stays as wide
    // as the window and the pane stays where it is.
    at_width(&stack, 1280);
    let pane =
        "String(Math.round(document.querySelector('.tree-right').getBoundingClientRect().right))";
    let before = stack.js_string(pane);
    let (x, y) = handle_in(&stack, ".review-table", "File:line");
    let start = header_width_in(&stack, ".review-table", "File:line");
    stack.drag((x, y), (x + 200.0, y));
    wait_width(&stack, ".review-table", "File:line", start + 200.0);
    assert!(header_width_in(&stack, ".review-table", "File:line") > start + 150.0);
    assert_eq!(
        stack.js_string(&scrolls_sideways_js(".review-table")),
        "true"
    );
    assert_eq!(stack.js_string(pane), before, "the pane moved");
    stack.assert_no_model_calls();
}
