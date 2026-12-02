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
    let prompt = unified_system_prompt("", "", None, Some(&f), None, None, None, None);
    let layer4 = &prompt[prompt
        .find("=== LAYER 4: FOCUSED FINDING")
        .expect("layer 4")..];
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
