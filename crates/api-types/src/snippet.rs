//! What "the code around a finding" means on both ends of the wire (work order B.3).
//!
//! The batch context endpoint (`POST /api/onboard/finding-context/batch`) cuts a window of
//! [`CONTEXT_RADIUS`] lines either side of a finding's line and reports whether the line still
//! matches the finding's stored snippet; the detail pane checks the same two things on a window it
//! cuts itself from a file the viewer holds. The radius and the comparison are defined here, once,
//! so the server and the pane cannot disagree about either.

/// Lines of context either side of the finding's own line.
pub const CONTEXT_RADIUS: usize = 3;

/// Whether a line's current text still contains, or is contained by, the first line of the
/// stored snippet, both trimmed. An empty `expect` has nothing to compare against and matches. A
/// blank `actual` matches no snippet: "contained by" must not make an empty line a match for
/// everything, which would let a caller probe a line the display blanks out.
///
/// `actual` must be the line as it is DISPLAYED, that is redacted in the context of its whole
/// file: the stored snippet was redacted when it was built, so a comparison against an unredacted
/// line would let a caller learn the contents of a line the display hides.
pub fn line_matches_snippet(actual: &str, expect: &str) -> bool {
    let (actual, expect) = (actual.trim(), expect.trim());
    expect.is_empty()
        || (!actual.is_empty() && (actual.contains(expect) || expect.contains(actual)))
}

/// The capture that holds the line of code an outside tool (eslint, semgrep) named, masked like
/// every other quoted line. Such a row's snippet is the tool's message, and the snippet is part of
/// the key a decision is stored by, so the code stands beside it and not in its place.
pub const CODE_LINE_CAPTURE: &str = "code_line";

/// The snippet of a problem no line could be read for: a stand-in in words, never code. It is part
/// of the key a decision is stored by, so it stays word for word.
pub const NO_LINE_SNIPPET: &str = "A problem seen outside its part was not settled";

/// The name our own checks for a person to judge carry where an outside tool's row carries its own.
const OWN_CHECKS: &str = "camerata-arch";

/// Whether `preview_tool` names an outside tool: a linter, not one of our own checks.
pub fn is_outside_tool(preview_tool: Option<&str>) -> bool {
    preview_tool.is_some_and(|tool| tool != OWN_CHECKS)
}

/// The code a row shows. An outside tool's row shows the line it named (`code_line`), or nothing
/// when the inspection was saved before that line was kept: never the tool's message. A row with
/// no readable line shows nothing. Every other row shows its snippet.
pub fn code_shown<'a>(
    snippet: &'a str,
    preview_tool: Option<&str>,
    code_line: Option<&'a str>,
) -> &'a str {
    if is_outside_tool(preview_tool) {
        code_line.unwrap_or_default()
    } else if snippet == NO_LINE_SNIPPET {
        ""
    } else {
        snippet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linter_row_shows_the_code_and_never_the_linters_message() {
        let message = "Unexpected any. Specify a different type.";
        let code = "const x: any = load();";
        assert_eq!(code_shown(message, Some("eslint"), Some(code)), code);
        assert_eq!(code_shown(message, Some("eslint"), None), "");
    }

    #[test]
    fn every_other_row_shows_its_own_code() {
        assert_eq!(code_shown("eval(x)", None, None), "eval(x)");
        assert_eq!(code_shown("eval(x)", Some(OWN_CHECKS), None), "eval(x)");
        assert_eq!(code_shown(NO_LINE_SNIPPET, None, None), "");
    }

    #[test]
    fn containment_either_way_on_trimmed_text() {
        assert!(line_matches_snippet("  let x = 1;  ", "let x = 1;"));
        assert!(
            line_matches_snippet("let x", "let x = 1;"),
            "a truncated line"
        );
        assert!(line_matches_snippet("anything", "  "), "nothing to compare");
        assert!(line_matches_snippet("", ""));
        assert!(
            !line_matches_snippet("", "let x = 1;"),
            "a blank line matches nothing"
        );
        assert!(!line_matches_snippet("   ", "let x = 1;"));
        assert!(!line_matches_snippet("let y = 2;", "let x = 1;"));
    }

    #[test]
    fn the_radius_is_three() {
        assert_eq!(CONTEXT_RADIUS, 3);
    }
}
