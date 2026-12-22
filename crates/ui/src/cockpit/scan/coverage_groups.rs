//! The scan coverage list says each note once (#1583): notes that carry a repository and the same
//! tool and text are one group with a repo count and the repos under it. A note about the whole
//! scan (no repository) stays its own entry. The header count stays the number of notes, so the
//! grouping hides nothing.

use super::wire::CoverageNoteView;

/// One line of the coverage list: a tool, a message, and the repos it applies to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CoverageGroup {
    pub tool: String,
    pub message: String,
    /// Sorted by name, no repeats. Empty for a note about the whole scan.
    pub repos: Vec<String>,
}

/// Group `notes` by (tool, message) among the notes that name a repository; the rest stay as they
/// are. Largest groups first, then the order the notes arrived in.
pub(super) fn group_coverage_notes(notes: &[CoverageNoteView]) -> Vec<CoverageGroup> {
    let mut groups: Vec<CoverageGroup> = Vec::new();
    for note in notes {
        match note.named_repo() {
            None => groups.push(CoverageGroup {
                tool: note.tool.clone(),
                message: note.message.clone(),
                repos: Vec::new(),
            }),
            Some(repo) => {
                let found = groups.iter_mut().find(|g| {
                    !g.repos.is_empty() && g.tool == note.tool && g.message == note.message
                });
                match found {
                    Some(g) => {
                        if !g.repos.iter().any(|r| r == repo) {
                            g.repos.push(repo.to_string());
                        }
                    }
                    None => groups.push(CoverageGroup {
                        tool: note.tool.clone(),
                        message: note.message.clone(),
                        repos: vec![repo.to_string()],
                    }),
                }
            }
        }
    }
    for g in groups.iter_mut() {
        g.repos.sort();
    }
    // Stable: equal sizes keep the arrival order.
    groups.sort_by_key(|g| std::cmp::Reverse(g.repos.len()));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(tool: &str, repo: Option<&str>, message: &str) -> CoverageNoteView {
        CoverageNoteView {
            tool: tool.to_string(),
            message: message.to_string(),
            repo: repo.map(str::to_string),
        }
    }

    #[test]
    fn the_same_note_on_many_repos_is_one_group_with_its_repos_sorted() {
        let notes = vec![
            note("unrouted", Some("acme/web"), "Could not preview R-1"),
            note("unrouted", Some("acme/api"), "Could not preview R-1"),
        ];
        let groups = group_coverage_notes(&notes);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].repos, vec!["acme/api", "acme/web"]);
    }

    #[test]
    fn different_text_splits_and_a_note_without_a_repo_stays_alone() {
        let notes = vec![
            note("unrouted", Some("acme/api"), "Could not preview R-1"),
            note("unrouted", Some("acme/api"), "Could not preview R-2"),
            note("runtime-eol", None, "Not checked: acme/api Node range"),
            note("runtime-eol", None, "Not checked: acme/api Node range"),
        ];
        let groups = group_coverage_notes(&notes);
        assert_eq!(groups.len(), 4, "{groups:?}");
        assert!(groups.iter().filter(|g| g.repos.is_empty()).count() == 2);
    }

    #[test]
    fn the_biggest_group_comes_first() {
        let notes = vec![
            note("unrouted", Some("acme/api"), "A"),
            note("unrouted", Some("acme/api"), "B"),
            note("unrouted", Some("acme/web"), "B"),
        ];
        let groups = group_coverage_notes(&notes);
        assert_eq!(groups[0].message, "B");
        assert_eq!(groups[0].repos.len(), 2);
    }
}
