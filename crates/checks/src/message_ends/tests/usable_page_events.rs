//! What a listener of the page reads of a message only when another field of it is true.

use super::{repo, Seen};

fn seen(detail: &str) -> Seen {
    let code = format!("window.addEventListener(\"shop:paid\", (e) => {{ if (e.detail.on) show(e.detail.total.toFixed()); }});\nwindow.dispatchEvent(new CustomEvent(\"shop:paid\", {{ detail: {detail} }}));\n");
    repo(&[("src/a.ts", &code)])
}

#[test]
fn a_field_that_is_read_under_a_condition_is_compared() {
    let lines = |seen: &Seen| seen.found.lines(&seen.lists);
    let right = seen("{ on: true, total: 3 }");
    assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
    let other = seen("{ on: true, sum: 3 }");
    assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
    // The code never gets to the place that reads it.
    let never = seen("{ on: false, sum: 3 }");
    assert!(never.found.differences.is_empty(), "{:#?}", lines(&never));
}
