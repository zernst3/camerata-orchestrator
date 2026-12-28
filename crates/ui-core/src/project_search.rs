//! The search over the Projects home (#1252): which projects it shows and the count line over them.

/// Whether a project named `name` is shown while `search` is in the box: its name contains the
/// text, whatever the case of the letters and with the spaces around the text left out. An empty
/// box shows every project.
pub fn matches(name: &str, search: &str) -> bool {
    name.to_lowercase().contains(&search.trim().to_lowercase())
}

/// The line over the list: "3 projects", and "Showing 1 of 3 projects" while some are hidden.
pub fn count_line(shown: usize, all: usize) -> String {
    let noun = if all == 1 { "project" } else { "projects" };
    if shown == all {
        format!("{all} {noun}")
    } else {
        format!("Showing {shown} of {all} {noun}")
    }
}

/// In place of the list when no name matches. It names the text as it was typed.
pub fn no_match(search: &str) -> String {
    format!("No projects match \"{search}\".")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_matches_whatever_the_case_and_the_spaces_around_the_text() {
        for search in ["", "   ", "acme", " ACME ", "me po", "Acme Portal"] {
            assert!(matches("Acme Portal", search), "{search:?}");
        }
        for search in ["acme  portal", "portals", "acme/portal", "."] {
            assert!(!matches("Acme Portal", search), "{search:?}");
        }
        assert!(matches("ÉCOLE", "école"));
    }

    #[test]
    fn the_line_counts_with_the_right_plural() {
        assert_eq!(count_line(1, 1), "1 project");
        assert_eq!(count_line(3, 3), "3 projects");
        assert_eq!(count_line(1, 3), "Showing 1 of 3 projects");
        assert_eq!(count_line(0, 1), "Showing 0 of 1 project");
    }

    #[test]
    fn the_sentence_quotes_the_text_as_it_was_typed() {
        assert_eq!(no_match(" acme"), "No projects match \" acme\".");
    }
}
