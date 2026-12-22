//! Markdown from outside, read on a real screen: the description of a unit of work and the context a
//! person adds to it. HTML in the text shows as text, a link opens only as a web page and an image
//! is a link to it. The clean twin, ordinary Markdown typed by hand, still renders and is still there
//! after the page is loaded again.

use serde_json::json;

use super::full_app::{GOVERNED_DEVELOPMENT, INSPECTION};
use super::support::{Seed, SeededProject, Stack};

const DESCRIPTION: &str = "Totals round the wrong way.\n\n\
     <img src=\"nowhere.png\" onerror=\"window.planted = true\">\n\n\
     [run me](javascript:window.planted=true)\n\n\
     ![a chart](https://example.com/chart.png)";

const TYPED: &str = "Read **this** first: [the guide](https://example.com/guide)";

/// The rendered texts of the unit on screen.
const BODY: &str = ".wi-detail-body";

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project with one native unit of work whose description holds HTML.
    pub const UnitWithHtmlInItsText: Seed = Seed::variant("base").then(a_unit_with_html);
}

fn a_unit_with_html(project: &SeededProject) {
    let unit = project.post(
        "/api/uow/native",
        &json!({ "title": "Acme checkout fix", "description": DESCRIPTION }),
    );
    assert!(unit["uow_id"].is_string(), "{unit}");
}

fn open_the_unit(stack: &Stack) {
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&GOVERNED_DEVELOPMENT);
    stack.click(".govdev-uow-cardmain", "");
    stack.wait_text(BODY, "Totals round the wrong way.");
}

/// How many elements `selector` finds inside the rendered texts.
fn built(stack: &Stack, selector: &str) -> String {
    stack.js_string(&format!(
        "String(document.querySelectorAll('{BODY} {selector}').length)"
    ))
}

#[test]
fn html_in_a_description_shows_as_text_and_ordinary_markdown_still_renders() {
    let stack = Stack::open_app(Seed::UnitWithHtmlInItsText);
    open_the_unit(&stack);

    // The planted case: the tag is on screen as text and nothing was built from it.
    stack.wait_text(BODY, "<img src=\"nowhere.png\"");
    stack.wait_text(BODY, "run me");
    assert_eq!(built(&stack, "img"), "0", "an image element was built");
    assert_eq!(built(&stack, "[onerror]"), "0");
    assert_eq!(built(&stack, "a[href^=\"javascript\"]"), "0");
    assert_eq!(
        built(&stack, "a[href=\"https://example.com/chart.png\"]"),
        "1",
        "an image is a link to it"
    );
    assert!(!stack.js_bool("window.planted === true"), "the text ran");

    // The clean twin, typed as a person does.
    stack.click(".btn-secondary", "Add context");
    stack.type_into("textarea.clarify-q", "", TYPED);
    let before_save = stack.mark();
    stack.click(".btn-run", "Save context");
    stack.wait_text(&format!("{BODY} strong"), "this");
    let link = "a[href=\"https://example.com/guide\"]";
    assert_eq!(built(&stack, link), "1", "an ordinary link is a link");

    // It was saved, and reads the same after the page is loaded again.
    stack.settle(before_save, &["/intake/context"]);
    stack.reload();
    open_the_unit(&stack);
    stack.wait_text(&format!("{BODY} strong"), "this");
    assert_eq!(built(&stack, link), "1");
    assert_eq!(built(&stack, "img"), "0");
    assert!(!stack.js_bool("window.planted === true"), "the text ran");
    stack.assert_no_model_calls();
}
