//! A pinned tool's changed-install refusal (#709) and its way out, the reinstall (#1115): the
//! sentences, the route and the reading of a refusal for the tool it names, shared by the server
//! that writes the sentences and the app that offers the "Reinstall <tool>" button.
//!
//! The refusal reaches the app as text in three places: the message of an inspection that did not
//! start, the reason of a failed tools part, and the message of a refused PDF export. Each holds
//! one sentence built by [`missing_sentence`], [`added_sentence`] or [`changed_sentence`], and
//! [`refused_tool`] reads the tool back out of it. Building and reading live side by side here so
//! they cannot drift apart.

/// The tools a reinstall accepts, by the name a refusal gives them, in the order a list of them
/// is shown.
pub const TOOLS: [&str; 7] = [
    "ruff",
    "node",
    "eslint",
    "python",
    "semgrep",
    "osv-scanner",
    "typst",
];

/// The folder under the tooling folder a changed install is moved into.
pub const CHANGED_DIR: &str = "changed";

/// The route, for the server's router: `POST` reinstalls `:tool`. The answer is
/// [`ReinstallAnswer`]; a refusal is `{"error": <sentence>}` with a non-success status.
pub const ROUTE: &str = "/api/tools/:tool/reinstall";

/// [`ROUTE`] for one tool.
pub fn route_for(tool: &str) -> String {
    format!("/api/tools/{tool}/reinstall")
}

/// A finished reinstall, as the route answers it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReinstallAnswer {
    /// [`reinstalled_sentence`].
    pub sentence: String,
}

/// The button's label.
pub fn button_label(tool: &str) -> String {
    format!("Reinstall {tool}")
}

const BECAUSE: &str = " was not run because ";
const MISSING: &str = " is missing from its install.";
const ADDED: &str = " was added to its install after Camerata installed it.";
const CHANGED: &str = " was changed after Camerata installed it.";

/// `file` (encoded, so it holds no space) was recorded at install and is not there now.
pub fn missing_sentence(tool: &str, file: &str) -> String {
    format!("{tool}{BECAUSE}{file}{MISSING}")
}

/// `file` is there now and was not recorded at install.
pub fn added_sentence(tool: &str, file: &str) -> String {
    format!("{tool}{BECAUSE}{file}{ADDED}")
}

/// `file` is there now with other contents, another link target or another kind.
pub fn changed_sentence(tool: &str, file: &str) -> String {
    format!("{tool}{BECAUSE}{file}{CHANGED}")
}

/// The sentence a finished reinstall shows. `kept_at` is where the changed copy was moved, under
/// the tooling folder; `None` when there was no install to move.
pub fn reinstalled_sentence(tool: &str, kept_at: Option<&str>) -> String {
    match kept_at {
        Some(kept) => format!(
            "{tool} was installed again. The changed copy is kept at {kept}; you may delete it."
        ),
        None => format!("{tool} was installed again."),
    }
}

/// The tool a changed-install refusal in `text` names, if `text` holds one: the first of
/// [`missing_sentence`], [`added_sentence`] or [`changed_sentence`] in it, wherever it sits (a
/// refusal is quoted inside a longer line, sometimes with its closing period dropped). `None` for
/// any other text, so a button is offered only where the refusal is.
pub fn refused_tool(text: &str) -> Option<&'static str> {
    let mut first: Option<(usize, &'static str)> = None;
    for tool in TOOLS {
        let marker = format!("{tool}{BECAUSE}");
        let mut from = 0;
        while let Some(found) = text[from..].find(&marker) {
            let at = from + found;
            from = at + marker.len();
            let starts_a_word = text[..at]
                .chars()
                .next_back()
                .is_none_or(|c| c == ' ' || c == ':' || c == '\n');
            // The file is one word (it holds no space): the ending follows it directly.
            let rest = &text[from..];
            let after_file = &rest[rest.find(' ').unwrap_or(rest.len())..];
            let ends = [MISSING, ADDED, CHANGED]
                .iter()
                .any(|end| after_file.starts_with(end.trim_end_matches('.')));
            if starts_a_word && ends && first.is_none_or(|(seen, _)| at < seen) {
                first = Some((at, tool));
                break;
            }
        }
    }
    first.map(|(_, tool)| tool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_refusal_sentence_reads_back_as_its_tool() {
        for tool in TOOLS {
            for sentence in [
                missing_sentence(tool, "pinned/acme-1/bin/x"),
                added_sentence(tool, "pinned/acme-1/.DS_Store"),
                changed_sentence(tool, "pinned/acme-1/bin/x"),
            ] {
                assert_eq!(refused_tool(&sentence), Some(tool), "{sentence}");
            }
        }
    }

    #[test]
    fn a_refusal_quoted_in_a_longer_line_reads_back_as_its_tool() {
        let line = format!(
            "this inspection did not start: ruff 0.17.5 could not be provisioned: {}. Nothing \
             was sent to a model.",
            added_sentence("ruff", "pinned/ruff-0.17.5/ruff-plugin.so").trim_end_matches('.')
        );
        assert_eq!(refused_tool(&line), Some("ruff"));
        let part = format!(
            "commodity taint pass failed: {}",
            changed_sentence("semgrep", "pinned/semgrep-1.185.0/venv/bin/semgrep")
        );
        assert_eq!(refused_tool(&part), Some("semgrep"));
    }

    #[test]
    fn other_text_names_no_tool() {
        for text in [
            "",
            "ruff 0.17.5 could not be provisioned: the download failed",
            "semgrep did not run: the tool timed out",
            "acme-ruff was not run because x was changed after Camerata installed it.",
            "ruff was not run because the inspection stopped.",
            "Scan failed",
        ] {
            assert_eq!(refused_tool(text), None, "{text}");
        }
    }

    #[test]
    fn the_route_and_the_sentences_read_as_the_issue_says() {
        assert_eq!(route_for("ruff"), "/api/tools/ruff/reinstall");
        assert_eq!(button_label("osv-scanner"), "Reinstall osv-scanner");
        assert_eq!(
            reinstalled_sentence("ruff", Some("changed/ruff-20261212T101500Z")),
            "ruff was installed again. The changed copy is kept at \
             changed/ruff-20261212T101500Z; you may delete it."
        );
    }
}
