//! `fetch` with something else in its place. One such file counts for the whole app: a call says
//! nothing certain any more when `fetch` may send another request than the one written.

use super::lines;

/// The call in `a.ts` when `setup.ts` holds `setup`.
fn beside(setup: &str) -> String {
    lines(&[("a.ts", "fetch('/api/a');"), ("setup.ts", setup)]).swap_remove(0)
}

const AS_WRITTEN: &str = "a.ts:1 GET /api/a";
const CHANGED: &str = "a.ts:1 ? changed";

#[test]
fn a_question_about_fetch_puts_nothing_in_its_place() {
    for setup in [
        "if (window.fetch === mine) log(1);",
        "if (window.fetch == null) log(1);",
        "const known = globalThis.fetch || mine;",
        "log(window.fetch !== mine ? 1 : 2);",
    ] {
        assert_eq!(beside(setup), AS_WRITTEN, "{setup}");
    }
    for setup in [
        "window.fetch = mine;",
        "window.fetch ??= mine;",
        "window.fetch ||= mine;",
        "if (window.fetch !== mine) window.fetch = mine;",
    ] {
        assert_eq!(beside(setup), CHANGED, "{setup}");
    }
}
