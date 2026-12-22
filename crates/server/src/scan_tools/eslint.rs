use super::*;

/// A note that the preview could not be produced for a tool — surfaced as a
/// benign info-severity preview finding rather than swallowed (never a false
/// clean). Pulled out so the caller and tests share one shape.
/// The npm PACKAGE that must be present in the provisioned eslint workspace for
/// `selector`'s plugin namespace to resolve, or `None` when `selector` is a CORE
/// eslint rule (`eqeqeq`, `no-var`) that needs nothing beyond eslint itself.
///
/// # Why this check exists (W6 / C11)
///
/// `--rule '{"@typescript-eslint/no-explicit-any": "error"}'` is not a per-rule
/// risk: an unregistered namespace is a FATAL CONFIG ERROR that aborts the entire
/// eslint invocation ("A configuration object specifies rule X, but could not find
/// plugin Y"), writing nothing to stdout. One unprovisioned plugin therefore takes
/// down the preview for every OTHER selected rule in the same run, including the
/// plain core rules that would have worked. Partitioning the selectors up front
/// (see [`partition_eslint_selectors`]) turns that into a disclosed gap for the one
/// affected rule instead of a silent zero for all of them.
///
/// The package name follows eslint's own plugin-naming convention
/// (`naming.normalizePackageName`), so it is derived rather than table-driven — a
/// corpus rule citing a plugin Camerata has never heard of still gets the right
/// answer instead of being mistaken for a core rule:
///
/// - `eqeqeq`                             → `None` (core)
/// - `react-hooks/exhaustive-deps`        → `eslint-plugin-react-hooks`
/// - `@typescript-eslint/no-explicit-any` → `@typescript-eslint/eslint-plugin`
/// - `@scope/foo/some-rule`               → `@scope/eslint-plugin-foo`
pub fn eslint_plugin_package_for_selector(selector: &str) -> Option<String> {
    let parts: Vec<&str> = selector.split('/').filter(|s| !s.is_empty()).collect();
    if selector.starts_with('@') {
        match parts.len() {
            // `@scope` alone is not a rule id at all; nothing to resolve.
            0 | 1 => None,
            // `@scope/rule` — the namespace IS the scope, package `@scope/eslint-plugin`.
            2 => Some(format!("{}/eslint-plugin", parts[0])),
            // `@scope/plugin/rule` — package `@scope/eslint-plugin-<plugin>`.
            _ => Some(format!("{}/eslint-plugin-{}", parts[0], parts[1])),
        }
    } else if parts.len() >= 2 {
        Some(format!("eslint-plugin-{}", parts[0]))
    } else {
        // No namespace separator: a core eslint rule.
        None
    }
}

/// `true` when `package` is installed in the provisioned eslint workspace's
/// `node_modules`. Probes `package.json` rather than the directory so a
/// half-removed package (empty dir left behind by an interrupted `npm install`)
/// reads as ABSENT — the conservative direction, since a present-but-broken
/// package is the fatal case we are avoiding.
fn eslint_package_present(workspace: &Path, package: &str) -> bool {
    workspace
        .join("node_modules")
        .join(package)
        .join("package.json")
        .exists()
}

/// Split eslint rule selectors into the ones that can safely be handed to
/// `--rule` for this provisioned workspace, and the ones whose plugin package is
/// missing — returned as `(runnable, unresolvable)` where each `unresolvable`
/// entry is `(selector, missing_package)`.
///
/// See [`eslint_plugin_package_for_selector`] for why an unresolvable selector
/// must be withheld rather than attempted.
pub fn partition_eslint_selectors(
    selectors: &[String],
    workspace: &Path,
) -> (Vec<String>, Vec<(String, String)>) {
    let mut runnable = Vec::new();
    let mut unresolvable = Vec::new();
    for sel in selectors {
        match eslint_plugin_package_for_selector(sel) {
            None => runnable.push(sel.clone()),
            Some(pkg) if eslint_package_present(workspace, &pkg) => runnable.push(sel.clone()),
            Some(pkg) => unresolvable.push((sel.clone(), pkg)),
        }
    }
    (runnable, unresolvable)
}

const ESLINT_UNRESOLVABLE_PREFIX: &str = "Could not preview the eslint rule `";
const ESLINT_UNRESOLVABLE_PACKAGE: &str = "`: its plugin package `";

/// The coverage note for one eslint selector withheld because its plugin package is missing
/// (see [`partition_eslint_selectors`]). The one producer of the note:
/// [`eslint_unresolvable_selector`] reads the selector back from it, so the two cannot drift.
///
/// The note is partial: eslint still ran every OTHER selected rule. The ledger reconciliation
/// therefore applies it only to a rule whose own selectors it names (#1099, PR 1150 review), so a
/// rule whose plugin loaded is never read as not run because another rule's plugin is missing.
pub fn eslint_unresolvable_note(selector: &str, package: &str) -> CoverageNote {
    CoverageNote {
        tool_failed: false,
        repo: None,
        tool: ScanTool::Eslint.name().to_string(),
        message: format!(
            "{ESLINT_UNRESOLVABLE_PREFIX}{selector}{ESLINT_UNRESOLVABLE_PACKAGE}{package}` is not \
             installed in Camerata's eslint workspace, so eslint cannot resolve the rule. Every \
             OTHER selected eslint rule was still previewed. It enforces once wired into CI."
        ),
    }
}

/// The selector an [`eslint_unresolvable_note`] is about, or `None` for any other note (a note
/// about the whole eslint run, such as eslint failing or parsing no file).
pub fn eslint_unresolvable_selector(note: &CoverageNote) -> Option<&str> {
    if note.tool != ScanTool::Eslint.name() {
        return None;
    }
    note.message
        .strip_prefix(ESLINT_UNRESOLVABLE_PREFIX)?
        .split_once(ESLINT_UNRESOLVABLE_PACKAGE)
        .map(|(selector, _)| selector)
}

/// The exact `--format` value Camerata passes to eslint: one of eslint's own
/// BUILT-IN formatter names, shipped inside the `eslint` package.
///
/// This is a named constant rather than an inline string so the C11 regression
/// test can assert the invariant directly: the formatter must never again be an
/// npm PACKAGE name, because eslint resolves a non-built-in `--format` relative
/// to its cwd — the scanned repo — where Camerata's tooling packages do not
/// exist. See [`parse_eslint_json`]'s doc comment for the post-mortem.
pub const ESLINT_FORMATTER: &str = "json";

/// Build the full eslint argument vector for one scan invocation: the bundled
/// flat config, the built-in JSON formatter, one `--rule` override per runnable
/// selector, and `.` as the target.
///
/// Pure and separated from [`run_one_tool`]'s I/O purely so the invariant "we
/// never pass an npm formatter package" is assertable in a unit test instead of
/// only observable by running a real eslint against a real provisioned workspace.
pub fn eslint_args(config_path: &str, runnable_selectors: &[String]) -> Vec<String> {
    eslint_args_ignoring_links(config_path, runnable_selectors, &[])
}

/// Most symbolic links the eslint run will name on its command line. A repository with more
/// than this is reported as "eslint did not run" (a disclosed gap) rather than started with an
/// argument list the operating system may refuse.
pub const ESLINT_LINK_IGNORE_LIMIT: usize = 3000;

/// Every symbolic link under `repo`, as repository-relative `/`-separated paths in sorted order.
/// The walk never follows a link, and skips `node_modules` and `.git`, which eslint never reads.
///
/// eslint follows a symbolic link to a FILE (it lints the file the link points at), so a link
/// that points outside the repository would put an outside file's contents in front of the
/// linter and its findings in the report. Each path returned here is handed to eslint as an
/// `--ignore-pattern`, so the linked file is never opened.
pub fn symlinks_under(repo: &Path) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut stack: Vec<PathBuf> = vec![repo.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_symlink() {
                if let Ok(rel) = path.strip_prefix(repo) {
                    found.push(rel.to_string_lossy().replace('\\', "/"));
                }
            } else if kind.is_dir() {
                let name = entry.file_name();
                if name != "node_modules" && name != ".git" {
                    stack.push(path);
                }
            }
        }
    }
    found.sort();
    found
}

/// One `--ignore-pattern` value for a repository-relative path: glob characters in the name are
/// escaped so the pattern names exactly that one path.
fn eslint_ignore_pattern(rel: &str) -> String {
    let mut out = String::with_capacity(rel.len() + 2);
    for (i, c) in rel.chars().enumerate() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') || (i == 0 && matches!(c, '!' | '#')) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// [`eslint_args`] plus one `--ignore-pattern` per symbolic link in `ignored_links`
/// (see [`symlinks_under`]), so eslint never opens a linked file.
pub fn eslint_args_ignoring_links(
    config_path: &str,
    runnable_selectors: &[String],
    ignored_links: &[String],
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "--config".to_string(),
        config_path.to_string(),
        "--format".to_string(),
        ESLINT_FORMATTER.to_string(),
        // The bundled config carries a "warn"-level baseline so eslint always has a coherent
        // base; a selected rule is passed below at "error". `--quiet` drops every warning at the
        // source, so the baseline cannot reach the output (see also
        // [`keep_selected_eslint_findings`], which enforces the same on what is parsed).
        "--quiet".to_string(),
        // An `eslint-disable` comment in the client's code hides nothing from an inspection; it is
        // counted and named instead ([`crate::client_suppressions`]).
        "--no-inline-config".to_string(),
    ];
    for sel in runnable_selectors {
        args.push("--rule".to_string());
        args.push(format!("{{\"{sel}\": \"error\"}}"));
    }
    for link in ignored_links {
        args.push("--ignore-pattern".to_string());
        args.push(eslint_ignore_pattern(link));
    }
    args.push(".".to_string());
    args
}

/// Keep only the eslint findings whose rule id is one of the `selected` selectors (the
/// runnable set handed to `--rule`).
///
/// # Why this exists
///
/// Camerata's bundled eslint config enables a baseline of core rules (`no-console`,
/// `eqeqeq`, `no-var`, `prefer-const`, ...). Every message eslint printed used to become a
/// preview [`Finding`], so a scan that selected only the React Hooks rules still shipped
/// `no-console` and `eqeqeq` rows into `report.findings` and from there into every client
/// artifact, and `eqeqeq` / `no-var` / `prefer-const` even grounded to
/// `JAVASCRIPT-STRICT-EQUALITY-1`, `JAVASCRIPT-NO-VAR-1` and `JAVASCRIPT-CONST-DEFAULT-1`
/// with their citations, selected or not. The scan reports what the project selected.
pub fn keep_selected_eslint_findings(findings: Vec<Finding>, selected: &[String]) -> Vec<Finding> {
    findings
        .into_iter()
        .filter(|f| selected.iter().any(|s| s == &f.rule_id))
        .collect()
}
