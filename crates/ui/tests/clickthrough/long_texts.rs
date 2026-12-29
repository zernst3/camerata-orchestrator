//! Long texts from data, clicked through in the whole app with the longest text of the rule
//! library: closed they are a few lines, the button and the keyboard open and close them, the id
//! of a rule in them opens that rule, and nothing runs off the side of a narrow or a wide window.

use serde_json::{json, Value};

use super::review_queue_parity::{pick_order, reach_review, wait_flat};
use super::support::{get_json, js_str, Seed, SeededProject, Stack};

/// The rule of the base fixture's `sql-02` site, which gets the longest text as its standard.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const PLACE: &str = "src/orders/repo.rs:77";
const LONG: Seed = Seed::variant("base").then(cite_the_longest_text);

const CITED: &str = ".site-detail [data-control='cited-standard']";
const TOGGLE: &str =
    ".site-detail [data-control='cited-standard'] [data-control='long-text-toggle']";
const REST: &str = ".site-detail [data-control='cited-standard'] .long-rest";

fn directive(rule: &Value) -> &str {
    rule["options"][0]["directive"].as_str().unwrap_or_default()
}

fn words(rule: &Value) -> usize {
    directive(rule).split_whitespace().count()
}

/// The rule of the library with the longest text of its first option.
fn longest(server: &str) -> Value {
    let rules = get_json(&format!("{server}/api/corpus-rules"));
    let rules = rules.as_array().expect("the rule library").clone();
    let longest = rules.into_iter().max_by_key(words).expect("a rule");
    assert!(words(&longest) > 1000, "{} words", words(&longest));
    longest
}

fn cite_the_longest_text(project: &SeededProject) {
    let mut rule = longest(project.server);
    rule["id"] = json!(RULE);
    rule["default_option"] = rule["options"][0]["id"].clone();
    let report = json!({
        "files_scanned": 1, "gated": false, "repos": ["acme/portal"],
        "findings": [{
            "repo": "acme/portal", "path": "src/orders/repo.rs", "line": 77, "rule_id": RULE,
            "severity": "high", "snippet": "format!(\"SELECT\")", "detail": "A query.",
            "status": "active", "kind": "defect",
        }],
        "proposed_rules": [rule],
        "recommendations": {},
    });
    project.post(
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

/// Whether the rest of the text can be seen.
fn wait_open(stack: &Stack, open: bool) {
    stack.wait_for(
        if open {
            "the text to open"
        } else {
            "the text to close"
        },
        &format!(
            "document.querySelector({rest}).getClientRects().length {is} 0 && \
             document.querySelector({toggle}).getAttribute('aria-expanded') === '{open}'",
            rest = js_str(REST),
            toggle = js_str(TOGGLE),
            is = if open { ">" } else { "===" },
        ),
    );
}

fn height(stack: &Stack, selector: &str) -> f64 {
    stack
        .js(&format!(
            "document.querySelector({}).getBoundingClientRect().height",
            js_str(selector)
        ))
        .as_f64()
        .expect("a height")
}

/// Nothing in the cited standard is wider than its place, and no paragraph is a wall.
fn assert_readable(stack: &Stack, width: u32) {
    let wide = stack.js_string(&format!(
        "[...document.querySelectorAll({all})].filter(e => \
           e.getBoundingClientRect().right > document.querySelector({cited})\
             .getBoundingClientRect().right + 1).map(e => e.className).join(', ')",
        all = js_str(&format!("{CITED} *")),
        cited = js_str(CITED),
    ));
    assert_eq!(wide, "", "runs off the side at {width}");
    let most = stack
        .js(&format!(
            "Math.max(...[...document.querySelectorAll({})]\
             .map(e => e.textContent.split(/\\s+/).length))",
            js_str(&format!("{CITED} .long-par, {CITED} .long-item"))
        ))
        .as_f64()
        .expect("a number of words");
    assert!(most <= 200.0, "one paragraph has {most} words");
}

#[test]
fn the_cited_standard_opens_closes_and_leads_to_the_rules_it_names() {
    let stack = Stack::open_app(LONG);
    let text = directive(&longest(&format!(
        "http://127.0.0.1:{}",
        stack.app_server().port
    )))
    .to_string();
    let first = text
        .split_inclusive(". ")
        .next()
        .expect("a sentence")
        .trim();
    let last = text.trim().rsplit(". ").next().expect("a last sentence");

    reach_review(&stack);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    for (width, height_of_window) in [(1000, 900), (1600, 900)] {
        stack.set_window(width, height_of_window);
        stack.click(".review-table .site-row .col-loc", PLACE);
        stack.wait_text(CITED, first);
        wait_open(&stack, false);
        let closed = height(&stack, CITED);
        assert!(closed < 220.0, "closed it is {closed} high at {width}");
        assert_readable(&stack, width);
        // What a decision needs is there without opening anything.
        assert!(stack.text(".site-detail").contains("Severity"));

        // By keyboard: Enter opens, Space closes, and the keyboard stays on the button.
        stack.js(&format!(
            "document.querySelector({}).focus({{preventScroll: true}})",
            js_str(TOGGLE)
        ));
        stack.key("Enter");
        wait_open(&stack, true);
        assert!(stack.text(CITED).contains(last), "the end can be read");
        assert!(height(&stack, CITED) > 3.0 * closed);
        assert_readable(&stack, width);
        stack.key(" ");
        wait_open(&stack, false);

        // By mouse, and the same words are there: whole, in order, once.
        stack.click(TOGGLE, "Show all");
        wait_open(&stack, true);
        let shown = stack.js_string(&format!(
            "[...document.querySelectorAll({})].map(e => e.textContent).join(' ')",
            js_str(&format!("{CITED} .long-par, {CITED} .long-item"))
        ));
        let squeezed = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(squeezed(&shown), squeezed(&text));
        stack.click(TOGGLE, "Show less");
        wait_open(&stack, false);
    }

    // The id of a rule opens it over the page; Esc closes that window only.
    stack.click(TOGGLE, "Show all");
    wait_open(&stack, true);
    let other = "SUPABASE-AUTH-EDGE-JWT-1";
    stack.click(&format!("{CITED} [data-control='rule-ref']"), other);
    stack.wait_rule_text(Some(other));
    stack.key("Escape");
    stack.wait_rule_text(None);
    stack.wait_for(
        "the keyboard to be back on the id",
        &format!("document.activeElement.textContent === '{other}'"),
    );
    wait_open(&stack, true);
    stack.wait_screen_name("Inspection");
    stack.assert_no_model_calls();
}
