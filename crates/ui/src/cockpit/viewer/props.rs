use super::*;

// ── What the props-only component is given ───────────────────────────────────────────────

/// The in-file search, as the component draws it.
#[derive(Clone, PartialEq, Default)]
pub(in crate::cockpit) struct SearchProps {
    pub needle: String,
    /// The field is open and owns the keyboard. Closed with a needle left: highlights only.
    pub field_open: bool,
    /// `3 of 12`, `3 of 12 (wrapped)`, `No matches`.
    pub status: String,
    /// `(file line, char column)` of every match, in file order.
    pub matches: Arc<Vec<(usize, usize)>>,
    pub needle_chars: usize,
    /// The match Enter will step from.
    pub current: Option<usize>,
}

/// The symbol prompt, as the component draws it.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct SymbolPromptProps {
    pub text: String,
    pub error: Option<String>,
}

/// Where the references request stands.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) enum RefsLoad {
    Loading,
    /// The server did not answer.
    Failed,
    Loaded(Arc<SymbolRefsView>),
}

/// The references list, as the component draws it.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct RefsProps {
    pub symbol: String,
    pub load: RefsLoad,
    pub selected: usize,
}

/// Where the file stands.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) enum FileStateView {
    Loading,
    /// The server did not answer.
    Failed,
    Loaded(Arc<SourceFileView>),
}

/// The finding the viewer is on, as the header and the highlight need it.
#[derive(Clone, PartialEq, Default)]
pub(in crate::cockpit) struct ViewerFinding {
    pub repo: String,
    pub path: String,
    pub rule_id: String,
    pub severity: String,
    pub line: usize,
    /// The stored one-line evidence: the floor shown when no code can be.
    pub snippet: String,
    /// The first 7 characters of the commit the report recorded, when it recorded one.
    pub sha7: String,
    /// The scan and the audit recorded different commits for this repo.
    pub sha_conflict: bool,
}

impl ViewerFinding {
    pub(in crate::cockpit) fn from_finding(f: &FindingView, sha: &str, sha_conflict: bool) -> Self {
        Self {
            repo: f.repo.clone(),
            path: f.path.clone(),
            rule_id: f.rule_id.clone(),
            severity: f.severity.clone(),
            line: f.line,
            snippet: f.code_shown().to_string(),
            sha7: camerata_ui_core::source::short_sha(sha).to_string(),
            sha_conflict,
        }
    }
}
