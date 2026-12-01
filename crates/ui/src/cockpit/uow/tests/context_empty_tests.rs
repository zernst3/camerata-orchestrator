//! Tests for `is_context_empty`.

use super::is_context_empty;

#[test]
fn empty_string_is_empty() {
    assert!(is_context_empty(""));
}

#[test]
fn whitespace_only_is_empty() {
    assert!(is_context_empty("   "));
    assert!(is_context_empty("\t\n"));
}

#[test]
fn non_empty_string_is_not_empty() {
    assert!(!is_context_empty("some context"));
    assert!(!is_context_empty("  padded  "));
}
