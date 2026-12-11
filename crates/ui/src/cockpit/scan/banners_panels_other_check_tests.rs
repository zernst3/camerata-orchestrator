//! #911: the app's list of what did not run prints the Not checked row of a rule whose tool did
//! not run but which has findings from another check in the shared builder's words, the same
//! words the PDF and the workbook print.

use super::*;
use camerata_api_types::not_checked::{
    not_reviewed_row_for_final_rows, not_reviewed_with_findings_from_other_checks,
};

const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const PASS: &str = "commodity taint pass";

/// The banner over the disclosure as the server sends it: the rule id, then the builder's text.
fn render(findings: usize) -> String {
    render_text(&not_reviewed_with_findings_from_other_checks(
        PASS, findings,
    ))
}

/// The banner over a disclosure whose text is `text`.
fn render_text(text: &str) -> String {
    #[derive(Clone, PartialEq, Props)]
    struct Case {
        failed_passes: Vec<FailedPassView>,
    }
    fn harness(case: Case) -> Element {
        rsx! { IncompletePassesBanner { failed_passes: case.failed_passes, compact: false } }
    }
    let wire = serde_json::json!({
        "repo": "acme/app",
        "pass": PASS,
        "reason": format!("{RULE}: {text}"),
        "class": "content",
        "scope_note": true,
    });
    let view: FailedPassView = serde_json::from_value(wire).expect("a disclosure");
    let mut vdom = VirtualDom::new_with_props(
        harness,
        Case {
            failed_passes: vec![view],
        },
    );
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

#[test]
fn the_app_prints_the_not_checked_row_in_the_shared_words_singular_and_plural() {
    for n in [1, 2] {
        let html = render(n);
        let expected = not_reviewed_with_findings_from_other_checks(PASS, n);
        assert!(html.contains(RULE), "{html}");
        assert!(html.contains(&expected), "{expected:?} in {html}");
    }
    assert!(render(1).contains("The finding under this rule came from another check"));
    assert!(render(2).contains("The findings under this rule came from other checks"));
}

/// #937: the server writes the row again from the final rows, so a rule whose findings were all
/// merged away or ruled out arrives with the text that claims no finding, and the banner prints
/// it as written: no "finding" word over no finding.
#[test]
fn the_app_prints_the_row_with_no_finding_left_as_written() {
    let text = not_reviewed_row_for_final_rows(PASS, 0);
    let html = render_text(&text);
    assert!(html.contains(RULE), "{html}");
    assert!(html.contains(&text), "{text:?} in {html}");
    assert!(!html.contains("came from another check"), "{html}");
    assert!(!html.contains("came from other checks"), "{html}");
}
