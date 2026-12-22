//! What a client's repository holds that asks a check to stay quiet: Camerata's own waiver
//! comments and baseline file, the tools' own comments (`nosemgrep`, `noqa`, `eslint-disable`,
//! `allow(clippy::...)`) and the two files that steer a tool.
//!
//! A first inspection obeys none of them. The tools are started so that they do not
//! (`scan_tools::invoke`), the steering files are left out of the private copy the tools run on
//! ([`is_steering_file`]) and what was found is counted and named here, for the package to print.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// What asked for the silence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SuppressionKind {
    /// A `camerata:allow` comment.
    Waiver,
    /// `.camerata/baseline.json`.
    Baseline,
    /// A `nosemgrep` comment.
    Semgrep,
    /// A `noqa` comment.
    Ruff,
    /// An `eslint-disable` or `eslint <rule>: ...` comment.
    Eslint,
    /// An `allow(clippy::...)` attribute.
    Clippy,
    /// A `.semgrepignore` or `osv-scanner.toml` file.
    ToolFile,
}

impl SuppressionKind {
    /// The words the package uses for it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiver => "camerata:allow",
            Self::Baseline => "baseline file",
            Self::Semgrep => "nosemgrep",
            Self::Ruff => "noqa",
            Self::Eslint => "eslint comment",
            Self::Clippy => "clippy allow",
            Self::ToolFile => "tool settings file",
        }
    }
}

/// One place in a client's repository that asked a check to stay quiet and was not obeyed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuppressionPlace {
    pub repo: String,
    /// Repo-relative, `/`-separated.
    pub path: String,
    /// 1-based; `0` for a whole file.
    pub line: usize,
    pub kind: SuppressionKind,
    /// How many exceptions the place holds: 1, except for a baseline file with many entries.
    pub entries: usize,
}

impl SuppressionPlace {
    /// The place as the package names it.
    pub fn named(&self, with_repo: bool) -> String {
        let repo = if with_repo {
            format!("{}: ", self.repo)
        } else {
            String::new()
        };
        let line = if self.line == 0 {
            String::new()
        } else {
            format!(" line {}", self.line)
        };
        format!("{repo}{}{line} ({})", self.path, self.kind.label())
    }
}

/// Files a tool reads from the folder it runs on to learn what to leave out. Compared in any
/// letter case, because the usual macOS disk opens them in any letter case.
const STEERING_FILES: &[&str] = &[".semgrepignore", "osv-scanner.toml"];

/// True for a file that tells semgrep or osv-scanner what to leave out.
pub fn is_steering_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    STEERING_FILES.iter().any(|f| name.eq_ignore_ascii_case(f))
}

fn pattern(source: &str) -> Option<Regex> {
    Regex::new(source).ok()
}

static SEMGREP: LazyLock<Option<Regex>> =
    LazyLock::new(|| pattern(r"(?i)(#|//|/\*|<!--|--|;)\s*nosem(grep)?\b"));
static RUFF: LazyLock<Option<Regex>> =
    LazyLock::new(|| pattern(r"(?i)#\s*((ruff|flake8)\s*:\s*)?noqa\b"));
static ESLINT: LazyLock<Option<Regex>> =
    LazyLock::new(|| pattern(r"((//|/\*)\s*eslint-disable)|(/\*\s*eslint\s+[^*]*:)"));
static CLIPPY: LazyLock<Option<Regex>> =
    LazyLock::new(|| pattern(r"#!?\[\s*(allow|expect)\s*\([^\]]*\bclippy::"));

/// The language comments to look for in a file, by its extension.
fn language_kind(path: &str) -> Option<(SuppressionKind, &'static LazyLock<Option<Regex>>)> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "py" | "pyi" | "pyw" => Some((SuppressionKind::Ruff, &RUFF)),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte"
        | "astro" => Some((SuppressionKind::Eslint, &ESLINT)),
        "rs" => Some((SuppressionKind::Clippy, &CLIPPY)),
        _ => None,
    }
}

/// Every place in `files` (path and content) that asks a check to stay quiet, in file order.
pub fn find(repo: &str, files: &[(String, String)]) -> Vec<SuppressionPlace> {
    let mut found = Vec::new();
    for (path, content) in files {
        let place = |line: usize, kind: SuppressionKind, entries: usize| SuppressionPlace {
            repo: repo.to_string(),
            path: path.clone(),
            line,
            kind,
            entries,
        };
        for waiver in crate::suppression::parse_inline_waivers(path, content) {
            found.push(place(waiver.line, SuppressionKind::Waiver, 1));
        }
        if path == ".camerata/baseline.json" {
            let entries = serde_json::from_str::<crate::suppression::Baseline>(content)
                .map_or(0, |b| b.entries.len());
            if entries > 0 {
                found.push(place(0, SuppressionKind::Baseline, entries));
            }
        }
        if is_steering_file(path) {
            found.push(place(0, SuppressionKind::ToolFile, 1));
        }
        let language = language_kind(path);
        for (at, line) in content.lines().enumerate() {
            if SEMGREP.as_ref().is_some_and(|p| p.is_match(line)) {
                found.push(place(at + 1, SuppressionKind::Semgrep, 1));
            }
            if let Some((kind, pattern)) = language {
                if pattern.as_ref().is_some_and(|p| p.is_match(line)) {
                    found.push(place(at + 1, kind, 1));
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(path: &str, content: &str) -> Vec<(usize, SuppressionKind)> {
        find("acme/web", &[(path.to_string(), content.to_string())])
            .into_iter()
            .map(|p| (p.line, p.kind))
            .collect()
    }

    #[test]
    fn every_kind_of_exception_is_found_at_its_line() {
        use SuppressionKind::*;
        for (path, text, want) in [
            (
                "a.py",
                "import os\nimport sys  # noqa: F401\n",
                vec![(2, Ruff)],
            ),
            (
                "a.py",
                "# ruff: noqa\n# flake8: NOQA\n",
                vec![(1, Ruff), (2, Ruff)],
            ),
            (
                "a.py",
                "run(x)  # nosemgrep: some.rule\n",
                vec![(1, Semgrep)],
            ),
            ("a.go", "run(x) // nosem\n", vec![(1, Semgrep)]),
            (
                "a.ts",
                "/* eslint-disable */\nx // eslint-disable-line\n",
                vec![(1, Eslint), (2, Eslint)],
            ),
            ("a.vue", "/* eslint eqeqeq: \"off\" */\n", vec![(1, Eslint)]),
            (
                "a.rs",
                "#![allow(clippy::all)]\n#[allow(dead_code, clippy::unwrap_used)]\n",
                vec![(1, Clippy), (2, Clippy)],
            ),
            (
                "a.rs",
                "x(); // camerata:allow R-ONE -- known\n",
                vec![(1, Waiver)],
            ),
            ("web/.semgrepignore", "src/\n", vec![(0, ToolFile)]),
            (
                "OSV-Scanner.toml",
                "[[IgnoredVulns]]\n",
                vec![(0, ToolFile)],
            ),
        ] {
            assert_eq!(places(path, text), want, "{path}: {text:?}");
        }
    }

    #[test]
    fn ordinary_code_holds_no_exception() {
        for (path, text) in [
            ("a.py", "noqa = 1\nprint('nosemantics')  # nosemantics\n"),
            ("a.ts", "const eslint = 1; // eslint is fine\n"),
            ("a.rs", "#[allow(dead_code)]\nfn f() {}\n"),
            ("a.md", "Write `# noqa` to silence ruff.\n"),
            ("scanner.toml", "[a]\n"),
            (".camerata/baseline.json", "{\"entries\":[]}"),
        ] {
            assert!(places(path, text).is_empty(), "{path}: {text:?}");
        }
    }

    #[test]
    fn a_place_is_named_by_path_line_and_kind() {
        let mut place = SuppressionPlace {
            repo: "acme/web".into(),
            path: "src/a.py".into(),
            line: 3,
            kind: SuppressionKind::Ruff,
            entries: 1,
        };
        assert_eq!(place.named(false), "src/a.py line 3 (noqa)");
        assert_eq!(place.named(true), "acme/web: src/a.py line 3 (noqa)");
        place.line = 0;
        assert_eq!(place.named(false), "src/a.py (noqa)");
    }
}
