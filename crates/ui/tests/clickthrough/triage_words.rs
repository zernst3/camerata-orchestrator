//! The words of the review table explain themselves: a pointer on a head or a cell gets the
//! sentence as the browser's own hover text, and the keyboard gets the same text in a small box
//! without losing the table's keys.

use camerata_api_types::triage_words::{all_words, ColumnWord, WordPlace};

use super::support::{js_str, Seed, Stack};

/// The head of a column, as a JS expression.
fn head(label: &str) -> String {
    format!(
        "[...document.querySelectorAll('.review-table thead th')].find(th => th.textContent.trim() === {})",
        js_str(label)
    )
}

/// The review table with one group open, and in hand its first row that has an answer and an effort
/// in Stage 1.
fn open_a_row() -> Stack {
    let stack = Stack::open(Seed::Base);
    super::open_subgroup(
        &stack,
        "cat:security",
        "rule:SEC-NO-RAW-SQL-CONCAT-1",
        "sub:SEC-NO-RAW-SQL-CONCAT-1/0",
        1,
    );
    let row = "[...document.querySelectorAll('.site-row')]\
               .find(r => / (low|medium|high)$/.test(r.querySelector('.col-s1').textContent.trim()))";
    stack.wait_for("a row with an answer and an effort", &format!("!!{row}"));
    let place = stack.js_string(&format!(
        "({row}).querySelector('.site-loc').textContent.trim()"
    ));
    stack.click(".site-row .col-loc", &place);
    stack.wait_for(
        "the row in hand",
        &format!("({row}).classList.contains('focused')"),
    );
    stack
}

/// Move the pointer to the middle of `element` (a JS expression) and return the hover text the
/// browser shows there: the title of the nearest element under the pointer that has one.
fn hover_text(stack: &Stack, element: &str) -> String {
    let at = stack.js_string(&format!(
        "(() => {{ const e = {element}; e.scrollIntoView({{block: 'nearest', inline: 'nearest'}}); \
         const r = e.getBoundingClientRect(); \
         return (r.left + r.width / 2) + ' ' + (r.top + r.height / 2); }})()"
    ));
    let (x, y) = at.split_once(' ').expect("a point");
    let (x, y): (f64, f64) = (x.parse().unwrap(), y.parse().unwrap());
    stack.move_to(x, y);
    stack.wait_for(
        "the pointer on the word",
        &format!("!!({element}) && ({element}).matches(':hover')"),
    );
    stack.js_string(&format!(
        "(document.elementFromPoint({x}, {y}).closest('[title]') || {{title: ''}}).title"
    ))
}

/// The box the keyboard gets, or nothing.
const BOX: &str = "((document.querySelector('.word-help-bubble') || {}).textContent || '')";

/// Press Tab until `element` has the focus. Each press is waited for, so none is lost.
fn tab_to(stack: &Stack, element: &str) {
    stack.js("window.__tabFrom = null; true");
    for _ in 0..60 {
        stack.wait_for(
            "the focus moved on",
            "document.activeElement !== window.__tabFrom",
        );
        if stack.js_bool(&format!(
            "(window.__tabFrom = document.activeElement) === ({element})"
        )) {
            return;
        }
        stack.key("Tab");
    }
    panic!("60 presses of Tab never reached {element}");
}

#[test]
fn a_pointer_on_a_head_and_on_a_cell_reads_what_the_word_means() {
    let model = super::Model::load();
    let stack = open_a_row();
    for column in [ColumnWord::Kind, ColumnWord::Stage1, ColumnWord::Stage2] {
        stack.wait_for(
            "the head's text",
            &format!("({}).title !== ''", head(column.label())),
        );
        assert_eq!(
            hover_text(&stack, &head(column.label())),
            column.sentence(),
            "the head {}",
            column.label()
        );
    }
    let words = all_words();
    let sentence_and_word = |row: &str, cell: &str, places: &[WordPlace]| {
        let element = format!("({row}).querySelector('.{cell}')");
        let hover = hover_text(&stack, &element);
        let shown = stack.js_string(&format!("({element}).textContent.trim()"));
        assert!(
            words
                .iter()
                .filter(|w| places.contains(&w.place))
                .any(|w| hover.contains(w.sentence)),
            "{cell} {shown:?} does not say what it means: {hover:?}"
        );
        assert!(
            hover.contains(&shown),
            "{cell} {shown:?} is not in its hover: {hover:?}"
        );
    };
    let in_hand = "document.querySelector('.site-row.focused')";
    sentence_and_word(in_hand, "col-kind", &[WordPlace::Kind]);
    sentence_and_word(in_hand, "col-s1", &[WordPlace::Stage1]);
    // A row on the escalation queue has a word in Stage 2.
    let site = model.site("auth-01");
    let (path, line) = (
        site["path"].as_str().unwrap(),
        site["line"].as_u64().unwrap(),
    );
    let (category, rule, group, rows) =
        super::node_path_of(&stack, site["rule_id"].as_str().unwrap(), path, line);
    super::open_subgroup(&stack, &category, &rule, &group, rows);
    let place = format!("{path}:{line}");
    stack.click(".site-row .col-loc", &place);
    stack.wait_for(
        "the escalated row in hand",
        &format!("T.has('.site-row.focused .col-loc', {})", js_str(&place)),
    );
    sentence_and_word(
        in_hand,
        "col-s2",
        &[WordPlace::Escalation, WordPlace::Outlier],
    );
    stack.assert_no_model_calls();
}

#[test]
fn the_keyboard_gets_the_same_text_and_keeps_the_tables_keys() {
    let stack = open_a_row();
    let stage1 = head("Stage 1");
    stack.wait_for("the head's text", &format!("({stage1}).title !== ''"));
    stack.js("document.getElementById('camerata-tree-region').focus()");
    tab_to(&stack, &stage1);
    stack.wait_for(
        "the box of the head",
        &format!("{BOX} === {}", js_str(ColumnWord::Stage1.sentence())),
    );
    // Esc closes it and the head keeps the focus.
    stack.key("Escape");
    stack.wait_for("no box", &format!("{BOX} === ''"));

    let cell = "document.querySelector('.site-row.focused .col-s1')";
    tab_to(&stack, cell);
    stack.wait_for(
        "the box of the cell, whole and on the screen",
        &format!(
            "(() => {{ const b = document.querySelector('.word-help-bubble'); if (!b) return false; \
             const r = b.getBoundingClientRect(); \
             return b.textContent === ({cell}).title && r.width > 0 && r.left >= 0 && r.top >= 0 && \
             r.right <= innerWidth && r.bottom <= innerHeight; }})()"
        ),
    );
    // The next key is the table's own again: the row below comes in hand and the box is gone.
    let before = stack.js_string("document.querySelector('.site-row.focused .site-loc').id");
    stack.key("ArrowDown");
    stack.wait_for(
        "the next row in hand",
        &format!(
            "!!document.querySelector('.site-row.focused') && \
             document.querySelector('.site-row.focused .site-loc').id !== {}",
            js_str(&before)
        ),
    );
    stack.wait_for(
        "the focus on the table",
        &format!("{BOX} === '' && document.activeElement.id === 'camerata-tree-region'"),
    );
    stack.key("ArrowUp");
    stack.wait_for(
        "the first row in hand again",
        &format!(
            "(document.querySelector('.site-row.focused .site-loc') || {{}}).id === {}",
            js_str(&before)
        ),
    );
    stack.assert_no_model_calls();
}

/// A scroll takes the row in hand off the page, and with it the cell that has the focus. The
/// browser then leaves the focus on nothing, so the arrow keys did nothing until a click. The
/// grouped order keeps the row drawn; the flat one does not.
#[test]
fn a_scroll_that_takes_the_focused_cell_away_leaves_the_keys_with_the_table() {
    let stack = Stack::open(Seed::Base);
    super::page_stays::flat(&stack);
    stack.wait_for("a first row", "T.count('.site-row .col-loc') > 0");
    stack.click(".site-row .col-loc", "");
    let cell = "document.querySelector('.site-row.focused .col-s1')";
    stack.wait_for("the row in hand", &format!("!!{cell}"));
    let first = stack.js_string("document.querySelector('.site-row.focused .site-loc').id");
    stack.js("document.getElementById('camerata-tree-region').focus()");
    tab_to(&stack, cell);
    stack.wait_for("the box of the cell", &format!("{BOX} !== ''"));

    // Count what the script reads of the heads while only rows change under them.
    stack.js(
        "(() => { const all = document.querySelectorAll.bind(document); window.__headReads = 0; \
         document.querySelectorAll = (q) => { \
           if (q === '.review-table thead th') window.__headReads += 1; return all(q); }; \
         return true; })()",
    );
    stack.js(
        "(() => { const s = document.querySelector('#camerata-tree-region .review-table \
         [id^=\"chorale-scroll-\"]:not([id$=\"-kb\"])'); s.scrollTop = s.scrollHeight; \
         return s.scrollTop; })()",
    );
    stack.wait_for(
        "the row in hand off the page",
        &format!("!document.getElementById({})", js_str(&first)),
    );
    stack.wait_for(
        "the focus on the table and no box",
        &format!("{BOX} === '' && document.activeElement.id === 'camerata-tree-region'"),
    );
    assert_eq!(
        stack.js("window.__headReads").as_i64(),
        Some(0),
        "the heads are the same, so they are not read again"
    );

    // The next key moves on from the row that was in hand, and the one after that too.
    let mut before = first;
    for _ in 0..2 {
        stack.key("ArrowDown");
        stack.wait_for(
            "the next row in hand",
            &format!(
                "!!document.querySelector('.site-row.focused .site-loc') && \
                 document.querySelector('.site-row.focused .site-loc').id !== {}",
                js_str(&before)
            ),
        );
        before = stack.js_string("document.querySelector('.site-row.focused .site-loc').id");
    }
    stack.assert_no_model_calls();
}
