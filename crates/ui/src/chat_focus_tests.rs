//! #454: the focused-finding layer carries the server's focused context, the explanation modes,
//! honest uncertainty and no ruling.

use super::*;

fn focused_finding() -> FindingContext {
    FindingContext {
        rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        severity: "high".to_string(),
        path: "src/handler.rs".to_string(),
        line: 150,
        snippet: "db.query(input)".to_string(),
        detail: "The query is built from the caller's input.".to_string(),
        repo: "acme/app".to_string(),
        project_id: "acme-project".to_string(),
        focused: "Rule SEC-NO-RAW-SQL-CONCAT-1: Never build SQL from strings\nThe code, lines 100 to 399 of src/handler.rs (the enclosing function):\n> 150: db.query(input)\n".to_string(),
        ..FindingContext::default()
    }
}

#[test]
fn the_focused_layer_carries_the_focused_context_and_the_explanation_modes() {
    let f = focused_finding();
    let ctx = ChatContext {
        project_open: true,
        project: Some(OpenProject {
            id: "acme-project".into(),
            name: "Acme".into(),
            ..OpenProject::default()
        }),
        finding: Some(f),
        ..ChatContext::default()
    };
    let prompt = ctx
        .routed_prompt(&[], "why was this flagged", 60_000)
        .system;
    let layer4 = &prompt[prompt
        .find("=== finding:focused")
        .expect("the focused piece")..];
    assert!(
        layer4.contains("Never build SQL from strings"),
        "the rule text: {layer4}"
    );
    assert!(
        layer4.contains("lines 100 to 399"),
        "the wide window: {layer4}"
    );
    for mode in [
        "Plain language",
        "How it would break or be exploited",
        "The strongest case that it is a false alarm",
        "A short checklist to check it by hand",
        "What the fix changes, and its risk",
        "Why this severity",
    ] {
        assert!(layer4.contains(mode), "{mode}: {layer4}");
    }
    assert!(layer4.contains("Say when you cannot tell"), "{layer4}");
    assert!(layer4.contains("what would settle it"), "{layer4}");
    assert!(layer4.contains("Never rule for the reviewer"), "{layer4}");
    assert!(!layer4.contains('\u{2014}'), "no em dash: {layer4}");
}

/// A read answers ONE ask: an answer for another row, or for an earlier ask of the same row, is
/// never taken for the row asked about now. It reads as still reading (Send stays blocked),
/// never as ready (another row's context sent) or failed (another ask's failure shown).
#[test]
fn a_focused_read_for_another_row_or_another_ask_is_still_reading() {
    let asked = FindingContext {
        site_key: "acme/app\u{0}src/handler.rs\u{0}00000000000000aa\u{0}0".to_string(),
        serial: 2,
        ..focused_finding()
    };
    let answer = |key: &str, serial: u64, result: Result<String, String>| FocusFetch {
        site_key: key.to_string(),
        serial,
        result: result.map(|text| FocusedText {
            text,
            ..FocusedText::default()
        }),
    };
    let other_row = "acme/app\u{0}src/other.rs\u{0}00000000000000bb\u{0}0";
    let ok = || Ok("FOCUSED-CONTEXT".to_string());
    assert_eq!(
        focus_read(Some(&asked), Some(&answer(&asked.site_key, 2, ok()))),
        FocusRead::Ready(FocusedText {
            text: "FOCUSED-CONTEXT".to_string(),
            ..FocusedText::default()
        }),
        "the answer for this ask is used"
    );
    assert_eq!(
        focus_read(Some(&asked), Some(&answer(other_row, 2, ok()))),
        FocusRead::Reading,
        "another row's answer"
    );
    assert_eq!(
        focus_read(Some(&asked), Some(&answer(&asked.site_key, 1, ok()))),
        FocusRead::Reading,
        "an earlier ask of the same row"
    );
    assert_eq!(
        focus_read(
            Some(&asked),
            Some(&answer(other_row, 1, Err("gone".to_string())))
        ),
        FocusRead::Reading,
        "another ask's failure"
    );
    assert_eq!(
        focus_read(Some(&asked), None),
        FocusRead::Reading,
        "nothing answered yet"
    );
}
