use super::*;
use camerata_rules::rule_names::carries_made_up_mark;

/// The coverage note for a selected rule no scan tool is wired for. The one producer of the
/// note: [`unrouted_note_rule`] reads the rule id back from it, so the two cannot drift.
///
/// The note says the rule was not checked. That is only true when the ledger shows the rule as
/// not run, so [`notes_the_ledger_backs`] drops the note for a rule the ledger shows as run (the
/// AI review judges every selected rule that no tool answers).
pub fn unrouted_note(rule_id: &str) -> CoverageNote {
    CoverageNote {
        tool_failed: false,
        repo: None,
        tool: UNROUTED_TOOL.to_string(),
        message: format!("{rule_id}{UNROUTED_NOTE_SUFFIX}"),
    }
}

/// What the live view's deterministic panel says of the selected rules no tool here checks
/// (#198): a count of rules, never of findings.
pub fn unrouted_progress_reason(rules: usize) -> String {
    format!(
        "{rules} selected rule{} with no tool here to check {}",
        if rules == 1 { "" } else { "s" },
        if rules == 1 { "it" } else { "them" }
    )
}

/// The `tool` of an [`unrouted_note`].
const UNROUTED_TOOL: &str = "unrouted";

const UNROUTED_NOTE_SUFFIX: &str =
    " was not checked in this inspection: no tool here checks it and the AI review did not run on it.";

/// The wording a report saved before the note was reworded carries: read back so such a report
/// is filtered and judged like a new one, never written.
const LEGACY_NOTE_PREFIX: &str = "Could not preview ";
const LEGACY_NOTE_SUFFIX: &str =
    " \u{2014} no scan-runnable tool wired for its linter source; it enforces once wired into CI.";

/// The rule id an [`unrouted_note`] names, or `None` for any other note.
pub fn unrouted_note_rule(note: &CoverageNote) -> Option<&str> {
    if note.tool != UNROUTED_TOOL {
        return None;
    }
    let rule = note
        .message
        .strip_suffix(UNROUTED_NOTE_SUFFIX)
        .or_else(|| {
            note.message
                .strip_prefix(LEGACY_NOTE_PREFIX)?
                .strip_suffix(LEGACY_NOTE_SUFFIX)
        })?;
    // A rule id is one token: text with a space in it is some other message.
    (!rule.is_empty() && !rule.contains(char::is_whitespace)).then_some(rule)
}

/// Whether the ledger shows `rule` as run in `repo`. An entry with no repo belongs to no single
/// repo and speaks for every one. A note that names no repo (one written before notes named
/// their repo) is backed when any entry of the rule ran.
fn ledger_shows_run(
    ledger: &crate::scan_ledger::ScanLedger,
    rule: &str,
    repo: Option<&str>,
) -> bool {
    ledger.rules().any(|e| {
        e.rule_id == rule
            && e.ran
            && match repo {
                Some(repo) => e.repo.is_empty() || e.repo == repo,
                None => true,
            }
    })
}

/// The notes whose claim the ledger backs. An unrouted note says its rule was not checked in its
/// repo. A rule with no tool is judged by the model and the ledger records it as run, so the claim
/// is false for it and the note is dropped. A rule the ledger does not show as run in that repo
/// (or has no entry for) keeps its note: nothing selected is skipped silently. Every other note
/// passes through unchanged.
///
/// The one filter: the report the app receives ([`crate::onboard::ScanReport::seal`]) and the
/// client export both use it, so they carry the same notes.
pub fn notes_the_ledger_backs(
    notes: &[CoverageNote],
    ledger: &crate::scan_ledger::ScanLedger,
) -> Vec<CoverageNote> {
    notes
        .iter()
        .filter(|n| match unrouted_note_rule(n) {
            Some(rule) => !ledger_shows_run(ledger, rule, n.repo.as_deref()),
            None => true,
        })
        .cloned()
        .collect()
}

/// Derive the scan tool a rule's findings would come from, by inspecting its
/// grounding sources' `linter` field (the corpus's tool+rule provenance), falling
/// back to [`crate::mechanical_gate::semgrep_covered_rule_ids`] when no source names
/// one.
///
/// Recognized prefixes (case-insensitive on the tool token):
/// - `clippy: ...` / `clippy::...`            -> [`ScanTool::Clippy`]
/// - `Ruff: ...` / a bare `RUF...`/`S...` code -> [`ScanTool::Ruff`]
/// - `semgrep` / `semgrep: ...`               -> [`ScanTool::Semgrep`]
/// - any `eslint`/`@typescript-eslint`/`@angular-eslint`/`eslint-plugin-*`/`vue/`
///   style id                                  -> [`ScanTool::Eslint`]
///
/// Returns `None` when no source maps to a scan tool we drive (e.g. Checkstyle,
/// RuboCop, golangci-lint, Roslyn — not wired end-to-end here; the caller emits a
/// graceful NOTE for these).
///
/// # W3 wiring-gap fix: the `semgrep_covered_rule_ids` fallback
///
/// `mechanical_gate::detector_channel` (the build-time "does this mechanical rule have
/// a real detector" gate, and the scan-time ledger's speculative pre-pass recording in
/// `onboard::audit_repos`) both treat a rule id present in
/// [`crate::mechanical_gate::semgrep_covered_rule_ids`] as "covered by Semgrep" —
/// that set is derived from the bundled `security.yml`/`taint-security.yml` rule ids
/// via `semgrep_floor_category`, INDEPENDENTLY of whether the corpus rule's own
/// `[[sources]]` names `linter = "semgrep"`. `SEC-NO-RAW-SQL-CONCAT-1` and
/// `SEC-NO-COMMAND-INJECTION-1` (among others) are claimed-covered that way but carry
/// NO `linter` source at all. Before this fallback, that meant the build gate and the
/// ledger's speculative pre-pass entry both believed Semgrep covered these (very
/// commonly selected, default-on) rules, while THIS function — the one `group_by_tool`
/// actually uses to decide whether to drive Semgrep at scan time — had no way to know
/// that and routed them to `ungrouped` ("no scan-runnable tool wired") instead. The
/// practical effect: Semgrep (and the whole `taint-security.yml` commodity layer) never
/// actually ran in EITHER the headless or the server/UI scan path, for any repo,
/// ever — `ensure_semgrep` was unreachable except via the opt-in-only
/// `CICD-SEMGREP-SECURITY-SCAN-1` rule nobody selects by default. Because the failure
/// mode was "unrouted" (a routing gap) rather than a hard tool failure, the ledger's
/// reconciliation (`reconcile_external_tool_ledger`) correctly treats a routing gap as
/// "not evidence the tool itself didn't run" and so never corrected the speculative
/// `ran = true, findings_emitted = 0` entry — a silent false "verified clean" on every
/// scan. This fallback makes the two "is this covered by Semgrep" definitions agree:
/// one `semgrep_covered_rule_ids`, consulted everywhere.
///
/// This is the rule's FIRST tool, the one its row in the record is about. Every tool that is
/// started for it: [`tools_for_rule`].
pub fn tool_for_rule(rule: &Rule) -> Option<ScanTool> {
    tools_for_rule(rule).into_iter().next()
}

/// Every scan tool that checks a part of `rule`, each once. A rule can have several: since the
/// merges of December 2026 `SEC-NO-RAW-SQL-CONCAT-1` is checked by the bundled Semgrep patterns in
/// every language and by a Ruff check in Python. Semgrep comes first when its patterns cover the
/// rule, because they are not tied to one language.
pub fn tools_for_rule(rule: &Rule) -> Vec<ScanTool> {
    let semgrep = crate::mechanical_gate::semgrep_covered_rule_ids()
        .contains(rule.id.0.as_str())
        .then_some(ScanTool::Semgrep);
    let mut out: Vec<ScanTool> = Vec::new();
    for tool in semgrep.into_iter().chain(
        rule.sources
            .iter()
            .filter_map(|s| s.linter.as_deref())
            .filter_map(tool_for_linter),
    ) {
        if !out.contains(&tool) {
            out.push(tool);
        }
    }
    out
}

/// Rules that a person or the AI reviewer has to judge as a whole, but whose named linter checks
/// run as well, because a mechanical rule with those checks was merged into them (December 2026).
const LINTERS_RUN_BESIDE_THE_REVIEW: &[&str] = &["TESTING-AS-DOCUMENTATION-1"];

/// The tool whose rule `rule_id` is, or `None` when it is one of ours (a native rule found by
/// the floor, a checker or the model). A merged place records no source of its own, so the
/// report's unfold reads it from the rule id it carried.
///
/// Native ids are the corpus's own: upper-case words ending in a number (`SEC-NO-RAW-SQL-1`)
/// or an `AI-` id, the model's or the library's: neither is a tool's. Everything else is a tool's: the grounded Semgrep and ESLint ids
/// the tables know, then the shape of each tool's ids (a Semgrep id has a dot, a Clippy lint
/// a `clippy::` prefix or underscores, a Ruff code letters then digits, an ESLint rule is
/// kebab-case, scoped with `/` or `@`).
pub fn tool_for_rule_id(rule_id: &str) -> Option<&'static str> {
    let id = rule_id.trim();
    if id.is_empty() {
        return None;
    }
    if crate::semgrep_floor_category(id).is_some() {
        return Some(ScanTool::Semgrep.name());
    }
    if crate::eslint_floor_category(id).is_some() {
        return Some(ScanTool::Eslint.name());
    }
    let native_shape = carries_made_up_mark(id)
        || (id
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
            && id
                .rsplit('-')
                .next()
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            && id.contains('-'));
    if native_shape {
        return None;
    }
    let lower = id.to_ascii_lowercase();
    if lower.starts_with("clippy::") || (lower.contains('_') && !lower.contains(['.', '/', ' '])) {
        return Some(ScanTool::Clippy.name());
    }
    if lower.contains('.') {
        return Some(ScanTool::Semgrep.name());
    }
    let letters = id.chars().take_while(|c| c.is_ascii_uppercase()).count();
    let rest = &id[letters..];
    if (1..=5).contains(&letters)
        && (2..=4).contains(&rest.len())
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return Some(ScanTool::Ruff.name());
    }
    if lower.contains(['-', '/', '@']) || lower.chars().all(|c| c.is_ascii_lowercase()) {
        return Some(ScanTool::Eslint.name());
    }
    None
}

/// Whether `s` is shaped like a real lint rule identifier (`kebab-case`, optionally
/// `scope/kebab-case` or `scope/kebab_case`) rather than a prose description of a tool
/// CONVENTION. A handful of corpus `[[sources]].linter` annotations describe how a
/// tool behaves by DEFAULT rather than naming an actual rule — e.g. `jest:
/// jest.useFakeTimers() API`, `jest: testMatch default glob`, `vitest: include default
/// glob` (see `crates/rules/principles/javascript/testing/*.toml`). Handing one of
/// those to `eslint --rule` as if it were a real id would either silently no-op or
/// error; this keeps them out of both the routing decision ([`tool_for_linter`]) and
/// the generated `--rule` arguments ([`selector_for_linter`]), while leaving every
/// genuine rule id (hyphens, underscores, scope slashes, `@scope` prefixes) untouched.
fn looks_like_lint_rule_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/'))
}

/// Map a single `linter` source string to a scan tool. Pure; the core of the
/// linter-source -> tool grouping that the tests pin.
pub fn tool_for_linter(linter: &str) -> Option<ScanTool> {
    let trimmed = linter.trim();
    let lower = trimmed.to_ascii_lowercase();
    // The "tool token" is the bit before the first `:` or `::` separator.
    let token = lower.split([':'].as_ref()).next().unwrap_or(&lower).trim();

    if token == "semgrep" {
        return Some(ScanTool::Semgrep);
    }
    if token == "clippy" || token.starts_with("clippy::") {
        return Some(ScanTool::Clippy);
    }
    if token == "ruff" {
        return Some(ScanTool::Ruff);
    }
    // eslint family: bare `eslint`, scoped plugins (`@typescript-eslint`,
    // `@angular-eslint`), `eslint-plugin-*`, the `vue/` rule namespace enforced via
    // eslint-plugin-vue, and a few named plugin scopes the corpus grounds specific
    // rules against today (`react-hooks` — eslint-plugin-react-hooks; `jest` —
    // eslint-plugin-jest).
    let is_eslint_family = token == "eslint"
        || token.starts_with("eslint-")
        || token.starts_with("@typescript-eslint")
        || token.starts_with("@angular-eslint")
        || token.starts_with("vue/")
        || token == "react-hooks"
        || token == "jest";
    if !is_eslint_family {
        return None;
    }
    // No-colon forms (`@angular-eslint/prefer-inject`) are already fully-qualified
    // rule ids; trust them as before — there is no "after the colon" to validate.
    let Some((_, after)) = trimmed.split_once(':') else {
        return Some(ScanTool::Eslint);
    };
    // A colon-separated source (`token: after`) must have an `after` shaped like a
    // real rule id. Several `jest:` sources in the corpus describe a CONVENTION the
    // tool enforces by its own defaults, not a lint rule — those must never be
    // claimed as eslint-routable (see `looks_like_lint_rule_id`'s doc comment).
    if looks_like_lint_rule_id(after.trim()) {
        Some(ScanTool::Eslint)
    } else {
        None
    }
}

/// Every selector token of `rule`'s linter sources ([`selector_for_linter`]), in source order.
/// The one place both the run (which selectors a tool is handed) and the ledger reconciliation
/// (which rule a per-selector note is about, #1099) read a rule's selectors, so they cannot drift.
pub fn rule_tool_selectors(rule: &Rule) -> Vec<String> {
    rule.sources
        .iter()
        .filter_map(|s| s.linter.as_deref())
        .filter_map(selector_for_linter)
        .collect()
}

/// The selectors of `rule` that belong to `tool`: a tool is never handed another tool's check.
pub(super) fn rule_selectors_for_tool(rule: &Rule, tool: ScanTool) -> Vec<String> {
    rule.sources
        .iter()
        .filter_map(|s| s.linter.as_deref())
        .filter(|l| tool_for_linter(l) == Some(tool))
        .filter_map(selector_for_linter)
        .collect()
}

/// The tool-specific rule SELECTOR token derived from a `linter` source, used to
/// build the tool's `--select`/`-W`/`--rule` config so the preview enables exactly
/// the selected rules. Returns the bit AFTER the tool token (the rule id), trimmed.
///
/// Examples:
/// - `"Ruff: S608"`            -> `"S608"`
/// - `"clippy: unwrap_used"`   -> `"unwrap_used"`
/// - `"eslint: eqeqeq"`        -> `"eqeqeq"`
/// - `"@typescript-eslint: no-explicit-any"` -> `"@typescript-eslint/no-explicit-any"`
/// - `"react-hooks: exhaustive-deps"` -> `"react-hooks/exhaustive-deps"`
/// - `"jest: no-conditional-expect"` -> `"jest/no-conditional-expect"`
/// - `"eslint-plugin-vue: vue/component-api-style"` -> `"vue/component-api-style"`
///   (the corpus already wrote the rule in fully-qualified form after the colon —
///   NOT re-prefixed to `vue/vue/component-api-style`)
/// - `"semgrep"`               -> `None` (semgrep selects by config pack, not id)
/// - `"jest: jest.useFakeTimers() API"` -> `None` (a convention, not a rule id)
pub fn selector_for_linter(linter: &str) -> Option<String> {
    let trimmed = linter.trim();
    let tool = tool_for_linter(trimmed)?;
    if tool == ScanTool::Semgrep {
        return None;
    }
    // Split on the first `:` (the corpus convention is `Tool: rule-id`).
    let after = trimmed
        .split_once(':')
        .map(|(_, after)| after.trim())
        .unwrap_or("");
    if after.is_empty() {
        // No `:` separator — the whole token IS the rule id for some eslint
        // plugins recorded as `@angular-eslint/prefer-inject` with no colon.
        if tool == ScanTool::Eslint {
            return Some(trimmed.to_string());
        }
        return None;
    }
    if tool == ScanTool::Eslint && !looks_like_lint_rule_id(after) {
        // `tool_for_linter` already filters most of these at the routing stage, but
        // this guard is defensive — a rule id this function is ever asked about must
        // never be handed to `eslint --rule` unless it is actually shaped like one.
        return None;
    }
    // eslint scoped plugins record `@typescript-eslint: no-explicit-any`; the real
    // eslint rule id is `@typescript-eslint/no-explicit-any`. Likewise `react-hooks:
    // exhaustive-deps` -> `react-hooks/exhaustive-deps` and `jest:
    // no-conditional-expect` -> `jest/no-conditional-expect`.
    let lower = trimmed.to_ascii_lowercase();
    if tool == ScanTool::Eslint
        && (lower.starts_with("@typescript-eslint")
            || lower.starts_with("@angular-eslint")
            || lower.starts_with("eslint-plugin")
            || lower.starts_with("react-hooks:")
            || lower.starts_with("jest:"))
    {
        let scope = trimmed.split(':').next().unwrap_or("").trim();
        // eslint-plugin-foo: rule  ->  foo/rule ; @scope: rule -> @scope/rule
        let scope = scope.strip_prefix("eslint-plugin-").unwrap_or(scope);
        // Guard against double-prefixing when the corpus already wrote the rule in
        // fully-qualified `scope/rule` form after the colon (the convention used by
        // the Vue sources: `eslint-plugin-vue: vue/component-api-style`) — keep it
        // as-is rather than producing `vue/vue/component-api-style`.
        if after.starts_with(&format!("{scope}/")) {
            return Some(after.to_string());
        }
        return Some(format!("{scope}/{after}"));
    }
    Some(after.to_string())
}

pub fn note_finding(repo: &str, tool: &str, message: impl Into<String>) -> Finding {
    let message = message.into();
    let mut finding = Finding {
        repo: repo.to_string(),
        path: crate::onboard::placeholder_paths::SCAN_PREVIEW_PATH.to_string(),
        line: 0,
        rule_id: format!("PREVIEW-NOTE-{}", tool.to_ascii_uppercase()),
        severity: "info".to_string(),
        snippet: String::new(),
        detail: message.clone(),
        // The row's `preview` field says it came from a tool; the status is the plain word.
        status: crate::finding_status::ACTIVE.to_string(),
        preview: true,
        preview_tool: Some(tool.to_string()),
        // A5.6: "the tool could not run" is an honesty row, structurally distinguishable
        // from both a fault and "assessed and clean".
        kind: Some(camerata_api_types::audit::FindingKind::NotAssessed(
            camerata_api_types::audit::NotAssessedKind {
                reason: camerata_api_types::audit::NotAssessedReason::ToolFailed,
                reason_detail: message,
            },
        )),
        ..Finding::default()
    };
    // Tool stderr can echo the client's code, secrets included.
    crate::onboard::redact::redact_finding(&mut finding);
    finding
}

/// Whether a rule's detector channel runs on every repo in a deterministic inspection and
/// records itself in the ledger, so the rule needs no unrouted note.
///
/// * `arch_checker` runs in the architectural pass, which records the rule as run or queues its
///   config-gated or incomplete-scan note.
/// * `clone_advisory` runs in the clone advisory seam, which records the rule as run or queues
///   its coverage note.
/// * `gateway_rule_registry` runs only for a rule in [`crate::onboard::AUDIT_RULES`], which the
///   floor runs on every repo. A gateway arm outside that list does not run in a scan, so its
///   rule keeps the note.
/// * `semgrep` is not here: its tool can be missing, so a semgrep rule keeps the note unless the
///   ledger shows it ran.
fn detector_runs_in_every_inspection(
    rule_id: &str,
    checker_ids: &HashSet<&str>,
    semgrep_ids: &HashSet<&str>,
) -> bool {
    match crate::mechanical_gate::detector_channel(rule_id, checker_ids, semgrep_ids, None) {
        Some("arch_checker") => true,
        Some(ch) if ch == crate::mechanical_gate::CLONE_ADVISORY_CHANNEL => true,
        Some("gateway_rule_registry") => crate::onboard::AUDIT_RULES.contains(&rule_id),
        _ => false,
    }
}

/// Group the SELECTED mechanical rules by the scan tool that would produce their
/// findings, dropping `layer3_only` rules (CodeQL / paid tiers never preview) and
/// any rule whose tool we can't derive. Returns `(by_tool, ungrouped)` where
/// `ungrouped` holds rule ids we recognized as mechanical but couldn't route to a
/// driven tool (the caller emits a graceful note for these).
///
/// Pure over the corpus: takes a `lookup` resolving a rule id to its corpus
/// [`Rule`] (the real caller passes `|id| set.get_by_id(id)`), not I/O. Taking a
/// closure rather than the `RuleSet` lets the unit tests drive this with
/// hand-built [`Rule`]s (whose fields are public) without the private `RuleSet`
/// constructor.
///
/// `present_languages` — when `Some`, tools whose required language is absent from
/// the set are omitted entirely (stack-gating: a Rust-only repo won't have eslint
/// or ruff in the output, even if a JS rule was selected). When `None`, no gating
/// (all tools pass; backward-compat).
pub fn group_by_tool<'a, 'r>(
    selected: &'a [SelectedRule],
    lookup: &(dyn Fn(&str) -> Option<&'r Rule> + Send + Sync),
    present_languages: Option<&HashSet<String>>,
) -> (
    BTreeMap<ScanTool, Vec<&'a SelectedRule>>,
    Vec<&'a SelectedRule>,
) {
    let mut by_tool: BTreeMap<ScanTool, Vec<&SelectedRule>> = BTreeMap::new();
    let mut ungrouped: Vec<&SelectedRule> = Vec::new();
    // A rule a channel that runs on every inspection answers is checked even with no scan
    // tool, so it never gets an unrouted note. No corpus is passed: the preview linter channel
    // is the routing this function does itself. A rule outside the corpus always keeps the
    // note: the corpus is what says its enforcement tier and what the ledger records.
    let checker_ids = camerata_checks::arch_checker::all_checker_rule_ids();
    let semgrep_ids = crate::mechanical_gate::semgrep_covered_rule_ids();
    let answered = |id: &str| detector_runs_in_every_inspection(id, &checker_ids, &semgrep_ids);

    for sr in selected {
        let Some(rule) = lookup(&sr.id) else {
            // Not in the corpus: no scan tool can derive a route, so the caller emits the
            // note. The seal drops it only when the ledger shows the rule ran.
            ungrouped.push(sr);
            continue;
        };
        // Architectural rules have no off-the-shelf linter (they need a custom AST checker),
        // so the preview cannot run them. They remain covered by the AI review (advisory).
        // Only MECHANICAL rules attempt the preview.
        let runs_linters = rule.enforcement == camerata_rules::EnforcementKind::Mechanical
            || LINTERS_RUN_BESIDE_THE_REVIEW.contains(&rule.id.0.as_str());
        if !runs_linters || rule.is_layer3_only() {
            continue;
        }
        let tools = tools_for_rule(rule);
        if tools.is_empty() && !answered(&sr.id) {
            ungrouped.push(sr);
        }
        for tool in tools {
            // A tool whose language is absent from the repo is silently omitted (no note, no
            // false-clean). The stack gates, regardless of rule selection.
            if tool_languages_present(tool, present_languages) {
                by_tool.entry(tool).or_default().push(sr);
            }
        }
    }

    (by_tool, ungrouped)
}

/// Derive the distinct tool-name strings that `run_scan_tools` WOULD register on the
/// job for the given rule selection, WITHOUT running any tool.  Used by the pre-declaration
/// step in `onboard_audit_start` so the job can show the correct "N" before any tool
/// executes.
///
/// `present_languages` must be the SAME set passed to `run_scan_tools` so the
/// pre-declared "N" matches the stack-gated tools that actually run. When `None`,
/// no stack-gating is applied (backward-compat).
///
/// Returns a `Vec<String>` of tool names in stable order (sorted, then "unrouted" last
/// when applicable).  The result mirrors exactly what `run_scan_tools` would call
/// `det_register_tool` with, so the pre-declared total always matches what the live
/// pass fills in.
pub fn preview_tool_ids_for_rules<'r>(
    selected: &[SelectedRule],
    lookup: &(dyn Fn(&str) -> Option<&'r Rule> + Send + Sync),
    present_languages: Option<&HashSet<String>>,
) -> Vec<String> {
    let (by_tool, ungrouped) = group_by_tool(selected, lookup, present_languages);
    let mut names: Vec<String> = by_tool.keys().map(|t| t.name().to_string()).collect();
    if !ungrouped.is_empty() {
        names.push("unrouted".to_string());
    }
    names
}
