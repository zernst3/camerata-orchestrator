use super::*;

// ─── stack-aware language gating ─────────────────────────────────────────────

/// Derive the set of languages PRESENT in a file list by mapping each file
/// extension to a normalised language label. The label strings match what
/// [`crate::onboard::propose::lang_for_ext`] returns; they are case-sensitive
/// (e.g. `"Rust"`, `"Python"`, `"JavaScript"`, `"TypeScript"`).
///
/// Pure; used by the stack-gating predicate so the test suite can drive it
/// without touching the filesystem.
pub fn languages_from_files(files: &[(String, String)]) -> HashSet<String> {
    files
        .iter()
        .filter_map(|(path, _)| crate::onboard::propose::lang_for_ext(path))
        .map(|l| l.to_string())
        .collect()
}

/// Return `true` if `tool` should run given the set of languages PRESENT in the
/// repo being scanned. A tool whose required language is absent is **omitted**
/// from the run (and from the pre-declared tool count) — it must NOT appear as a
/// passing "✓ 0" on a stack that has no such files.
///
/// Language membership rules (each tool gates on at least one language):
/// - `Clippy`  → Rust present
/// - `Ruff`    → Python present
/// - `Eslint`  → JavaScript OR TypeScript present
/// - `Semgrep` → any semgrep-supported language present (Python, JS, TS, Go,
///   Java, Ruby, Rust, C#, PHP, C, C++); passes if present_languages
///   is empty (unknown / can't derive → run conservatively).
///
/// When `present_languages` is `None`, all tools pass (backward-compat: callers
/// that haven't threaded language info through yet don't regress).
pub fn tool_languages_present(tool: ScanTool, present: Option<&HashSet<String>>) -> bool {
    let Some(langs) = present else {
        return true; // no language info → don't gate
    };
    // If we couldn't derive any languages (e.g. empty repo or all binary files)
    // be conservative: let all tools through rather than silently omitting them.
    if langs.is_empty() {
        return true;
    }
    match tool {
        ScanTool::Clippy => langs.contains("Rust"),
        ScanTool::Ruff => langs.contains("Python"),
        ScanTool::Eslint => langs.contains("JavaScript") || langs.contains("TypeScript"),
        ScanTool::Semgrep => {
            // Semgrep supports a broad polyglot set; gate on any recognized language
            // from that set being present. If the language list is non-empty but
            // contains NONE of these, the repo is e.g. pure SQL/Kotlin/Swift — do
            // not run semgrep (would produce a misleading "✓ 0").
            const SEMGREP_LANGS: &[&str] = &[
                "Python",
                "JavaScript",
                "TypeScript",
                "Go",
                "Java",
                "Ruby",
                "Rust",
                "C#",
                "PHP",
                "C",
                "C++",
            ];
            SEMGREP_LANGS.iter().any(|l| langs.contains(*l))
        }
    }
}
