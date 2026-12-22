//! The Projects home's search (#1252): which projects a typed text shows, and the line that counts
//! them. Pure: no clock, no network, no screen.

/// Whether a project named `name` shows while the search box holds `query`: the name contains the
/// text, whatever the letter case and the spaces around the text. A blank text shows every project.
pub fn matches_search(name: &str, query: &str) -> bool {
    name.to_lowercase().contains(&query.trim().to_lowercase())
}

/// The count line over the list: "3 projects", or "Showing 1 of 3 projects" while the search hides
/// any of them.
pub fn count_line(shown: usize, total: usize) -> String {
    let noun = if total == 1 { "project" } else { "projects" };
    if shown < total {
        format!("Showing {shown} of {total} {noun}")
    } else {
        format!("{total} {noun}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_matches_whatever_the_case_and_the_outer_spaces() {
        for query in ["portal", "PORTAL", "  Portal\t", "me po", "", "   "] {
            assert!(matches_search("Acme Portal", query), "{query:?}");
        }
        for query in ["portals", "acme  portal", "p-1"] {
            assert!(!matches_search("Acme Portal", query), "{query:?}");
        }
        assert!(matches_search("\u{c9}cole", "\u{e9}co"), "not ASCII only");
    }

    #[test]
    fn the_count_line_has_the_right_plural_and_says_when_some_are_hidden() {
        for (shown, total, line) in [
            (1, 1, "1 project"),
            (3, 3, "3 projects"),
            (1, 3, "Showing 1 of 3 projects"),
            (0, 3, "Showing 0 of 3 projects"),
            (0, 1, "Showing 0 of 1 project"),
        ] {
            assert_eq!(count_line(shown, total), line);
        }
    }
}
