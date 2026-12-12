//! #996 item 3 (owner ruling): well-known text files with no extension count as docs. One fixed
//! list, matched on the file name with case ignored. Anything else keeps today's treatment.

use super::files::{is_admissible_text, text_kind, TextKind};

#[test]
fn each_well_known_name_is_docs_whatever_its_case_and_folder() {
    for name in [
        "LICENSE",
        "LICENCE",
        "COPYING",
        "NOTICE",
        "AUTHORS",
        "CONTRIBUTORS",
        "CHANGELOG",
        "README",
    ] {
        for path in [
            name.to_string(),
            name.to_ascii_lowercase(),
            format!("packages/acme-ui/{name}"),
            format!("docs/{}", capitalized(name)),
        ] {
            assert_eq!(text_kind(&path), Some(TextKind::Docs), "{path}");
            assert!(is_admissible_text(&path), "{path}");
        }
    }
}

fn capitalized(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// Anything else keeps today's treatment: an extensionless name not on the list, a name that only
/// starts with one on the list, and a name on the list with an extension (judged by its extension,
/// as before).
#[test]
fn anything_else_keeps_its_treatment() {
    for path in ["run", "notes", "LICENSES", "README-old", "bin/AUTHORS_x"] {
        assert_eq!(text_kind(path), None, "{path}");
        assert!(!is_admissible_text(path), "{path}");
    }
    assert_eq!(text_kind("README.md"), Some(TextKind::Docs));
    assert_eq!(text_kind("CHANGELOG.rst"), None);
    assert_eq!(text_kind("Makefile"), Some(TextKind::Build));
}
