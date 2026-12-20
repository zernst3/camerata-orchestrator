use super::*;

#[test]
fn no_saved_sentence_says_scan_in_todays_words() {
    for (before, today) in BEFORE_THIS_BUILD {
        assert!(before.contains("scan"), "{before:?} is a saved sentence");
        assert!(
            !today.to_lowercase().contains("scan"),
            "{today:?} is today's words"
        );
        assert_eq!(todays_words(before), today, "{before:?}");
    }
}

#[test]
fn a_text_with_no_saved_sentence_is_borrowed_unchanged() {
    let text = "no rust files matched this inspection's file set";
    assert!(matches!(todays_words(text), Cow::Borrowed(t) if t == text));
}

#[test]
fn each_saved_sentence_reads_in_todays_words_inside_a_longer_text() {
    let cases = [
        (
            "no rust files matched this scan's file set",
            "no rust files matched this inspection's file set",
        ),
        (
            "2 of the 3 candidate site groups for ARCH-NO-COPIED-HANDLER-1 were not assessed this \
             scan (over the limit or no answer)",
            "2 of the 3 candidate site groups for ARCH-NO-COPIED-HANDLER-1 were not assessed in \
             this inspection (over the limit or no answer)",
        ),
        (
            "3 candidate site groups were found, but the assessment did not run in this scan \
             (deterministic-only scan), so the rule is reported as not assessed",
            "3 candidate site groups were found, but the assessment did not run in this \
             inspection (deterministic-only inspection), so the rule is reported as not assessed",
        ),
        (
            "eslint was never invoked for acme/portal this scan (no selected rule routed to it)",
            "eslint was never invoked for acme/portal in this inspection (no selected rule routed \
             to it)",
        ),
        (
            "Found by semgrep during this scan (SEC-1). This check has not yet been",
            "Found by semgrep during this inspection (SEC-1). This check has not yet been",
        ),
    ];
    for (before, today) in cases {
        assert_eq!(todays_words(before), today);
    }
}
