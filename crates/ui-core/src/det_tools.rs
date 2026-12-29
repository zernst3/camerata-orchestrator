//! What the progress panel calls each check that runs without a model, and what it does.
//!
//! The server's keys (`architectural`, `dep-audit` and the rest) stay as they are in the job and in
//! saved inspections. Only the panel reads them here.

/// One check as the panel names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetTool {
    /// The name, with the repository in front of it when the inspection has several.
    pub name: String,
    /// One short sentence on what it does; `None` for a check this build does not know.
    pub about: Option<&'static str>,
}

/// The name and the sentence for the server's key `key`: `tool`, or `owner/repo:tool` when the
/// inspection has several repositories.
pub fn det_tool(key: &str) -> DetTool {
    let (repo, tool) = match key.rsplit_once(':') {
        Some((repo, tool)) => (Some(repo), tool),
        None => (None, key),
    };
    let (name, about) = known(tool).map_or_else(
        || (crate::scan::det_tool_label(tool), None),
        |(name, about)| (name.to_string(), Some(about)),
    );
    DetTool {
        name: repo.map_or_else(|| name.clone(), |repo| format!("{repo}: {name}")),
        about,
    }
}

fn known(tool: &str) -> Option<(&'static str, &'static str)> {
    Some(match tool {
        "floor" => (
            "Security floor",
            "Always on: looks for secrets in the code and other plain security faults.",
        ),
        "architectural" => (
            "Camerata's own checks",
            "Whole-project checks such as database access rules, unused code and imports across layers.",
        ),
        "eslint" => (
            "ESLint for JavaScript and TypeScript",
            "Reads the JavaScript and TypeScript code for common mistakes.",
        ),
        "clippy" => (
            "Clippy for Rust",
            "Builds the Rust code and reports common mistakes.",
        ),
        "ruff" => (
            "Ruff for Python",
            "Reads the Python code for common mistakes.",
        ),
        "semgrep" => (
            "Semgrep code patterns",
            "Searches the code for patterns that are known to be unsafe.",
        ),
        "unrouted" => (
            "Rules without a tool",
            "Selected rules that none of these tools can check. An AI review still gets them.",
        ),
        "dep-audit" => (
            "Known problems in packages",
            "Compares the packages your code uses with public lists of known security problems.",
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: [&str; 8] = [
        "floor",
        "architectural",
        "eslint",
        "clippy",
        "ruff",
        "semgrep",
        "unrouted",
        "dep-audit",
    ];

    #[test]
    fn every_check_has_a_readable_name_and_one_plain_sentence() {
        for key in KEYS {
            let tool = det_tool(key);
            assert_ne!(tool.name, key);
            let about = tool.about.unwrap_or_else(|| panic!("{key} says nothing"));
            assert!(about.ends_with('.') && about.len() <= 100, "{key}: {about}");
            for text in [tool.name.as_str(), about] {
                assert!(
                    !text.contains(['\u{2014}', '\u{2013}']) && !text.contains(" - "),
                    "{key}: {text}"
                );
                assert!(!text.to_lowercase().contains("architectural"), "{text}");
            }
        }
        assert_eq!(det_tool("architectural").name, "Camerata's own checks");
    }

    #[test]
    fn with_several_repositories_the_name_says_which() {
        let tool = det_tool("acme/api:dep-audit");
        assert_eq!(tool.name, "acme/api: Known problems in packages");
        assert_eq!(tool.about, det_tool("dep-audit").about);
    }

    #[test]
    fn a_check_of_a_newer_server_keeps_its_own_name() {
        let tool = det_tool("golint");
        assert_eq!((tool.name.as_str(), tool.about), ("golint", None));
    }
}
