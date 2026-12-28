//! The two floating buttons (the terminal and the chat) never keep the end of a page: scrolled to
//! its end, no text of the page is under them. And the hint of the search over the saved
//! inspections is readable in a small window.

use super::full_app::INSPECTION;
use super::support::{Screen, Seed, Stack};

const RULES: Screen = Screen {
    tab: "Rules",
    shows: (".h1", "Rules"),
    boot_reads: &[],
};

/// `(page, seen)`: the page scrolled to its end, and each piece of its text that can be seen there,
/// as `[text, box]`. Text that a closed section or a list with its own scrolling hides cannot be seen.
const TEXT_AT_THE_END: &str = r#"
  const page = document.querySelector('.cockpit-scroll');
  page.scrollTop = page.scrollHeight;
  const seen = [];
  const open = new Map([[page, [-Infinity, Infinity]]]);
  const window_of = (el) => {
    if (!open.has(el)) {
      let [top, bottom] = window_of(el.parentElement);
      if (getComputedStyle(el).overflowY !== 'visible') {
        const box = el.getBoundingClientRect();
        [top, bottom] = [Math.max(top, box.top), Math.min(bottom, box.bottom)];
      }
      open.set(el, [top, bottom]);
    }
    return open.get(el);
  };
  const walker = document.createTreeWalker(page, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (!n.textContent.trim() || !n.parentElement.checkVisibility()) { continue; }
    const [top, bottom] = window_of(n.parentElement);
    const range = document.createRange();
    range.selectNodeContents(n);
    for (const r of range.getClientRects()) {
      const part = { left: r.left, right: r.right, top: Math.max(r.top, top), bottom: Math.min(r.bottom, bottom) };
      if (r.width > 0 && part.bottom > part.top) { seen.push([n.textContent.trim(), part]); }
    }
  }
"#;

/// The first piece of text under a floating button, or "".
const TEXT_UNDER_A_BUTTON: &str = r#"
  const buttons = [...document.querySelectorAll('.chat-fab, .term-fab')]
    .map((b) => b.getBoundingClientRect());
  if (buttons.length !== 2) { return 'there are ' + buttons.length + ' floating buttons'; }
  const under = seen.find(([, r]) => buttons.some((b) =>
    r.left < b.right && r.right > b.left && r.top < b.bottom && r.bottom > b.top));
  return under ? under[0] : '';
"#;

/// How much room the end of the page keeps below its last text, in pixels.
const ROOM_AT_THE_END: &str = r#"
  return page.getBoundingClientRect().bottom - Math.max(...seen.map(([, r]) => r.bottom));
"#;

/// Reads `what` of the text at the end of the page.
fn at_the_end(what: &str) -> String {
    format!("(() => {{ {TEXT_AT_THE_END} {what} }})()")
}

fn the_end_of_the_page_is_free(stack: &Stack, page: &str) {
    for (width, height) in [(1280, 720), (900, 560)] {
        stack.set_window(width, height);
        stack.wait_frames(3);
        let covered = stack.js_string(&at_the_end(TEXT_UNDER_A_BUTTON));
        assert_eq!(covered, "", "{page} in a window of {width}x{height}");
        // The buttons reach 68px up from the bottom edge.
        let room = stack
            .js(&at_the_end(ROOM_AT_THE_END))
            .as_f64()
            .unwrap_or_default();
        assert!(
            room >= 68.0,
            "{page} in a window of {width}x{height} keeps {room}px at its end"
        );
    }
}

#[test]
fn no_text_stays_under_the_floating_buttons_at_the_end_of_a_page() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    the_end_of_the_page_is_free(&stack, "the Inspection screen");
    stack.propose_rules();
    the_end_of_the_page_is_free(&stack, "the Inspection screen with rules");
    stack.open_screen(&RULES);
    the_end_of_the_page_is_free(&stack, "the Rules screen");
    stack.assert_no_model_calls();
}

#[test]
fn the_search_over_the_saved_inspections_shows_its_whole_hint_in_a_small_window() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    stack.wait_for_start_on();
    stack.start_and_finish();
    // Come back to the project as a new visit: its saved inspections are listed.
    stack.reload();
    let landing = Screen {
        tab: "Inspection",
        shows: (
            ".saved-inspections-screen .history-heading",
            "Saved inspections",
        ),
        boot_reads: &["/inspection-history"],
    };
    let before = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(".onboard-leave-actions button", "Set up a new inspection");
    stack.click(
        ".onboard-leave-actions button",
        "Confirm: set up a new inspection",
    );
    stack.open_screen_meanwhile(&landing);
    stack.settle(before, landing.boot_reads);
    stack.wait_for(
        "the search over the saved inspections",
        "!!document.querySelector('.history-search')",
    );
    for (width, height) in [(1280, 720), (900, 560), (760, 560)] {
        stack.set_window(width, height);
        stack.wait_frames(3);
        let sizes = stack.js_string(
            r#"(() => {
              const field = document.querySelector('.history-search');
              const style = getComputedStyle(field);
              const pen = document.createElement('canvas').getContext('2d');
              pen.font = style.font;
              const hint = pen.measureText(field.placeholder).width;
              const room = field.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
              return hint <= room ? '' : 'the hint needs ' + hint + 'px and has ' + room + 'px';
            })()"#,
        );
        assert_eq!(sizes, "", "in a window of {width}x{height}");
    }
    stack.assert_no_model_calls();
}
