//! Scan result merging and audit jobs: floor categories, preview dedup, the external
//! tool ledger reconcile, resume, and the audit job request types.

use crate::*;

/// Map an external-tool (semgrep) rule id to the CORPUS rule id it is evidence for, or
/// `None` when the tool rule has no corpus-grounded twin (net-new coverage that must
/// pass through untouched, or a rule we haven't grounded yet).
///
/// Originally scoped to just the FLOOR (`crate::onboard::AUDIT_RULES`) overlap case
/// (hence the name): the floor runs at the Layer-1 gate AND at scan preview, semgrep
/// runs at scan preview AND CI (Layer-2 / Layer-3), and several semgrep rules duplicate
/// a floor rule on the same (repo, path, line) axis. W3 (the commodity-class taint
/// layer) generalizes this table's ACTUAL use beyond that original scope: it is also
/// the GROUNDING map `crate::report_export::corpus_rule_for` joins against so a preview
/// finding's citation, severity calibration, authored remediation, and effort estimate
/// come from OUR corpus rule rather than a generic "found by this tool" label — and it
/// is the signal `mechanical_gate::semgrep_covered_rule_ids` uses to recognize a
/// `mechanical` corpus rule as genuinely detector-backed (channel 3). Every mapped
/// corpus rule id below therefore means "a semgrep rule answers for this corpus rule,"
/// which is a superset of "...and ALSO has a floor twin" — the table comment marks
/// which rows are floor overlaps (dedup-relevant) vs. grounding-only (no floor twin, no
/// dedup collapse, just citation/remediation attachment).
///
/// | Semgrep rule id                                       | Corpus rule id                  | Floor twin? |
/// |--------------------------------------------------------|----------------------------------|-------------|
/// | `camerata.security.hardcoded-secret`                   | `SEC-NO-HARDCODED-SECRETS-1`     | yes |
/// | `camerata.security.hardcoded-secret-dquote`            | `SEC-NO-HARDCODED-SECRETS-1`     | yes |
/// | `camerata.security.sql-string-concat-python`           | `SEC-NO-RAW-SQL-CONCAT-1`        | yes |
/// | `camerata.security.sql-string-concat-js`               | `SEC-NO-RAW-SQL-CONCAT-1`        | yes |
/// | `camerata.security.sql-string-concat-rust`             | `SEC-NO-RAW-SQL-CONCAT-1`        | yes |
/// | `camerata.security.sql-string-concat-csharp`           | `SEC-NO-RAW-SQL-CONCAT-1`        | yes |
/// | `camerata.security.taint-sql-injection-{python,js,rust,csharp,go,ruby,java}` | `SEC-NO-RAW-SQL-CONCAT-1` | yes |
/// | `camerata.security.disabled-tls-rust`                  | `SEC-NO-DISABLED-TLS-1`          | yes |
/// | `camerata.security.disabled-tls-csharp`                | `SEC-NO-DISABLED-TLS-1`          | yes |
/// | `camerata.security.yaml-unsafe-load`                   | `SEC-NO-UNSAFE-DESERIALIZATION-1`| yes |
/// | `camerata.security.taint-xss-{python,js,csharp,go,ruby,java}` | `SEC-NO-UNSAFE-HTML-SINK-1` | no (grounding-only) |
/// | `camerata.security.taint-open-redirect-{python,js,csharp,go,ruby,java}` | `SEC-NO-OPEN-REDIRECT-1` | no (grounding-only) |
/// | `camerata.security.exec-injection` / `-js`             | `SEC-NO-COMMAND-INJECTION-1`     | no (grounding-only) |
/// | `camerata.security.taint-command-injection-{python,js,rust,csharp,go,ruby,java}` | `SEC-NO-COMMAND-INJECTION-1` | no (grounding-only) |
/// | `camerata.security.taint-ruby-eval-send`               | `RUBY-AVOID-EVAL-SEND-1`         | no (grounding-only; closes a pre-existing phantom detector) |
/// | `camerata.security.taint-log-secret-{python,js,rust,csharp,go,ruby,java}` | `SEC-NO-SENSITIVE-DATA-IN-LOGS-1` | no (grounding-only; `severity: ERROR` -> "high") |
/// | `camerata.security.taint-log-pii-{python,js,rust,csharp,go,ruby,java}` | `SEC-NO-SENSITIVE-DATA-IN-LOGS-1` | no (grounding-only; `severity: WARNING` -> "medium") |
///
/// The remaining semgrep rules (`weak-hash-*`, `path-traversal-python`,
/// `subprocess-shell-true`) have no corpus-grounded twin yet and map to `None`.
///
/// NOTE: rule ids here must be the NORMALIZED (clean) form — `normalize_semgrep_rule_id`
/// in `scan_tools` strips any absolute-path prefix before findings reach this function.
///
/// IMPORTANT: do NOT remove rules from either ruleset to fix overlap. The floor enforces
/// at Layer 1 (gate); semgrep enforces at Layers 2-3 (CI). Trimming semgrep would punch
/// a hole in CI coverage. The fix is presentation-time dedup at scan preview only (see
/// `dedup_scan_previews`). Decision: docs/decisions/2026-06-22_scan_floor_semgrep_dedup.md
/// and docs/decisions/2026-10-06_w3_commodity_taint_layer.md
pub(crate) fn semgrep_floor_category(semgrep_rule_id: &str) -> Option<&'static str> {
    match semgrep_rule_id {
        "camerata.security.hardcoded-secret" | "camerata.security.hardcoded-secret-dquote" => {
            Some("SEC-NO-HARDCODED-SECRETS-1")
        }
        "camerata.security.sql-string-concat-python"
        | "camerata.security.sql-string-concat-js"
        | "camerata.security.sql-string-concat-rust"
        | "camerata.security.sql-string-concat-csharp"
        | "camerata.security.taint-sql-injection-python"
        | "camerata.security.taint-sql-injection-js"
        | "camerata.security.taint-sql-injection-rust"
        | "camerata.security.taint-sql-injection-csharp"
        | "camerata.security.taint-sql-injection-go"
        | "camerata.security.taint-sql-injection-ruby"
        | "camerata.security.taint-sql-injection-java" => Some("SEC-NO-RAW-SQL-CONCAT-1"),
        "camerata.security.disabled-tls-rust" | "camerata.security.disabled-tls-csharp" => {
            Some("SEC-NO-DISABLED-TLS-1")
        }
        "camerata.security.yaml-unsafe-load" => Some("SEC-NO-UNSAFE-DESERIALIZATION-1"),
        "camerata.security.taint-xss-python"
        | "camerata.security.taint-xss-js"
        | "camerata.security.taint-xss-csharp"
        | "camerata.security.taint-xss-go"
        | "camerata.security.taint-xss-ruby"
        | "camerata.security.taint-xss-java" => Some("SEC-NO-UNSAFE-HTML-SINK-1"),
        "camerata.security.taint-open-redirect-python"
        | "camerata.security.taint-open-redirect-js"
        | "camerata.security.taint-open-redirect-csharp"
        | "camerata.security.taint-open-redirect-go"
        | "camerata.security.taint-open-redirect-ruby"
        | "camerata.security.taint-open-redirect-java" => Some("SEC-NO-OPEN-REDIRECT-1"),
        "camerata.security.exec-injection"
        | "camerata.security.exec-injection-js"
        | "camerata.security.taint-command-injection-python"
        | "camerata.security.taint-command-injection-js"
        | "camerata.security.taint-command-injection-rust"
        | "camerata.security.taint-command-injection-csharp"
        | "camerata.security.taint-command-injection-go"
        | "camerata.security.taint-command-injection-ruby"
        | "camerata.security.taint-command-injection-java" => Some("SEC-NO-COMMAND-INJECTION-1"),
        // Grounded to the Ruby-specific corpus rule (not SEC-NO-COMMAND-INJECTION-1): this
        // closes RUBY-AVOID-EVAL-SEND-1's pre-existing phantom-detector gap (it declared a
        // Brakeman integration Camerata never ran) with a real taint-mode detector for the
        // exact defect the corpus TOML already describes.
        "camerata.security.taint-ruby-eval-send" => Some("RUBY-AVOID-EVAL-SEND-1"),
        // Sensitive-data-in-logs taint class (new): both the secret/credential (ERROR ->
        // "high") and PII (WARNING -> "medium") rule families ground to the SAME corpus rule
        // — SEC-NO-SENSITIVE-DATA-IN-LOGS-1's own `[decision].why` is what documents the two
        // severities, not two separate corpus rules. See
        // `crates/server/assets/semgrep-rules/taint-security.yml`'s "Sensitive data reaching
        // a log sink" section for the full rationale. CWE-532.
        "camerata.security.taint-log-secret-python"
        | "camerata.security.taint-log-secret-js"
        | "camerata.security.taint-log-secret-rust"
        | "camerata.security.taint-log-secret-csharp"
        | "camerata.security.taint-log-secret-go"
        | "camerata.security.taint-log-secret-ruby"
        | "camerata.security.taint-log-secret-java"
        | "camerata.security.taint-log-pii-python"
        | "camerata.security.taint-log-pii-js"
        | "camerata.security.taint-log-pii-rust"
        | "camerata.security.taint-log-pii-csharp"
        | "camerata.security.taint-log-pii-go"
        | "camerata.security.taint-log-pii-ruby"
        | "camerata.security.taint-log-pii-java" => Some("SEC-NO-SENSITIVE-DATA-IN-LOGS-1"),
        _ => None,
    }
}

/// Map an external-tool (ESLint) rule id to the CORPUS rule id it is evidence for —
/// the ESLint-backed counterpart to [`semgrep_floor_category`] above, doing the SAME two
/// jobs for the ESLint-routed subset of the corpus: (1) the grounding map
/// `crate::report_export::corpus_rule_for` joins against so a preview finding's citation,
/// severity calibration, authored remediation, and effort estimate come from OUR corpus
/// rule rather than a generic "found by this tool" label, and (2) a signal
/// [`finding_grounds_to`] uses to recognize that a raw ESLint SARIF `ruleId` (e.g.
/// `react-hooks/exhaustive-deps`) is evidence a specific corpus rule actually fired —
/// needed for [`reconcile_external_tool_ledger`]'s emitted-count correction, exactly as
/// `semgrep_floor_category` is needed there for Semgrep.
///
/// Every id on the left is ALSO present in some corpus rule's own
/// `[[sources]].linter` annotation (`crates/rules/principles/javascript/**`) — this
/// table exists only to join a raw tool-native rule id back to the corpus id that
/// authored it, mirroring `semgrep_floor_category`'s hand-maintained style rather than
/// deriving it from a scan (ESLint rule ids, unlike Semgrep's, are stable well-known
/// plugin-namespaced strings; there is no bundled ruleset to derive the reverse map
/// from the way `mechanical_gate::semgrep_covered_rule_ids` does).
///
/// `JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1` and `JAVASCRIPT-REACT-RULES-OF-HOOKS-1` are the
/// motivating fix: both declare `enforcement = "mechanical"` with a `react-hooks:`
/// linter source, but before `scan_tools::tool_for_linter` recognized that token at all,
/// neither corpus id resolved to ANY detector channel (see `mechanical_gate::
/// detector_channel`) — they relied entirely on the semantic/AI pass, which is exactly
/// the class of gap a benchmark scoring near-zero on planted mechanical defects exposed.
///
/// One ambiguity: `jest/no-conditional-expect` is cited by TWO corpus rules
/// (`TESTING-ARRANGE-ACT-ASSERT-1` and `TESTING-DETERMINISTIC-1`). This
/// table grounds that one raw id to `TESTING-DETERMINISTIC-1` only — its
/// authored rationale is specifically about a conditional assert undermining a test's
/// deterministic pass/fail behavior, the tighter semantic fit — rather than crediting
/// both (which would double-count a single tool finding across two ledger rows).
/// `TESTING-ARRANGE-ACT-ASSERT-1` is NOT "no detector" as a result: `tool_for_linter`
/// still recognizes its `jest: no-conditional-expect` source and routes it to Eslint for
/// the scan-preview pass and the `detector_channel`/ledger "has a detector" check; this
/// table just isn't the one that credits ITS corpus id when the raw finding arrives.
pub(crate) fn eslint_floor_category(eslint_rule_id: &str) -> Option<&'static str> {
    match eslint_rule_id {
        "react-hooks/exhaustive-deps" => Some("JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1"),
        "react-hooks/rules-of-hooks" => Some("JAVASCRIPT-REACT-RULES-OF-HOOKS-1"),
        "eqeqeq" => Some("JAVASCRIPT-STRICT-EQUALITY-1"),
        "no-var" => Some("JAVASCRIPT-NO-VAR-1"),
        "prefer-const" => Some("JAVASCRIPT-CONST-DEFAULT-1"),
        "no-restricted-imports" => Some("JAVASCRIPT-NEXT-DUAL-API-1"),
        "@typescript-eslint/no-explicit-any" => Some("JAVASCRIPT-TYPESCRIPT-NO-EXPLICIT-ANY-1"),
        "@typescript-eslint/no-floating-promises" => {
            Some("JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1")
        }
        "@typescript-eslint/no-non-null-assertion" => {
            Some("JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1")
        }
        "jest/no-conditional-expect" | "jest/expect-expect" | "jest/no-done-callback" => {
            Some("TESTING-DETERMINISTIC-1")
        }
        "jest/prefer-spy-on" => Some("JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1"),
        "jest/no-identical-title" | "jest/valid-title" => Some("TESTING-AS-DOCUMENTATION-1"),
        "jest/no-disabled-tests" | "jest/no-focused-tests" => {
            Some("JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1")
        }
        _ => None,
    }
}

/// Dispatch a tool-native rule id to WHICHEVER external-tool grounding table (Semgrep's
/// or ESLint's) claims it, or `None` when neither does. The single place every grounding
/// consumer ([`finding_grounds_to`], `report_export::corpus_rule_for`, and the
/// newly-discovered-row pass in [`reconcile_external_tool_ledger`]) should call instead
/// of hand-chaining `semgrep_floor_category`/`eslint_floor_category` themselves, so a
/// THIRD external tool's grounding table (were one added later) only needs wiring here
/// once rather than at every call site.
pub(crate) fn external_tool_floor_category(tool_rule_id: &str) -> Option<&'static str> {
    semgrep_floor_category(tool_rule_id).or_else(|| eslint_floor_category(tool_rule_id))
}

/// Whether `rule_id` belongs to the owner-mandated, SEVERITY-CAPPED-AT-LOW observability
/// convention class — the single source of truth both halves of that structural cap read
/// from. The class is the rules on how an app logs. ARCH-OBSERVABILITY-SILENT-FAILURE-1 left it by
/// the owner's decision of December 25, 2026: its text rates a lost save, payment or deletion
/// medium, so its own `max_severity` limits it and its rows stand with the work to do.
///   - `ai_audit`'s D8 severity-ceiling pass forces the EXPORTED SEVERITY STRING to exactly
///     `"low"` for a matching finding, regardless of what any other calibration pass
///     proposed.
///   - `report_export::is_informational` checks this FIRST (ahead of its own hard
///     "critical/high is never informational" invariant) so a matching finding routes to
///     the `informational` appendix — never an action bucket (do_now/do_next/plan) —
///     EVEN IF some caller fed a raw high/critical severity straight in without the D8
///     ceiling pass having run first. Both halves exist because capping the severity STRING
///     alone is not sufficient: `report_export::matrix_bucket` routes a bare "low" severity
///     to `"plan"` (an action bucket) by default, same as "medium" — only an explicit
///     bucket-routing override (the `is_informational` check) actually keeps this class out
///     of every action tier.
///
/// See `docs/RULE_AUTHORING.md`'s channel guidance: this is NOT a mechanical gate/check
/// (channel B) — there is no detector that blocks a write. It is a calibration-pipeline
/// classification that decides how a SEMANTIC finding's severity and bucket get rendered
/// once the model (or the deterministic floor, in principle) has already produced one.
pub(crate) fn is_observability_convention_class(rule_id: &str) -> bool {
    camerata_rules::rule_names::is_observability_rule(rule_id)
}

/// W24 — rules about TEST COVERAGE, identified by rule id rather than by prose.
///
/// A missing or weak test is real work and belongs in the report. It is not a CRITICAL,
/// which in this report means an unauthenticated exposure or a full compromise: no test was
/// ever the thing an attacker exploited. Shipping one at Critical alongside "anyone can read
/// every row" spends the client's alarm on the wrong row and devalues the findings next to
/// it, which is the whole reason severity anchors exist.
///
/// Matched on the rule ID, not on the finding's text. The corpus has 56 rules with `TESTING`
/// in the id across every language pack, and the id is authored while the text is generated
/// — so this cannot drift with a reworded detail, and it cannot misfire on a security finding
/// that merely MENTIONS tests. That distinction is not theoretical here: the D5 severity
/// floor matched substrings and raised anything containing "urls" because it also contains
/// "rls".
pub(crate) fn is_test_coverage_class(rule_id: &str) -> bool {
    camerata_rules::rule_names::is_about_tests(rule_id)
}

/// Map ANY finding's rule id (floor OR any preview tool) to a normalized security
/// category string, or `None` when no category mapping exists. Used by
/// `dedup_scan_previews` for cross-tool dedup: two findings on the same
/// (repo, path, line) with the SAME normalized category are duplicates; different
/// categories on the same line are KEPT (conservative / surface-over-hide).
///
/// Category vocabulary (lowercase, hyphen-separated):
/// - `"secret"` — hardcoded secrets, vendor tokens, private keys
/// - `"sql"`    — raw SQL string concatenation (injection)
/// - `"exec"`   — OS command / exec injection
/// - `"hash"`   — weak cryptographic hash
/// - `"path"`   — path traversal
/// - `"shell"`  — subprocess with shell=True
/// - `"deser"`  — unsafe deserialization (yaml.load w/o SafeLoader, pickle, unserialize,
///   Marshal.load, BinaryFormatter, …). Replaces the old `"yaml"` category so
///   the floor rule SEC-NO-UNSAFE-DESERIALIZATION-1 and the semgrep rule
///   camerata.security.yaml-unsafe-load share one category and collapse
///   correctly when they fire on the same (repo, path, line).
/// - `"tls"`    — disabled TLS / cert verification
/// - `"xss"`    — cross-site scripting via a raw-HTML sink (W3)
/// - `"redirect"` — open redirect via an unvalidated redirect target (W3)
/// - `"log-sensitive"` — a secret/credential or regulated-PII value reaching a logging sink
///
/// Decision: docs/decisions/2026-06-23_stack_gating_and_crosstool_dedup.md and
/// docs/decisions/2026-10-06_w3_commodity_taint_layer.md
pub(crate) fn finding_security_category(rule_id: &str) -> Option<&'static str> {
    match rule_id {
        // Floor rules (SEC-* ids from AUDIT_RULES)
        "SEC-NO-HARDCODED-SECRETS-1" | "SEC-NO-PRIVATE-KEY-1" | "SEC-NO-VENDOR-TOKEN-1" => {
            Some("secret")
        }
        "SEC-NO-RAW-SQL-CONCAT-1" => Some("sql"),
        "SEC-NO-DISABLED-TLS-1" => Some("tls"),
        // SEC-NO-UNSAFE-DESERIALIZATION-1: the floor rule for the deser category.
        // camerata.security.yaml-unsafe-load (semgrep) maps to the same category so that
        // a floor finding and a semgrep finding on the same (repo, path, line) collapse to
        // one row, floor canonical. The old "yaml" category string is retired; both sides
        // now use "deser" (broader: covers pickle, unserialize, Marshal.load, BinaryFormatter).
        "SEC-NO-UNSAFE-DESERIALIZATION-1" => Some("deser"),
        // W3: corpus rules with no floor twin — categorized so two EXTERNAL-TOOL findings
        // (e.g. a taint rule and a future second tool) can still collapse on the same line;
        // never collapses against a floor row since no floor row carries these ids.
        "SEC-NO-UNSAFE-HTML-SINK-1" => Some("xss"),
        "SEC-NO-OPEN-REDIRECT-1" => Some("redirect"),
        "SEC-NO-COMMAND-INJECTION-1" => Some("exec"),
        "RUBY-AVOID-EVAL-SEND-1" => Some("exec"),
        // Semgrep rules (camerata.security.*)
        // NOTE: keep these in sync with the rule ids in
        // crates/server/assets/semgrep-rules/security.yml and taint-security.yml. A semgrep
        // rule whose id is missing here returns None, so the deduper cannot categorize it and
        // it will NEVER collapse against an overlapping floor finding (the 2026-06-23 dedup
        // gap: the -rust/-csharp/-dquote ids were added to the corpus but not registered here).
        "camerata.security.hardcoded-secret" | "camerata.security.hardcoded-secret-dquote" => {
            Some("secret")
        }
        "camerata.security.sql-string-concat-python"
        | "camerata.security.sql-string-concat-js"
        | "camerata.security.sql-string-concat-rust"
        | "camerata.security.sql-string-concat-csharp"
        | "camerata.security.taint-sql-injection-python"
        | "camerata.security.taint-sql-injection-js"
        | "camerata.security.taint-sql-injection-rust"
        | "camerata.security.taint-sql-injection-csharp"
        | "camerata.security.taint-sql-injection-go"
        | "camerata.security.taint-sql-injection-ruby"
        | "camerata.security.taint-sql-injection-java" => Some("sql"),
        "camerata.security.exec-injection"
        | "camerata.security.exec-injection-js"
        | "camerata.security.taint-command-injection-python"
        | "camerata.security.taint-command-injection-js"
        | "camerata.security.taint-command-injection-rust"
        | "camerata.security.taint-command-injection-csharp"
        | "camerata.security.taint-command-injection-go"
        | "camerata.security.taint-command-injection-ruby"
        | "camerata.security.taint-command-injection-java"
        | "camerata.security.taint-ruby-eval-send" => Some("exec"),
        "camerata.security.weak-hash-python"
        | "camerata.security.weak-hash-js"
        | "camerata.security.weak-hash-rust"
        | "camerata.security.weak-hash-csharp" => Some("hash"),
        "camerata.security.disabled-tls-rust" | "camerata.security.disabled-tls-csharp" => {
            Some("tls")
        }
        "camerata.security.path-traversal-python" => Some("path"),
        "camerata.security.subprocess-shell-true" => Some("shell"),
        // yaml-unsafe-load maps to "deser" (not "yaml") so it collapses with the
        // floor rule SEC-NO-UNSAFE-DESERIALIZATION-1 when both fire on the same line.
        "camerata.security.yaml-unsafe-load" => Some("deser"),
        "camerata.security.taint-xss-python"
        | "camerata.security.taint-xss-js"
        | "camerata.security.taint-xss-csharp"
        | "camerata.security.taint-xss-go"
        | "camerata.security.taint-xss-ruby"
        | "camerata.security.taint-xss-java" => Some("xss"),
        "camerata.security.taint-open-redirect-python"
        | "camerata.security.taint-open-redirect-js"
        | "camerata.security.taint-open-redirect-csharp"
        | "camerata.security.taint-open-redirect-go"
        | "camerata.security.taint-open-redirect-ruby"
        | "camerata.security.taint-open-redirect-java" => Some("redirect"),
        // Sensitive-data-in-logs taint class: secret and PII sources share one category —
        // no floor twin either way, so this only matters for collapsing the two SEVERITY
        // tiers against each other if both ever fired on the identical (repo, path, line),
        // which keeps the stronger (secret/"high") row canonical per `finding_dedup_rank`.
        "camerata.security.taint-log-secret-python"
        | "camerata.security.taint-log-secret-js"
        | "camerata.security.taint-log-secret-rust"
        | "camerata.security.taint-log-secret-csharp"
        | "camerata.security.taint-log-secret-go"
        | "camerata.security.taint-log-secret-ruby"
        | "camerata.security.taint-log-secret-java"
        | "camerata.security.taint-log-pii-python"
        | "camerata.security.taint-log-pii-js"
        | "camerata.security.taint-log-pii-rust"
        | "camerata.security.taint-log-pii-csharp"
        | "camerata.security.taint-log-pii-go"
        | "camerata.security.taint-log-pii-ruby"
        | "camerata.security.taint-log-pii-java" => Some("log-sensitive"),
        // Ruff / ESLint lints that overlap with floor or semgrep in the same category.
        // S608 = possible SQL injection (Ruff/flake8-bandit) — same category as the floor SQL rule.
        "S608" => Some("sql"),
        _ => None,
    }
}

/// Precedence rank for a finding when choosing the canonical row among duplicates.
/// Lower = higher precedence (kept as canonical). Ordering:
///   0 = floor (deterministic, stable, gate-enforced SEC-* id)
///   1 = clippy / ruff / eslint (native language linter)
///   2 = semgrep (polyglot, more permissive category match)
pub(crate) fn finding_dedup_rank(f: &crate::onboard::Finding) -> u8 {
    if !f.preview {
        return 0; // floor finding (enforced, never preview)
    }
    match f.preview_tool.as_deref() {
        Some("clippy") | Some("ruff") | Some("eslint") => 1,
        Some("semgrep") => 2,
        _ => 1,
    }
}

/// Generalized scan-preview dedup: merge `previews` into `existing` (floor + any
/// already-accumulated preview findings), collapsing findings that share the same
/// `(repo, path, line)` AND a compatible `finding_security_category` into a single
/// canonical row.
///
/// ## Canonical preference order
///
/// floor > clippy/ruff/eslint (rank 1) > semgrep (rank 2)
///
/// When a new preview finding duplicates an EXISTING row, the existing row is
/// kept if its rank is lower (higher precedence), and the new finding's rule id is
/// appended to `also_matches` on the canonical. If the new finding has HIGHER
/// precedence than the existing preview row, the new finding BECOMES canonical (its
/// rule_id is kept and the old rule_id is swapped into `also_matches`).
///
/// ## Conservative dedup
///
/// Only deduplicated when same location AND same security category. Two findings on
/// the same line but different categories are BOTH kept ("surface over hide").
///
/// ## Backward compatibility
///
/// This is a strict superset of the old `dedup_preview_against_floor` contract.
/// The floor↔semgrep dedup behavior is preserved exactly as a special case.
///
/// Decision: docs/decisions/2026-06-23_stack_gating_and_crosstool_dedup.md
pub(crate) fn dedup_scan_previews(
    existing: &mut [crate::onboard::Finding],
    previews: Vec<crate::onboard::Finding>,
) -> Vec<crate::onboard::Finding> {
    dedup_scan_previews_with(existing, previews, None, None)
}

/// The tool rule selectors each corpus rule names in its `sources[].linter` entries, by native
/// rule id, normalised for comparison with a preview row's tool rule id (see
/// [`normalised_tool_rule_id`]). `linter = "@typescript-eslint: no-non-null-assertion"` on
/// `JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1` yields
/// `@typescript-eslint/no-non-null-assertion`. Semgrep entries name a config pack, not a rule
/// id, so they yield nothing.
pub(crate) fn native_tool_selectors(
    corpus: &camerata_rules::RuleSet,
) -> std::collections::HashMap<String, Vec<String>> {
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for rule in corpus.iter() {
        let selectors: Vec<String> = rule
            .sources
            .iter()
            .filter_map(|s| s.linter.as_deref())
            .filter_map(crate::scan_tools::selector_for_linter)
            .map(|sel| normalised_tool_rule_id(&sel))
            .collect();
        if !selectors.is_empty() {
            out.insert(rule.id.0.clone(), selectors);
        }
    }
    out
}

/// A tool rule id in the form used to compare a preview row's id with a corpus selector:
/// lower case, without a `clippy::` prefix.
pub(crate) fn normalised_tool_rule_id(id: &str) -> String {
    let lower = id.trim().to_ascii_lowercase();
    lower.strip_prefix("clippy::").unwrap_or(&lower).to_string()
}

/// Whether the preview row's tool rule id IS the tool rule the native rule `native_id` is
/// enforced by: the corpus's own `sources[].linter` mapping (`selectors`, from
/// [`native_tool_selectors`]) or the built-in tool-id map ([`external_tool_floor_category`]).
pub(crate) fn preview_is_native_rule_tool(
    preview_rule_id: &str,
    native_id: &str,
    selectors: Option<&std::collections::HashMap<String, Vec<String>>>,
) -> bool {
    if external_tool_floor_category(preview_rule_id) == Some(native_id) {
        return true;
    }
    let wanted = normalised_tool_rule_id(preview_rule_id);
    selectors
        .and_then(|m| m.get(native_id))
        .is_some_and(|sels| sels.contains(&wanted))
}

/// The `Finding::captures` key listing the preview tools that also reported a row of the same
/// rule id at its place (comma separated, no duplicates). Provenance only: not a rule id and
/// never read as one.
pub(crate) const ALSO_SEEN_BY_CAPTURE: &str = "also_seen_by";

pub(crate) fn note_also_seen_by(f: &mut crate::onboard::Finding, tool: &str) {
    let entry = f
        .captures
        .entry(ALSO_SEEN_BY_CAPTURE.to_string())
        .or_default();
    if !entry.split(',').any(|t| t == tool) {
        if !entry.is_empty() {
            entry.push(',');
        }
        entry.push_str(tool);
    }
}

/// [`dedup_scan_previews`] with the corpus's tool mapping. A preview row collapses into an
/// existing row at the same `(repo, path, line)` when:
///
/// 1. both carry the SAME rule id (a deterministic row and the preview of the same rule);
/// 2. the preview's tool rule id is the tool rule the existing native rule is enforced by
///    (`selectors`, from the rule file's `sources[].linter`; for example the eslint rule
///    `@typescript-eslint/no-non-null-assertion` and
///    `JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1`); or
/// 3. both share a security category (as before).
///
/// Both ids stay on the merged row (the folded one in `also_matches`) and the merged row keeps
/// the higher of the two severities ([`merged_preview_severity`]), with one exception: a style
/// linter's label never outranks a reviewed severity unless the corpus authors a severity for
/// that check. A collapse never lowers a severity and never drops a violation (the folded row's
/// place is the canonical row's place), and a collapse that changes a severity, or keeps a
/// reviewed one over a style linter's higher label, says so in the row's severity note.
pub(crate) fn dedup_scan_previews_with(
    existing: &mut [crate::onboard::Finding],
    previews: Vec<crate::onboard::Finding>,
    selectors: Option<&std::collections::HashMap<String, Vec<String>>>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<crate::onboard::Finding> {
    let mut out: Vec<crate::onboard::Finding> = Vec::with_capacity(previews.len());
    let tools = crate::review_tree::ToolMap::from_selectors(selectors);

    for preview in previews {
        // An existing finding at the same location that is the same rule or the same rule
        // FAMILY: the native rule this tool rule enforces, or another tool's rule enforcing that
        // same native rule (`review_tree::family_of`). A row of another family at the same line
        // is NOT folded in: it stays its own row and the grouping pass links it.
        let preview_family = crate::review_tree::family_of(&preview, &tools);
        let same_place = |f: &crate::onboard::Finding| {
            f.repo == preview.repo && f.path == preview.path && f.line == preview.line
        };
        // The row with the IDENTICAL rule id wins over the first row that merely shares a
        // category or a tool mapping.
        let twin_idx = existing
            .iter()
            .position(|f| same_place(f) && f.rule_id == preview.rule_id)
            .or_else(|| {
                existing.iter().position(|f| {
                    same_place(f)
                        && (preview_is_native_rule_tool(&preview.rule_id, &f.rule_id, selectors)
                            || crate::review_tree::family_of(f, &tools) == preview_family)
                })
            });

        if let Some(idx) = twin_idx {
            let existing_rank = finding_dedup_rank(&existing[idx]);
            let preview_rank = finding_dedup_rank(&preview);
            // The merged row keeps the higher severity of the two, unless that is a style
            // linter's label over a reviewed severity; the note says what the merge did.
            let merged = merged_preview_severity(&existing[idx], &preview, selectors, corpus);

            if preview_rank >= existing_rank {
                // Existing row has equal or higher precedence: keep it, fold preview in.
                // Both ids stay on the row. For the same id there is no second rule id; which
                // tool also saw the row is recorded in `captures` (`also_seen_by`), never in
                // `also_matches`, which every rule-id consumer (scorecard, remediation plan)
                // reads as rule ids.
                if preview.rule_id != existing[idx].rule_id {
                    if !existing[idx].also_matches.contains(&preview.rule_id) {
                        existing[idx].also_matches.push(preview.rule_id.clone());
                    }
                } else if let Some(tool) = preview.preview_tool.as_deref() {
                    note_also_seen_by(&mut existing[idx], tool);
                }
                // The collapsed tool row keeps its own rule, tool, key and line (A1).
                existing[idx].flagged_by.push(flagged_by_of(&preview));
                merged.apply(&mut existing[idx]);
                crate::scan_tools::settle_open_question(&mut existing[idx], &preview);
                crate::follow_reviewers::fold_source_doubt(&mut existing[idx], &preview);
                // drop the preview finding (continue to next)
            } else {
                // Preview has higher precedence: promote it to canonical, demote existing.
                let old_rule_id = existing[idx].rule_id.clone();
                let mut new_canonical = preview;
                new_canonical
                    .also_matches
                    .append(&mut existing[idx].also_matches);
                if old_rule_id != new_canonical.rule_id
                    && !new_canonical.also_matches.contains(&old_rule_id)
                {
                    new_canonical.also_matches.push(old_rule_id);
                }
                // The row it replaces becomes a collapsed source, with what it had collected.
                new_canonical
                    .flagged_by
                    .append(&mut existing[idx].flagged_by);
                new_canonical.flagged_by.push(flagged_by_of(&existing[idx]));
                merged.apply(&mut new_canonical);
                crate::scan_tools::settle_open_question(&mut new_canonical, &existing[idx]);
                crate::follow_reviewers::fold_source_doubt(&mut new_canonical, &existing[idx]);
                existing[idx] = new_canonical;
                // promoted to existing; don't push to out
            }
        } else {
            // No twin at this (repo, path, line): net-new coverage or a different defect —
            // keep it.
            out.push(preview);
        }
    }

    out
}

/// The tools whose severity is a strictness preference about style, not a judgement about
/// harm: a project fails its build on an ESLint, Clippy or Ruff "error" by choice (W24, see
/// `scan_tools::capped_preview_severity`). Semgrep is not on the list: it is a security scanner.
/// The security family inside a style linter is exempt, row by row ([`is_security_family_lint`]).
const STYLE_LINTERS: &[&str] = &["eslint", "clippy", "ruff"];

/// Whether `preview`, a style linter's row, is one of the linter's security checks, which a
/// reviewed severity does not outrank: an `eslint-plugin-security` id (`security/...`), a Ruff `S`
/// rule (flake8-bandit, `S` and three digits), or any lint the corpus maps to a security rule
/// (the row it folds into is of a security rule and the lint is that rule's tool).
fn is_security_family_lint(
    preview: &crate::onboard::Finding,
    existing: &crate::onboard::Finding,
    selectors: Option<&std::collections::HashMap<String, Vec<String>>>,
) -> bool {
    let mapped_to_security_rule = crate::ai_audit::finding_class(existing)
        == crate::ai_audit::FindingClass::Security
        && (preview.rule_id == existing.rule_id
            || preview_is_native_rule_tool(&preview.rule_id, &existing.rule_id, selectors));
    lint_id_is_security(preview) || mapped_to_security_rule
}

/// Whether a linter's rule id is one of its security checks: an `eslint-plugin-security` id
/// (`security/...`) or a Ruff `S` rule (flake8-bandit).
pub(crate) fn lint_rule_is_security(tool: &str, rule_id: &str) -> bool {
    let id = rule_id.to_ascii_lowercase();
    let last = id.rsplit(['/', ':']).next().unwrap_or(&id);
    let is_ruff_s = last.len() == 4
        && last.starts_with('s')
        && last[1..].bytes().all(|b| b.is_ascii_digit())
        && tool.eq_ignore_ascii_case("ruff");
    let is_security_plugin = id
        .split('/')
        .rev()
        .skip(1)
        .any(|segment| segment.contains("security"));
    is_ruff_s || is_security_plugin
}

/// Whether a style linter's row is by its own id one of the linter's security checks
/// ([`lint_rule_is_security`]).
pub(crate) fn lint_id_is_security(preview: &crate::onboard::Finding) -> bool {
    lint_rule_is_security(
        preview.preview_tool.as_deref().unwrap_or(""),
        &preview.rule_id,
    )
}

/// Whether `f` is a style linter's preview row.
pub(crate) fn is_style_linter_row(f: &crate::onboard::Finding) -> bool {
    f.preview
        && f.preview_tool
            .as_deref()
            .is_some_and(|t| STYLE_LINTERS.iter().any(|s| t.eq_ignore_ascii_case(s)))
}

/// What a preview collapse does to the merged row's severity: the severity it ends at and the
/// note it leaves.
pub(crate) struct MergedSeverity {
    pub(crate) severity: String,
    /// The severity the merged row's canonical side carried before, for the note.
    from: String,
    /// Why, as the end of the note's sentence; `None` when the two severities agreed.
    why: Option<String>,
    /// The note says "kept" (a reviewed severity held over a style label), not "raised".
    kept: bool,
}

impl MergedSeverity {
    /// Write the severity onto the merged row and record the note through the one shared
    /// writer (`severity_bounds::record_adjustment`).
    fn apply(self, row: &mut crate::onboard::Finding) {
        if let Some(why) = self.why {
            if self.kept {
                crate::severity_bounds::record_adjustment(
                    row,
                    &format!("severity kept at {}: {why}", self.severity),
                );
            } else {
                crate::ai_audit::record_severity_adjustment(row, &self.from, &self.severity, &why);
            }
        }
        row.severity = self.severity;
    }
}

/// The severity of a collapse of `preview` into `existing` (cause 2 of the 2026-11-15 false-alarm
/// diagnosis). The higher of the two, as before, except that a STYLE LINTER's label never
/// outranks a REVIEWED severity (a row stage 1 rated) unless the corpus rule for that check
/// itself authors a severity (`min_severity`): about 67 style rows shipped at medium that way
/// although the auditor and calibration both said low. Whichever row ends canonical, the note
/// is written against the severity the existing row carried.
pub(crate) fn merged_preview_severity(
    existing: &crate::onboard::Finding,
    preview: &crate::onboard::Finding,
    selectors: Option<&std::collections::HashMap<String, Vec<String>>>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> MergedSeverity {
    let rank = crate::report_export::severity_rank;
    let from = existing.severity.clone();
    if rank(&preview.severity) >= rank(&existing.severity) {
        // Not higher: the existing severity stands and nothing changed.
        return MergedSeverity {
            severity: from.clone(),
            from,
            why: None,
            kept: false,
        };
    }
    let reviewed = crate::ai_audit::stage1_of(existing).is_some();
    if is_style_linter_row(preview)
        && reviewed
        && !is_security_family_lint(preview, existing, selectors)
        && !corpus_authors_severity(preview, existing, selectors, corpus)
    {
        let tool = preview.preview_tool.as_deref().unwrap_or("style linter");
        return MergedSeverity {
            severity: from.clone(),
            from,
            why: Some(format!(
                "the style linter {tool} rated this place {}, and a style linter's label does not \
                 outrank the reviewed severity",
                preview.severity
            )),
            kept: true,
        };
    }
    let who = preview
        .preview_tool
        .as_deref()
        .map(|t| format!("the {t} row folded in at the same place"))
        .unwrap_or_else(|| "the row folded in at the same place".to_string());
    MergedSeverity {
        severity: preview.severity.clone(),
        from,
        why: Some(format!("{who} was rated higher")),
        kept: false,
    }
}

/// Whether the corpus authors a severity (`min_severity`) for the check `preview` reports: the
/// corpus rule its own id resolves to, or the native rule it is the tool of (the existing row's
/// rule, through the rule file's `sources[].linter` mapping or the built-in tool map).
fn corpus_authors_severity(
    preview: &crate::onboard::Finding,
    existing: &crate::onboard::Finding,
    selectors: Option<&std::collections::HashMap<String, Vec<String>>>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> bool {
    let authored = |id: &str| {
        crate::report_export::corpus_rule_for(id, corpus).is_some_and(|r| r.min_severity.is_some())
    };
    authored(&preview.rule_id)
        || ((preview.rule_id == existing.rule_id
            || preview_is_native_rule_tool(&preview.rule_id, &existing.rule_id, selectors))
            && authored(&existing.rule_id))
}

/// The record a row leaves on the row it is collapsed into: its own rule, tool, line and key.
pub(crate) fn flagged_by_of(f: &crate::onboard::Finding) -> crate::review_tree::FlaggedBy {
    crate::review_tree::FlaggedBy {
        rule_id: f.rule_id.clone(),
        tool: f.preview_tool.clone(),
        site_key: camerata_api_types::site_key::site_key(
            &f.repo, &f.path, &f.rule_id, &f.snippet, 0,
        ),
        path: f.path.clone(),
        line: f.line,
    }
}

/// Backward-compatible alias kept so the large existing test suite (`dedup_preview_against_floor`)
/// continues to pass without modification. Delegates directly to `dedup_scan_previews`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn dedup_preview_against_floor(
    existing: &mut [crate::onboard::Finding],
    previews: Vec<crate::onboard::Finding>,
) -> Vec<crate::onboard::Finding> {
    dedup_scan_previews(existing, previews)
}

/// The preview findings in files the project admits: a linter runs over the whole checkout, so
/// the result of one in a file the exclusion list names is dropped here, before it can reach the
/// report.
pub(crate) fn admitted_previews(
    previews: Vec<crate::onboard::Finding>,
    spec: &str,
    scope: &crate::onboard::scope::ScanScope,
) -> Vec<crate::onboard::Finding> {
    previews
        .into_iter()
        .filter(|f| scope.admits(spec, &f.path))
        .collect()
}

/// The languages present, the admitted files and the paths for the private copy (or why they
/// could not be listed).
pub(crate) type StagedForScan = (
    std::collections::HashSet<String>,
    Vec<(String, String)>,
    Result<Vec<String>, String>,
);

/// What one repository's tools are given: the languages present, the admitted files (for the
/// evidence check), and the paths the private copy holds for the code tools: the admitted set plus
/// the Cargo files a build needs ([`crate::scan_mirror::code_tool_paths`]).
pub(crate) fn staged_for_scan(
    dir: &std::path::Path,
    scope: &crate::onboard::scope::RepoScope,
) -> StagedForScan {
    match crate::onboard::files::read_local_repo_files(dir, scope) {
        Ok(ex) => {
            let langs = crate::scan_tools::languages_from_files(&ex.files);
            let staged = crate::scan_mirror::code_tool_paths(&ex, dir, scope);
            (langs, ex.files, staged)
        }
        Err(e) => (
            Default::default(),
            Vec::new(),
            Err(format!("the repository could not be read: {e}")),
        ),
    }
}

/// What the preview tools found, one entry per repository they were asked to check. It is held
/// until the AI review is done and joins the report then ([`join_scan_preview`]), so the review
/// never sees a tool's row and the merge decides what it always did.
#[derive(Default)]
pub struct PreviewRun {
    repos: Vec<RepoPreview>,
}

/// One repository's part of a [`PreviewRun`].
struct RepoPreview {
    spec: String,
    dir: std::path::PathBuf,
    notes: Vec<crate::onboard::CoverageNote>,
    /// `None` when no tool could be started: the private copy could not be made, and `notes` say so.
    ran: Option<RanPreview>,
}

/// What the tools of one repository returned.
struct RanPreview {
    rows: Vec<crate::onboard::Finding>,
    /// The files the evidence check of `rows` reads; empty when there is no row to check.
    files: Vec<(String, String)>,
    attempted: std::collections::HashSet<&'static str>,
    left_out: Vec<String>,
}

/// A tool that could not be provisioned while the tools ran (#587, #582): what had finished, and
/// the repositories it left unfinished (the one it stopped on and every one after it).
pub struct PreviewRunStopped {
    pub stop: crate::scan_tools::ToolProvisioningStop,
    finished: PreviewRun,
    unfinished: Vec<String>,
}

/// Run every CI-tier mechanical rule's own tool ([`crate::scan_tools::run_scan_tools`]) over each
/// repository, for the rules that are locally previewable ([`split_scannable_rules`]'s
/// `preview_rules`), and hold what they found. Nothing runs when `preview_rules` is empty or no
/// corpus is loaded. The rows are advisory: they carry stable tool rule ids, stay out of the AI
/// review and are labelled "not enforced until wired". Rules marked `layer3_only` were already left
/// out by `split_scannable_rules`.
///
/// For each repository the languages present decide which tools run
/// ([`crate::scan_tools::run_scan_tools`]): a tool whose language is absent is left out and never
/// reads as a passing "0 findings".
#[allow(clippy::too_many_arguments)] // one preview pass's inputs, in the order the pass uses them
pub async fn collect_scan_preview(
    sources: &[(String, std::path::PathBuf)],
    preview_rules: &[crate::onboard::SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    // The async job to report per-tool progress into (`(store, id)`), or `None` with no job (the
    // command line). It gets no rows: a line that a built-in check reports too would count twice
    // until the join merges them.
    job: Option<(&crate::jobs::JobStore, &str)>,
    // Whether a preview tool that executes the repository's code (`cargo clippy`) may run: the
    // engagement's client-tooling decision (see `crate::client_lock`).
    tooling: crate::client_lock::ClientTooling,
    // The project's exclusion list: a preview finding in a file it names is dropped.
    scope: &crate::onboard::scope::ScanScope,
    // Where the pinned scan tools live (#587). They were provisioned when the run started; here
    // each is only verified.
    tools: &crate::pinned_tools::ToolEnv,
) -> Result<PreviewRun, Box<PreviewRunStopped>> {
    let mut run = PreviewRun::default();
    let Some(set) = corpus.filter(|_| !preview_rules.is_empty()) else {
        return Ok(run);
    };
    let lookup = |id: &str| set.get_by_id(id);
    for (index, (spec, dir)) in sources.iter().enumerate() {
        // Only the rules bound to this repo (or project-level) preview against it.
        let for_repo: Vec<crate::onboard::SelectedRule> = preview_rules
            .iter()
            .filter(|r| r.applies_to(spec))
            .cloned()
            .collect();
        if for_repo.is_empty() {
            continue;
        }
        // Derive the language set present in this repo so stack-gating can omit
        // tools whose language is absent (e.g. no eslint on a Rust-only repo).
        let dir_clone = dir.clone();
        let repo_scope = scope.for_repo(spec);
        let (present_languages, files, staged) =
            tokio::task::spawn_blocking(move || staged_for_scan(&dir_clone, &repo_scope))
                .await
                .unwrap_or_else(|e| {
                    (
                        Default::default(),
                        Vec::new(),
                        Err(format!("the file list could not be made: {e}")),
                    )
                });
        // Every external tool runs on the scan's mirror of this repository (the admitted files and
        // the Cargo files a build needs, no link, no `.git`), never on the checkout, so nothing a
        // tool writes is there for the AI review to read. Built once here, removed when this
        // repository's tools finish, on every path out of this block.
        let mirror = match staged {
            Ok(rels) => crate::scan_mirror::Mirror::build(dir, rels, spec)
                .await
                .map_err(|e| e.to_string()),
            Err(why) => Err(why),
        };
        let mirror = match mirror {
            Ok(m) => m,
            Err(why) => {
                // Never a silent skip: every tool that would have run is disclosed as a
                // failed part, so the run can be resumed.
                let tool_names = crate::scan_tools::preview_tool_ids_for_rules(
                    &for_repo,
                    &lookup,
                    Some(&present_languages),
                );
                run.repos.push(RepoPreview {
                    spec: spec.clone(),
                    dir: dir.clone(),
                    notes: crate::scan_mirror::not_run_notes(spec, tool_names, &why),
                    ran: None,
                });
                continue;
            }
        };
        let copy_failed = mirror.copy_failed.clone();
        let ran = crate::scan_tools::run_scan_tools(
            spec,
            mirror.path(),
            &for_repo,
            &lookup,
            Some(&present_languages),
            job,
            tooling,
            sources.len() > 1,
            tools,
        )
        .await;
        let (rows, mut notes, attempted, left_out) = match ran {
            Ok(outcome) => outcome,
            // The mirror is removed and the caller ends the run. Nothing of this repository is
            // kept, whatever it started, so its rules read "did not run", as do those of every
            // repository after it.
            Err(stop) => {
                mirror.finish().await;
                return Err(Box::new(PreviewRunStopped {
                    stop,
                    finished: run,
                    unfinished: sources[index..]
                        .iter()
                        .map(|(spec, _)| spec.clone())
                        .collect(),
                }));
            }
        };
        // A tool's message must not name the private copy's folder.
        for note in &mut notes {
            note.message = crate::scan_mirror::scrub_mirror_path(&note.message, mirror.path());
        }
        mirror.finish().await;
        // Keyed by its own id, never a tool's name: a note keyed by a tool's name would read
        // as that tool not running, and every rule of it with no finding as "did not run".
        notes.extend(crate::scan_mirror::not_copied_note(
            spec,
            crate::scan_mirror::MIRROR_NOTE_TOOL,
            &copy_failed,
        ));
        // Every note names the repository it is about before it joins the report (PR 1150
        // review). A note that names no repository is about the whole scan and reads for
        // every repository, so an unstamped "semgrep failed" here would read as semgrep
        // failing on every repository, and a repository where it ran would lose its
        // credit and gain a failed part. `run_scan_tools` stamps the notes it returns;
        // this stamps every note, whoever built it.
        for note in &mut notes {
            note.repo.get_or_insert_with(|| spec.clone());
        }
        // The rows the report can hold: none in a file the exclusion list names, none of a parked
        // rule.
        let mut rows = admitted_previews(rows, spec, scope);
        crate::parked_rules::drop_tool_findings(&mut rows, corpus);
        run.repos.push(RepoPreview {
            spec: spec.clone(),
            dir: dir.clone(),
            notes,
            ran: Some(RanPreview {
                files: if rows.is_empty() { Vec::new() } else { files },
                rows,
                attempted,
                left_out,
            }),
        });
    }
    Ok(run)
}

/// Fold what the preview tools found into `report`, after the AI review: the rows are
/// deduplicated against the ones already there and the ledger is corrected to what really ran.
/// Everything the merge decides is decided here, on the reviewed report.
///
/// `stopped` is set when the tools did not get to their end: the rules of the repositories it
/// names read "did not run", for its reason.
pub(crate) fn join_scan_preview(
    report: &mut crate::onboard::ScanReport,
    run: PreviewRun,
    corpus: Option<&camerata_rules::RuleSet>,
    stopped: Option<&PreviewStopped>,
) {
    if preview_refused(report, corpus) {
        return;
    }
    // Every tool NAME that was actually invoked per repo (whether or not it then succeeded), for
    // `reconcile_external_tool_ledger` to tell "the tool ran and found nothing" apart from "the
    // tool was never invoked this scan at all". See `scan_tools::run_scan_tools`'s doc comment.
    let mut tools_attempted: std::collections::HashMap<
        String,
        std::collections::HashSet<&'static str>,
    > = std::collections::HashMap::new();
    // Pass-1 W1 seal fix: this appends rows after `onboard::audit_repos`'s own merge stages, so the
    // ledger records it as a stage of its own at the end (`finish_preview_pass`).
    let rows_in = report.findings.len();
    // The tool rule ids the corpus's native rules are enforced by, so a preview row of
    // such a tool rule collapses into the native rule's row on the same line.
    let selectors = corpus
        .filter(|_| !run.repos.is_empty())
        .map(native_tool_selectors);
    for repo in run.repos {
        if let Some(ran) = repo.ran {
            report
                .ledger
                .record_left_out_for_time(&repo.spec, ran.left_out);
            tools_attempted
                .entry(repo.spec)
                .or_default()
                .extend(ran.attempted);
            // Dedup preview findings that overlap the deterministic floor or other preview
            // tools BEFORE appending. When two tools flag the same (repo, path, line) for a
            // compatible security category, the higher-precedence finding is kept canonical
            // and the other tool's id is folded into `also_matches`. See `dedup_scan_previews`.
            join_repo_previews(
                report,
                ran.rows,
                selectors.as_ref(),
                corpus,
                &ran.files,
                Some(&repo.dir),
            );
        }
        report.coverage_notes.extend(repo.notes);
    }
    finish_preview_pass(report, rows_in, &tools_attempted, corpus, stopped);
}

/// After an outage stop nothing merges (#582): the note says so and `true` comes back.
fn preview_refused(
    report: &mut crate::onboard::ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> bool {
    let Some(note) = report.scan_merges_refusal("preview checks") else {
        return false;
    };
    report.note_once(note);
    // #849: the CI-tier rule loop of `onboard::audit_repos` recorded every external-tool rule as
    // "ran, 0 findings", and only the reconciliation corrects those rows. No tool result joins
    // this report, so it runs with an empty attempted set: every such row then reads "did not
    // run", in the saved report, the integrity gate and every export.
    let nothing_attempted: std::collections::HashMap<
        String,
        std::collections::HashSet<&'static str>,
    > = std::collections::HashMap::new();
    reconcile_external_tool_ledger(report, &nothing_attempted, corpus);
    true
}

/// [`collect_scan_preview`] and [`join_scan_preview`] in one step, for a report no AI review stands
/// between: a refused report starts no tool. An inspection runs the two halves apart
/// ([`crate::tool_phase`]).
#[allow(clippy::too_many_arguments)] // the report, and one preview pass's inputs
pub async fn merge_scan_preview(
    report: &mut crate::onboard::ScanReport,
    sources: &[(String, std::path::PathBuf)],
    preview_rules: &[crate::onboard::SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    job: Option<(&crate::jobs::JobStore, &str)>,
    tooling: crate::client_lock::ClientTooling,
    scope: &crate::onboard::scope::ScanScope,
    tools: &crate::pinned_tools::ToolEnv,
) -> Result<(), crate::scan_tools::ToolProvisioningStop> {
    if preview_refused(report, corpus) {
        return Ok(());
    }
    match collect_scan_preview(sources, preview_rules, corpus, job, tooling, scope, tools).await {
        Ok(run) => {
            join_scan_preview(report, run, corpus, None);
            Ok(())
        }
        // The ledger is reconciled before the stop goes back (#910): a caller may still hand this
        // report on, and the CI-tier loop's "ran, 0 findings" placeholders must not survive for a
        // tool that never ran. The stop is named on every row it left unchecked (PR 933 round 2),
        // never on the repos that finished before.
        Err(ended) => {
            let stopped = PreviewStopped {
                why: ended.stop.to_string(),
                unfinished: ended.unfinished,
            };
            join_scan_preview(report, ended.finished, corpus, Some(&stopped));
            Err(ended.stop)
        }
    }
}

/// Why the preview tools did not get to their end (#910), and the repos left unfinished.
pub(crate) struct PreviewStopped {
    pub why: String,
    pub unfinished: Vec<String>,
}

impl PreviewStopped {
    /// Whether the stop is why a tool was not invoked for `repo`: a repo it left unfinished, or
    /// an entry that names no repo (the pass did not finish, so no repo can speak for it).
    fn explains(&self, repo: &str) -> bool {
        repo.is_empty() || self.unfinished.iter().any(|r| r == repo)
    }
}

/// The end of the preview pass, on every way out of it that has run the loop: the run that
/// finished and the run a provisioning stop ended (#910), which passes the stop in `stopped`.
fn finish_preview_pass(
    report: &mut crate::onboard::ScanReport,
    rows_in: usize,
    tools_attempted: &std::collections::HashMap<String, std::collections::HashSet<&'static str>>,
    corpus: Option<&camerata_rules::RuleSet>,
    stopped: Option<&PreviewStopped>,
) {
    // Pass-1 W1 seal fix: one ledger stage entry for every row this pass ADDED (net of its own
    // internal `dedup_scan_previews` collapsing), a no-op when nothing was added this run. See
    // the `rows_in` snapshot in `join_scan_preview` and
    // `crate::scan_ledger::record_addition_stage`'s doc comment.
    let rows_out = report.findings.len();
    crate::scan_ledger::record_addition_stage(
        &mut report.ledger,
        "external-tool-preview-merge",
        rows_in,
        rows_out,
        "external_tool_preview_findings",
    );
    // W3: reconcile the ledger's ExternalTool-tier entries against what ACTUALLY happened in
    // the tools' run, unconditionally, even when no tool ran at all (empty
    // `preview_rules` / no corpus), because `onboard::audit_repos`'s CI-tier rule loop may have
    // already speculatively recorded such an entry as `ran = true, findings_emitted = 0` purely
    // on the strength of "a semgrep rule maps to this corpus rule" — BEFORE this pass (the one
    // that actually runs the tool) executed at all. See `reconcile_external_tool_ledger`'s doc
    // comment for why this correction can't happen earlier.
    reconcile_tool_ledger_after(report, tools_attempted, corpus, stopped);
}

/// Join one repo's external-tool preview rows to the report: collapse those that overlap rows
/// already there ([`dedup_scan_previews_with`]), then append the rest. The rows are tool output
/// and carry snippets that reach the client, so they get the same evidence check the audit's own
/// rows get (`onboard::evidence_check`), with the counts added to the same ledger tally.
pub(crate) fn join_repo_previews(
    report: &mut crate::onboard::ScanReport,
    previews: Vec<crate::onboard::Finding>,
    selectors: Option<&std::collections::HashMap<String, Vec<String>>>,
    corpus: Option<&camerata_rules::RuleSet>,
    files: &[(String, String)],
    root: Option<&std::path::Path>,
) {
    // Style-lint rows are rated low before they meet the rows already there (calibration round
    // 2, change A). The tool causes are decided later, after the group reviewer
    // ([`crate::settle_tool_causes`]).
    let mut previews = previews;
    crate::tool_row_groups::rate_style_lint_rows(&mut previews);
    // A tool's row can take the place of a row that is there, which the next rescan needs (#1839).
    let before = report.findings.clone();
    let mut deduped = dedup_scan_previews_with(&mut report.findings, previews, selectors, corpus);
    let mut joined = crate::scan_ledger::JoinedRows::default();
    for (was, now) in before.iter().zip(&report.findings) {
        if now.preview && !was.preview {
            joined.replaced(was, &flagged_by_of(was));
        }
    }
    report.ledger.record_joined(joined);
    crate::onboard::evidence_check::verify_and_record(
        &mut report.ledger,
        &mut deduped,
        files,
        root,
    );
    crate::scan_tools::code_line::record_code_lines(&mut deduped, files, root);
    report.findings.extend(deduped);
}

/// Corrects the ledger's `RuleTier::ExternalTool` entries to reflect what the scan-time
/// external-tool pass (the loop in [`merge_scan_preview`] above) ACTUALLY produced, instead of
/// the speculative `ran = true, findings_emitted = 0` placeholder `onboard::audit_repos`'s
/// CI-tier rule loop records before this pass runs (that loop only knows "a semgrep rule maps
/// to this corpus rule id" — it cannot know whether semgrep is installed, provisions
/// successfully, or actually executes for THIS scan, because the two loops run in different,
/// decoupled pipeline stages).
///
/// Three outcomes, decided per rule id:
///
/// 1. **The tool ran for the repo**: it was invoked (`tools_attempted`) and no `CoverageNote`
///    names it for the repo (#1099). The entry is corrected to
///    `ran = true` with the REAL emitted count (from `report.findings`, post-dedup, via
///    [`finding_grounds_to`]), never the hardcoded `0` the pre-pass loop guessed. A genuinely
///    clean pass (tool ran, zero findings) is still honestly `verified_clean()` here. A finding
///    under the rule's id is never on its own evidence the tool ran (#888): without an
///    invocation the entry takes outcome 2 or 3, keeping its finding count.
/// 2. **The tool is absent or failed for every repo this scan touched** (a `CoverageNote` whose
///    `tool` matches names a hard failure, not merely "unrouted"). The entry is corrected to
///    `ran = false` with a disclosed reason ("commodity taint pass did not run: <reason>"), and
///    a matching [`crate::ai_audit::FailedPass`] is pushed onto `report.failed_passes` — the
///    SAME disclosure mechanism every other degraded pass in this codebase uses. Never a
///    silent "verified clean", never a refused export (`report.findings`/`report.ledger`'s
///    OTHER entries are completely untouched).
/// 3. **The tool was never even INVOKED this scan at all** — `tools_attempted` (from
///    [`merge_scan_preview`], ultimately [`crate::scan_tools::run_scan_tools`]'s own
///    `attempted` return value) doesn't contain `"semgrep"`. This happens when the whole
///    preview loop never ran (`preview_rules` empty or no corpus), or every repo's selected
///    rules happened to route away from Semgrep, or the language gate omitted it everywhere —
///    none of which produce a `CoverageNote` (a tool nothing ever tried to invoke fails
///    silently, by construction). Without this check, such a scan would fall through to
///    outcome 1 purely because `emitted == 0 && failed_tools` is empty — exactly the silent
///    "verified clean, except nothing ever ran" class this whole ledger exists to prevent. The
///    entry is corrected to `ran = false` with a disclosed reason and a `FailedPass`, the same
///    as outcome 2 — the pass-level outcome is what's authoritative here, not the absence of a
///    per-finding failure note.
///
/// The decision is per (rule, repo): a tool that failed or was withheld on one repo says nothing
/// about the rule on another, and the failure is still visible in `report.coverage_notes` either
/// way (this function never removes a `CoverageNote`). That holds because every tool note names
/// its repo: [`merge_scan_preview`] stamps each note with the repo it merges before the note joins
/// the report (as `run_scan_tools` does for the notes it returns). A note that names no repo is
/// about the whole scan and reads for every repo, the safe side for a note nothing can place; the
/// preview pass never stores a tool note that way. A note about one eslint selector applies only
/// to the rule whose selectors name it ([`note_is_about_rule`]). A tool's note for the repo (or
/// for the whole scan) beats every finding under the rule's id (#1099): "invoked" is counted before any tool
/// runs, so a withheld, failed or unable tool is invoked too, and a finding another check filed
/// under the id is no evidence it ran. The rule then reads "did not run", with its findings kept
/// and counted on the row. An outage-stopped attempt (#849), where no tool started, reads "did not
/// run" for every rule, whatever findings carry its id (#888).
/// Which external tool backs `rule_id`'s detector, for [`reconcile_external_tool_ledger`]'s
/// per-rule disclosure text. Reuses `scan_tools::tool_for_rule` verbatim (the SAME function
/// `group_by_tool`/`run_scan_tools` use to decide which tool actually drives a rule at scan
/// time) against `corpus`, so this can never answer a different question than what really
/// ran. Falls back to `"semgrep"` when `corpus` is absent or the rule id has no corpus
/// record — this is the ONLY tool `reconcile_external_tool_ledger` ever had to reason about
/// before ESLint-backed corpus rules existed, so every pre-existing caller that doesn't pass
/// a corpus (every test written before this function learned about ESLint) keeps its exact
/// original "semgrep" behavior.
pub(crate) fn external_tool_name_for_ledger_rule(
    rule_id: &str,
    corpus: Option<&camerata_rules::RuleSet>,
) -> &'static str {
    corpus
        .and_then(|c| c.get_by_id(rule_id))
        .and_then(crate::scan_tools::tool_for_rule)
        .map(|t| t.name())
        .unwrap_or("semgrep")
}

/// Human-readable pass label for a tool name, used in disclosure text
/// (`report.failed_passes` / the ledger's `skip_reason`). Semgrep keeps its original,
/// already-tested "commodity taint pass" label verbatim; every other tool gets an honest
/// "the `<tool>` preview pass" label naming itself.
pub(crate) fn pass_label_for_tool(tool_name: &str) -> String {
    if tool_name == "semgrep" {
        "commodity taint pass".to_string()
    } else {
        format!("the {tool_name} preview pass")
    }
}

/// Which external tools were invoked for which repo. [`merge_scan_preview`] builds the per-repo
/// map; the flat set is the shape callers had before the ledger was per repo, and answers for
/// every repo at once.
pub(crate) trait ToolsAttempted {
    /// Whether `tool` was invoked for `repo`. An empty `repo` (an entry that names no repo) asks
    /// whether it was invoked for any repo.
    fn invoked(&self, repo: &str, tool: &str) -> bool;
}

impl ToolsAttempted for std::collections::HashSet<&str> {
    fn invoked(&self, _repo: &str, tool: &str) -> bool {
        self.contains(tool)
    }
}

impl ToolsAttempted for std::collections::HashMap<String, std::collections::HashSet<&'static str>> {
    fn invoked(&self, repo: &str, tool: &str) -> bool {
        if repo.is_empty() {
            self.values().any(|tools| tools.contains(tool))
        } else {
            self.get(repo).is_some_and(|tools| tools.contains(tool))
        }
    }
}

/// The repos named in a pass disclosure: the one repo an entry is about, or every repo of the
/// scan for an entry that names none.
pub(crate) fn repo_for_disclosure(report: &crate::onboard::ScanReport, repo: &str) -> String {
    if repo.is_empty() {
        report.repos.join(", ")
    } else {
        repo.to_string()
    }
}

/// Add a "did not run" disclosure unless the very same one is already on the report. The
/// reconciliation can run more than once over one report (an outage-stopped attempt reaches the
/// preview pass's stop on every call, #849), and the same rule must not be disclosed twice.
fn push_disclosure_once(
    report: &mut crate::onboard::ScanReport,
    disclosure: crate::ai_audit::FailedPass,
) {
    if !report.failed_passes.contains(&disclosure) {
        report.failed_passes.push(disclosure);
    }
}

/// Whether a tool's `note` is about the rule whose selectors are `rule_selectors`. A note about
/// one eslint selector ([`crate::scan_tools::eslint_unresolvable_note`]: its plugin package is
/// missing, and eslint still ran every other selected rule) is about a rule only when the rule's
/// own selectors name it (PR 1150 review): a rule whose plugin loaded ran, and its findings came
/// from eslint, never "from another check". Every other note is about the whole run of the tool,
/// so it is about every rule of it. With no selectors to compare (`None`), the note applies.
fn note_is_about_rule(
    note: &crate::onboard::CoverageNote,
    rule_selectors: Option<&[String]>,
) -> bool {
    match (
        crate::scan_tools::eslint_unresolvable_selector(note),
        rule_selectors,
    ) {
        (Some(selector), Some(own)) => own.iter().any(|s| s == selector),
        _ => true,
    }
}

pub(crate) fn reconcile_external_tool_ledger(
    report: &mut crate::onboard::ScanReport,
    tools_attempted: &impl ToolsAttempted,
    corpus: Option<&camerata_rules::RuleSet>,
) {
    reconcile_tool_ledger_after(report, tools_attempted, corpus, None);
}

/// [`reconcile_external_tool_ledger`], told when a provisioning stop ended the pass: a tool not
/// invoked for a repo the stop left unfinished did not run because the inspection stopped, and
/// the row says so in the stop's own words (PR 933 round 2).
fn reconcile_tool_ledger_after(
    report: &mut crate::onboard::ScanReport,
    tools_attempted: &impl ToolsAttempted,
    corpus: Option<&camerata_rules::RuleSet>,
    stopped: Option<&PreviewStopped>,
) {
    // Decided per (rule, repo): a tool that failed or was never invoked on one repo says nothing
    // about the rule on another repo, and a finding on one repo is no evidence for another.
    let external: Vec<(String, String)> = report
        .ledger
        .rules()
        .filter(|r| r.tier == crate::scan_ledger::RuleTier::ExternalTool)
        .map(|r| (r.rule_id.clone(), r.repo.clone()))
        .collect();

    for (rule_id, repo) in external {
        let emitted = report
            .findings
            .iter()
            .filter(|f| (repo.is_empty() || f.repo == repo) && finding_grounds_to(f, &rule_id))
            .count();

        // Which tool backs THIS rule id: "semgrep" unless the corpus says otherwise (see
        // `external_tool_name_for_ledger_rule`'s doc comment for why that default is safe).
        let tool_name = external_tool_name_for_ledger_rule(&rule_id, corpus);
        let pass_label = pass_label_for_tool(tool_name);

        // The rule's own tool selectors, so a note about one selector (an eslint rule whose plugin
        // package is missing) applies only to the rule it names. `None` when the corpus has no
        // record of the rule: such a note then applies, the safe side of not knowing.
        let rule_selectors = corpus
            .and_then(|c| c.get_by_id(&rule_id))
            .map(crate::scan_tools::rule_tool_selectors);

        // A note for this tool that names this repo, or names no repo at all (a note about the
        // whole scan). "unrouted" is a ROUTING gap (a selected rule with no tool to drive it),
        // never a tool-execution failure.
        let failure = report
            .coverage_notes
            .iter()
            .filter(|n| n.tool != "unrouted" && n.tool == tool_name)
            .filter(|n| note_is_about_rule(n, rule_selectors.as_deref()))
            .find(|n| match n.repo.as_deref() {
                Some(note_repo) => repo.is_empty() || note_repo == repo,
                None => true,
            })
            .map(|n| {
                (
                    n.message.clone(),
                    n.tool_failed,
                    crate::scan_tools::is_client_tooling_skip(n),
                )
            });

        // #888, #1099: a finding under the rule's id credits the rule as run only when its tool
        // was invoked AND has no note for this repository. "Attempted" is counted before any tool
        // runs, so a tool the client lock withheld, one that was started and failed and one that
        // could not run are all attempted: only the tool's own note says it did not run. A finding
        // that reached the report another way (a deterministic row under the same id, or an
        // attempt the outage stop ended before any tool started) is kept, and its count stays on
        // the row, but the row falls through to "did not run" below.
        if emitted > 0 && failure.is_none() && tools_attempted.invoked(&repo, tool_name) {
            report
                .ledger
                .correct_rule_after_external_pass(&repo, rule_id, true, None, emitted);
            continue;
        }

        // #911 (the PO ruling on PR 899): from here on the rule did not run. With findings under
        // its id from another check, it is in the findings and in the Not checked list, and its
        // row says the findings do not mean the rule was checked, in the one shared text. The
        // reason a tool did not run stays on the rules of it with no such finding and on the
        // tool's own note.
        let other_checks = (emitted > 0).then(|| {
            camerata_api_types::not_checked::not_reviewed_with_findings_from_other_checks(
                &pass_label,
                emitted,
            )
        });
        let row_reason = |reason: &str| {
            other_checks
                .clone()
                .unwrap_or_else(|| format!("{pass_label} did not run: {reason}"))
        };

        if let Some((reason, invoked_and_failed, withheld)) = failure {
            report.ledger.correct_rule_after_external_pass(
                &repo,
                rule_id.clone(),
                false,
                Some(row_reason(&reason)),
                emitted,
            );
            // #999: the engine's own reason, never the note's words.
            let why = if withheld {
                camerata_api_types::not_checked::PassNotRunWhy::TurnedOffBySetting
            } else if invoked_and_failed {
                camerata_api_types::not_checked::PassNotRunWhy::ToolFailed
            } else {
                camerata_api_types::not_checked::PassNotRunWhy::ToolCouldNotRun
            };
            report.ledger.note_pass_not_run(
                &repo,
                &rule_id,
                crate::scan_ledger::PassNotRun {
                    pass: pass_label.clone(),
                    why,
                },
            );
            if invoked_and_failed {
                // The tool was started and then crashed or wrote nothing usable: a failed part.
                // It locks a client export and is re-run on resume. One entry per repo and
                // pass, however many rules the tool was asked to check.
                let repo_name = repo_for_disclosure(report, &repo);
                let already = report
                    .failed_passes
                    .iter()
                    .any(|f| !f.scope_note && f.repo == repo_name && f.pass == pass_label);
                if !already {
                    report.failed_passes.push(crate::ai_audit::FailedPass {
                        repo: repo_name,
                        pass: pass_label.clone(),
                        reason: format!("{pass_label} failed: {reason}"),
                        files_not_reviewed: 0,
                        class: crate::ai_audit::FailureClass::Io,
                        files: Vec::new(),
                        attempts: Vec::new(),
                        scope_note: false,
                    });
                }
                // The failed part is one entry per pass; a rule with findings from another check
                // also gets its own line, so every surface carries the row's text (#911).
                if let Some(text) = &other_checks {
                    let disclosure = crate::ai_audit::FailedPass {
                        repo: repo_for_disclosure(report, &repo),
                        pass: pass_label.clone(),
                        reason: format!("{rule_id}: {text}"),
                        files_not_reviewed: 0,
                        class: crate::ai_audit::FailureClass::Content,
                        files: Vec::new(),
                        attempts: Vec::new(),
                        scope_note: true,
                    };
                    push_disclosure_once(report, disclosure);
                }
            } else {
                let disclosure = crate::ai_audit::FailedPass {
                    repo: repo_for_disclosure(report, &repo),
                    pass: pass_label.clone(),
                    reason: format!("{rule_id}: {}", row_reason(&reason)),
                    files_not_reviewed: 0,
                    class: crate::ai_audit::FailureClass::Content,
                    files: Vec::new(),
                    attempts: Vec::new(),
                    // A mechanical tool that was not run (by policy, not installed for this
                    // stack, or no rule routed to it) is a disclosed limit of the scope, not a
                    // failed part.
                    scope_note: true,
                };
                push_disclosure_once(report, disclosure);
            }
            continue;
        }

        if !tools_attempted.invoked(&repo, tool_name) {
            // Outcome 3: a pass-level skip with no per-finding failure note to key off of.
            let scope = if repo.is_empty() {
                "any inspected repo".to_string()
            } else {
                repo.clone()
            };
            // #999: the inspection stopped first (a provisioning stop, or an outage that ended the
            // attempt before the pass), or the tool was never started for the repo.
            let why =
                if stopped.is_some_and(|s| s.explains(&repo)) || report.ledger.outage().is_some() {
                    camerata_api_types::not_checked::PassNotRunWhy::InspectionStopped
                } else {
                    camerata_api_types::not_checked::PassNotRunWhy::NotStarted
                };
            let reason = match stopped.filter(|s| s.explains(&repo)) {
                // "the inspection stopped: <tool> could not be provisioned while inspecting
                // <repo>: <why>". The row reads "<pass> did not run: <that>", so the integrity
                // gate still reads a tool that did not run.
                Some(s) => s.why.clone(),
                None => format!(
                    "{tool_name} was never invoked for {scope} in this inspection (no selected rule \
                     routed to it, no supported language was present or the preview pass did not \
                     run at all)"
                ),
            };
            report.ledger.correct_rule_after_external_pass(
                &repo,
                rule_id.clone(),
                false,
                Some(row_reason(&reason)),
                emitted,
            );
            report.ledger.note_pass_not_run(
                &repo,
                &rule_id,
                crate::scan_ledger::PassNotRun {
                    pass: pass_label.clone(),
                    why,
                },
            );
            let disclosure = crate::ai_audit::FailedPass {
                repo: repo_for_disclosure(report, &repo),
                pass: pass_label.clone(),
                reason: format!("{rule_id}: {}", row_reason(&reason)),
                files_not_reviewed: 0,
                class: crate::ai_audit::FailureClass::Content,
                files: Vec::new(),
                attempts: Vec::new(),
                // A mechanical tool that was not run (by policy, not installed for this stack, or
                // no rule routed to it) is a disclosed limit of the scope, not a failed part.
                scope_note: true,
            };
            push_disclosure_once(report, disclosure);
            continue;
        }

        // Attempted, no hard failure, genuinely zero findings — a real clean result.
        report
            .ledger
            .correct_rule_after_external_pass(&repo, rule_id, true, None, 0);
    }

    // Grading-cycle fix (2026-10-07): the loop above only CORRECTS rule ids `onboard::
    // audit_repos`'s speculative pre-pass already registered — which only ever covers
    // corpus rules the user actually SELECTED this run. But once Semgrep runs at all, it
    // runs its WHOLE bundled commodity-taint ruleset (`taint-security.yml`/`security.yml`
    // — see `scan_tools`'s module doc comment), which can produce real, exported findings
    // for a grounded corpus rule id (e.g. `SEC-NO-COMMAND-INJECTION-1`) the user never
    // selected at all, and so was NEVER pre-registered as `RuleTier::ExternalTool` in the
    // first place. Before this fix, such a finding shipped in the export while contributing
    // ZERO to every ledger total (`render_ledger_summary`'s per-family `findings_emitted`
    // sum only ever iterates the ledger's rules, which never contained that id) — the exact
    // "family reports findings=0 while preview rows ARE present in the export" defect.
    // This second pass discovers any such row and records it fresh, so the ledger's
    // per-family counts always equal the rows actually exported, never a strict subset of
    // them keyed off selection alone. It is keyed by (rule, repo), so a repo the rule was
    // tracked for does not hide a finding of the same rule in another repo.
    // Discovery is deliberately scoped to the GROUNDING MAPS only (`external_tool_floor_category`
    // — Semgrep's `semgrep_floor_category` plus ESLint's `eslint_floor_category`, each a
    // closed, well-known set) rather than trusting an untracked `f.rule_id`/`also_matches`
    // member verbatim as if it were itself a corpus id — a tool-native id with no grounding
    // mapping has no corpus rule to credit, and inventing a ledger row keyed on a raw
    // `camerata.security.*`/eslint-plugin string would just add noise with no real rule
    // behind it. ESLint's bundled base config (`assets/eslint/camerata.config.mjs`) runs a
    // handful of core rules at "warn" UNCONDITIONALLY (not gated on selection) — `eqeqeq`,
    // `no-var`, `prefer-const` among them — so exactly the same "the tool ran its whole
    // baseline, not just the selected subset" shape Semgrep's whole-ruleset behavior already
    // required this discovery pass for applies to ESLint too.
    let mut newly_discovered: std::collections::BTreeMap<(String, String), usize> =
        std::collections::BTreeMap::new();
    for f in &report.findings {
        if !f.preview {
            continue;
        }
        // The primary's own id, plus every absorbed sibling (`also_matches` — a merge can
        // fold in MORE THAN ONE distinct tool rule id onto one primary row), each grounded
        // independently; `also_matches` already-tracked members are the correction loop
        // above's job, not this discovery pass's.
        let candidates =
            std::iter::once(f.rule_id.as_str()).chain(f.also_matches.iter().map(String::as_str));
        for candidate in candidates {
            if let Some(grounded) = external_tool_floor_category(candidate) {
                let tracked = report.ledger.rule_for_repo(grounded, &f.repo).is_some()
                    || report.ledger.rule_for_repo(grounded, "").is_some();
                if !tracked {
                    *newly_discovered
                        .entry((grounded.to_string(), f.repo.clone()))
                        .or_insert(0) += 1;
                }
            }
        }
    }
    for ((rule_id, repo), emitted) in newly_discovered {
        report.ledger.record_rule(
            &repo,
            rule_id,
            crate::scan_ledger::RuleTier::ExternalTool,
            true,
            None,
            0,
            emitted,
        );
    }
    note_unfinished_checks(report);
    record_tools_that_ran(report, corpus);
}

/// Mark the rule of every Semgrep check that did not finish on a file
/// ([`crate::scan_tools::unfinished_checks_of`]). The tool did run, so the rows above read "ran,
/// nothing found" for it, and a file with no answer is not a clean one. Last, as the correction
/// above writes the rows anew. A check with no rule in the library keeps its note only.
fn note_unfinished_checks(report: &mut crate::onboard::ScanReport) {
    use crate::scan_tools::{id_of_bundled, unfinished_checks_of, unfinished_reason};
    use std::collections::BTreeMap;
    // For each rule and repository what happened, each with the checks it happened to: a rule with
    // several checks names the files once.
    type Reasons<'n> = Vec<(&'n str, Vec<&'n str>)>;
    let mut open: BTreeMap<(&'static str, &str), Reasons<'_>> = BTreeMap::new();
    for note in &report.coverage_notes {
        let repos = match &note.repo {
            Some(repo) => std::slice::from_ref(repo),
            None => report.repos.as_slice(),
        };
        let Some((checks, what)) = unfinished_checks_of(note) else {
            continue;
        };
        for check in checks {
            let Some(rule) = semgrep_floor_category(&id_of_bundled(check)) else {
                continue;
            };
            for repo in repos {
                let reasons = open.entry((rule, repo)).or_default();
                match reasons.iter_mut().find(|(known, _)| *known == what) {
                    None => reasons.push((what, vec![check])),
                    Some((_, of)) if of.contains(&check) => {}
                    Some((_, of)) => of.push(check),
                }
            }
        }
    }
    let told: Vec<_> = open
        .into_iter()
        .map(|((rule, repo), reasons)| {
            let each = reasons.iter().map(|(what, of)| unfinished_reason(of, what));
            (rule, repo.to_string(), each.collect::<Vec<_>>().join("; "))
        })
        .collect();
    for (rule, repo, why) in told {
        report.ledger.note_unfinished_check(rule, &repo, why);
    }
}

/// Write down which external tool ran on which repository, read off the rows the reconciliation has
/// just corrected: a tool ran where at least one of its rules did.
fn record_tools_that_ran(
    report: &mut crate::onboard::ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
) {
    let mut ran: std::collections::BTreeSet<(String, &'static str)> =
        std::collections::BTreeSet::new();
    for rule in report.ledger.rules() {
        if rule.tier != crate::scan_ledger::RuleTier::ExternalTool || !rule.ran {
            continue;
        }
        let tool = external_tool_name_for_ledger_rule(&rule.rule_id, corpus);
        if rule.repo.is_empty() {
            ran.extend(report.repos.iter().map(|repo| (repo.clone(), tool)));
        } else {
            ran.insert((rule.repo.clone(), tool));
        }
    }
    let ran = ran
        .into_iter()
        .map(|(repo, tool)| crate::scan_ledger::PreviewToolRan {
            repo,
            tool: tool.to_string(),
        })
        .collect();
    report.ledger.record_preview_tools_ran(ran);
}

/// Whether finding `f` is evidence that the corpus rule `rule_id` was evaluated — either `f`
/// IS that rule (a floor row, or a preview row whose own id already equals the corpus id), OR
/// `f`'s own rule id GROUNDS to `rule_id` via [`external_tool_floor_category`] (a standalone
/// preview row for a tool rule that hasn't been deduped into anything else — Semgrep OR
/// ESLint), OR one of `f.also_matches` does (the tool's rule id was folded into a
/// floor/higher-precedence row by [`dedup_scan_previews`] — the defect is still real and
/// still counted, just not as its own top-level row). Mirrors `ScanLedger::fired_rule_ids`'s
/// own "a merged-away rule still counts" principle at the cross-tool-grounding layer.
pub(crate) fn finding_grounds_to(f: &crate::onboard::Finding, rule_id: &str) -> bool {
    if f.rule_id == rule_id {
        return true;
    }
    if external_tool_floor_category(&f.rule_id) == Some(rule_id) {
        return true;
    }
    f.also_matches
        .iter()
        .any(|m| m == rule_id || external_tool_floor_category(m) == Some(rule_id))
}

/// The scan mode a desktop scan runs in ([`crate::ai_audit::resolve_scan_mode`]), with the one
/// notice the resolution may carry (the CLI backend cannot batch) added to the scan's notes.
pub(crate) fn scan_mode_for_run(
    requested: Option<crate::ai_audit::ScanMode>,
    backend: &crate::llm::BackendResolution,
    efficiency: crate::efficiency::EfficiencyConfig,
    notes: &mut Vec<String>,
) -> crate::ai_audit::ScanMode {
    let choice = crate::ai_audit::resolve_scan_mode(requested, backend, efficiency);
    if let Some(notice) = choice.notice {
        eprintln!("[camerata-server] {notice}");
        notes.push(notice);
    }
    choice.mode
}

/// Mode 3 — START an async audit JOB. Spawns the same audit in the background and returns a
/// job id IMMEDIATELY, so the request never blocks for the (possibly many-minute) run. The
/// UI polls `GET /api/onboard/audit/job/:id` for progress + incremental findings, then the
/// final report. The work is decoupled from this request — it survives a dropped poll.
/// The repos one project holds, by name and by folder, for deciding which project a saved run
/// belongs to.
pub(crate) struct ProjectRepoSet {
    pub(crate) id: String,
    pub(crate) names: std::collections::HashSet<String>,
    pub(crate) dirs: Vec<std::path::PathBuf>,
}

impl ProjectRepoSet {
    /// Whether every repo the run inspected is one of this project's repos (by name or folder).
    pub(crate) fn holds_all_repos_of(&self, record: &crate::run_store::RunRecord) -> bool {
        let canon = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        !record.repos.is_empty()
            && record.repos.iter().all(|repo| {
                self.names.contains(&repo.name)
                    || self.dirs.contains(&canon(std::path::Path::new(&repo.dir)))
            })
    }
}

/// The repo set of every project.
pub(crate) fn project_repo_sets(state: &AppState) -> Vec<ProjectRepoSet> {
    let canon = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    state
        .projects
        .list()
        .into_iter()
        .map(|project| ProjectRepoSet {
            id: project.id.clone(),
            names: project.repos.iter().cloned().collect(),
            dirs: resolve_local_sources(state, &project.repos)
                .sources
                .iter()
                .map(|(_, dir)| canon(dir))
                .collect(),
        })
        .collect()
}

/// Whether the saved run `record` belongs to the project `project_id`.
///
/// A cockpit run belongs to the project it was started in and to no other, whatever repos two
/// projects share: a consultant's second client must never be offered (or resume) the first
/// client's inspection. A cockpit run saved before runs recorded their project is placed by its
/// repos, and only when exactly one project holds all of them (with several holders it is listed
/// nowhere rather than guessed). The command line's runs match by repos.
pub(crate) fn run_belongs_to_project(
    sets: &[ProjectRepoSet],
    project_id: &str,
    record: &crate::run_store::RunRecord,
) -> bool {
    use crate::run_store::RunOrigin;
    match (record.origin, record.project_id.as_deref()) {
        (RunOrigin::Cockpit, Some(owner)) => owner == project_id,
        (RunOrigin::Cockpit, None) => {
            let holders: Vec<&ProjectRepoSet> = sets
                .iter()
                .filter(|set| set.holds_all_repos_of(record))
                .collect();
            holders.len() == 1 && holders[0].id == project_id
        }
        (RunOrigin::Cli, _) => sets
            .iter()
            .any(|set| set.id == project_id && set.holds_all_repos_of(record)),
        // A repeatability pass is no inspection (#907): no project lists or resumes it. The
        // project's "Delete source" still reaches its sessions through the checkouts it covers.
        (RunOrigin::Repeatability | RunOrigin::RuleProof, _) => false,
    }
}

/// The refusal for resuming `record` while the open (active) project is not the one it belongs
/// to, or `None` when it belongs to the open project. A resume runs the run's saved request under
/// the open project and can land the report in it, so it must be the project that started the run.
pub(crate) fn resume_project_refusal(
    state: &AppState,
    record: &crate::run_store::RunRecord,
) -> Option<String> {
    let Some(open) = state.projects.active() else {
        return Some("open the project this inspection belongs to before resuming it".to_string());
    };
    let sets = project_repo_sets(state);
    if run_belongs_to_project(&sets, &open.id, record) {
        return None;
    }
    Some(match record.project_id.as_deref() {
        Some(owner) => {
            let name = state.projects.get(owner).map_or_else(
                || "another project".to_string(),
                |p| format!("\"{}\"", p.name),
            );
            format!(
                "this inspection was started in {name}, not in the open project \"{}\"; open \
                 {name} to run what remains, so its report lands in the right project",
                open.name
            )
        }
        None => format!(
            "this inspection was saved before runs recorded their project and cannot be placed \
             in the open project \"{}\"; run it again from the scan screen",
            open.name
        ),
    })
}

/// The query of `GET /api/inspections`.
#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct InspectionsQuery {
    /// The project to list for; the open (active) project when absent.
    #[serde(default)]
    pub(crate) project_id: Option<String>,
}

/// `GET /api/inspections`: the saved inspections of the open project, newest first, each with its
/// id, when it started, its repos, where it stands (complete, incomplete, interrupted or live),
/// how many parts remain and what finishing it should cost. The cockpit offers the newest
/// unfinished one on the scan screen ("This inspection was interrupted"). A run belongs to the
/// project when every repo it inspected is one of the project's repos (by name or by folder).
pub(crate) async fn list_saved_inspections(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<InspectionsQuery>,
) -> impl IntoResponse {
    let project = query
        .project_id
        .as_deref()
        .and_then(|id| state.projects.get(id))
        .or_else(|| state.projects.active());
    let state_folder = tokio::task::spawn_blocking(state_folder_notice)
        .await
        .unwrap_or_else(|_| serde_json::json!({ "runs_moved": 0, "runs_in_both": [] }));
    let Some(project) = project else {
        return Json(serde_json::json!({
            "project_id": null, "inspections": [], "state_folder": state_folder
        }));
    };
    let sets = project_repo_sets(&state);
    let project_id = project.id.clone();
    let listed_for = project_id.clone();
    let listed = tokio::task::spawn_blocking(move || {
        crate::run_store::list_inspections_in(&crate::run_store::runs_dir(), |record| {
            run_belongs_to_project(&sets, &listed_for, record)
        })
    })
    .await
    .unwrap_or_default();
    // A run imported into a project has its sessions on that project's inspection: the project's
    // own "Delete source" reaches them, so the run offers no action of its own (#889), and there
    // is nothing left to import (#906).
    let listed: Vec<_> = listed
        .into_iter()
        .map(|mut row| {
            if (row.can_delete_source || row.can_import)
                && state.inspections.find_run(&row.id).is_some()
            {
                row.can_delete_source = false;
                row.can_import = false;
            }
            row
        })
        .collect();
    Json(serde_json::json!({
        "project_id": project_id, "inspections": listed, "state_folder": state_folder
    }))
}

/// `POST /api/inspections/:id/delete-source`: "Delete source" for one saved run no project owns
/// (#889). Removes the Claude Code sessions the run's list names, then the list; the run's
/// findings, reports and exports stay. The words in `message` are the ones the app shows.
pub(crate) async fn delete_run_source(
    State(state): State<AppState>,
    axum::extract::Path(run_id): axum::extract::Path<String>,
) -> axum::response::Response {
    match crate::client_source::run_sessions::delete_run_sessions(&state, &run_id).await {
        Ok(done) => Json(serde_json::json!({
            "ok": true,
            "code": "deleted",
            "message": done.message(),
            "run_id": done.run_id,
            "sessions": done.removed.sessions,
            "files_removed": done.removed.files_removed,
            "bytes_removed": done.removed.bytes_removed,
            "already_gone": done.removed.already_gone,
        }))
        .into_response(),
        Err(refusal) => refusal.into_response(),
    }
}

/// How long the scan screen says how many saved runs the move brought over.
const MOVED_NOTICE_SECS: u64 = 7 * 24 * 60 * 60;

/// The move of saved runs out of the cache folder (issue 342), for the scan screen: how many runs
/// moved in the last 7 days, and the runs in both folders, which need a person (PO ruling
/// 2026-12-01: neither copy is touched, the app names both locations).
fn state_folder_notice() -> serde_json::Value {
    state_folder_json(
        camerata_api_types::state_dir::runs_moved_within(MOVED_NOTICE_SECS),
        &camerata_api_types::state_dir::runs_in_both(),
    )
}

/// The wire shape of [`state_folder_notice`].
pub(crate) fn state_folder_json(
    runs_moved: usize,
    in_both: &[camerata_api_types::state_dir::RunInBoth],
) -> serde_json::Value {
    let runs_in_both: Vec<serde_json::Value> = in_both
        .iter()
        .map(|run| {
            serde_json::json!({
                "run_id": run.run_id,
                "locations": run
                    .locations
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::json!({ "runs_moved": runs_moved, "runs_in_both": runs_in_both })
}

/// What "Run what remains" would do for a saved run: the parts that remain, what they should
/// cost, and the plain reason the resume cannot start now when it cannot.
/// A run is previewed only in the project that started it, as it is resumed (409 otherwise, in
/// the same words).
pub(crate) async fn run_resume_plan(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    // The limit the run was saved with, so the confirmation can offer to change it.
    let mut saved_limit = None;
    if let Ok(record) = crate::run_store::read_record(&id) {
        if let Some(why) = resume_project_refusal(&state, &record) {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({ "error": why })),
            )
                .into_response();
        }
        saved_limit = record.args["max_cost_usd"].as_f64();
    }
    match crate::run_store::preview_resume(&id) {
        Ok(preview) => {
            let mut body = serde_json::json!(preview);
            body["saved_limit_usd"] = serde_json::json!(saved_limit);
            (StatusCode::OK, Json(body)).into_response()
        }
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

/// `GET /api/inspections/:id/figures`: the run figures only the saved run's folder holds (the
/// sessions' wall clock and each batch stage's batch status), for the app's operator-only Run
/// figures panel (GitHub #293). Metrics only: no batch id, path or repository name. Read-only, and
/// nothing the client package is built from is read or written. 404 for an id that names no saved
/// run (or is not a run id at all), with no path in the answer.
pub(crate) async fn inspection_figures(Path(id): Path<String>) -> impl IntoResponse {
    let not_found = || {
        (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "no saved run with this id" })),
        )
            .into_response()
    };
    if !crate::run_store::figures::is_run_id(&id) {
        return not_found();
    }
    let dir = crate::run_store::runs_dir().join(&id);
    match tokio::task::spawn_blocking(move || crate::run_store::figures::record_figures(&dir)).await
    {
        Ok(Ok(figures)) => (StatusCode::OK, Json(figures)).into_response(),
        _ => not_found(),
    }
}

/// The query of `POST /api/inspections/:id/resume`. `max_cost_usd` raises the spend limit the
/// saved run was started with (the operator approving a paused run's new estimate); absent, the
/// saved limit stands. The limit is not part of the run's identity, so a resume accepts a new one.
#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct ResumeQuery {
    #[serde(default)]
    pub(crate) max_cost_usd: Option<f64>,
}

impl ResumeQuery {
    /// The saved request with the limit this resume was approved at.
    pub(crate) fn apply(&self, mut req: AuditReq) -> AuditReq {
        if self.max_cost_usd.is_some() {
            req.max_cost_usd = self.max_cost_usd;
        }
        req
    }
}

/// True when the run's recorded reasons say the spend limit stopped it.
pub(crate) fn reasons_name_spend_limit(reasons: &[String]) -> bool {
    reasons.iter().any(|r| {
        r.contains("the spend limit stopped the run")
            || r.contains("the spend limit or an outage stopped the run")
    })
}

/// True when the checkpoint the run left in its folder paused it.
pub(crate) fn checkpoint_stopped(folder: &std::path::Path) -> bool {
    std::fs::read(folder.join(crate::cost_checkpoint::CHECKPOINT_FILE))
        .ok()
        .and_then(|bytes| {
            serde_json::from_slice::<crate::cost_checkpoint::CostCheckpoint>(&bytes).ok()
        })
        .is_some_and(|cp| cp.stopped)
}

/// Start the saved run `id` again as a background job that runs only the parts that are not
/// done. The same job the scan button starts, with the saved request and `resume_run` set, so a
/// refusal (the repo moved on, the rules changed, the run is in use) fails the job with the reason.
pub(crate) async fn run_resume_start(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<ResumeQuery>,
) -> Response {
    let record = match crate::run_store::read_record(&id) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    if let Some(why) = resume_project_refusal(&state, &record) {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": why })),
        )
            .into_response();
    }
    // A raised limit is for a run the spend limit stopped (a hard stop or the checkpoint's
    // pause); on any other run it would only change what the run may spend, so it is refused.
    if query.max_cost_usd.is_some()
        && !reasons_name_spend_limit(&record.incomplete_reasons)
        && !checkpoint_stopped(&crate::run_store::runs_dir().join(&id))
    {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "a new spend limit can be set only on a run the spend limit stopped; \
                          this run was not stopped by its spend limit"
            })),
        )
            .into_response();
    }
    // A run another build started is refused here, before any job exists: the build that starts
    // an inspection must finish it. The app offers "Start again on this build" instead.
    if let Some(why) = crate::run_store::engine_pin::other_build_refusal(
        record.pin.as_ref(),
        &crate::run_store::engine_pin::BuildId::current(),
    ) {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": why, "other_build": true })),
        )
            .into_response();
    }
    let req: AuditReq =
        match serde_json::from_value(record.args) {
            Ok(r) => r,
            Err(_) => return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "this run was not started from the app, so the app cannot resume it; \
                              use `camerata inspect --resume` instead"
                })),
            )
                .into_response(),
        };
    let claim = match crate::claim_inspection(&state, None) {
        Ok(claim) => claim,
        Err(there) => return already_running(&there),
    };
    let job_id = start_audit_job(
        &state,
        query.apply(req),
        AuditJobOptions {
            claim: Some(claim),
            resume_run: Some(id),
            // Without it a rescan would end as a full inspection, and no unit would hear of it.
            delta: record.rescan,
            ..AuditJobOptions::default()
        },
    )
    .await;
    (
        StatusCode::OK,
        Json(serde_json::json!({ "job_id": job_id })),
    )
        .into_response()
}

/// The query of `POST /api/inspections/:id/restart` (#927): the spend limit to start the
/// inspection again under, as the operator typed it in **Start again on this build**'s field.
/// Absent, the limit the inspection was saved with stands; blank, there is no limit (as a blank
/// spend limit on the scan screen); otherwise it must be a positive dollar amount.
#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct RestartQuery {
    #[serde(default)]
    pub(crate) max_cost_usd: Option<String>,
}

impl RestartQuery {
    /// The limit to start again under: `Ok(None)` keeps the saved one, `Ok(Some(None))` is no
    /// limit, `Ok(Some(Some(usd)))` is the new limit. `Err` is the refusal for a value that is not
    /// a positive dollar amount (zero, negative, not a number, not finite): nothing starts.
    pub(crate) fn limit(&self) -> Result<Option<Option<f64>>, String> {
        let Some(text) = self.max_cost_usd.as_deref() else {
            return Ok(None);
        };
        let text = text.trim();
        if text.is_empty() {
            return Ok(Some(None));
        }
        match text.parse::<f64>() {
            Ok(usd) if usd.is_finite() && usd > 0.0 => Ok(Some(Some(usd))),
            _ => Err(format!(
                "The spend limit \"{text}\" is not a positive dollar amount. Enter a number such \
                 as 25, or leave it blank for no limit. Nothing was started."
            )),
        }
    }
}

/// `POST /api/inspections/:id/restart`: start the saved cockpit inspection `id` again, from
/// scratch, on this build ("Start again on this build", offered for an inspection another build
/// started). The same job the scan button starts, with the request the inspection was saved with,
/// as a NEW run that records `restarted_from`. It reuses no stored reply: the new run has its own
/// journal, and the project's incremental cache is not read (its replies may come from the other
/// build). Refused, with no job, for a run of another project or one not started from the app. It
/// makes the spend checks of a fresh start (#634): the job fails with Start's sentence when a
/// client inspection has no spend limit or its limit is under the projection. `max_cost_usd`
/// ([`RestartQuery`], #927) starts it under a new limit, which those checks then hold it to; a
/// value that is not a positive dollar amount is refused with 400 and no job.
pub(crate) async fn run_restart_start(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<RestartQuery>,
) -> Response {
    let record = match crate::run_store::read_record(&id) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    if let Some(why) = resume_project_refusal(&state, &record) {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": why })),
        )
            .into_response();
    }
    if record.origin != crate::run_store::RunOrigin::Cockpit {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "this inspection was started from the command line, so the app cannot \
                          start it again; run camerata inspect again instead"
            })),
        )
            .into_response();
    }
    // A new run would lose the link, and with it what the inspection is for.
    if record.earlier.is_some() {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "this inspection continues from a delivered one, and starting it again \
                          would lose that link; start it again from the delivered inspection"
            })),
        )
            .into_response();
    }
    let mut req: AuditReq = match serde_json::from_value(record.args) {
        Ok(r) => r,
        Err(_) => {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "this inspection was not started from the app, so the app cannot \
                              start it again"
                })),
            )
                .into_response()
        }
    };
    // The limit typed in "Start again on this build" replaces the saved one (#927).
    match query.limit() {
        Ok(Some(limit)) => req.max_cost_usd = limit,
        Ok(None) => {}
        Err(why) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": why })),
            )
                .into_response()
        }
    }
    // From scratch: no baseline from the incremental cache, whichever build left it.
    req.incremental = false;
    let claim = match crate::claim_inspection(&state, None) {
        Ok(claim) => claim,
        Err(there) => return already_running(&there),
    };
    let job_id = start_audit_job(
        &state,
        req,
        AuditJobOptions {
            claim: Some(claim),
            restarted_from: Some(id),
            // A restart is a fresh start: the same spend checks as Start (#564, #634).
            spend_checks: true,
            ..AuditJobOptions::default()
        },
    )
    .await;
    (
        StatusCode::OK,
        Json(serde_json::json!({ "job_id": job_id })),
    )
        .into_response()
}

/// The answer to a start for a project whose inspection is not over: nothing was started, and which
/// one is there, for the app to show.
fn already_running(there: &crate::jobs::AlreadyRunning) -> Response {
    let refusal = serde_json::json!({
        "error": crate::jobs::AlreadyRunning::SENTENCE, "running_job": there.job_id,
    });
    (StatusCode::CONFLICT, Json(refusal)).into_response()
}

/// The project an inspection is started for, blank for none. The app names it, because another window
/// can open another project on this server between the screen and the press.
#[derive(serde::Deserialize)]
pub(crate) struct StartOf {
    project_id: Option<String>,
}

pub(crate) async fn onboard_audit_start(
    State(state): State<AppState>,
    axum::extract::Query(StartOf { project_id }): axum::extract::Query<StartOf>,
    Json(req): Json<AuditReq>,
) -> Response {
    let known = match project_id.as_deref() {
        None => true,
        Some("") => state.projects.active().is_none(),
        Some(id) => state.projects.get(id).is_some(),
    };
    if !known {
        let why = "the project this inspection is for is not open here. Open it again, then start";
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": why })),
        )
            .into_response();
    }
    let claim = match crate::claim_inspection(&state, project_id.as_deref()) {
        Ok(claim) => claim,
        Err(there) => return already_running(&there),
    };
    // A fresh start from the scan screen makes the spend checks (#564).
    let job_id = start_audit_job(
        &state,
        req,
        AuditJobOptions {
            claim: Some(claim),
            spend_checks: true,
            ..AuditJobOptions::default()
        },
    )
    .await;
    Json(serde_json::json!({ "job_id": job_id })).into_response()
}

impl AuditReq {
    /// How this scan executes: the environment's efficiency switches, the request's spend
    /// limit and the project's fix model (`fix_model`, from [`fix_step_model`]). A limit that is
    /// not a positive number cannot be honored as written, so it becomes the smallest possible
    /// limit (one pass runs, the rest are reported as not run), never "no limit": a typo must
    /// not remove the guard.
    pub(crate) fn run_controls(
        &self,
        fix_model: Option<String>,
        clone_judge_model: Option<String>,
    ) -> crate::cost_cap::RunControls {
        crate::cost_cap::RunControls {
            scope: Default::default(),
            clone_judge_model,
            max_cost_usd: self.max_cost_usd.map(|cap| {
                crate::cost_cap::RunControls::validate_cap(cap).unwrap_or(f64::MIN_POSITIVE)
            }),
            fix_model,
            ..crate::cost_cap::RunControls::from_env()
        }
    }

    /// [`Self::run_controls_for_project`] for the app's active project. Test support only: the
    /// synchronous route that read the active project here is gone (#829) and the job names its
    /// own project.
    #[cfg(test)]
    pub(crate) fn run_controls_for(&self, state: &AppState) -> crate::cost_cap::RunControls {
        self.run_controls_for_project(state.projects.active().as_ref())
    }

    /// [`Self::run_controls`] for `project` (the job's own project, which is not always the
    /// active one): its fix model (unset unless the operator picked one), its clone judge (its
    /// setting, else its fast band) and its review settings (group review, duplicate check,
    /// finder and finder model). The one place the project's settings become run controls.
    pub(crate) fn run_controls_for_project(
        &self,
        project: Option<&crate::project::Project>,
    ) -> crate::cost_cap::RunControls {
        let fix_model = project
            .map(|p| {
                p.model_for_step(crate::project::StepKind::Fix)
                    .trim()
                    .to_string()
            })
            .filter(|m| !m.is_empty());
        let judge = project
            .map(super::projects::clone_judge_model_of)
            .filter(|m| !m.is_empty());
        let mut controls = self.run_controls(fix_model, judge);
        // With no project the run is a new project's: the agent finder on Opus 5.5, not the
        // library's engine default (the routes treat no project as a client engagement).
        let review = project
            .map_or_else(camerata_api_types::project::ReviewSettings::default, |p| {
                p.review.clone()
            });
        controls.review = review.clone();
        controls.finder = review.finder.into();
        controls.fill_models_from_project(&review);
        // The project's exclusion list travels with the run: every file read of this run's
        // checkout goes through it (a list that cannot be used excludes everything, and the
        // start paths refuse first with the reason: `scope::start_refusal`).
        controls.scope = crate::onboard::scope::ScanScope::of_project_or_nothing(project);
        // The project's Batch highlight budget per file (#1023), read at the inspection start.
        // Saved limits that cannot be read refuse the start with the sentence naming them before
        // anything is read (`inspection_stage_efforts`), so the default here is only ever read by
        // a run with no project.
        if let Some(Ok(limits)) = project.map(crate::project::Project::limits) {
            controls.batch_highlight_budget = limits.batch_highlight_budget();
        }
        controls
    }
}

/// How a started audit job differs from the plain "scan" the UI's scan button starts. Every
/// field defaults to the plain scan, so [`onboard_audit_start`] passes `default()`.
#[derive(Default)]
pub(crate) struct AuditJobOptions {
    /// The project the job belongs to. `None` = the active project (the plain scan).
    pub project_id: Option<String>,
    /// A prior scan manifest to use instead of the project's persisted incremental cache. The
    /// delta rescan builds one from `git diff` so only the files changed since the inspected
    /// commit are re-audited.
    pub prior_override: Option<crate::scan_cache::ScanManifest>,
    /// Set for a delta retest: the finished report is recorded as a `DeltaRetest` inspection
    /// entry instead of a full one. With `resume_run`, what the run's record says of its rescan.
    pub delta: Option<DeltaRetest>,
    /// The saved run to resume instead of starting a new one ("Run what remains"). The job then
    /// runs only the parts that are not done, through [`crate::run_store::open_for_resume`].
    pub resume_run: Option<String>,
    /// Make the spend checks of a fresh start (#564): a client inspection needs a spend limit,
    /// and a limit under the projection refuses ([`start_spend_refusal`]). Checked right after
    /// the client lock, before any repository is located. Set by [`onboard_audit_start`] and by
    /// the restart ([`run_restart_start`], #634).
    pub spend_checks: bool,
    /// The saved run this job starts again from scratch ("Start again on this build"), recorded
    /// on the new run ([`crate::run_store::RunRecord::restarted_from`]). Never set with
    /// `resume_run`.
    pub restarted_from: Option<String>,
    /// The project, taken for this job by whoever starts it. `None`: the start takes it itself,
    /// and its job fails at once when the project has an inspection already.
    pub claim: Option<crate::jobs::StartClaim>,
}

/// The commits a delta retest ran between. Kept in the record of its run
/// ([`crate::run_store::RunRecord::rescan`]), so a resume ends as the rescan it is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeltaRetest {
    pub base_inspection_id: String,
    pub from_sha: String,
    pub to_sha: String,
    /// #791: files that did not change and were read because they import a changed file (0 when
    /// **Also read files that import a changed file** was not ticked). Stated on the cover.
    pub importers_read: usize,
    /// Notes to show with the result (for example "the inspection ran on a dirty tree").
    pub notes: Vec<String>,
}

impl DeltaRetest {
    /// The kind of inspection the retest is recorded as.
    pub(crate) fn kind(&self) -> crate::inspections::InspectionKind {
        crate::inspections::InspectionKind::DeltaRetest {
            base_inspection_id: self.base_inspection_id.clone(),
            from_sha: self.from_sha.clone(),
            to_sha: self.to_sha.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    /// Issue 342: a run in both state folders reaches the scan screen with both locations, and
    /// the count of moved runs with it, in the shape the app reads.
    #[test]
    fn the_state_folder_notice_names_a_run_in_both_folders_with_both_locations() {
        let run = camerata_api_types::state_dir::RunInBoth {
            run_id: "r-1".to_string(),
            locations: vec![
                std::path::PathBuf::from("/Users/auditor/data/camerata/runs/r-1"),
                std::path::PathBuf::from("/Users/auditor/cache/camerata/runs/r-1"),
            ],
        };
        let body = super::state_folder_json(2, &[run]);
        let read: camerata_ui_core::saved_inspections::StateFolder =
            serde_json::from_value(body).unwrap();
        assert_eq!(read.runs_moved, 2);
        assert_eq!(read.runs_in_both.len(), 1);
        assert_eq!(read.runs_in_both[0].run_id, "r-1");
        assert_eq!(
            read.runs_in_both[0].locations,
            [
                "/Users/auditor/data/camerata/runs/r-1",
                "/Users/auditor/cache/camerata/runs/r-1"
            ]
        );
    }

    /// What one repository's code tools are given in production: the admitted set plus the Cargo
    /// files a build needs, never another repo's lockfile or a vendored dependency file.
    #[test]
    fn staged_for_scan_gives_code_tools_the_admitted_set_and_cargo_files_only() {
        let dir = tempfile::tempdir().unwrap();
        for rel in [
            "src/acme-ok.rs",
            "Cargo.toml",
            "Cargo.lock",
            "package-lock.json",
            "vendor/acme-lib/package-lock.json",
        ] {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let (_langs, _files, staged) =
            staged_for_scan(dir.path(), &crate::onboard::scope::RepoScope::none());
        let staged = staged.expect("readable");
        assert!(staged.iter().any(|p| p == "Cargo.lock"), "{staged:?}");
        assert!(staged.iter().any(|p| p == "src/acme-ok.rs"), "{staged:?}");
        assert!(
            !staged.iter().any(|p| p.ends_with("package-lock.json")),
            "{staged:?}"
        );
    }

    use super::*;

    /// Item 31: a linter runs over the whole checkout, so a preview finding in a file the
    /// project's exclusion list names is dropped, and the others stay.
    #[test]
    fn a_preview_finding_in_an_excluded_file_is_dropped() {
        let finding = |path: &str| crate::onboard::Finding {
            repo: "acme/app".to_string(),
            path: path.to_string(),
            rule_id: "RUST-CLIPPY-1".to_string(),
            ..Default::default()
        };
        let previews = vec![finding("seeds/data.rs"), finding("src/lib.rs")];
        let scope =
            crate::onboard::scope::ScanScope::from_patterns(&["app/seeds/**".to_string()]).unwrap();
        let kept = admitted_previews(previews.clone(), "acme/app", &scope);
        let paths: Vec<&str> = kept.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["src/lib.rs"]);
        let all = admitted_previews(
            previews,
            "acme/app",
            &crate::onboard::scope::ScanScope::none(),
        );
        assert_eq!(all.len(), 2, "nothing is dropped without an exclusion");
    }
}
