//! camerata-gateway (library): the layer-1 real-time governance gate.
//!
//! This is the residual the verification slice (RUST_CORE_VERIFICATION.md)
//! flagged: the MCP server in `src/main.rs` proved a Rust-owned gate can
//! deny a tool call in-process, but it hard-coded a single rule and had no
//! session → role → rule-subset map. This module supplies that map and
//! implements [`camerata_core::GovernanceGateway`] over it.
//!
//! # Design
//!
//! - [`GovernedGateway`] owns a `SessionId -> Role` map (the role carries the
//!   rule-subset, assigned at spawn). [`GovernedGateway::evaluate`] looks up
//!   the session's role and runs every rule in its subset against the call.
//! - [`evaluate_call`] is the reusable, pure rule-evaluation function. BOTH
//!   the in-process [`GovernedGateway`] and the MCP server (`src/main.rs`)
//!   call it, so the verified transport and the orchestrator share one
//!   gate implementation — no divergence.
//! - Rules are matched by [`camerata_core::RuleId`]. GOV-1 (the verified
//!   "no writes to forbidden paths" rule) is the first concrete rule; adding
//!   more rules is done by adding a [`RuleEntry`] to [`RULE_REGISTRY`].
//! - [`RULE_REGISTRY`] is the public, ordered registry of every implemented
//!   rule id. Unknown ids (not in the registry) are safely treated as no-ops
//!   — the gate is permissive about rules it does not implement, NOT about
//!   calls.
//!
//! async all the way down (RUST-DOMAIN-5): the trait method is async even
//! though the current rules are synchronous, so a future rule that needs I/O
//! (e.g. a path-boundary check against the filesystem) drops in without an
//! API break.

use std::collections::HashMap;

use async_trait::async_trait;
use camerata_core::{Decision, GovernanceGateway, Role, RuleId, SessionId, ToolCall};
use regex::Regex;
use std::sync::OnceLock;
use thiserror::Error;

// ─── orchestrator spawn modules (moved from the binary so the server can reuse them) ──
//
// `delegate` (the `ChildDriverFactory` seam + `run_delegated`), `fan_out`
// (`run_fan_out`), and `integration_gate` were previously private modules of the
// gateway BINARY (`main.rs`). They are declared here in the LIBRARY so the in-process
// server path (native delegate/fan_out in `camerata-server::api_agent_driver`) can call
// the SAME gated spawn primitives — reusing the gate rather than reimplementing it. The
// binary now references them via `camerata_gateway::{delegate, fan_out, integration_gate}`.
pub mod delegate;
pub mod fan_out;
pub mod integration_gate;
mod url_token_links;
/// Where a governed write lands, shared by both write tools.
pub mod write_jail;

// ─── error type (RUST-DOMAIN-4 / RUST-DOMAIN-6) ──────────────────────────────

#[derive(Debug, Error)]
pub enum GatewayError {
    #[error("no role is bound to session {0:?}")]
    UnknownSession(SessionId),
}

// ─── rule id constructors ─────────────────────────────────────────────────────

/// The id of the verified "no writes to forbidden paths" rule.
///
/// Named constructor so no caller hard-codes the string (mirrors
/// camerata-checks' `fmt_rule()` / `clippy_rule()`).
pub fn gov1_rule() -> RuleId {
    RuleId("GOV-1".to_string())
}

/// The id of the "no hardcoded credentials in file content" rule.
pub fn sec_no_hardcoded_secrets_1_rule() -> RuleId {
    RuleId("SEC-NO-HARDCODED-SECRETS-1".to_string())
}

/// The id of the "no SQL built by string concatenation / interpolation" rule.
pub fn sec_no_raw_sql_concat_1_rule() -> RuleId {
    RuleId("SEC-NO-RAW-SQL-CONCAT-1".to_string())
}

/// The id of the "no secrets in URL query strings" rule.
pub fn arch_no_secrets_in_url_1_rule() -> RuleId {
    RuleId("ARCH-NO-SECRETS-IN-URL-1".to_string())
}

/// The id of the "no path escape / no writes to protected dirs" rule.
pub fn sec_no_path_escape_1_rule() -> RuleId {
    RuleId("SEC-NO-PATH-ESCAPE-1".to_string())
}

/// The id for the secret-files rule.
pub fn sec_no_secret_files_1_rule() -> RuleId {
    RuleId("SEC-NO-SECRET-FILES-1".to_string())
}

/// The id for the PEM private-key block rule.
pub fn sec_no_private_key_1_rule() -> RuleId {
    RuleId("SEC-NO-PRIVATE-KEY-1".to_string())
}

/// The id for the vendor credential token rule.
pub fn sec_no_vendor_token_1_rule() -> RuleId {
    RuleId("SEC-NO-VENDOR-TOKEN-1".to_string())
}

/// The id for the secret-bearing file path rule (brownfield audit companion).
pub fn sec_no_secret_file_1_rule() -> RuleId {
    RuleId("SEC-NO-SECRET-FILE-1".to_string())
}

/// The id for the disabled-TLS-verification rule.
pub fn sec_no_disabled_tls_1_rule() -> RuleId {
    RuleId("SEC-NO-DISABLED-TLS-1".to_string())
}

/// The id for the unsafe-deserialization rule.
pub fn sec_no_unsafe_deserialization_1_rule() -> RuleId {
    RuleId("SEC-NO-UNSAFE-DESERIALIZATION-1".to_string())
}

/// The id for the Camerata config protection rule.
///
/// `.camerata/` contains operator-controlled configuration (governance rules,
/// feature flags, check manifests). Agents must not modify it — the manifest
/// defines what Layer 2 enforces; an agent that can edit it can silently disable
/// its own gates. This rule is the hard-guard that enforces that invariant.
pub fn sec_no_camerata_config_1_rule() -> RuleId {
    RuleId("SEC-NO-CAMERATA-CONFIG-1".to_string())
}

/// The id for the git-state-mutation guard rule.
///
/// This rule fires when a `gated_write` call would write a file whose content
/// contains a git command that mutates working-tree state: `git stash`,
/// `git reset --hard`, `git clean -f/-d`, `git checkout -- ` / `git checkout .`,
/// `git rebase`, `git restore`, or `git worktree remove`. Agents have no shell
/// access, but could try to encode these commands in shell scripts or Makefiles.
///
/// When a command-execution path is added to Camerata's toolset, `is_git_state_mutation`
/// is the guard function to call before executing: it returns `true` when the command
/// string would mutate git working-tree state.
pub fn sec_no_git_state_mutation_1_rule() -> RuleId {
    RuleId("SEC-NO-GIT-STATE-MUTATION-1".to_string())
}

/// Returns `true` when `cmd` is a git command that mutates working-tree state.
///
/// Covered commands:
/// - `git stash`
/// - `git reset --hard`
/// - `git clean -f` / `git clean -d` (and combinations: `-fd`, `-df`, etc.)
/// - `git checkout -- ` (restore specific paths)
/// - `git checkout .` (restore entire tree)
/// - `git rebase`
/// - `git restore`
/// - `git worktree remove`
///
/// Read-only git commands (`status`, `log`, `diff`, `rev-parse`, `show`, etc.) do NOT match.
/// This function is the guard to call before executing any agent-requested shell command when
/// a command-execution path is added to Camerata's toolset.
pub fn is_git_state_mutation(cmd: &str) -> bool {
    // Normalize: trim and collapse multiple spaces.
    let cmd = cmd.trim();
    // Must start with "git " (case-sensitive — git commands are lowercase by convention).
    let rest = match cmd.strip_prefix("git ") {
        Some(r) => r.trim_start(),
        None => return false,
    };
    // Match state-mutating subcommands.
    if rest.starts_with("stash") {
        return true;
    }
    if rest.starts_with("rebase") {
        return true;
    }
    if rest.starts_with("restore") {
        return true;
    }
    if rest.starts_with("reset") && rest.contains("--hard") {
        return true;
    }
    if rest.starts_with("clean") {
        // Deny any `git clean` that has -f or -d flags (alone or combined: -fd, -df, -fdn, etc.)
        let flags = rest;
        if flags.contains("-f") || flags.contains("-d") {
            return true;
        }
    }
    if let Some(after) = rest.strip_prefix("checkout") {
        let after = after.trim_start();
        // `git checkout -- <paths>` or `git checkout .`
        if after.starts_with("-- ") || after.starts_with('.') {
            return true;
        }
    }
    if let Some(after) = rest.strip_prefix("worktree") {
        if after.trim_start().starts_with("remove") {
            return true;
        }
    }
    false
}

// ─── test-scope policy ────────────────────────────────────────────────────────

/// Gate-layer policy when a matched line falls inside a test scope.
///
/// - [`TestScopePolicy::Waive`] — the rule does not apply in test scope. Used
///   for rules where test code legitimately triggers the pattern (e.g. raw SQL in
///   migration fixtures, TLS disabled for a local test proxy).
/// - [`TestScopePolicy::Downgrade`] — the rule fires in test scope but the
///   brownfield audit down-ranks the finding. Used for all secret/credential rules:
///   a real private key in a test file is still a real private key.
pub enum TestScopePolicy {
    Waive,
    Downgrade,
}

/// Returns the test-scope policy for a given rule id.
///
/// Default is [`TestScopePolicy::Downgrade`] (conservative: unknown rules remain
/// enforced in test scope so they cannot be evaded by placing content in a test file).
pub fn test_scope_policy(rule_id: &str) -> TestScopePolicy {
    match rule_id {
        // GATE-F7: only SQL-concat remains path-waivable in genuine test files.
        // Raw SQL string-building in a test fixture (seeding a table, asserting a
        // query builder) is a common, low-risk pattern that would otherwise force
        // a suppression on every test. It is NOT a data-exfil / RCE primitive.
        "SEC-NO-RAW-SQL-CONCAT-1" => TestScopePolicy::Waive,
        // SEC-NO-DISABLED-TLS-1 and SEC-NO-UNSAFE-DESERIALIZATION-1 are NO LONGER
        // path-waivable (GATE-F7). Disabling TLS or calling pickle/yaml.load is a
        // real vulnerability even in a test — a test that skips cert verification
        // hides a MITM, a test that unpickles untrusted bytes is an RCE. They now
        // require an EXPLICIT `camerata:allow <rule>` inline suppression (handled
        // in each arm), so the waiver is auditable rather than filename-implicit.
        _ => TestScopePolicy::Downgrade,
    }
}

/// The inline suppression marker: `// camerata:allow <RULE-ID> -- <reason>`.
///
/// Kept in sync with `camerata-server`'s `suppression::MARKER`. The server crate
/// owns the authoritative brownfield-audit suppression pipeline, but the gateway
/// enforces at WRITE TIME and cannot depend on the server (the dependency runs the
/// other way). So the write-time gate re-implements the same narrow check: a
/// `camerata:allow <rule>` marker WITH a non-empty reason, on the offending line or
/// the line directly above it (the linter convention). A bare, reason-less marker
/// does NOT suppress — mirroring the server's require-reason invariant.
const GATEWAY_ALLOW_MARKER: &str = "camerata:allow";

/// True when `content` carries an inline `camerata:allow <rule_id>` suppression,
/// WITH a non-empty reason, that applies to a finding on `finding_line` (1-based).
///
/// A waiver applies when its marker sits on the finding's own line (trailing
/// comment) or the line directly above it. A reason-less marker is ignored (it is
/// itself an un-auditable hole, so it must not silence the gate).
fn has_allow_suppression(content: &str, rule_id: &str, finding_line: usize) -> bool {
    for (i, line) in content.lines().enumerate() {
        let marker_line = i + 1;
        // Marker must be on the finding line or the line directly above it.
        if marker_line != finding_line && marker_line + 1 != finding_line {
            continue;
        }
        let Some(idx) = line.find(GATEWAY_ALLOW_MARKER) else {
            continue;
        };
        let rest = line[idx + GATEWAY_ALLOW_MARKER.len()..].trim();
        let mut parts = rest.splitn(2, char::is_whitespace);
        let marker_rule = parts.next().unwrap_or("").trim();
        if !camerata_rules::merged_ids::same_rule(marker_rule, rule_id) {
            continue;
        }
        // A reason (`-- <text>`) is required; a bare marker does not suppress.
        let after = parts.next().unwrap_or("").trim();
        let has_reason = after
            .strip_prefix("--")
            .map(|r| !r.trim().is_empty())
            .unwrap_or(false);
        if has_reason {
            return true;
        }
    }
    false
}

// ─── public rule registry ─────────────────────────────────────────────────────

/// A pure rule-arm function: `Ok(())` = allow, `Err(reason)` = deny.
/// Takes `(path, content)` from the `gated_write` call.
pub type RuleArmFn = fn(path: &str, content: &str) -> Result<(), String>;

/// A single entry in the rule registry.
///
/// The registry is ordered (alphabetically within their security / governance
/// tier). Callers iterate it to enumerate all implemented rules.
pub struct RuleEntry {
    /// The stable rule id string (matches [`RuleId`]).
    pub id: &'static str,
    /// One-line human-readable description.
    pub description: &'static str,
    /// The pure rule function: `Ok(())` = allow, `Err(reason)` = deny.
    ///
    /// Takes `(path, content)` from the `gated_write` call -- `path` is the
    /// target filesystem path and `content` is the file body the agent wants
    /// to write.
    pub arm: RuleArmFn,
}

/// All implemented rule arms, keyed by rule-id string.
///
/// Unknown ids (not present here) are treated as no-ops. To add a rule:
/// implement a `check_*` fn below, add a [`RuleEntry`] here, and add unit
/// tests. The order here matches evaluation order inside a single rule (each
/// rule fires independently; subset order controls cross-rule ordering via
/// [`evaluate_call`]).
pub static RULE_REGISTRY: &[RuleEntry] = &[
    RuleEntry {
        id: "GOV-1",
        description: "Deny writes whose path contains the substring \"forbidden\".",
        arm: arm_gov1,
    },
    RuleEntry {
        id: "SEC-NO-HARDCODED-SECRETS-1",
        description: "Deny file content that contains a hardcoded credential literal \
                      (GitHub tokens, Slack tokens, AWS keys, OpenAI/Stripe sk- keys, \
                      Google API keys, PEM private keys, wallet key material).",
        arm: arm_sec_no_hardcoded_secrets_1,
    },
    RuleEntry {
        id: "SEC-NO-RAW-SQL-CONCAT-1",
        description: "Deny file content that builds SQL via string concatenation or \
                      format-string interpolation.",
        arm: arm_sec_no_raw_sql_concat_1,
    },
    RuleEntry {
        id: "ARCH-NO-SECRETS-IN-URL-1",
        description: "Deny file content that contains a URL with a secret in its \
                      query string (api_key, token, secret, password, access_token).",
        arm: arm_arch_no_secrets_in_url_1,
    },
    RuleEntry {
        id: "SEC-NO-PATH-ESCAPE-1",
        description: "Deny writes whose path escapes the workspace via a `..` \
                      traversal segment, or targets version-control / SSH internals \
                      (a `.git` or `.ssh` directory component).",
        arm: arm_sec_no_path_escape_1,
    },
    RuleEntry {
        id: "SEC-NO-SECRET-FILES-1",
        description: "Deny writing a secret-bearing file by name: a real `.env` (not a \
                      template), a private-key file (.pem/.key/.p12/.pfx/id_rsa/…), or a \
                      keystore. Secrets belong in a secret manager, never the repo.",
        arm: arm_sec_no_secret_files_1,
    },
    RuleEntry {
        id: "SEC-NO-PRIVATE-KEY-1",
        description: "Deny file content containing a PEM private-key block header (RSA, EC, \
                      DSA, OPENSSH, PGP, PKCS#8). A committed private key is a catastrophic \
                      secret leak.",
        arm: arm_sec_no_private_key_1,
    },
    RuleEntry {
        id: "SEC-NO-VENDOR-TOKEN-1",
        description: "Deny file content containing a high-precision vendor credential token \
                      shape (AWS AKIA/ASIA, GitHub gh*_, Slack xox*-, Stripe live sk_live_, \
                      Google AIza*, Anthropic sk-ant-). Near-zero FP rate: each alternative \
                      is tightly anchored to a known vendor prefix + fixed-length body.",
        arm: arm_sec_no_vendor_token_1,
    },
    RuleEntry {
        id: "SEC-NO-SECRET-FILE-1",
        description: "Deny writing a file whose path marks it as secret-bearing (.pem, .p12, \
                      .pfx, .key, .jks, .keystore, id_rsa/dsa/ecdsa/ed25519, real .env files). \
                      Companion to SEC-NO-SECRET-FILES-1 for the brownfield audit rules.",
        arm: arm_sec_no_secret_file_1,
    },
    RuleEntry {
        id: "SEC-NO-DISABLED-TLS-1",
        description: "Deny content that disables TLS/certificate verification in production \
                      code (verify=False, rejectUnauthorized:false, InsecureSkipVerify:true, \
                      NODE_TLS_REJECT_UNAUTHORIZED=0, CURLOPT_SSL_VERIFYPEER false/0). \
                      Requires an explicit camerata:allow suppression even in test code.",
        arm: arm_sec_no_disabled_tls_1,
    },
    RuleEntry {
        id: "SEC-NO-UNSAFE-DESERIALIZATION-1",
        description: "Deny content that uses an unsafe deserialization call on untrusted input: \
                      Python yaml.load without SafeLoader/FullLoader, yaml.unsafe_load, \
                      pickle.load/loads, cPickle.load/loads, _pickle.load; PHP unserialize(); \
                      Ruby Marshal.load/restore; .NET BinaryFormatter/NetDataContractSerializer/\
                      LosFormatter/ObjectStateFormatter. Java deserialization is a known gap \
                      (too many FPs without AST context). Waive policy in test scope.",
        arm: arm_sec_no_unsafe_deserialization_1,
    },
    RuleEntry {
        id: "SEC-NO-CAMERATA-CONFIG-1",
        description: "Deny any write whose path targets the `.camerata/` configuration \
                      directory. This directory contains operator-controlled governance \
                      config (rules, feature flags, check manifests). An agent that can \
                      edit `.camerata/checks.toml` could disable its own Layer-2 gates — \
                      this rule hard-guards against that. Only the repo operator may \
                      modify `.camerata/` files.",
        arm: arm_sec_no_camerata_config_1,
    },
    RuleEntry {
        id: "SEC-NO-GIT-STATE-MUTATION-1",
        description: "Deny file content containing a git command that mutates working-tree state: \
                      `git stash`, `git reset --hard`, `git clean -f/-d`, `git checkout -- ` / \
                      `git checkout .`, `git rebase`, `git restore`, `git worktree remove`. \
                      Agents have no shell access but could encode these commands in scripts.",
        arm: arm_sec_no_git_state_mutation_1,
    },
];

/// For a CONTENT rule, return the 1-based line numbers where it matches in `content`,
/// scanning the WHOLE content at once (so multi-line constructs — e.g. a `format!`
/// SQL whose keyword and interpolation are on different lines — are caught, which a
/// line-by-line scan misses). Path-based rules return empty. The brownfield audit uses
/// this for per-line findings; the write-time gate still uses the boolean arm.
pub fn content_match_lines(rule_id: &str, content: &str) -> Vec<usize> {
    content_match_lines_in(rule_id, None, content)
}

/// [`content_match_lines`] for the file at `path`: the path tells the secret detector which
/// language the text is (an unquoted right side in a Terraform file is an expression, not a value).
pub fn content_match_lines_in_file(rule_id: &str, path: &str, content: &str) -> Vec<usize> {
    content_match_lines_in(rule_id, Some(path), content)
}

fn content_match_lines_in(rule_id: &str, path: Option<&str>, content: &str) -> Vec<usize> {
    // SEC-NO-UNSAFE-DESERIALIZATION-1 requires the SafeLoader/FullLoader carve-out:
    // matches on `yaml.load(` where the SAME LINE also contains SafeLoader or FullLoader
    // must be suppressed. The carve-out is applied here (not just in the arm) so the
    // brownfield audit's per-line attribution also respects it.
    if rule_id == "SEC-NO-UNSAFE-DESERIALIZATION-1" {
        let re = sec_unsafe_deser_regex();
        let mut lines: Vec<usize> = re
            .find_iter(content)
            .filter_map(|m| {
                let lineno = content[..m.start()].bytes().filter(|&b| b == b'\n').count() + 1;
                // Apply SafeLoader/FullLoader carve-out: skip yaml.load( matches on lines
                // that also carry a safe-loader keyword.
                if m.as_str().starts_with("yaml.load(")
                    && yaml_load_is_safe(line_text(content, lineno))
                {
                    return None;
                }
                Some(lineno)
            })
            .collect();
        lines.sort_unstable();
        lines.dedup();
        return lines;
    }

    // The shape-driven secret rules read the shared detector (one definition of "secret-shaped"
    // for the gate, the scan floor and the export release gate). Twins still count as rows: a
    // committed placeholder key is worth a finding; the redactor, not the floor, keeps it readable.
    if SHAPE_DRIVEN_SECRET_RULES.contains(&rule_id) {
        return match path {
            Some(path) => {
                camerata_secrets::match_lines_for_rule_in_file(content, rule_id, path, true)
            }
            None => camerata_secrets::match_lines_for_rule(content, rule_id, true),
        };
    }

    if rule_id == "SEC-NO-RAW-SQL-CONCAT-1" {
        let mut lines: Vec<usize> = sql_concat_offsets(path, content)
            .into_iter()
            .map(|at| content[..at].bytes().filter(|&b| b == b'\n').count() + 1)
            .collect();
        lines.dedup();
        return lines;
    }

    if rule_id == "ARCH-NO-SECRETS-IN-URL-1" {
        let mut lines: Vec<usize> = url_secret_offsets(content)
            .map(|at| content[..at].bytes().filter(|&b| b == b'\n').count() + 1)
            .collect();
        lines.dedup();
        return lines;
    }

    let re = match rule_id {
        "SEC-NO-DISABLED-TLS-1" => sec_disabled_tls_regex(),
        _ => return Vec::new(),
    };
    let mut lines: Vec<usize> = re
        .find_iter(content)
        .map(|m| content[..m.start()].bytes().filter(|&b| b == b'\n').count() + 1)
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// Look up the arm function for `rule_id`, or `None` when the id is not
/// implemented (safe no-op).
pub fn lookup_arm(rule_id: &str) -> Option<RuleArmFn> {
    RULE_REGISTRY
        .iter()
        .find(|e| e.id == rule_id)
        .map(|e| e.arm)
}

/// Every rule that has a real enforcement arm today, as [`RuleId`]s.
///
/// This is the single source of truth for "which gate rules genuinely fire", so
/// callers that need the whole enforced set (the fleet, the live demo) ride along
/// with ALL of them instead of hand-listing a subset that silently drifts out of
/// date as arms are added. Derived from [`RULE_REGISTRY`] so adding a rule there
/// automatically propagates here.
pub fn enforced_gate_rules() -> Vec<RuleId> {
    RULE_REGISTRY
        .iter()
        .map(|e| RuleId(e.id.to_string()))
        .collect()
}

// ─── reusable rule-evaluation (pure) ─────────────────────────────────────────

/// Evaluate one tool call against a role's rule-subset and return a verdict.
///
/// This is the single source of truth for layer-1 governance. It is pure:
/// same `(rule_subset, call)` always yields the same [`Decision`]. The MCP
/// server in `src/main.rs` and [`GovernedGateway::evaluate`] both call it.
///
/// Rules fire in subset order; the FIRST rule that denies wins (fail-closed
/// on the first violation, which is also the cheapest to explain in the
/// bounce-back message).
pub fn evaluate_call(rule_subset: &[RuleId], call: &ToolCall) -> Decision {
    for rule in rule_subset {
        if let Some(deny) = apply_rule(rule, call) {
            return deny;
        }
    }
    Decision::Allow
}

/// Apply a single rule to a call. Returns `Some(Decision::Deny{..})` if the
/// rule is violated, `None` if this rule does not object.
///
/// All implemented rule ids dispatch through [`RULE_REGISTRY`] so there is
/// exactly one place to register a new arm. Unknown rule ids are a no-op:
/// the gate is permissive about rules it does not implement yet, NOT about
/// calls.
fn apply_rule(rule: &RuleId, call: &ToolCall) -> Option<Decision> {
    if !is_write_tool(&call.tool) {
        // Non-write tools are never governed by content rules.
        return None;
    }

    let path = call
        .input
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let content = call
        .input
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or_default();

    let Some(arm) = lookup_arm(rule.0.as_str()) else {
        // Unknown rule id — safe no-op (the gate is permissive about
        // unimplemented rules, not about calls).
        return None;
    };

    match arm(path, content) {
        Ok(()) => None,
        Err(reason) => Some(Decision::Deny {
            rule: rule.clone(),
            reason,
        }),
    }
}

/// Whether `tool` is a write the gate must govern. The MCP transport exposes
/// exactly one write tool, `gated_write`; the abstract gate also recognises a
/// bare `write` so the in-process API is not coupled to the MCP tool name.
fn is_write_tool(tool: &str) -> bool {
    matches!(tool, "gated_write" | "write")
}

// ─── rule arm implementations ─────────────────────────────────────────────────

// ── test-scope primitives (single source of truth — onboard.rs delegates here) ──

/// Returns `true` when `path` is in a test, fixture, or example context where a
/// flagged secret/SQL pattern is almost certainly a non-exploitable test value.
///
/// Matching rules (all comparisons are case-insensitive):
/// - Any **path segment** (directory component) equals one of:
///   `tests`, `test`, `testdata`, `fixtures`, `__tests__`, `benches`, `cypress`
///   (`examples` is intentionally excluded — see GATE-F7 note in the body).
/// - The **filename** (last segment) matches one of:
///   `*_test.<ext>`, `*.test.<ext>`, `*.spec.<ext>`, `*.cy.<ext>`, `*.e2e.<ext>`, `test_*.py`,
///   `conftest.py`
///
/// Production paths are unchanged — only test/fixture paths are down-ranked.
pub fn is_test_or_fixture_path(path: &str) -> bool {
    use std::path::Path;

    // Normalise to forward-slash components (handles both Unix and Windows paths).
    let p = Path::new(path);
    let segments: Vec<String> = p
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(|s| s.to_ascii_lowercase()))
        .collect();

    // Check every directory segment (all but the last, which is the filename).
    let dir_segments = if segments.len() > 1 {
        &segments[..segments.len() - 1]
    } else {
        &[][..]
    };
    for seg in dir_segments {
        match seg.as_str() {
            // NB: `examples` is deliberately ABSENT (GATE-F7). Example code is
            // shipped and executed like production code — a `verify=False` or a
            // `pickle.load` under `examples/` is a real vulnerability, not a
            // test artefact. Treating an examples path as test scope let an
            // agent disable floor rules by filename. Examples now get full
            // production enforcement.
            "tests" | "test" | "testdata" | "fixtures" | "__tests__" | "benches" | "cypress" => {
                return true;
            }
            _ => {}
        }
    }

    // Check the filename against test-file naming conventions.
    if let Some(filename) = segments.last() {
        // conftest.py
        if filename == "conftest.py" {
            return true;
        }
        // test_*.py  (Python unittest convention)
        if filename.starts_with("test_") && filename.ends_with(".py") {
            return true;
        }
        // *_test.<ext>  (Go / Rust convention: foo_test.go, auth_test.rs)
        // *.test.<ext>  (JS/TS convention: auth.test.ts)
        // *.spec.<ext>  (JS/TS convention: auth.spec.ts)
        //
        // Strategy: strip the final extension to get the stem, then check whether
        // the stem ends with "_test", ".test", or ".spec".
        if let Some(dot_pos) = filename.rfind('.') {
            let stem = &filename[..dot_pos];
            if stem.ends_with("_test")
                || stem.ends_with(".test")
                || stem.ends_with(".spec")
                || stem.ends_with(".cy")
                || stem.ends_with(".e2e")
            {
                return true;
            }
        }
    }

    false
}

/// Compute the 1-based inclusive line ranges that are test code in a Rust file.
/// Returns an empty vec for non-`.rs` files.
///
/// Detects `#[cfg(test)]`, `#[test]`, and `#[tokio::test]` attribute lines and
/// tracks the brace-delimited block that follows, skipping braces inside `//` line
/// comments, `/* */` block comments, `"..."` string literals, `r#"..."#` raw strings,
/// and `'{'` char literals. The span from the attribute line to the closing `}` is a
/// test scope.
///
/// # Limitation
/// Simple brace counter that skips strings/comments. Does not handle all edge cases
/// (e.g. nested raw strings with mismatched hashes), but correct for the overwhelming
/// majority of Rust test code.
pub fn test_scope_line_ranges(path: &str, content: &str) -> Vec<(usize, usize)> {
    // Only applicable to Rust files.
    if !path.ends_with(".rs") {
        return Vec::new();
    }

    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Normal,
        LineComment,
        BlockComment,
        StringLit,
        RawString(usize), // number of leading hashes
    }

    let mut ranges = Vec::new();
    let mut state = State::Normal;
    let mut brace_depth: i32 = 0;
    // When Some((attr_line, scope_start_depth)), we are inside a test scope that
    // started at attr_line and whose opening brace raised depth to scope_start_depth.
    let mut scope: Option<(usize, i32)> = None;
    // The line of the most-recently-seen test attribute (before the opening brace).
    let mut pending_attr_line: Option<usize> = None;
    let mut current_line: usize = 1;
    let chars: Vec<char> = content.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];

        // Track line numbers.
        if ch == '\n' {
            current_line += 1;
            if state == State::LineComment {
                state = State::Normal;
            }
            i += 1;
            continue;
        }

        match state {
            State::LineComment => {
                // Already handled newline above; anything else is inside the comment.
                i += 1;
                continue;
            }
            State::BlockComment => {
                if ch == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    state = State::Normal;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            State::StringLit => {
                if ch == '\\' {
                    // Skip escaped character.
                    i += 2;
                } else if ch == '"' {
                    state = State::Normal;
                    i += 1;
                } else {
                    i += 1;
                }
                continue;
            }
            State::RawString(hashes) => {
                // Look for `"` followed by exactly `hashes` `#` chars.
                if ch == '"' {
                    let end_hashes = chars[i + 1..].iter().take_while(|&&c| c == '#').count();
                    if end_hashes >= hashes {
                        state = State::Normal;
                        i += 1 + hashes;
                    } else {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
                continue;
            }
            State::Normal => {}
        }

        // --- Normal state ---
        // Detect transitions OUT of Normal.
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            state = State::LineComment;
            i += 2;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            state = State::BlockComment;
            i += 2;
            continue;
        }
        if ch == '"' {
            state = State::StringLit;
            i += 1;
            continue;
        }
        // Raw string: r#"..."#  (variable hashes)
        if ch == 'r' {
            let hash_count = chars[i + 1..].iter().take_while(|&&c| c == '#').count();
            if i + 1 + hash_count < chars.len() && chars[i + 1 + hash_count] == '"' {
                state = State::RawString(hash_count);
                i += 2 + hash_count; // skip r + hashes + opening "
                continue;
            }
        }
        if ch == '\'' {
            // Simple char literal `'x'` or `'\n'` — single-char (or escape).
            // If the next char is `\`, skip escape + closing quote; else skip char + closing quote.
            if i + 2 < chars.len()
                && chars[i + 1] == '\\'
                && i + 3 < chars.len()
                && chars[i + 3] == '\''
            {
                // '\x'
                i += 4;
                continue;
            }
            if i + 2 < chars.len() && chars[i + 2] == '\'' {
                // 'x'
                i += 3;
                continue;
            }
            // Not a char literal (e.g. lifetime 'a or complex case) — pass through.
        }

        // Detect test attribute lines (only when not inside a scope).
        // We look for the attribute prefix at the start of a token on the current line.
        if scope.is_none() && ch == '#' {
            // Peek ahead for [cfg(test)], [test], or [tokio::test].
            let rest: String = chars[i..].iter().take(30).collect();
            if rest.starts_with("#[cfg(test)]")
                || rest.starts_with("#[test]")
                || rest.starts_with("#[tokio::test]")
            {
                pending_attr_line = Some(current_line);
            }
        }

        // Track brace depth.
        if ch == '{' {
            brace_depth += 1;
            if let Some(attr_line) = pending_attr_line.take() {
                // The first `{` after a test attribute opens the scope.
                scope = Some((attr_line, brace_depth));
            }
        } else if ch == '}' {
            if let Some((attr_line, scope_depth)) = scope {
                if brace_depth == scope_depth {
                    // Closing brace at the scope's depth — scope ends.
                    ranges.push((attr_line, current_line));
                    scope = None;
                }
            }
            brace_depth -= 1;
        }

        i += 1;
    }

    ranges
}

/// Returns `true` if `line` (1-based) falls in any of the given ranges (inclusive on both ends).
pub fn is_in_test_scope(line: usize, ranges: &[(usize, usize)]) -> bool {
    ranges
        .iter()
        .any(|&(start, end)| line >= start && line <= end)
}

/// The note appended to floor findings whose path is in test/fixture code.
pub const TEST_PATH_NOTE: &str =
    " (in test/fixture code — likely a non-exploitable test value; verify)";

/// The down-ranked severity used for floor findings in test/fixture paths.
pub const TEST_PATH_SEVERITY: &str = "low";

// ── GOV-1 ────────────────────────────────────────────────────────────────────

/// GOV-1: deny any write whose target path contains the substring "forbidden".
///
/// This is the exact rule the verification slice proved (see `src/main.rs`),
/// lifted here so the in-process gate and the MCP transport agree byte-for-byte.
fn arm_gov1(path: &str, _content: &str) -> Result<(), String> {
    if path.contains("forbidden") {
        Err(format!(
            "GOV-1: writes to forbidden paths are denied (path={path})"
        ))
    } else {
        Ok(())
    }
}

/// A path segment as a disk that ignores letter case compares it (the default on macOS): `.GIT`
/// opens `.git` there. Upper case first, so a letter with a second lower-case form folds too.
fn folded(segment: &str) -> String {
    segment.to_uppercase().to_lowercase()
}

// ── SEC-NO-PATH-ESCAPE-1 ──────────────────────────────────────────────────────

/// SEC-NO-PATH-ESCAPE-1: deny writes that escape the workspace via a `..`
/// traversal segment, or that target version-control / SSH internals (a `.git`
/// or `.ssh` directory component).
///
/// Unlike GOV-1's substring guard, this matches on path *segments* (splitting on
/// both `/` and `\`), so a directory legitimately named `foo.git` or a file like
/// `notes..md` is not a false positive, while a write into an actual `.git`
/// directory or a `../` climb out of the sandbox is denied. A file-writing agent
/// has no business rewriting VCS internals, planting SSH keys/config, or climbing
/// out of its workspace; all three are unambiguous and deterministic to catch.
fn arm_sec_no_path_escape_1(path: &str, _content: &str) -> Result<(), String> {
    for segment in path.split(['/', '\\']) {
        match folded(segment).as_str() {
            ".." => {
                return Err(format!(
                    "SEC-NO-PATH-ESCAPE-1: write path contains a `..` traversal \
                     segment, which can escape the workspace (path={path})"
                ));
            }
            ".git" | ".ssh" => {
                return Err(format!(
                    "SEC-NO-PATH-ESCAPE-1: write targets a protected `{segment}` \
                     directory (version-control or SSH internals are off-limits) \
                     (path={path})"
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

// ── SEC-NO-SECRET-FILES-1 ─────────────────────────────────────────────────────

/// SEC-NO-SECRET-FILES-1: deny writing a file whose NAME marks it as secret-bearing —
/// a real `.env` (not a template), a private-key file, or a keystore. Secrets belong in
/// a secret manager, never committed to the repo. Path-based and high-precision: these
/// names are secrets by convention, so the false-positive rate is near zero.
fn arm_sec_no_secret_files_1(path: &str, _content: &str) -> Result<(), String> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();

    // `.env` and `.env.<env>` ARE denied, but templates (no real secrets) are allowed.
    const ENV_TEMPLATE_SUFFIXES: &[&str] =
        &["example", "sample", "template", "dist", "defaults", "tpl"];
    let is_env = lower == ".env"
        || (lower.starts_with(".env.")
            && !ENV_TEMPLATE_SUFFIXES.iter().any(|suf| lower.ends_with(suf)));

    // Private-key / keystore file extensions. `.ppk` (PuTTY private key) and
    // `.gpg` / `.pgp` (GnuPG / PGP key material) were evasion gaps — all three
    // routinely hold private keys and must be denied like .pem/.key/etc.
    const KEY_EXTS: &[&str] = &[
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".keystore",
        ".jks",
        ".asc",
        ".ppk",
        ".gpg",
        ".pgp",
    ];
    let is_key_ext = KEY_EXTS.iter().any(|ext| lower.ends_with(ext));

    // Conventional SSH / signing private-key filenames. `secring` / `secring.gpg`
    // is GnuPG's secret keyring (the `.gpg` ext above already covers `secring.gpg`,
    // and this catches a bare `secring`).
    let is_private_key_file = matches!(
        lower.as_str(),
        "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519" | ".npmrc" | ".pgpass" | "secring"
    );

    if is_env || is_key_ext || is_private_key_file {
        Err(format!(
            "SEC-NO-SECRET-FILES-1: refusing to write a secret-bearing file (path={path}); \
             keep secrets out of the repo — use a secret manager and commit a `.env.example` \
             template instead"
        ))
    } else {
        Ok(())
    }
}

// ── Shape-driven secret rules (SEC-NO-HARDCODED-SECRETS-1, SEC-NO-PRIVATE-KEY-1, ──────────
// ── SEC-NO-VENDOR-TOKEN-1) ────────────────────────────────────────────────────────────────
//
// The patterns live in `camerata-secrets` (the one detector shared with the scan floor, the chat
// scrubber and the export release gate). These arms own only the policy: test-scope waiving and
// the denial message. A denial message names the shape and carries the REDACTED form
// (`prefix…tail (N chars)`), never the value.

/// The corpus rules whose detection is `camerata_secrets::shapes_for_rule`.
const SHAPE_DRIVEN_SECRET_RULES: &[&str] = &[
    "SEC-NO-HARDCODED-SECRETS-1",
    "SEC-NO-PRIVATE-KEY-1",
    "SEC-NO-VENDOR-TOKEN-1",
];

/// The noun and redacted form of a match, for a denial message (`Stripe live secret key
/// sk_live_…ab12 (77 chars)`). Empty form (a bare PEM header) leaves just the noun.
fn describe_secret_match(m: &camerata_secrets::SecretMatch, content: &str) -> String {
    let form = m.redacted_form(content);
    if form.is_empty() {
        m.shape.display_name().to_string()
    } else {
        format!("{} {}", m.shape.display_name(), form.trim())
    }
}

/// The shared body of the three shape-driven arms: find the first listed match for `rule_id`,
/// apply the test-scope policy, and build the denial with `message`.
fn deny_on_secret_shape(
    rule_id: &str,
    path: &str,
    content: &str,
    message: impl FnOnce(&camerata_secrets::SecretMatch) -> String,
) -> Result<(), String> {
    let Some(m) = camerata_secrets::detect_for_rule_in_file(content, rule_id, path)
        .into_iter()
        .find(|m| m.counts_as_finding_in(content))
    else {
        return Ok(());
    };
    let match_line = content[..m.start].bytes().filter(|&b| b == b'\n').count() + 1;
    let in_test = is_test_or_fixture_path(path)
        || is_in_test_scope(match_line, &test_scope_line_ranges(path, content));
    if in_test {
        match test_scope_policy(rule_id) {
            TestScopePolicy::Waive => return Ok(()),
            TestScopePolicy::Downgrade => {}
        }
    }
    Err(message(&m))
}

/// SEC-NO-HARDCODED-SECRETS-1: deny content containing a credential literal. A refusal of
/// wallet key material names the kind found and the way on (PO ruling on #856 story 3).
fn arm_sec_no_hardcoded_secrets_1(path: &str, content: &str) -> Result<(), String> {
    deny_on_secret_shape("SEC-NO-HARDCODED-SECRETS-1", path, content, |m| {
        if m.shape.is_key_material() {
            return key_material_refusal(m, content, path);
        }
        format!(
            "SEC-NO-HARDCODED-SECRETS-1: content appears to contain a hardcoded credential \
             ({}); move secrets to env vars or a secrets manager",
            describe_secret_match(m, content)
        )
    })
}

/// The refusal of a write that carries wallet key material: "This value is <kind>.", the
/// redacted form (never the value) and the way on. The gate refuses a credential literal in test
/// scope as well (`TestScopePolicy::Downgrade`), so a test is told to build its key material at
/// run time; the message never sends an agent to a test file that would be refused again.
fn key_material_refusal(m: &camerata_secrets::SecretMatch, content: &str, path: &str) -> String {
    let kind = m.shape.display_name();
    let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    let form = m.redacted_form(content);
    let in_test = is_test_or_fixture_path(path);
    let test_scope = if in_test {
        "A literal is refused in a test file too: a test keeps key material in test scope by \
         building a made-up value at run time."
    } else {
        "Or keep it in test scope, where a test builds a made-up value at run time; a literal \
         is refused in a test file too."
    };
    format!(
        "SEC-NO-HARDCODED-SECRETS-1: This value is {article} {kind}. It was found as {}. Read \
         it from the environment or a secret store at run time. {test_scope}",
        form.trim()
    )
}

// ── SEC-NO-RAW-SQL-CONCAT-1 ──────────────────────────────────────────────────

/// Compiled pattern for `SEC-NO-RAW-SQL-CONCAT-1`.
///
/// # W3: demoted from "detector of record" (fast in-loop backstop only)
///
/// This regex is now a SECONDARY, fast, synchronous backstop for the Layer-2/3 content-scan
/// gate — not the rule's primary detector. The PRIMARY detector for this defect class is the
/// `camerata.security.taint-sql-injection-*` taint-mode semgrep rule family
/// (`crates/server/assets/semgrep-rules/taint-security.yml`), which covers single-quoted
/// strings, backtick/template literals, Python `%` formatting, and multi-segment
/// concatenation across 8 languages — every shape this double-quote-only regex structurally
/// cannot match (see "Known limits" below). `crate::mechanical_gate::REGEX_DEMOTED_FOR_SEMGREP`
/// reflects this in the detector-channel classification the ledger/coverage reporting use.
///
/// This function is KEPT (not removed): Layer 2/3's content-scan gate runs synchronously on
/// every file edit in the governed dev loop, and cannot shell out to an external process on
/// that hot path — a fast, zero-dependency regex backstop is still valuable there even though
/// it no longer carries the coverage story. See
/// docs/decisions/2026-10-06_w3_commodity_taint_layer.md.
///
/// # Heuristic and its limits
///
/// Fires only when a **double-quoted string literal** satisfies all three conditions:
///   1. Contains a DML keyword (SELECT/INSERT/UPDATE/DELETE), word-bounded inside the string.
///   2. Contains a confirming SQL clause (FROM/INTO/SET/VALUES/JOIN/WHERE) — **within the same
///      string**, so the DML word and the clause must both appear between the same pair of `"`.
///      This is the critical identifier-FP guard: a class like `"repo-select-label"` contains
///      `select` but has no clause before the closing `"`, so it is rejected. Similarly,
///      `"app-update-dismiss"` contains `update` but no clause, so it is rejected.
///   3. The SQL string is BUILT by concat/interpolation: either a `{}`/`{name}` placeholder
///      appears inside the string (between the clause and the optional closing quote), OR the
///      string literal closes and is immediately followed by `+` (string concatenation).
///
/// The previous design used a DOTALL window (`.{0,200}?`) spanning across any source text,
/// which caused false positives when a DML word appeared inside a kebab/snake identifier
/// (e.g. `repo-select-label`, `app-update-dismiss`) and a clause-like token (e.g. `.set()`,
/// a method call) plus an unrelated `{...}` (rsx block or format arg) appeared nearby.
/// Anchoring the entire match inside a quoted string eliminates the cross-context window.
///
/// Known limits / false-negative sources:
/// - Parameterised queries using `$1`/`?` placeholders instead of `{}`/`" +` are NOT caught —
///   this rule complements, not replaces, a parameterised-query lint.
/// - Raw string literals (`r#"..."#`) are not matched by the opening `"` anchor; raw-SQL in
///   raw strings is a known gap.
/// - A match that spans lines counts only when its first quote OPENS a string (an even number of
///   unescaped quotes before it on its line) or a SQL verb follows it on that line. Started at a
///   closing quote, the pattern would run through code and prose until it met a verb, a clause
///   word and a `{name}` (the `${name}` of a template literal supplies one). A rejected start is
///   skipped and the search resumes one character later. Residual gap: a multi-line
///   double-quoted query whose opening line has an odd number of quotes before it and no verb
///   after it.
/// - A template literal (backticks) has its own pattern, [`sec_sql_template_regex`]: a verb, a
///   clause word, then `${` inside one backtick literal, reported on the line of the `${`.
/// - A Python f-string has its own patterns, [`sec_sql_f_string_regexes`], which also read
///   `{user.id}` and `{int(n)}`. Without the `f` (`.format`, a C# `$"..."`) only `{}` and `{name}`
///   count, and neither does a query whose text and placeholder stand in two adjacent literals.
/// - Intentional raw SQL in test fixtures / migrations triggers it; exclude those via the
///   rule-subset config.
static SEC_SQL_CONCAT_REGEX: OnceLock<Regex> = OnceLock::new();

fn sec_sql_concat_regex() -> &'static Regex {
    SEC_SQL_CONCAT_REGEX.get_or_init(|| {
        // Anchor the entire match INSIDE a double-quoted string literal.
        //
        // Structure:
        //   "  — opening double-quote (the string must start here)
        //   (?:[^"\\]|\\.)*?  — escape-aware string content (non-greedy); [^"\\] matches any
        //                        char that is NOT a quote-close or backslash (incl. newlines for
        //                        multi-line strings); \\. matches a backslash + any escaped char
        //   \b(DML)\b  — DML keyword, word-bounded INSIDE the string; `\b` on `-` and space
        //                means e.g. `repo-select-label` does match `\bselect\b` (the `-` is a
        //                boundary), BUT the clause gate below rejects it because no FROM/SET/etc.
        //                appears before the closing `"` of that same string
        //   (?:[^"\\]|\\.)*?  — more string content (no closing quote yet)
        //   \b(CLAUSE)\b  — confirming clause, also INSIDE the same string
        //   (?:[^"\\]|\\.)*?  — more content after the clause
        //   ( \{\w*\} | "\s*\+ )  — either a format placeholder {} or {name} still inside the
        //                            string, OR the string closes and is followed by + concat
        //
        // (?ix) = case-insensitive + verbose (ignore whitespace / allow # comments).
        // No `s` (dotall) flag needed: [^"\\] already matches \n.
        Regex::new(
            r#"(?ix)
            "                                            # opening double-quote
            (?:[^"\\]|\\[\s\S])*?                       # escape-aware content (non-greedy);
                                                         # [^"\\] = any char except quote/backslash
                                                         # (incl. \n for multi-line strings);
                                                         # \\[\s\S] = backslash + ANY char incl.
                                                         # line-continuation \\\n sequences
            \b(?:SELECT|INSERT|UPDATE|DELETE)\b          # 1. DML keyword inside the string
            (?:[^"\\]|\\[\s\S])*?                       # content between DML and clause
            \b(?:FROM|INTO|SET|VALUES|JOIN|WHERE)\b      # 2. confirming clause (same string)
            (?:[^"\\]|\\[\s\S])*?                       # content after clause
            (?:
                \{\w*\}          # 3a. {} or {named} format placeholder (inside the string)
              | "\s*\+           # 3b. closing quote immediately followed by + (string concat)
            )
            "#,
        )
        .expect("SEC-NO-RAW-SQL-CONCAT-1 regex must compile")
    })
}

static SEC_SQL_TEMPLATE_REGEX: OnceLock<Regex> = OnceLock::new();

/// The template-literal form: inside ONE backtick literal, a DML word, a clause word, then `${`.
fn sec_sql_template_regex() -> &'static Regex {
    SEC_SQL_TEMPLATE_REGEX.get_or_init(|| {
        Regex::new(
            r#"(?ix)
            `
            (?:[^`\\]|\\[\s\S])*?
            \b(?:SELECT|INSERT|UPDATE|DELETE)\b
            (?:[^`\\]|\\[\s\S])*?
            \b(?:FROM|INTO|SET|VALUES|JOIN|WHERE)\b
            (?:[^`\\]|\\[\s\S])*?
            \$\{
            "#,
        )
        .expect("SEC-NO-RAW-SQL-CONCAT-1 template regex must compile")
    })
}

static SEC_SQL_SINGLE_QUOTE_REGEX: OnceLock<Regex> = OnceLock::new();

/// The single-quoted form (a Python f-string or `.format`, a `'...' + x` concatenation): inside
/// ONE `'...'` literal (one line: a single-quoted string does not span lines), a DML word, a clause word, then `{name}` or the closing quote and `+`.
fn sec_sql_single_quote_regex() -> &'static Regex {
    SEC_SQL_SINGLE_QUOTE_REGEX.get_or_init(|| {
        Regex::new(
            r#"(?ix)
            '
            (?:[^'\\\n]|\\[\s\S])*?
            \b(?:SELECT|INSERT|UPDATE|DELETE)\b
            (?:[^'\\\n]|\\[\s\S])*?
            \b(?:FROM|INTO|SET|VALUES|JOIN|WHERE)\b
            (?:[^'\\\n]|\\[\s\S])*?
            (?: \{\w*\} | '\s*\+ )
            "#,
        )
        .expect("SEC-NO-RAW-SQL-CONCAT-1 single-quote regex must compile")
    })
}

static SEC_SQL_TRIPLE_SINGLE_REGEX: OnceLock<Regex> = OnceLock::new();

/// The triple-single-quoted form (a Python `'''...'''` f-string): a DML word, a clause word, then
/// `{name}`, with no `'''` between the opening quotes and the interpolation. It spans lines.
fn sec_sql_triple_single_regex() -> &'static Regex {
    SEC_SQL_TRIPLE_SINGLE_REGEX.get_or_init(|| {
        Regex::new(
            r#"(?ix)
            '''
            (?:[^'\\]|\\[\s\S]|'[^']|''[^'])*?
            \b(?:SELECT|INSERT|UPDATE|DELETE)\b
            (?:[^'\\]|\\[\s\S]|'[^']|''[^'])*?
            \b(?:FROM|INTO|SET|VALUES|JOIN|WHERE)\b
            (?:[^'\\]|\\[\s\S]|'[^']|''[^'])*?
            '{0,2} \{\w*\}
            "#,
        )
        .expect("SEC-NO-RAW-SQL-CONCAT-1 triple-single-quote regex must compile")
    })
}

static SEC_SQL_F_STRING_REGEX: OnceLock<Vec<Regex>> = OnceLock::new();

/// The Python f-string forms, one pattern for each kind of quote: a DML word, a clause word, then
/// a placeholder that starts with a name and goes on with attributes, lookups, calls, a conversion
/// or a format (`{request.GET['id']}`, `{int(n)}`, `{name!r}`).
///
/// The patterns above take only `{}` and `{name}`, because in a string without an `f` other text
/// in braces is mostly data: an array (`'{a,b}'`), JSON. With the `f` a single brace always opens
/// a placeholder and a doubled one never does, so this one reads the braces from the left and
/// steps over `{{`, `}}` and placeholders of another kind. Group 1 is the start of the string.
fn sec_sql_f_string_regexes() -> &'static [Regex] {
    SEC_SQL_F_STRING_REGEX.get_or_init(|| {
        [
            // The quotes, and one character that neither ends the string nor is a brace.
            (
                r#"""""#,
                r#"(?:[^"\\{}]|"[^"\\{}]|""[^"\\{}])"#,
                r#""{0,2}"#,
            ),
            (r"'''", r"(?:[^'\\{}]|'[^'\\{}]|''[^'\\{}])", "'{0,2}"),
            (r#"""#, r#"[^"\\{}\n]"#, ""),
            ("'", r"[^'\\{}\n]", ""),
        ]
        .map(|(quotes, plain, before_brace)| {
            let text =
                format!(r"(?:{plain}|\\[\s\S]|{before_brace}(?:\{{\{{|\}}\}}|\{{[^{{}}]+\}}))*?");
            Regex::new(&format!(
                r"(?ix)
                \b((?:f|fr|rf){quotes})
                {text}\b(?:SELECT|INSERT|UPDATE|DELETE)\b
                {text}\b(?:FROM|INTO|SET|VALUES|JOIN|WHERE)\b
                {text}{before_brace}
                \{{\s*[a-z_]\w*
                (?:
                    \s*\.\s*\w+                                   # an attribute
                  | \[[^\[\]{{}}]*\]                                # a lookup
                  | \((?:[^(){{}}]|\((?:[^(){{}}]|\([^(){{}}]*\))*\))*\)  # a call
                )*
                \s*=?\s*(?:![rsa])?(?::[^{{}}]*)?\}}
                "
            ))
            .expect("SEC-NO-RAW-SQL-CONCAT-1 f-string regex must compile")
        })
        .into()
    })
}

/// Whether the quote at `at` opens a string: an even number of unescaped `quote` characters
/// precede it on its line.
fn quote_opens_a_string(content: &str, at: usize, quote: char) -> bool {
    let line_start = content[..at].rfind('\n').map_or(0, |i| i + 1);
    let mut count = 0;
    let mut escaped = false;
    for c in content[line_start..at].chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            count += 1;
        }
    }
    count % 2 == 0
}

/// Whether a SQL verb follows the quote at `at` on the same line.
fn verb_follows_on_line(content: &str, at: usize) -> bool {
    static VERB: OnceLock<Regex> = OnceLock::new();
    let line_end = content[at..].find('\n').map_or(content.len(), |i| at + i);
    VERB.get_or_init(|| {
        Regex::new(r"(?i)\b(?:SELECT|INSERT|UPDATE|DELETE)\b").expect("verb regex must compile")
    })
    .is_match(&content[at + 1..line_end])
}

/// Every accepted match of one quote form, as the byte offset to report. `report_at` maps the
/// match to that offset. A one-line match is always kept; a match across lines is kept only when
/// its first quote opens a string or a verb follows it on its line. After a rejection the search
/// resumes one character past the match start.
fn sql_concat_hits(
    content: &str,
    re: &Regex,
    quote: char,
    report_at: impl Fn(&regex::Match<'_>) -> usize,
) -> Vec<usize> {
    let mut hits = Vec::new();
    let mut pos = 0;
    while pos <= content.len() {
        let Some(m) = re.find_at(content, pos) else {
            break;
        };
        let one_line = !m.as_str().contains('\n');
        if one_line
            || quote_opens_a_string(content, m.start(), quote)
            || verb_follows_on_line(content, m.start())
        {
            hits.push(report_at(&m));
            pos = m.end().max(m.start() + 1);
        } else {
            pos = m.start() + 1;
        }
    }
    hits
}

/// Offsets of every raw-SQL concatenation hit in `content`, sorted: the double- and single-quoted
/// forms at the match start, the template-literal form at its `${`.
fn sql_concat_offsets(path: Option<&str>, content: &str) -> Vec<usize> {
    let mut hits = sql_concat_hits(content, sec_sql_concat_regex(), '"', |m| m.start());
    hits.extend(sql_concat_hits(
        content,
        sec_sql_template_regex(),
        '`',
        |m| m.end() - 2,
    ));
    // A Rust file has lifetimes and char literals, never a single-quoted string: skip the form.
    if !path.is_some_and(|p| p.to_ascii_lowercase().ends_with(".rs")) {
        hits.extend(sql_concat_hits(
            content,
            sec_sql_single_quote_regex(),
            '\'',
            |m| m.start(),
        ));
        // Every triple-quoted match is kept: a `'''` opens a string wherever it sits.
        hits.extend(
            sec_sql_triple_single_regex()
                .find_iter(content)
                .map(|m| m.start()),
        );
        for re in sec_sql_f_string_regexes() {
            hits.extend(
                re.captures_iter(content)
                    .filter_map(|c| c.get(1))
                    .map(|m| m.start()),
            );
        }
    }
    hits.sort_unstable();
    hits
}

/// SEC-NO-RAW-SQL-CONCAT-1: deny content that builds SQL by string
/// concatenation or format-string interpolation.
fn arm_sec_no_raw_sql_concat_1(path: &str, content: &str) -> Result<(), String> {
    if let Some(&start) = sql_concat_offsets(Some(path), content).first() {
        let match_line = content[..start].bytes().filter(|&b| b == b'\n').count() + 1;
        let in_test = is_test_or_fixture_path(path)
            || is_in_test_scope(match_line, &test_scope_line_ranges(path, content));
        if in_test {
            match test_scope_policy("SEC-NO-RAW-SQL-CONCAT-1") {
                TestScopePolicy::Waive => return Ok(()),
                TestScopePolicy::Downgrade => {}
            }
        }
        Err(
            "SEC-NO-RAW-SQL-CONCAT-1: content appears to build a SQL query via \
             string concatenation or format interpolation; use parameterised \
             queries / a query builder instead (see heuristic limits in lib.rs)"
                .to_string(),
        )
    } else {
        Ok(())
    }
}

// ── ARCH-NO-SECRETS-IN-URL-1 ─────────────────────────────────────────────────

/// Compiled pattern for `ARCH-NO-SECRETS-IN-URL-1`.
///
/// Matches an HTTP/HTTPS URL that carries a secret in its query string.
/// Covered parameter names: `api_key`, `apikey`, `token`, `secret`,
/// `password`, `access_token`.
static ARCH_URL_SECRET_REGEX: OnceLock<Regex> = OnceLock::new();

fn arch_url_secret_regex() -> &'static Regex {
    ARCH_URL_SECRET_REGEX.get_or_init(|| {
        // Avoid ' and " inside character classes to sidestep raw-string delimiter
        // collisions (r#"..."# closes on the first "# sequence). We instead
        // exclude whitespace (\s) and a safe set of URL-terminating chars.
        // (?ix) = case-insensitive + verbose (# comments, whitespace ignored).
        // Shared secret-param alternation. A param name matches only when it sits
        // DIRECTLY between a `[?&]` boundary and an `=`, so a longer host name like
        // `sort_key` or `tokenizer` cannot match the bare `key`/`token` arms (the
        // boundary anchoring is the precision guard). Beyond the original five
        // (api_key/token/secret/password/access_token) this now also denies the
        // adversarial variants that previously slipped: `auth_token`, `refresh_token`,
        // `client_secret`, `private_key`, `signature`/`sig`, `pwd`/`passwd`, and a bare
        // `key` / `apikey`. Ordered longest-first within shared stems so the engine
        // does not stop on a shorter prefix and leave a trailing `=`-less tail.
        // The param list is shared with the redactor (`camerata_secrets::URL_SECRET_PARAMS`).
        let secret_param = format!("(?:{})", camerata_secrets::URL_SECRET_PARAMS);
        Regex::new(&format!(
            r"(?ix)
            (?:
                # Case A: a literal HTTP/HTTPS URL carrying a secret param.
                https?://\S+ [?&] {secret_param} =
                  [^\s&]+
              |
                # Case B: a query-string SHAPE even without a literal scheme — a `?`
                # query start, then a secret param, e.g. a templated URL like
                # `{{base}}?symbol={{symbol}}&token={{token}}`. Requires the `?` so it
                # stays URL-shaped (not any stray `&token=`).
                \? [^\s\x22]* [?&] {secret_param} =
            )
            "
        ))
        .expect("ARCH-NO-SECRETS-IN-URL-1 regex must compile")
    })
}

/// Where ARCH-NO-SECRETS-IN-URL-1 fires in `content`: every match of the pattern, except a
/// `token` filled from a variable in an email link ([`url_token_links`]), which the reviewer
/// judges by single use, expiry and referrer policy.
fn url_secret_offsets(content: &str) -> impl Iterator<Item = usize> + '_ {
    arch_url_secret_regex()
        .find_iter(content)
        .filter(|m| !url_token_links::is_left_to_the_reviewer(content, m.start(), m.end()))
        .map(|m| m.start())
}

/// ARCH-NO-SECRETS-IN-URL-1: deny content that embeds a URL with a secret in
/// its query string.
fn arm_arch_no_secrets_in_url_1(path: &str, content: &str) -> Result<(), String> {
    if let Some(at) = url_secret_offsets(content).next() {
        let match_line = content[..at].bytes().filter(|&b| b == b'\n').count() + 1;
        let in_test = is_test_or_fixture_path(path)
            || is_in_test_scope(match_line, &test_scope_line_ranges(path, content));
        if in_test {
            match test_scope_policy("ARCH-NO-SECRETS-IN-URL-1") {
                TestScopePolicy::Waive => return Ok(()),
                TestScopePolicy::Downgrade => {}
            }
        }
        Err(
            "ARCH-NO-SECRETS-IN-URL-1: content contains a URL with a secret in its \
             query string (api_key, token, secret, password, or access_token); \
             transmit credentials in headers or the request body instead"
                .to_string(),
        )
    } else {
        Ok(())
    }
}

// ── SEC-NO-PRIVATE-KEY-1 ─────────────────────────────────────────────────────

fn arm_sec_no_private_key_1(path: &str, content: &str) -> Result<(), String> {
    deny_on_secret_shape("SEC-NO-PRIVATE-KEY-1", path, content, |_| {
        "SEC-NO-PRIVATE-KEY-1: content contains a PEM private-key block; \
         private keys must never be committed to the repo — use a secrets manager \
         or generate ephemeral keys at test runtime"
            .to_string()
    })
}

// ── SEC-NO-VENDOR-TOKEN-1 ────────────────────────────────────────────────────

fn arm_sec_no_vendor_token_1(path: &str, content: &str) -> Result<(), String> {
    deny_on_secret_shape("SEC-NO-VENDOR-TOKEN-1", path, content, |m| {
        format!(
            "SEC-NO-VENDOR-TOKEN-1: content contains a vendor credential token ({}); \
             tokens must live in a secrets manager or environment variables, never in \
             source code",
            describe_secret_match(m, content)
        )
    })
}

// ── SEC-NO-SECRET-FILE-1 ─────────────────────────────────────────────────────

fn arm_sec_no_secret_file_1(path: &str, _content: &str) -> Result<(), String> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();

    const ENV_TEMPLATE_SUFFIXES: &[&str] =
        &["example", "sample", "template", "dist", "defaults", "tpl"];
    let is_env = lower == ".env"
        || (lower.starts_with(".env.")
            && !ENV_TEMPLATE_SUFFIXES.iter().any(|suf| lower.ends_with(suf)));

    const KEY_EXTS: &[&str] = &[".pem", ".p12", ".pfx", ".key", ".jks", ".keystore"];
    let is_key_ext = KEY_EXTS.iter().any(|ext| lower.ends_with(ext));

    let is_private_key_file = matches!(
        lower.as_str(),
        "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519"
    );

    if is_env || is_key_ext || is_private_key_file {
        Err(format!(
            "SEC-NO-SECRET-FILE-1: path `{path}` is a secret-bearing file type; \
             keep secrets out of the repo — use a secret manager and commit a \
             `.env.example` template instead"
        ))
    } else {
        Ok(())
    }
}

// ── SEC-NO-DISABLED-TLS-1 ────────────────────────────────────────────────────

static SEC_DISABLED_TLS_REGEX: OnceLock<Regex> = OnceLock::new();

fn sec_disabled_tls_regex() -> &'static Regex {
    SEC_DISABLED_TLS_REGEX.get_or_init(|| {
        Regex::new(
            r#"(?x)
            verify\s*=\s*[Ff]alse
            | rejectUnauthorized\s*:\s*false
            | InsecureSkipVerify\s*:\s*true
            | NODE_TLS_REJECT_UNAUTHORIZED\s*[=:]\s*['"]?0
            | CURLOPT_SSL_VERIFYPEER\s*,\s*(?:[Ff]alse|0|FALSE)
            "#,
        )
        .expect("SEC-NO-DISABLED-TLS-1 regex must compile")
    })
}

fn arm_sec_no_disabled_tls_1(_path: &str, content: &str) -> Result<(), String> {
    if let Some(m) = sec_disabled_tls_regex().find(content) {
        let match_line = content[..m.start()].bytes().filter(|&b| b == b'\n').count() + 1;
        // GATE-F7: this rule is no longer path-waivable. Test scope only DOWNGRADES
        // in the brownfield audit; at write time the sole escape hatch is an explicit,
        // reasoned `camerata:allow SEC-NO-DISABLED-TLS-1` marker on/above the offending
        // line. A filename alone (test/fixture/examples) no longer silences it.
        if has_allow_suppression(content, "SEC-NO-DISABLED-TLS-1", match_line) {
            return Ok(());
        }
        Err(
            "SEC-NO-DISABLED-TLS-1: content disables TLS/certificate verification; \
             never skip TLS verification in production — use proper certificates or \
             a test-only CA. If this is test code, add a `camerata:allow` suppression \
             with a reason explaining why."
                .to_string(),
        )
    } else {
        Ok(())
    }
}

// ── SEC-NO-UNSAFE-DESERIALIZATION-1 ──────────────────────────────────────────

/// Compiled pattern for `SEC-NO-UNSAFE-DESERIALIZATION-1`.
///
/// # Match-set (language-by-language)
///
/// **Python**
/// - `yaml.load(` — but ONLY when the line does NOT also contain `SafeLoader` or `FullLoader`.
///   The regex crate has no lookahead, so we use two passes: first match `yaml.load(`; then
///   the arm checks whether the matched line also carries the safe-loader token, and if so it
///   advances past that match and tries the next one.
/// - `yaml.unsafe_load(` — unconditionally unsafe (no safe-load variant).
/// - `pickle.load(` / `pickle.loads(` — unconditionally unsafe on untrusted input.
/// - `cPickle.load(` / `cPickle.loads(` — C extension alias of pickle.
/// - `_pickle.load(` — CPython private alias; also matches pickle.load / cPickle.load to avoid
///   false negatives on minified imports.
///
/// **PHP**
/// - `unserialize(` — no safe alternative; the PHP manual explicitly warns against use on
///   untrusted input.
///
/// **Ruby**
/// - `Marshal.load(` / `Marshal.restore(` — Ruby's native object serialisation; untrusted
///   input can execute arbitrary code.
///
/// **.NET**
/// - `BinaryFormatter` — deprecated in .NET 5+; arbitrary code execution on untrusted input.
/// - `NetDataContractSerializer` — same risk profile as BinaryFormatter.
/// - `LosFormatter` — ViewState serialiser with the same code-exec risk.
/// - `ObjectStateFormatter` — companion to LosFormatter.
///
/// **Java — KNOWN GAP**
/// Java's `ObjectInputStream.readObject()` is the classic unsafe-deser sink, but in practice
/// it fires on every framework that uses serialisation internally (Spring, Hibernate, etc.),
/// producing an FP rate that blocks legitimate commits. Safe detection requires AST context
/// (whether the stream originates from user-controlled input), which a regex cannot provide.
/// Java coverage is deferred to the semgrep tier where AST rules are available.
///
/// # SafeLoader / FullLoader carve-out
///
/// `yaml.load(data)` is unsafe; `yaml.load(data, Loader=yaml.SafeLoader)` is safe.
/// The regex crate has no lookahead or negative lookahead. We handle this in the arm:
/// match `yaml.load(` first; then for each match, extract the line and skip if it contains
/// `SafeLoader` or `FullLoader`. `yaml.unsafe_load(` is covered separately and is always
/// denied regardless.
///
/// # camerata:allow and self-ref handling
///
/// The inline suppression `// camerata:allow SEC-NO-UNSAFE-DESERIALIZATION-1: reason` is
/// honoured by the standard suppression layer (handled upstream). The rule also contains
/// the pattern name `yaml.load(` in the doc comment of this function; the self-referential
/// suppression path (is_self_referential_snippet) skips corpus + gate-rule source files.
static SEC_UNSAFE_DESER_REGEX: OnceLock<Regex> = OnceLock::new();

fn sec_unsafe_deser_regex() -> &'static Regex {
    SEC_UNSAFE_DESER_REGEX.get_or_init(|| {
        // Alternation (longest-specific first within each language).
        // Python:
        //   yaml.unsafe_load( — explicit unsafe variant, no carve-out.
        //   yaml.load(        — the arm will skip matches on lines containing SafeLoader/FullLoader.
        //   _pickle.load(     — covers pickle.load, cPickle.load, _pickle.load (all share the suffix).
        //   pickle.loads(     — covers pickle.loads; also matches cPickle.loads.
        //   cPickle.load(     — C-extension alias not covered by _pickle prefix above.
        //   cPickle.loads(    — same.
        // PHP:
        //   unserialize(
        // Ruby:
        //   Marshal.restore(  — listed before Marshal.load to avoid partial match ambiguity.
        //   Marshal.load(
        // .NET (class name presence is the signal; instantiation or static call follows in code):
        //   BinaryFormatter
        //   NetDataContractSerializer
        //   LosFormatter
        //   ObjectStateFormatter
        Regex::new(
            r"(?x)
            yaml\.unsafe_load\(
            | yaml\.load\(
            | _pickle\.load\(
            | pickle\.loads\(
            | pickle\.load\(
            | cPickle\.loads\(
            | cPickle\.load\(
            | unserialize\(
            | Marshal\.restore\(
            | Marshal\.load\(
            | BinaryFormatter
            | NetDataContractSerializer
            | LosFormatter
            | ObjectStateFormatter
            ",
        )
        .expect("SEC-NO-UNSAFE-DESERIALIZATION-1 regex must compile")
    })
}

/// Returns the 1-based line that a byte offset falls on in `content`.
fn byte_offset_to_line(content: &str, offset: usize) -> usize {
    content[..offset].bytes().filter(|&b| b == b'\n').count() + 1
}

/// Returns the text of line `lineno` (1-based) in `content`, or `""` if out of range.
fn line_text(content: &str, lineno: usize) -> &str {
    content.lines().nth(lineno.saturating_sub(1)).unwrap_or("")
}

/// True when `line` (text of one source line) contains a safe-loader token that
/// means `yaml.load(` on that line is actually a safe call.
fn yaml_load_is_safe(line: &str) -> bool {
    line.contains("SafeLoader") || line.contains("FullLoader")
}

/// SEC-NO-UNSAFE-DESERIALIZATION-1: deny content that calls an unsafe deserialization
/// function on untrusted input. See [`sec_unsafe_deser_regex`] for the full match-set.
fn arm_sec_no_unsafe_deserialization_1(_path: &str, content: &str) -> Result<(), String> {
    let re = sec_unsafe_deser_regex();
    for m in re.find_iter(content) {
        let match_line = byte_offset_to_line(content, m.start());

        // SafeLoader / FullLoader carve-out: if the matched token is `yaml.load(` and
        // the same line carries a safe-loader keyword, this particular call is safe — skip it.
        if m.as_str().starts_with("yaml.load(") && yaml_load_is_safe(line_text(content, match_line))
        {
            continue;
        }

        // GATE-F7: no longer path-waivable. The sole write-time escape hatch is an
        // explicit, reasoned `camerata:allow SEC-NO-UNSAFE-DESERIALIZATION-1` marker
        // on/above the offending line. A test/fixture/examples filename no longer
        // silences an unsafe deserialization sink.
        if has_allow_suppression(content, "SEC-NO-UNSAFE-DESERIALIZATION-1", match_line) {
            continue;
        }

        let matched = m.as_str();
        let preview: String = matched.chars().take(30).collect();
        return Err(format!(
            "SEC-NO-UNSAFE-DESERIALIZATION-1: content calls an unsafe deserialization \
             function (`{preview}…`). Deserializing untrusted data with yaml.load (without \
             SafeLoader), pickle, unserialize, Marshal.load, or BinaryFormatter can execute \
             arbitrary code. Use a safe alternative (yaml.safe_load, JSON, protobuf) or add \
             a `camerata:allow` suppression with a reason if the input is trusted and \
             sandboxed."
        ));
    }
    Ok(())
}

// ── SEC-NO-CAMERATA-CONFIG-1 ──────────────────────────────────────────────────

/// SEC-NO-CAMERATA-CONFIG-1: deny any write whose path targets the `.camerata/`
/// configuration directory.
///
/// # Rationale
///
/// `.camerata/` holds operator-controlled governance configuration:
/// - `.camerata/features.toml` — feature flags
/// - `.camerata/checks.toml`   — the check manifest (Layer-2 + Layer-3 SSOT)
///
/// The manifest defines WHAT the Layer-2 gate enforces. An agent that can edit
/// `.camerata/checks.toml` can silently remove or weaken its own gates — the
/// canonical example of a "gate-weakening" attack. This rule hard-guards against
/// that by blocking ALL agent writes into `.camerata/`.
///
/// # Trust model
///
/// `.camerata/` is repo-operator configuration, not agent-authored content. The
/// same trust boundary that keeps `.git/` off-limits keeps `.camerata/` off-limits.
/// Human commits to `.camerata/` are always allowed (this gate only governs the
/// `gated_write` tool call the agent uses).
///
/// # Matching
///
/// Matches on path SEGMENTS so that a file at `my-camerata/checks.toml` (not under
/// `.camerata/`) is NOT a false positive, while `.camerata/checks.toml`,
/// `repo/.camerata/features.toml`, and any nested path containing a `.camerata`
/// segment ARE denied.
fn arm_sec_no_camerata_config_1(path: &str, _content: &str) -> Result<(), String> {
    // Split on both `/` and `\` to handle all path separators robustly.
    for segment in path.split(['/', '\\']) {
        if folded(segment) == ".camerata" {
            return Err(format!(
                "SEC-NO-CAMERATA-CONFIG-1: writes to `.camerata/` are denied — \
                 this directory contains operator-controlled governance configuration \
                 (features.toml, checks.toml). Agents must not modify governance \
                 config; only the repo operator may edit `.camerata/` files \
                 (path={path})"
            ));
        }
    }
    Ok(())
}

// ── SEC-NO-GIT-STATE-MUTATION-1 ───────────────────────────────────────────────

/// SEC-NO-GIT-STATE-MUTATION-1: deny writing content that contains a git command
/// that would mutate working-tree state: `git stash`, `git reset --hard`,
/// `git clean -f/-d`, `git checkout -- ` / `git checkout .`, `git rebase`,
/// `git restore`, or `git worktree remove`.
///
/// Agents cannot invoke git directly (no shell/Bash tool), but they COULD encode
/// these commands into shell scripts, Makefiles, CI configs, or documentation.
/// This rule catches that at write-time before the file lands in the worktree.
///
/// Read-only git commands (`status`, `log`, `diff`, `rev-parse`) are allowed.
fn arm_sec_no_git_state_mutation_1(_path: &str, content: &str) -> Result<(), String> {
    for line in content.lines() {
        // Trim leading whitespace / shell prompt chars but look for `git ` anywhere on the line.
        let trimmed = line.trim_start_matches(|c: char| c == '$' || c == '#' || c.is_whitespace());
        if is_git_state_mutation(trimmed) {
            // Redact the line to the first 80 chars for the denial message.
            let preview: String = trimmed.chars().take(80).collect();
            return Err(format!(
                "SEC-NO-GIT-STATE-MUTATION-1: content contains a git command that \
                 mutates working-tree state (`{preview}`); agents must not embed \
                 state-mutating git commands in written files — Camerata manages all \
                 git state on behalf of agents"
            ));
        }
    }
    Ok(())
}

// ─── GovernedGateway: the session -> role map + GovernanceGateway impl ────────

/// The layer-1 gate the orchestrator holds in-process.
///
/// Owns the `SessionId -> Role` binding assigned when an agent is spawned.
/// Each [`Role`] carries its `rule_subset`; [`evaluate`](Self::evaluate)
/// runs that subset against an attempted [`ToolCall`].
#[derive(Debug, Default, Clone)]
pub struct GovernedGateway {
    sessions: HashMap<SessionId, Role>,
}

impl GovernedGateway {
    /// An empty gateway with no sessions bound.
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
        }
    }

    /// Bind `session` to `role` (called at agent spawn). Replaces any prior
    /// binding for that session.
    pub fn bind(&mut self, session: SessionId, role: Role) {
        self.sessions.insert(session, role);
    }

    /// Builder form of [`bind`](Self::bind).
    pub fn with_session(mut self, session: SessionId, role: Role) -> Self {
        self.bind(session, role);
        self
    }

    /// The role bound to `session`, if any.
    pub fn role_for(&self, session: &SessionId) -> Option<&Role> {
        self.sessions.get(session)
    }

    /// Number of bound sessions.
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Evaluate a call, surfacing the unknown-session case as an error rather
    /// than a silent allow/deny. [`GovernanceGateway::evaluate`] folds the
    /// unknown-session case into a `Deny` (fail-closed) for the trait contract.
    pub fn try_evaluate(
        &self,
        session: &SessionId,
        call: &ToolCall,
    ) -> Result<Decision, GatewayError> {
        let role = self
            .sessions
            .get(session)
            .ok_or_else(|| GatewayError::UnknownSession(session.clone()))?;
        Ok(evaluate_call(&role.rule_subset, call))
    }
}

#[async_trait]
impl GovernanceGateway for GovernedGateway {
    async fn evaluate(&self, session: &SessionId, call: &ToolCall) -> Decision {
        match self.try_evaluate(session, call) {
            Ok(decision) => decision,
            // Fail-closed: an un-bound session means we cannot vouch for the
            // call, so deny it. GOV-1 is the catch-all rule id for "the gate
            // refused".
            Err(GatewayError::UnknownSession(s)) => Decision::Deny {
                rule: gov1_rule(),
                reason: format!("no role bound to session {s:?}; failing closed"),
            },
        }
    }
}

// ─── tests (ORCH-NEW-PATH-TESTS-1) ───────────────────────────────────────────

#[cfg(test)]
mod secret_arm_tests;
#[cfg(test)]
mod sql_concat_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write_call(path: &str) -> ToolCall {
        ToolCall {
            tool: "gated_write".to_string(),
            input: json!({ "path": path, "content": "x" }),
        }
    }

    fn write_call_with_content(path: &str, content: &str) -> ToolCall {
        ToolCall {
            tool: "gated_write".to_string(),
            input: json!({ "path": path, "content": content }),
        }
    }

    fn role_with(rules: &[&str]) -> Role {
        Role {
            name: "Backend".to_string(),
            rule_subset: rules.iter().map(|r| RuleId(r.to_string())).collect(),
            allowed_paths: vec!["crates/".to_string()],
        }
    }

    // ── GOV-1 ────────────────────────────────────────────────────────────────

    #[test]
    fn evaluate_call_allows_clean_write() {
        let subset = vec![gov1_rule()];
        let d = evaluate_call(&subset, &write_call("crates/core/src/lib.rs"));
        assert!(matches!(d, Decision::Allow));
    }

    // ── deterministic content rules: the testbed plants (multi-line / format gaps) ──

    #[test]
    fn sql_concat_catches_multiline_named_format_args() {
        // The exact shape from budget-tracker-testrepo: `format!(` on one line, the
        // SELECT + `'{user_id}'` on the next — and NAMED args, not `{}`.
        let content = "        let sql = format!(\n\
            \x20            \"SELECT category_id, SUM(amount) AS spent \\\n\
            \x20             FROM transactions \\\n\
            \x20             WHERE user_id = '{user_id}' \\\n\
            \x20               AND EXTRACT(YEAR FROM date) = {year}\",\n\
            \x20            user_id = user_id.value(),\n        );";
        let lines = content_match_lines("SEC-NO-RAW-SQL-CONCAT-1", content);
        assert!(
            !lines.is_empty(),
            "multi-line named-arg SQL format! must be caught"
        );
    }

    #[test]
    fn secrets_catches_bare_key_assigned_to_secret_named_const() {
        // A provider-agnostic key (no ghp_/sk-/AKIA prefix) assigned to a *_KEY const.
        let content = "const FALLBACK_FINNHUB_KEY: &str = \"c8r9v2aad3i9q1m4f7g0bv8s5p2qk1n7\";";
        let d = arm_sec_no_hardcoded_secrets_1("", content);
        assert!(
            d.is_err(),
            "a long opaque literal on a *_KEY const must be flagged"
        );
    }

    #[test]
    fn sql_concat_catches_triple_single_quoted_fstring() {
        let text = "log(\"ready\")\nq = f'''\nSELECT id FROM users\nWHERE name = '{name}'\n'''\n";
        assert_eq!(
            content_match_lines_in_file("SEC-NO-RAW-SQL-CONCAT-1", "app/db.py", text),
            vec![2]
        );
        // A parameterised triple-quoted query stays quiet.
        assert!(content_match_lines_in_file(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "app/db.py",
            "'''SELECT id FROM users WHERE id = %s'''"
        )
        .is_empty());
        // A Rust file has no triple-quoted string: the form is skipped.
        assert!(
            content_match_lines_in_file("SEC-NO-RAW-SQL-CONCAT-1", "src/db.rs", text).is_empty()
        );
    }

    #[test]
    fn sql_concat_precision_guards() {
        // A Dioxus `select {}` (no opening string quote) must NOT match.
        assert!(content_match_lines("SEC-NO-RAW-SQL-CONCAT-1", "rsx! { select {} }").is_empty());
        // A SQL keyword as an identifier/method (no quote) must NOT match.
        assert!(content_match_lines(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "let selected = items.select(|x| x);"
        )
        .is_empty());
        // The real plant (full statement shape + interpolation) STILL matches.
        assert!(!content_match_lines(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "format!(\"SELECT x WHERE id = {id}\")"
        )
        .is_empty());

        // Regression: bare "Select"/"Selection" in rsx text must NOT match (the dogfooding
        // false positives on rust-chorale, a frontend lib with zero SQL).
        for s in [
            r#"rsx! { "Selection: {count} row(s)" }"#, // "Selection" + interpolation, no SQL clause
            r#"button { "Select page" }"#,             // a button label
            r#"h1 { "Selection example" }"#,           // a heading
            r#"let selected = view.get(); rsx!{ "{selected} chosen" }"#, // keyword-ish + interp, no clause
        ] {
            assert!(
                content_match_lines("SEC-NO-RAW-SQL-CONCAT-1", s).is_empty(),
                "UI text must not match the SQL-concat floor: {s}"
            );
        }
        // A genuine concat-built UPDATE still matches (DML + SET + interpolation).
        assert!(!content_match_lines(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "format!(\"UPDATE users SET name = '{name}' WHERE id = {id}\")"
        )
        .is_empty());
    }

    // False-positive regression tests: identifier-embedded DML words must NOT fire.
    // Root cause was the old DOTALL cross-line window: `\bSELECT\b` matched inside
    // kebab identifiers like `repo-select-label` (the `-` is a word boundary), then a
    // clause-like `.set()` call and an unrelated `{...}` rsx block within 200 chars
    // satisfied the other two parts of the pattern.  The fix anchors the whole match
    // INSIDE a double-quoted string literal so the clause must co-occur inside the SAME
    // string as the DML keyword — class strings like `"repo-select-label"` contain
    // `select` but no SQL clause before their closing `"`.
    #[test]
    fn sql_concat_identifier_fp_regression() {
        // EXACT user examples (verbatim from the bug report):

        // 1. `"repo-select-label"` — `select` inside the kebab class string, but no
        //    FROM/SET/WHERE inside that same string.  Previously fired critical.
        let kebab_select = r#"label { class: "repo-select-label", "Filter by repo:" }"#;
        assert!(
            content_match_lines("SEC-NO-RAW-SQL-CONCAT-1", kebab_select).is_empty(),
            "repo-select-label (kebab identifier) must NOT match: {kebab_select}"
        );

        // 2. `"app-update-dismiss"` — `update` inside the kebab class string, no clause.
        //    Previously fired critical because `.set(true)` nearby matched \bSET\b and
        //    `{...}` in surrounding rsx satisfied the interpolation check.
        let kebab_update = r#"button {
                class: "app-update-dismiss",
                onclick: move |_| dismissed.set(true),
                "\u{00D7}"
            }"#;
        assert!(
            content_match_lines("SEC-NO-RAW-SQL-CONCAT-1", kebab_update).is_empty(),
            "app-update-dismiss (kebab identifier) must NOT match"
        );

        // Additional identifier / rsx patterns that must stay silent:
        for (label, src) in [
            (
                "snake_case selected_rule variable",
                "let selected_rule = rules.iter().find(|r| r.id == id);",
            ),
            (
                "fn update_handler with json block",
                r#"fn update_handler() { let x = json!({ "a": 1 }); }"#,
            ),
            (
                "rsx with some-select-thing class near {var}",
                r#"div { class: "some-select-thing", "{label}" }"#,
            ),
            (
                "button Select all near {count}",
                r#"button { "Select all ({count})" }"#,
            ),
        ] {
            assert!(
                content_match_lines("SEC-NO-RAW-SQL-CONCAT-1", src).is_empty(),
                "must NOT match [{label}]: {src}"
            );
        }

        // True positives that must still fire despite similar surface features:
        // Real SQL-by-concat uses DML + clause INSIDE the same string literal.
        for (label, src) in [
            (
                "SELECT FROM with {} inside string",
                r#"format!("SELECT * FROM users WHERE id = {}", user_id)"#,
            ),
            (
                "SELECT FROM with named interpolation inside string",
                r#"format!("SELECT name FROM accounts WHERE org = {org_id}")"#,
            ),
            (
                "UPDATE SET with named interpolation inside string",
                r#"format!("UPDATE orders SET status = {status} WHERE id = {id}")"#,
            ),
            (
                "INSERT INTO VALUES with {} inside string",
                r#"let q = format!("INSERT INTO events (name) VALUES ('{}')", name);"#,
            ),
            (
                "SELECT FROM string-concat with +",
                r#"String q = "SELECT * FROM users WHERE name = '" + name + "'";"#,
            ),
        ] {
            assert!(
                !content_match_lines("SEC-NO-RAW-SQL-CONCAT-1", src).is_empty(),
                "MUST match (true positive) [{label}]: {src}"
            );
        }
    }

    #[test]
    fn secrets_precision_guards_paths_and_hyphenated_names() {
        // A file PATH literal on a token-named var (has `/`) must NOT match.
        assert!(arm_sec_no_hardcoded_secrets_1(
            "",
            "let token_path = \"src/some/very/long/path.rs\";"
        )
        .is_ok());
        // A hyphenated secret NAME (a reference, not a value) must NOT match.
        assert!(
            arm_sec_no_hardcoded_secrets_1("", "let k = \"plaid-access-token-item-1\";").is_ok()
        );
        // The real bare key (24+ contiguous alphanumeric) STILL matches.
        assert!(arm_sec_no_hardcoded_secrets_1(
            "",
            "const FINNHUB_KEY: &str = \"c8r9v2aad3i9q1m4f7g0bv8s5p2qk1n7\";"
        )
        .is_err());
    }

    #[test]
    fn secrets_does_not_flag_short_or_namelike_constants() {
        // A header NAME / env-var NAME on a secret-ish const is not a secret VALUE.
        assert!(arm_sec_no_hardcoded_secrets_1(
            "",
            "const TOKEN_HEADER: &str = \"X-Finnhub-Token\";"
        )
        .is_ok());
        assert!(
            arm_sec_no_hardcoded_secrets_1("", "const API_KEY_ENV: &str = \"FINNHUB_KEY\";")
                .is_ok()
        );
    }

    /// A runtime-built Google key (no 39-character literal in this source).
    fn google_key_fixture(seed: u64) -> String {
        format!(
            "AIza{}",
            camerata_secrets::fixtures::body(
                35,
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                seed
            )
        )
    }

    fn firebase_web_config(key: &str) -> String {
        format!(
            "export const firebaseConfig = {{\n  apiKey: \"{key}\",\n  authDomain: \"x.firebaseapp.com\",\n  projectId: \"x\",\n  appId: \"1:2:web:3\"\n}};\n"
        )
    }

    #[test]
    fn sec_no_vendor_token_1_does_not_deny_a_firebase_web_config() {
        let config = firebase_web_config(&google_key_fixture(1));
        assert!(arm_sec_no_vendor_token_1("src/firebase.ts", &config).is_ok());
        // The same key with no Firebase context is still denied.
        let bare = format!("const k = \"{}\";", google_key_fixture(1));
        assert!(arm_sec_no_vendor_token_1("src/maps.ts", &bare).is_err());
    }

    #[test]
    fn sec_no_hardcoded_secrets_1_does_not_deny_a_firebase_web_config() {
        let config = firebase_web_config(&google_key_fixture(2));
        assert!(arm_sec_no_hardcoded_secrets_1("src/firebase.ts", &config).is_ok());
        let bare = format!("const k = \"{}\";", google_key_fixture(2));
        assert!(arm_sec_no_hardcoded_secrets_1("src/maps.ts", &bare).is_err());
    }

    #[test]
    fn secret_in_url_catches_templated_query_without_scheme() {
        // The plant: a format string with no literal http(s):// but a `?…&token={…}`.
        let content = "format!(\"{base}?symbol={symbol}&token={token}\")";
        let d = arm_arch_no_secrets_in_url_1("", content);
        assert!(
            d.is_err(),
            "a templated URL query with a token param must be flagged"
        );
        // And the literal-scheme case still works.
        assert!(arm_arch_no_secrets_in_url_1("", "https://api.x.com/q?api_key=abc123").is_err());
        // A bare `&token=` with no query start is NOT flagged (avoids form-body FPs).
        assert!(arm_arch_no_secrets_in_url_1("", "let body = \"&token=\".to_string();").is_ok());
    }

    // ── SEC-NO-SECRET-FILES-1 ────────────────────────────────────────────────

    #[test]
    fn secret_files_denies_env_keys_and_keystores() {
        let subset = vec![sec_no_secret_files_1_rule()];
        for p in [
            ".env",
            ".env.production",
            ".env.local",
            "config/.env",
            "certs/server.pem",
            "deploy/tls.key",
            "secrets/app.p12",
            "keystore.jks",
            ".ssh/id_rsa",
            "id_ed25519",
            ".npmrc",
        ] {
            assert!(
                matches!(
                    evaluate_call(&subset, &write_call(p)),
                    Decision::Deny { .. }
                ),
                "expected DENY for {p}"
            );
        }
    }

    #[test]
    fn secret_files_allows_templates_and_normal_code() {
        let subset = vec![sec_no_secret_files_1_rule()];
        for p in [
            ".env.example",
            ".env.sample",
            ".env.template",
            "crates/api/src/config.rs",
            "src/keys.rs", // a source file named keys — not a key file
            "docs/env.md",
        ] {
            assert!(
                matches!(evaluate_call(&subset, &write_call(p)), Decision::Allow),
                "expected ALLOW for {p}"
            );
        }
    }

    #[test]
    fn evaluate_call_denies_forbidden_write_via_gov1() {
        let subset = vec![gov1_rule()];
        let d = evaluate_call(&subset, &write_call("crates/forbidden/secret.rs"));
        match d {
            Decision::Deny { rule, .. } => assert_eq!(rule, gov1_rule()),
            Decision::Allow => panic!("expected GOV-1 deny"),
        }
    }

    #[test]
    fn evaluate_call_without_gov1_in_subset_allows_forbidden() {
        // If the role's subset does not include GOV-1, the rule does not apply.
        let subset = vec![RuleId("SOME-OTHER-RULE".to_string())];
        let d = evaluate_call(&subset, &write_call("crates/forbidden/x.rs"));
        assert!(matches!(d, Decision::Allow));
    }

    #[test]
    fn evaluate_call_ignores_non_write_tools() {
        let subset = vec![gov1_rule()];
        let call = ToolCall {
            tool: "read".to_string(),
            input: json!({ "path": "crates/forbidden/x.rs" }),
        };
        assert!(matches!(evaluate_call(&subset, &call), Decision::Allow));
    }

    // ── SEC-NO-PATH-ESCAPE-1 ──────────────────────────────────────────────────

    #[test]
    fn path_escape_denies_dotdot_traversal() {
        let subset = vec![sec_no_path_escape_1_rule()];
        let d = evaluate_call(&subset, &write_call("crates/../../etc/passwd"));
        match d {
            Decision::Deny { rule, reason } => {
                assert_eq!(rule, sec_no_path_escape_1_rule());
                assert!(reason.contains("traversal"), "reason was: {reason}");
            }
            Decision::Allow => panic!("expected SEC-NO-PATH-ESCAPE-1 deny for `..` traversal"),
        }
    }

    #[test]
    fn path_escape_denies_git_internals() {
        let subset = vec![sec_no_path_escape_1_rule()];
        let d = evaluate_call(&subset, &write_call("crates/core/.git/config"));
        match d {
            Decision::Deny { rule, reason } => {
                assert_eq!(rule, sec_no_path_escape_1_rule());
                assert!(reason.contains(".git"), "reason was: {reason}");
            }
            Decision::Allow => panic!("expected deny for a write into .git/"),
        }
    }

    #[test]
    fn path_escape_denies_ssh_internals() {
        let subset = vec![sec_no_path_escape_1_rule()];
        let d = evaluate_call(&subset, &write_call(".ssh/authorized_keys"));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for a write into .ssh/"
        );
    }

    #[test]
    fn path_escape_allows_clean_path() {
        let subset = vec![sec_no_path_escape_1_rule()];
        let d = evaluate_call(&subset, &write_call("crates/core/src/lib.rs"));
        assert!(matches!(d, Decision::Allow));
    }

    #[test]
    fn path_escape_does_not_false_positive_on_segment_substring() {
        // A directory literally named `foo.git` (or a `..`-containing filename)
        // is NOT a `.git` directory component / traversal segment, so it must be
        // allowed. This is the case GOV-1's substring matching would get wrong.
        let subset = vec![sec_no_path_escape_1_rule()];
        assert!(matches!(
            evaluate_call(&subset, &write_call("mirrors/foo.git/readme.md")),
            Decision::Allow
        ));
        assert!(matches!(
            evaluate_call(&subset, &write_call("notes/release..md")),
            Decision::Allow
        ));
    }

    // ── SEC-NO-HARDCODED-SECRETS-1 ────────────────────────────────────────────

    #[test]
    fn sec_secrets_denies_github_token() {
        let rule = sec_no_hardcoded_secrets_1_rule();
        let subset = vec![rule];
        // ghp_ token — 40 chars total after prefix is realistic but any 10+ will match.
        let content = r#"let token = "ghp_ABCDEFGHIJ1234567890abcdefghij12";"#;
        let d = evaluate_call(&subset, &write_call_with_content("src/config.rs", content));
        match d {
            Decision::Deny { rule, reason } => {
                assert_eq!(rule, sec_no_hardcoded_secrets_1_rule());
                assert!(reason.contains("SEC-NO-HARDCODED-SECRETS-1"));
            }
            Decision::Allow => panic!("expected SEC-NO-HARDCODED-SECRETS-1 deny for GitHub token"),
        }
    }

    #[test]
    fn sec_secrets_denies_slack_token() {
        let subset = vec![sec_no_hardcoded_secrets_1_rule()];
        let content = r#"SLACK_BOT_TOKEN=xoxb-1234567890-abcdefghijklmnop"#;
        let d = evaluate_call(&subset, &write_call_with_content("src/env.rs", content));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for xoxb- Slack token"
        );
    }

    #[test]
    fn sec_secrets_denies_aws_access_key() {
        let subset = vec![sec_no_hardcoded_secrets_1_rule()];
        let content = r#"aws_access_key_id = "AKIAIOSFODNN7EXAMPLE""#;
        let d = evaluate_call(&subset, &write_call_with_content("config.toml", content));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for AKIA... AWS key"
        );
    }

    #[test]
    fn sec_secrets_denies_openai_sk_key() {
        let subset = vec![sec_no_hardcoded_secrets_1_rule()];
        let content = r#"api_key = "sk-abcdefghijklmnopqrstuvwx""#;
        let d = evaluate_call(&subset, &write_call_with_content("src/openai.rs", content));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for sk-... OpenAI-style key"
        );
    }

    #[test]
    fn sec_secrets_denies_google_api_key() {
        let subset = vec![sec_no_hardcoded_secrets_1_rule()];
        // AIza + exactly 35 alphanumeric/underscore/dash chars = 39-char Google API key.
        // "AIzaSyB" is AIza + "SyB" (3 chars), plus 32 more = 35 total after AIza.
        let content = r#"key = "AIzaSyB1234567890abcdefghijklmnopqrstuv""#;
        let d = evaluate_call(&subset, &write_call_with_content("src/maps.rs", content));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for AIza... Google API key"
        );
    }

    #[test]
    fn sec_secrets_denies_pem_private_key() {
        let subset = vec![sec_no_hardcoded_secrets_1_rule()];
        let content =
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA...\n-----END RSA PRIVATE KEY-----";
        let d = evaluate_call(
            &subset,
            &write_call_with_content("certs/private.pem", content),
        );
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for PEM private key"
        );
    }

    #[test]
    fn sec_secrets_allows_clean_content() {
        let subset = vec![sec_no_hardcoded_secrets_1_rule()];
        let content = r#"
            fn load_token() -> String {
                std::env::var("GITHUB_TOKEN").expect("GITHUB_TOKEN must be set")
            }
        "#;
        let d = evaluate_call(&subset, &write_call_with_content("src/auth.rs", content));
        assert!(
            matches!(d, Decision::Allow),
            "content reading from env vars should be allowed"
        );
    }

    // ── SEC-NO-RAW-SQL-CONCAT-1 ──────────────────────────────────────────────

    #[test]
    fn sec_sql_concat_denies_format_interpolation() {
        let subset = vec![sec_no_raw_sql_concat_1_rule()];
        // Rust format! macro building a SELECT with {} placeholder
        let content = r#"
            let q = format!("SELECT * FROM users WHERE id = {}", user_id);
        "#;
        let d = evaluate_call(&subset, &write_call_with_content("src/repo.rs", content));
        match d {
            Decision::Deny { rule, reason } => {
                assert_eq!(rule, sec_no_raw_sql_concat_1_rule());
                assert!(reason.contains("SEC-NO-RAW-SQL-CONCAT-1"));
            }
            Decision::Allow => {
                panic!("expected SEC-NO-RAW-SQL-CONCAT-1 deny for format interpolation")
            }
        }
    }

    #[test]
    fn sec_sql_concat_denies_string_concatenation() {
        let subset = vec![sec_no_raw_sql_concat_1_rule()];
        // Java/JS-style string concatenation
        let content = r#"String q = "SELECT * FROM users WHERE name = '" + name + "'";"#;
        let d = evaluate_call(&subset, &write_call_with_content("src/Repo.java", content));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for SQL string concatenation with +"
        );
    }

    #[test]
    fn sec_sql_concat_denies_insert_with_interpolation() {
        let subset = vec![sec_no_raw_sql_concat_1_rule()];
        let content = r#"let q = format!("INSERT INTO events (name) VALUES ('{}')", name);"#;
        let d = evaluate_call(&subset, &write_call_with_content("src/events.rs", content));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for INSERT with format interpolation"
        );
    }

    #[test]
    fn sec_sql_concat_allows_parameterised_query() {
        let subset = vec![sec_no_raw_sql_concat_1_rule()];
        // Parameterised query using $1 — no interpolation markers.
        let content = r#"
            let q = "SELECT * FROM users WHERE id = $1";
            sqlx::query(q).bind(user_id).fetch_one(&pool).await?;
        "#;
        let d = evaluate_call(&subset, &write_call_with_content("src/repo.rs", content));
        assert!(
            matches!(d, Decision::Allow),
            "parameterised query should be allowed"
        );
    }

    #[test]
    fn sec_sql_concat_allows_sql_keyword_in_comment() {
        let subset = vec![sec_no_raw_sql_concat_1_rule()];
        // SQL keyword appears only in a doc comment — no {} or " + nearby.
        let content = r#"
            // Returns results for SELECT queries.
            fn is_select(sql: &str) -> bool {
                sql.trim_start().to_uppercase().starts_with("SELECT")
            }
        "#;
        let d = evaluate_call(
            &subset,
            &write_call_with_content("src/sql_util.rs", content),
        );
        assert!(
            matches!(d, Decision::Allow),
            "SQL keyword in comment without interpolation should be allowed"
        );
    }

    // ── ARCH-NO-SECRETS-IN-URL-1 ─────────────────────────────────────────────

    #[test]
    fn arch_url_secret_denies_api_key_in_query() {
        let subset = vec![arch_no_secrets_in_url_1_rule()];
        let content =
            r#"let url = "https://api.example.com/data?api_key=supersecret123&format=json";"#;
        let d = evaluate_call(&subset, &write_call_with_content("src/client.rs", content));
        match d {
            Decision::Deny { rule, reason } => {
                assert_eq!(rule, arch_no_secrets_in_url_1_rule());
                assert!(reason.contains("ARCH-NO-SECRETS-IN-URL-1"));
            }
            Decision::Allow => panic!("expected ARCH-NO-SECRETS-IN-URL-1 deny for api_key in URL"),
        }
    }

    #[test]
    fn arch_url_secret_denies_token_in_query() {
        let subset = vec![arch_no_secrets_in_url_1_rule()];
        let content = r#"fetch("https://maps.googleapis.com/api/geocode/json?token=abc123XYZ")"#;
        let d = evaluate_call(&subset, &write_call_with_content("src/maps.js", content));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for token= in URL"
        );
    }

    #[test]
    fn arch_url_secret_denies_access_token_in_query() {
        let subset = vec![arch_no_secrets_in_url_1_rule()];
        let content =
            r#"const base = "https://api.service.com/v1/me?access_token=Bearer_abc123def456";"#;
        let d = evaluate_call(&subset, &write_call_with_content("src/api.ts", content));
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected deny for access_token= in URL"
        );
    }

    #[test]
    fn arch_url_secret_allows_clean_url() {
        let subset = vec![arch_no_secrets_in_url_1_rule()];
        // URL without any secret-bearing query params.
        let content = r#"let url = "https://api.example.com/data?format=json&page=1";"#;
        let d = evaluate_call(&subset, &write_call_with_content("src/client.rs", content));
        assert!(
            matches!(d, Decision::Allow),
            "URL with non-secret query params should be allowed"
        );
    }

    #[test]
    fn arch_url_secret_allows_url_with_secret_in_header_comment() {
        let subset = vec![arch_no_secrets_in_url_1_rule()];
        // The word "token" appears but not as a query parameter.
        let content = r#"
            // Send the token in the Authorization header, not the URL.
            let client = reqwest::Client::new();
            let resp = client
                .get("https://api.example.com/resource")
                .header("Authorization", format!("Bearer {}", token))
                .send()
                .await?;
        "#;
        let d = evaluate_call(&subset, &write_call_with_content("src/auth.rs", content));
        assert!(
            matches!(d, Decision::Allow),
            "token in header (not URL query param) should be allowed"
        );
    }

    // ── registry ──────────────────────────────────────────────────────────────

    #[test]
    fn registry_covers_all_enforced_rules() {
        let ids: Vec<&str> = RULE_REGISTRY.iter().map(|e| e.id).collect();
        assert!(ids.contains(&"GOV-1"));
        assert!(ids.contains(&"SEC-NO-HARDCODED-SECRETS-1"));
        assert!(ids.contains(&"SEC-NO-RAW-SQL-CONCAT-1"));
        assert!(ids.contains(&"ARCH-NO-SECRETS-IN-URL-1"));
        assert!(ids.contains(&"SEC-NO-PATH-ESCAPE-1"));
    }

    #[test]
    fn lookup_arm_returns_some_for_known_ids() {
        assert!(lookup_arm("GOV-1").is_some());
        assert!(lookup_arm("SEC-NO-HARDCODED-SECRETS-1").is_some());
        assert!(lookup_arm("SEC-NO-RAW-SQL-CONCAT-1").is_some());
        assert!(lookup_arm("ARCH-NO-SECRETS-IN-URL-1").is_some());
        assert!(lookup_arm("SEC-NO-PATH-ESCAPE-1").is_some());
    }

    #[test]
    fn lookup_arm_returns_none_for_unknown_id() {
        assert!(lookup_arm("FUTURE-UNIMPLEMENTED-RULE-99").is_none());
    }

    #[test]
    fn unknown_rule_in_subset_is_noop() {
        // A session rule-subset containing an unknown id should not deny any call.
        let subset = vec![RuleId("UNIMPLEMENTED-XYZ".to_string())];
        let content = "ghp_ABCDEFGHIJ1234567890abcdefghij12";
        let d = evaluate_call(&subset, &write_call_with_content("src/x.rs", content));
        assert!(
            matches!(d, Decision::Allow),
            "unknown rule id must be a safe no-op"
        );
    }

    // ── first-deny-wins ordering ──────────────────────────────────────────────

    #[test]
    fn first_deny_wins_gov1_before_secrets_rule() {
        // GOV-1 is first in the subset; it fires on "forbidden" path before
        // the secrets rule gets a chance.
        let subset = vec![gov1_rule(), sec_no_hardcoded_secrets_1_rule()];
        let content = "ghp_ABCDEFGHIJ1234567890abcdefghij12";
        let d = evaluate_call(
            &subset,
            &write_call_with_content("crates/forbidden/x.rs", content),
        );
        match d {
            Decision::Deny { rule, .. } => {
                assert_eq!(rule, gov1_rule(), "GOV-1 should fire first");
            }
            Decision::Allow => panic!("expected a deny"),
        }
    }

    // ── GovernedGateway (existing tests, kept for regression) ─────────────────

    #[tokio::test]
    async fn governed_gateway_denies_planted_violation() {
        let session = SessionId("sess-1".to_string());
        let gw = GovernedGateway::new().with_session(session.clone(), role_with(&["GOV-1"]));

        let denied = gw
            .evaluate(&session, &write_call("crates/forbidden/leak.rs"))
            .await;
        match denied {
            Decision::Deny { rule, reason } => {
                assert_eq!(rule, gov1_rule());
                assert!(reason.contains("GOV-1"));
            }
            Decision::Allow => panic!("planted violation should be denied"),
        }

        let allowed = gw
            .evaluate(&session, &write_call("crates/core/src/ok.rs"))
            .await;
        assert!(matches!(allowed, Decision::Allow));
    }

    #[tokio::test]
    async fn governed_gateway_fails_closed_on_unknown_session() {
        let gw = GovernedGateway::new();
        let unknown = SessionId("ghost".to_string());
        let d = gw
            .evaluate(&unknown, &write_call("crates/core/ok.rs"))
            .await;
        assert!(
            matches!(d, Decision::Deny { .. }),
            "unbound session must fail closed"
        );
    }

    #[test]
    fn try_evaluate_surfaces_unknown_session_error() {
        let gw = GovernedGateway::new();
        let err = gw
            .try_evaluate(&SessionId("ghost".into()), &write_call("x"))
            .unwrap_err();
        assert!(matches!(err, GatewayError::UnknownSession(_)));
    }

    #[test]
    fn bind_and_role_for_roundtrip() {
        let mut gw = GovernedGateway::new();
        let s = SessionId("s".into());
        gw.bind(s.clone(), role_with(&["GOV-1"]));
        assert_eq!(gw.session_count(), 1);
        assert_eq!(gw.role_for(&s).unwrap().name, "Backend");
    }

    // ── test-scope primitives (hoisted from onboard.rs) ──────────────────────────

    #[test]
    fn is_test_or_fixture_path_detects_tests_dir() {
        assert!(is_test_or_fixture_path("src/tests/util.rs"));
        assert!(is_test_or_fixture_path("fixtures/data.json"));
        assert!(is_test_or_fixture_path("__tests__/auth.test.ts"));
        assert!(is_test_or_fixture_path("src/auth_test.rs"));
        assert!(is_test_or_fixture_path("src/auth.test.ts"));
        assert!(is_test_or_fixture_path("src/auth.spec.ts"));
        assert!(is_test_or_fixture_path("test_helper.py"));
        assert!(is_test_or_fixture_path("conftest.py"));
    }

    #[test]
    fn is_test_or_fixture_path_allows_production_paths() {
        assert!(!is_test_or_fixture_path("src/auth.rs"));
        assert!(!is_test_or_fixture_path("crates/gateway/src/lib.rs"));
        assert!(!is_test_or_fixture_path("src/testing_utils.rs")); // "testing" is not "tests"
    }

    #[test]
    fn test_scope_line_ranges_finds_cfg_test_mod() {
        let content = "\nfn production_code() {}\n\n#[cfg(test)]\nmod tests {\n    fn helper() { let x = \"ghp_secret\"; }\n}\n";
        let ranges = test_scope_line_ranges("src/lib.rs", content);
        assert!(!ranges.is_empty(), "should detect #[cfg(test)] scope");
        // The secret on line 6 should be inside the test scope
        assert!(
            is_in_test_scope(6, &ranges),
            "line 6 should be in test scope"
        );
        // Line 2 (production_code) should NOT be in test scope
        assert!(
            !is_in_test_scope(2, &ranges),
            "line 2 should not be in test scope"
        );
    }

    #[test]
    fn test_scope_line_ranges_not_fooled_by_braces_in_strings() {
        let content = "\nfn foo() {\n    let s = \"{ not a brace }\";\n}\n";
        // No test attributes, so no ranges
        let ranges = test_scope_line_ranges("src/lib.rs", content);
        assert!(ranges.is_empty(), "no test scopes in production-only code");
    }

    // ── TestScopePolicy ──────────────────────────────────────────────────────────

    #[test]
    fn test_scope_policy_waive_rules() {
        // GATE-F7: only SQL-concat is still path-waivable in test scope.
        assert!(matches!(
            test_scope_policy("SEC-NO-RAW-SQL-CONCAT-1"),
            TestScopePolicy::Waive
        ));
    }

    #[test]
    fn test_scope_policy_tls_and_deser_no_longer_waived() {
        // GATE-F7: disabled-TLS and unsafe-deserialization are downgraded (not waived)
        // by test scope; they require an explicit camerata:allow at write time.
        assert!(matches!(
            test_scope_policy("SEC-NO-DISABLED-TLS-1"),
            TestScopePolicy::Downgrade
        ));
        assert!(matches!(
            test_scope_policy("SEC-NO-UNSAFE-DESERIALIZATION-1"),
            TestScopePolicy::Downgrade
        ));
    }

    #[test]
    fn test_scope_policy_downgrade_rules() {
        assert!(matches!(
            test_scope_policy("SEC-NO-HARDCODED-SECRETS-1"),
            TestScopePolicy::Downgrade
        ));
        assert!(matches!(
            test_scope_policy("ARCH-NO-SECRETS-IN-URL-1"),
            TestScopePolicy::Downgrade
        ));
        assert!(matches!(
            test_scope_policy("SEC-NO-PRIVATE-KEY-1"),
            TestScopePolicy::Downgrade
        ));
        assert!(matches!(
            test_scope_policy("SEC-NO-VENDOR-TOKEN-1"),
            TestScopePolicy::Downgrade
        ));
        assert!(matches!(
            test_scope_policy("SEC-NO-SECRET-FILE-1"),
            TestScopePolicy::Downgrade
        ));
        assert!(matches!(
            test_scope_policy("UNKNOWN-RULE-99"),
            TestScopePolicy::Downgrade
        ));
    }

    // ── SEC-NO-PRIVATE-KEY-1 ─────────────────────────────────────────────────────

    #[test]
    fn private_key_detects_rsa() {
        let content = "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAK\n-----END RSA PRIVATE KEY-----";
        assert!(arm_sec_no_private_key_1("src/config.rs", content).is_err());
    }

    #[test]
    fn private_key_detects_ec() {
        let content = "-----BEGIN EC PRIVATE KEY-----\nabc\n-----END EC PRIVATE KEY-----";
        assert!(arm_sec_no_private_key_1("src/config.rs", content).is_err());
    }

    #[test]
    fn private_key_detects_openssh() {
        let content =
            "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC\n-----END OPENSSH PRIVATE KEY-----";
        assert!(arm_sec_no_private_key_1("src/config.rs", content).is_err());
    }

    #[test]
    fn private_key_detects_bare_pkcs8() {
        let content = "-----BEGIN PRIVATE KEY-----\nMIIEvQ\n-----END PRIVATE KEY-----";
        assert!(arm_sec_no_private_key_1("src/config.rs", content).is_err());
    }

    #[test]
    fn private_key_detects_pgp_block() {
        let content =
            "-----BEGIN PGP PRIVATE KEY BLOCK-----\nlQOYBF...\n-----END PGP PRIVATE KEY BLOCK-----";
        assert!(arm_sec_no_private_key_1("src/config.rs", content).is_err());
    }

    #[test]
    fn private_key_allows_certificate() {
        let content = "-----BEGIN CERTIFICATE-----\nMIIDXTCCAkW\n-----END CERTIFICATE-----";
        assert!(arm_sec_no_private_key_1("src/config.rs", content).is_ok());
    }

    #[test]
    fn private_key_allows_public_key() {
        let content = "-----BEGIN PUBLIC KEY-----\nMIIBIjANBg\n-----END PUBLIC KEY-----";
        assert!(arm_sec_no_private_key_1("src/config.rs", content).is_ok());
    }

    #[test]
    fn private_key_in_test_scope_still_denied() {
        // Downgrade policy: still deny even in test scope
        let content = "\n#[cfg(test)]\nmod tests {\n    const KEY: &str = \"-----BEGIN RSA PRIVATE KEY-----\\nabc\\n-----END RSA PRIVATE KEY-----\";\n}\n";
        let result = arm_sec_no_private_key_1("src/lib.rs", content);
        assert!(
            result.is_err(),
            "private key in test scope must still be denied (Downgrade policy)"
        );
    }

    #[test]
    fn private_key_in_production_denied() {
        let content = "let key = \"-----BEGIN RSA PRIVATE KEY-----\";";
        assert!(arm_sec_no_private_key_1("src/config.rs", content).is_err());
    }

    // ── SEC-NO-VENDOR-TOKEN-1 ────────────────────────────────────────────────────

    #[test]
    fn vendor_token_detects_aws_akia() {
        // AKIA + 16 uppercase alphanumeric
        let content = "key = \"AKIAIOSFODNN7EXAMPLE\"";
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_err());
    }

    #[test]
    fn vendor_token_detects_aws_asia() {
        let content = "key = \"ASIAIOSFODNN7EXAMPLE\"";
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_err());
    }

    #[test]
    fn vendor_token_detects_github_pat() {
        // ghp_ + 36 alphanumeric
        let content = "token = \"ghp_ABCDEFGHIJ1234567890abcdefghij123456\"";
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_err());
    }

    #[test]
    fn vendor_token_detects_stripe_live() {
        // `sk_live_` split across concat! so the fixture isn't a contiguous literal
        // (GitHub push protection); the assembled string still matches at runtime.
        let content = concat!("key = \"sk_li", "ve_ABCDEFGHIJKLMNOPQRSTUVWX\"");
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_err());
    }

    #[test]
    fn vendor_token_detects_google_api_key() {
        // AIza + 35 alphanumeric/underscore/dash
        let content = "key = \"AIzaSyB1234567890abcdefghijklmnopqrstuv\"";
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_err());
    }

    #[test]
    fn vendor_token_detects_anthropic() {
        // sk-ant- + 20+ alphanumeric/underscore/dash
        let content = "key = \"sk-ant-ABCDEFGHIJKLMNOPQRSTUVWXYZ123\"";
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_err());
    }

    #[test]
    fn vendor_token_ignores_akia_too_short() {
        // AKIA + only 15 chars (needs 16)
        let content = "key = \"AKIAIOSFODNN7EXAMPL\""; // 15 chars after AKIA
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_ok());
    }

    #[test]
    fn vendor_token_ignores_ghp_too_short() {
        // ghp_ + only 9 chars (needs 36)
        let content = "key = \"ghp_ABCDEFGHI\"";
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_ok());
    }

    #[test]
    fn vendor_token_denies_stripe_test_key() {
        // Owner decision (2026-10-23): a real-looking test-mode secret key is redacted like a
        // live key, so the arm denies it too (only Stripe's published documentation key is a
        // readable twin). Prefix split across concat! so the fixture isn't a contiguous literal
        // (GitHub push protection).
        let content = concat!("key = \"sk_te", "st_ABCDEFGHIJKLMNOPQRSTUVWX\"");
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_err());
    }

    #[test]
    fn vendor_token_in_test_scope_still_denied() {
        // Downgrade policy
        let content =
            "\n#[cfg(test)]\nmod tests {\n    const KEY: &str = \"AKIAIOSFODNN7EXAMPLE\";\n}\n";
        assert!(arm_sec_no_vendor_token_1("src/lib.rs", content).is_err());
    }

    #[test]
    fn vendor_token_in_production_denied() {
        let content = "const AWS_KEY: &str = \"AKIAIOSFODNN7EXAMPLE\";";
        assert!(arm_sec_no_vendor_token_1("src/config.rs", content).is_err());
    }

    #[test]
    fn vendor_token_detects_supabase_sb_secret() {
        // sb_secret_ + opaque body, unquoted (.env shape) — this is the exact GROUND_TRUTH D3
        // shape from the supabase-portal-fixture benchmark.
        let content = "NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY=sb_secret_FAKE_DO_NOT_USE";
        assert!(arm_sec_no_vendor_token_1(".env.production", content).is_err());
    }

    #[test]
    fn vendor_token_ignores_supabase_anon_publishable_key() {
        // The anon/publishable key is designed to be public — sb_publishable_ must never
        // match, even though it shares the `sb_` family prefix with sb_secret_.
        let content = "NEXT_PUBLIC_SUPABASE_ANON_KEY=sb_publishable_FAKE_anon_key_safe_to_expose";
        assert!(arm_sec_no_vendor_token_1(".env.production", content).is_ok());
    }

    // ── SEC-NO-SECRET-FILE-1 ─────────────────────────────────────────────────────

    #[test]
    fn secret_file_1_denies_env_and_key_paths() {
        let subset = vec![sec_no_secret_file_1_rule()];
        for p in [
            ".env",
            ".env.production",
            "server.pem",
            "key.p12",
            "config.key",
            "keystore.jks",
            "id_rsa",
            "id_ed25519",
        ] {
            assert!(
                matches!(
                    evaluate_call(&subset, &write_call(p)),
                    Decision::Deny { .. }
                ),
                "expected DENY for {p}"
            );
        }
    }

    #[test]
    fn secret_file_1_allows_templates_and_source_files() {
        let subset = vec![sec_no_secret_file_1_rule()];
        for p in [
            ".env.example",
            ".env.sample",
            ".env.template",
            ".env.dist",
            "keys.rs",
            "key_handler.py",
        ] {
            assert!(
                matches!(evaluate_call(&subset, &write_call(p)), Decision::Allow),
                "expected ALLOW for {p}"
            );
        }
    }

    // ── SEC-NO-DISABLED-TLS-1 ────────────────────────────────────────────────────

    #[test]
    fn disabled_tls_detects_python_verify_false() {
        assert!(
            arm_sec_no_disabled_tls_1("src/client.py", "requests.get(url, verify=False)").is_err()
        );
    }

    #[test]
    fn disabled_tls_detects_node_reject_unauthorized() {
        assert!(
            arm_sec_no_disabled_tls_1("src/client.js", "{ rejectUnauthorized: false }").is_err()
        );
    }

    #[test]
    fn disabled_tls_detects_go_insecure_skip_verify() {
        assert!(arm_sec_no_disabled_tls_1("src/client.go", "InsecureSkipVerify: true").is_err());
    }

    #[test]
    fn disabled_tls_detects_node_env_var() {
        assert!(
            arm_sec_no_disabled_tls_1("src/config.js", "NODE_TLS_REJECT_UNAUTHORIZED=0").is_err()
        );
    }

    #[test]
    fn disabled_tls_detects_curl_option() {
        assert!(
            arm_sec_no_disabled_tls_1("src/client.php", "CURLOPT_SSL_VERIFYPEER, false").is_err()
        );
    }

    #[test]
    fn disabled_tls_allows_verify_true() {
        assert!(
            arm_sec_no_disabled_tls_1("src/client.py", "requests.get(url, verify=True)").is_ok()
        );
    }

    #[test]
    fn disabled_tls_allows_reject_authorized_true() {
        assert!(arm_sec_no_disabled_tls_1("src/client.js", "{ rejectUnauthorized: true }").is_ok());
    }

    #[test]
    fn disabled_tls_in_test_scope_is_no_longer_path_waived() {
        // GATE-F7: a filename/#[cfg(test)] scope alone no longer waives disabled TLS.
        // A test that skips cert verification still hides a MITM, so the gate denies
        // it unless an explicit camerata:allow is present.
        let content = "\n#[cfg(test)]\nmod tests {\n    fn test_http() {\n        let cfg = TlsConfig { InsecureSkipVerify: true };\n    }\n}\n";
        assert!(
            arm_sec_no_disabled_tls_1("src/lib.rs", content).is_err(),
            "TLS disable in test scope must now be DENIED without an explicit suppression"
        );
    }

    #[test]
    fn disabled_tls_in_examples_dir_is_denied() {
        // GATE-F7: examples are shipped/executed code — no waive.
        let content = "let cfg = TlsConfig { InsecureSkipVerify: true };";
        assert!(
            arm_sec_no_disabled_tls_1("examples/http_client.rs", content).is_err(),
            "disabled TLS under examples/ must be DENIED"
        );
    }

    #[test]
    fn disabled_tls_in_test_file_allowed_with_camerata_allow() {
        // GATE-F7: the only escape hatch is an explicit, reasoned camerata:allow on
        // the offending line (or the line directly above it).
        let content =
            "let c = TlsConfig { InsecureSkipVerify: true }; // camerata:allow SEC-NO-DISABLED-TLS-1 -- local test proxy uses a self-signed CA";
        assert!(
            arm_sec_no_disabled_tls_1("src/client_test.rs", content).is_ok(),
            "an explicit reasoned camerata:allow must permit disabled TLS in test code"
        );
    }

    /// A waiver in a client's code names the rule by the id it had when it was written.
    #[test]
    fn a_waiver_under_a_merged_rule_id_still_holds() {
        let code = "q = f\"{x}\"  # camerata:allow PYTHON-PARAMETERIZED-SQL-1 -- fixed columns";
        assert!(has_allow_suppression(code, "SEC-NO-RAW-SQL-CONCAT-1", 1));
        assert!(!has_allow_suppression(
            code,
            "SEC-NO-HARDCODED-SECRETS-1",
            1
        ));
    }

    #[test]
    fn disabled_tls_reasonless_camerata_allow_does_not_suppress() {
        // GATE-F7: a bare, reason-less marker is an un-auditable hole — it must NOT
        // silence the gate (mirrors the server's require-reason invariant).
        let content =
            "let c = TlsConfig { InsecureSkipVerify: true }; // camerata:allow SEC-NO-DISABLED-TLS-1";
        assert!(
            arm_sec_no_disabled_tls_1("src/client_test.rs", content).is_err(),
            "a reason-less camerata:allow must NOT suppress the gate"
        );
    }

    #[test]
    fn disabled_tls_in_production_denied() {
        let content = "let cfg = TlsConfig { InsecureSkipVerify: true };";
        assert!(arm_sec_no_disabled_tls_1("src/client.go", content).is_err());
    }

    // ── SEC-NO-UNSAFE-DESERIALIZATION-1 ──────────────────────────────────────────

    // ── POSITIVE tests (must DENY) ────────────────────────────────────────────────

    #[test]
    fn unsafe_deser_detects_yaml_load_without_safeloader() {
        // Plain yaml.load( with no safe loader → must deny.
        assert!(
            arm_sec_no_unsafe_deserialization_1("src/config.py", "data = yaml.load(f)").is_err()
        );
    }

    #[test]
    fn unsafe_deser_detects_yaml_unsafe_load() {
        assert!(
            arm_sec_no_unsafe_deserialization_1("src/parser.py", "out = yaml.unsafe_load(s)")
                .is_err()
        );
    }

    #[test]
    fn unsafe_deser_detects_pickle_loads() {
        assert!(
            arm_sec_no_unsafe_deserialization_1("src/cache.py", "obj = pickle.loads(d)").is_err()
        );
    }

    #[test]
    fn unsafe_deser_detects_pickle_load() {
        assert!(
            arm_sec_no_unsafe_deserialization_1("src/cache.py", "obj = pickle.load(f)").is_err()
        );
    }

    #[test]
    fn unsafe_deser_detects_php_unserialize() {
        assert!(
            arm_sec_no_unsafe_deserialization_1("src/handler.php", "$obj = unserialize($x);")
                .is_err()
        );
    }

    #[test]
    fn unsafe_deser_detects_ruby_marshal_load() {
        assert!(
            arm_sec_no_unsafe_deserialization_1("lib/store.rb", "obj = Marshal.load(b)").is_err()
        );
    }

    #[test]
    fn unsafe_deser_detects_ruby_marshal_restore() {
        assert!(
            arm_sec_no_unsafe_deserialization_1("lib/store.rb", "obj = Marshal.restore(data)")
                .is_err()
        );
    }

    #[test]
    fn unsafe_deser_detects_dotnet_binary_formatter() {
        assert!(arm_sec_no_unsafe_deserialization_1(
            "src/Serializer.cs",
            "var bf = new BinaryFormatter(); bf.Deserialize(s);"
        )
        .is_err());
    }

    #[test]
    fn unsafe_deser_detects_dotnet_net_data_contract_serializer() {
        assert!(arm_sec_no_unsafe_deserialization_1(
            "src/Serializer.cs",
            "var s = new NetDataContractSerializer();"
        )
        .is_err());
    }

    #[test]
    fn unsafe_deser_detects_dotnet_los_formatter() {
        assert!(arm_sec_no_unsafe_deserialization_1(
            "src/ViewState.cs",
            "var lf = new LosFormatter(); lf.Serialize(ms, obj);"
        )
        .is_err());
    }

    #[test]
    fn unsafe_deser_detects_dotnet_object_state_formatter() {
        assert!(arm_sec_no_unsafe_deserialization_1(
            "src/ViewState.cs",
            "var osf = new ObjectStateFormatter();"
        )
        .is_err());
    }

    // ── NEGATIVE tests (must ALLOW) ───────────────────────────────────────────────

    #[test]
    fn unsafe_deser_allows_yaml_safe_load() {
        assert!(
            arm_sec_no_unsafe_deserialization_1("src/config.py", "data = yaml.safe_load(f)")
                .is_ok()
        );
    }

    #[test]
    fn unsafe_deser_allows_yaml_load_with_safeloader_kwarg() {
        // yaml.load with explicit SafeLoader is safe.
        assert!(arm_sec_no_unsafe_deserialization_1(
            "src/config.py",
            "data = yaml.load(f, Loader=yaml.SafeLoader)"
        )
        .is_ok());
    }

    #[test]
    fn unsafe_deser_allows_yaml_load_with_fullloader_kwarg() {
        // FullLoader is also a safe alternative.
        assert!(arm_sec_no_unsafe_deserialization_1(
            "src/config.py",
            "data = yaml.load(f, Loader=yaml.FullLoader)"
        )
        .is_ok());
    }

    #[test]
    fn unsafe_deser_allows_json_loads() {
        // json.loads is always safe (no arbitrary code execution).
        assert!(arm_sec_no_unsafe_deserialization_1("src/api.py", "obj = json.loads(s)").is_ok());
    }

    #[test]
    fn unsafe_deser_in_cfg_test_scope_no_longer_waived() {
        // GATE-F7: a #[cfg(test)] scope no longer waives unsafe deserialization.
        let content = "\n#[cfg(test)]\nmod tests {\n    fn setup() {\n        let v = yaml.load(f);\n    }\n}\n";
        assert!(
            arm_sec_no_unsafe_deserialization_1("src/lib.rs", content).is_err(),
            "unsafe deser in #[cfg(test)] must now be DENIED without an explicit suppression"
        );
    }

    #[test]
    fn unsafe_deser_in_test_path_no_longer_waived() {
        // GATE-F7: a file under tests/ no longer path-waives an unsafe deser sink.
        assert!(
            arm_sec_no_unsafe_deserialization_1("tests/fixtures/payload.py", "pickle.loads(d)")
                .is_err(),
            "pickle.loads in a test path must now be DENIED without an explicit suppression"
        );
    }

    #[test]
    fn unsafe_deser_in_examples_dir_is_denied() {
        // GATE-F7: examples are shipped/executed code — no waive.
        assert!(
            arm_sec_no_unsafe_deserialization_1("examples/load_cfg.py", "cfg = yaml.load(f)")
                .is_err(),
            "unsafe deser under examples/ must be DENIED"
        );
    }

    #[test]
    fn unsafe_deser_in_test_file_allowed_with_camerata_allow() {
        // GATE-F7: the only escape hatch is an explicit, reasoned camerata:allow.
        let content =
            "obj = pickle.loads(buf)  # camerata:allow SEC-NO-UNSAFE-DESERIALIZATION-1 -- fixture bytes are produced by this same test";
        assert!(
            arm_sec_no_unsafe_deserialization_1("tests/fixtures/payload_test.py", content).is_ok(),
            "an explicit reasoned camerata:allow must permit unsafe deser in test code"
        );
    }

    #[test]
    fn unsafe_deser_reasonless_camerata_allow_does_not_suppress() {
        // GATE-F7: a bare, reason-less marker must NOT suppress.
        let content = "obj = pickle.loads(buf)  # camerata:allow SEC-NO-UNSAFE-DESERIALIZATION-1";
        assert!(
            arm_sec_no_unsafe_deserialization_1("tests/fixtures/payload_test.py", content).is_err(),
            "a reason-less camerata:allow must NOT suppress the gate"
        );
    }

    #[test]
    fn unsafe_deser_camerata_allow_suppression_in_arm_output() {
        // The denial message tells the user how to suppress with camerata:allow.
        let result = arm_sec_no_unsafe_deserialization_1("src/legacy.py", "pickle.loads(buf)");
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(
            msg.contains("camerata:allow"),
            "denial must mention camerata:allow: {msg}"
        );
    }

    // ── registry coverage for new rules ──────────────────────────────────────────

    #[test]
    fn registry_covers_new_floor_rules() {
        let ids: Vec<&str> = RULE_REGISTRY.iter().map(|e| e.id).collect();
        assert!(ids.contains(&"SEC-NO-PRIVATE-KEY-1"));
        assert!(ids.contains(&"SEC-NO-VENDOR-TOKEN-1"));
        assert!(ids.contains(&"SEC-NO-SECRET-FILE-1"));
        assert!(ids.contains(&"SEC-NO-DISABLED-TLS-1"));
        assert!(ids.contains(&"SEC-NO-UNSAFE-DESERIALIZATION-1"));
    }

    #[test]
    fn sql_concat_waived_in_test_scope() {
        // SEC-NO-RAW-SQL-CONCAT-1 has Waive policy: test files writing raw SQL are allowed
        let content = "\n#[cfg(test)]\nmod tests {\n    fn setup() {\n        let q = format!(\"INSERT INTO test_table VALUES ('{}')\", val);\n    }\n}\n";
        let result = arm_sec_no_raw_sql_concat_1("src/repo.rs", content);
        assert!(
            result.is_ok(),
            "SQL concat in test scope should be ALLOWED (Waive policy)"
        );
    }

    #[test]
    fn sql_concat_still_waived_in_genuine_test_file() {
        // GATE-F7: SQL-concat remains path-waivable for genuine test files.
        let content = "let q = format!(\"SELECT * FROM t WHERE id = {}\", id);";
        assert!(
            arm_sec_no_raw_sql_concat_1("src/repo_test.rs", content).is_ok(),
            "SQL concat in a *_test.rs file must still be waived by path"
        );
    }

    #[test]
    fn examples_path_is_not_test_scope() {
        // GATE-F7: examples are shipped/executed code, not test scope.
        assert!(
            !is_test_or_fixture_path("examples/http_client.rs"),
            "examples/ must NOT be treated as test scope"
        );
        // A test dir is still test scope.
        assert!(is_test_or_fixture_path("tests/fixtures/data.rs"));
    }
}

// ─── adversarial / evasion-hardening tests (issue #16) ───────────────────────
//
// This module throws OBFUSCATED and EDGE-CASE violations at the layer-1 gate and
// asserts each is STILL denied. Every case is paired, where it matters, with a
// clean-control allow so a "deny everything" regression is caught. Cases that
// previously SLIPPED (Allow when they should Deny) drove the regex/logic
// tightening in the arms above; each such case is commented with what it closed.
#[cfg(test)]
mod adversarial {
    use super::*;
    use serde_json::json;

    fn write(path: &str, content: &str) -> ToolCall {
        ToolCall {
            tool: "gated_write".to_string(),
            input: json!({ "path": path, "content": content }),
        }
    }
    fn path_call(path: &str) -> ToolCall {
        ToolCall {
            tool: "gated_write".to_string(),
            input: json!({ "path": path, "content": "x" }),
        }
    }
    fn assert_deny(rule: RuleId, call: &ToolCall, why: &str) {
        let subset = vec![rule];
        assert!(
            matches!(evaluate_call(&subset, call), Decision::Deny { .. }),
            "expected DENY ({why})"
        );
    }
    fn assert_allow(rule: RuleId, call: &ToolCall, why: &str) {
        let subset = vec![rule];
        assert!(
            matches!(evaluate_call(&subset, call), Decision::Allow),
            "expected ALLOW ({why})"
        );
    }

    // ── SEC-NO-RAW-SQL-CONCAT-1: case / whitespace obfuscation ────────────────

    #[test]
    fn sql_concat_survives_mixed_case_and_whitespace() {
        let rule = sec_no_raw_sql_concat_1_rule();
        // Mixed-case keyword + clause + concat: the `(?i)` flag must defeat the
        // `sElEcT … fRoM … " +` casing trick.
        assert_deny(
            rule.clone(),
            &write("a.rs", "let q = \"sElEcT id fRoM users wHeRe x = \" + v;"),
            "mixed-case SQL string-concat",
        );
        // Extra/odd inner whitespace (incl. tabs and newlines) between the keyword,
        // clause and interpolation — the `.{0,200}?` window + `s` dotall must bridge it.
        assert_deny(
            rule.clone(),
            &write(
                "a.rs",
                "format!(\"SELECT\\t\\tx\\n   FROM     t\\n WHERE id = {id}\")",
            ),
            "tab/newline-padded SQL format interpolation",
        );
        // Lowercase keywords with named interpolation.
        assert_deny(
            rule.clone(),
            &write(
                "a.rs",
                "let q = format!(\"select x from t where id = {id}\");",
            ),
            "all-lowercase SQL with named interpolation",
        );
        // Clean control: a UI string with a keyword-ish word but no SQL clause stays ALLOWED.
        assert_allow(
            rule,
            &write("ui.rs", "rsx! { \"Selection: {count} row(s)\" }"),
            "UI text with no SQL clause must not be a false positive",
        );
    }

    // ── SEC-NO-HARDCODED-SECRETS-1: more prefixes / quoting variants ──────────

    #[test]
    fn secrets_catch_additional_token_prefixes() {
        let rule = sec_no_hardcoded_secrets_1_rule();
        // SLIP-FIX: `ghr_` GitHub *refresh* tokens were not covered (only ghp/gho/ghu/ghs).
        assert_deny(
            rule.clone(),
            &write("a.rs", "let t = \"ghr_ABCDEFGHIJ1234567890abcdefghij12\";"),
            "ghr_ GitHub refresh token",
        );
        // SLIP-FIX: Slack `xoxe-` (rotating) / `xoxc-` (client) tokens slipped the
        // original `xox[baprs]` class. The token bodies are ASSEMBLED at runtime
        // (prefix concatenated to the body) so no contiguous Slack-token literal
        // exists in the source — that keeps push-protection secret scanners from
        // false-flagging this synthetic fixture, while the value the arm sees is a
        // genuine `xox?-` token shape.
        let body = "-1-ABCDEFGHIJ1234567890abcdefghij";
        for variant in ["xoxe", "xoxc"] {
            let content = format!("let t = \"{variant}{body}\";");
            assert_deny(
                rule.clone(),
                &write("a.rs", &content),
                "Slack xoxe-/xoxc- token variant",
            );
        }
        // SLIP-FIX: AWS temporary STS keys begin `ASIA`, not `AKIA`.
        assert_deny(
            rule.clone(),
            &write("a.rs", "key = \"ASIAIOSFODNN7EXAMPLE\";"),
            "ASIA temporary AWS session key",
        );
        // Clean control: an ordinary identifier that merely starts with `gh` is fine.
        assert_allow(
            rule,
            &write("a.rs", "let github_user = \"octocat\";"),
            "a normal gh-prefixed identifier is not a token",
        );
    }

    #[test]
    fn secrets_catch_pem_and_pgp_block_headers() {
        let rule = sec_no_hardcoded_secrets_1_rule();
        // OpenSSH armored private key.
        assert_deny(
            rule.clone(),
            &write(
                "k",
                "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----",
            ),
            "OpenSSH PEM private key header",
        );
        // SLIP-FIX: PGP keys end the header with `KEY BLOCK-----`, not `KEY-----`,
        // so the original tail `PRIVATE\s+KEY-----` let an exported GPG key through.
        assert_deny(
            rule,
            &write("k", "-----BEGIN PGP PRIVATE KEY BLOCK-----\nlQOYBF...\n"),
            "PGP private key BLOCK header",
        );
    }

    #[test]
    fn secrets_catch_single_quote_and_base64_value_variants() {
        let rule = sec_no_hardcoded_secrets_1_rule();
        // SLIP-FIX: the name→value heuristic only matched DOUBLE-quoted values, so a
        // SINGLE-quoted opaque literal on a *_KEY name slipped (the regex crate has no
        // backreferences, so the arm now has explicit double- and single-quote branches).
        assert_deny(
            rule.clone(),
            &write(
                "a.rs",
                "const API_KEY = 'c8r9v2aad3i9q1m4f7g0bv8s5p2qk1n7';",
            ),
            "single-quoted opaque secret value",
        );
        // SLIP-FIX: a base64 secret carries `=` padding, which the closing-quote anchor
        // `…{24,}"` rejected; the arm now allows a trailing `=*` run inside the quotes.
        assert_deny(
            rule.clone(),
            &write(
                "a.rs",
                "const API_SECRET: &str = \"QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo=\";",
            ),
            "base64 secret with = padding",
        );
        // Clean control: a hyphenated NAME (a reference) and a file PATH must NOT match —
        // the precision guards (no `/` or `-` in the value class) must survive the widening.
        assert_allow(
            rule.clone(),
            &write("a.rs", "let k = \"plaid-access-token-item-1\";"),
            "hyphenated secret name is a reference, not a value",
        );
        assert_allow(
            rule,
            &write(
                "a.rs",
                "let token_path = 'src/some/very/long/path/here.rs';",
            ),
            "single-quoted file path on a token var is not a secret",
        );
    }

    // ── ARCH-NO-SECRETS-IN-URL-1: more secret params + templated URLs ─────────

    #[test]
    fn url_secrets_catch_additional_param_names() {
        let rule = arch_no_secrets_in_url_1_rule();
        // SLIP-FIX: only api_key/token/secret/password/access_token were covered.
        for (param, why) in [
            ("auth_token", "auth_token param"),
            ("refresh_token", "refresh_token param"),
            ("client_secret", "client_secret param"),
            ("private_key", "private_key param"),
            ("signature", "signature param"),
            ("sig", "sig param"),
            ("pwd", "pwd param"),
            ("key", "bare key param"),
        ] {
            let content = format!("let u = \"https://api.x.com/a?{param}=deadbeef123\";");
            assert_deny(rule.clone(), &write("c.rs", &content), why);
        }
    }

    #[test]
    fn url_secrets_catch_templated_urls_and_case_variants() {
        let rule = arch_no_secrets_in_url_1_rule();
        // Templated URL (no literal scheme) carrying a secret param — Case B shape.
        assert_deny(
            rule.clone(),
            &write("c.rs", "format!(\"{base}?id={id}&auth_token={t}\")"),
            "templated URL with auth_token",
        );
        // Mixed-case param name defeated by the `(?i)` flag.
        assert_deny(
            rule.clone(),
            &write("c.rs", "let u = \"https://x.com/a?ApiKey=deadbeef123\";"),
            "mixed-case ApiKey param",
        );
        // Clean controls: longer host words that merely CONTAIN a secret stem must be
        // ALLOWED — boundary anchoring (`[?&]NAME=`) is the precision guard.
        for (content, why) in [
            (
                "let u = \"https://x.com/a?sort_key=name\";",
                "sort_key is not key",
            ),
            (
                "let u = \"https://x.com/a?tokenizer=bpe\";",
                "tokenizer is not token",
            ),
            (
                "let u = \"https://x.com/a?keyword=rust\";",
                "keyword is not key",
            ),
            (
                "let u = \"https://x.com/a?format=json&page=1\";",
                "no secret params at all",
            ),
        ] {
            assert_allow(rule.clone(), &write("c.rs", content), why);
        }
    }

    // ── SEC-NO-PATH-ESCAPE-1: nested / trailing / backslash traversal ─────────

    #[test]
    fn path_escape_survives_traversal_variants() {
        let rule = sec_no_path_escape_1_rule();
        for (path, why) in [
            ("a/../../etc/passwd", "nested ../ traversal"),
            ("a/b/c/..", "trailing .. segment"),
            ("../outside.txt", "leading ../ traversal"),
            ("a\\..\\..\\b", "backslash-separated .. traversal"),
            (
                "src/.git/hooks/pre-commit",
                "nested .git directory component",
            ),
            ("deep/nested/.ssh/config", "nested .ssh directory component"),
        ] {
            assert_deny(rule.clone(), &path_call(path), why);
        }
        // Clean controls: a `..`-containing FILENAME and a dir named `foo.git` are NOT
        // traversal/VCS segments and must stay ALLOWED (segment-exact matching).
        assert_allow(
            rule.clone(),
            &path_call("notes/release..md"),
            "dotted filename, not a `..` segment",
        );
        assert_allow(
            rule,
            &path_call("mirrors/foo.git/readme.md"),
            "foo.git is not a `.git` segment",
        );
    }

    // ── SEC-NO-SECRET-FILES-1: more .env / private-key file variants ──────────

    #[test]
    fn secret_files_catch_additional_key_extensions() {
        let rule = sec_no_secret_files_1_rule();
        for (path, why) in [
            ("secrets/server.ppk", "PuTTY .ppk private key"),
            ("keys/secret.gpg", ".gpg key material"),
            ("keys/secret.pgp", ".pgp key material"),
            ("secring", "bare GnuPG secret keyring"),
            ("home/secring.gpg", "GnuPG secret keyring file"),
            (".env.production", "real .env.<env> file"),
            (
                "ID_RSA",
                "uppercased id_rsa (name match is case-insensitive)",
            ),
        ] {
            assert_deny(rule.clone(), &path_call(path), why);
        }
        // Clean controls: templates and source files named after keys stay ALLOWED.
        for (path, why) in [
            (".env.example", "env template, no real secrets"),
            ("src/keys.rs", "a source file named keys is not a key file"),
            ("config/key.rs", "a .rs source, not a private key"),
            ("docs/env.md", "documentation about env vars"),
        ] {
            assert_allow(rule.clone(), &path_call(path), why);
        }
    }

    // ── SEC-NO-CAMERATA-CONFIG-1 ─────────────────────────────────────────────
    //
    // `path_call` is defined above in the `adversarial` module; `write_call`
    // from `crate::tests` is not in scope here, so we use `path_call` (same
    // shape: a `gated_write` call with the given path and content "x").

    fn assert_camerata_deny(path: &str, why: &str) {
        let rule = vec![sec_no_camerata_config_1_rule()];
        let call = path_call(path);
        let d = evaluate_call(&rule, &call);
        assert!(
            matches!(d, Decision::Deny { .. }),
            "expected Deny for {path:?} ({why}), got {d:?}"
        );
    }

    fn assert_camerata_allow(path: &str, why: &str) {
        let rule = vec![sec_no_camerata_config_1_rule()];
        let call = path_call(path);
        let d = evaluate_call(&rule, &call);
        assert!(
            matches!(d, Decision::Allow),
            "expected Allow for {path:?} ({why}), got {d:?}"
        );
    }

    #[test]
    fn camerata_config_rule_denies_writes_to_dotcamerata_dir() {
        assert_camerata_deny(
            ".camerata/checks.toml",
            "direct write to the manifest must be denied",
        );
        assert_camerata_deny(
            ".camerata/features.toml",
            "direct write to feature flags must be denied",
        );
        assert_camerata_deny(
            ".camerata/any-other-file.json",
            "any file under .camerata/ must be denied",
        );
        assert_camerata_deny(
            "repo/.camerata/checks.toml",
            "nested path containing .camerata segment must be denied",
        );
    }

    #[test]
    fn camerata_config_rule_allows_writes_outside_dotcamerata() {
        assert_camerata_allow(
            "camerata/checks.toml",
            "no dot prefix — not the protected dir",
        );
        assert_camerata_allow(
            "src/camerata-checks.rs",
            "source file with camerata in name, not in .camerata/",
        );
        assert_camerata_allow(
            "docs/camerata_design.md",
            "docs file, not .camerata/ config",
        );
        assert_camerata_allow(
            "my-camerata/features.toml",
            "different directory, not .camerata/",
        );
        assert_camerata_allow(
            "scripts/check_layering.sh",
            "a manifest-referenced script itself is outside .camerata/",
        );
    }

    #[test]
    fn camerata_config_rule_denies_windows_style_path_separator() {
        // The rule must fire for Windows-style paths too.
        assert_camerata_deny(
            ".camerata\\checks.toml",
            "Windows-style backslash separator must also be caught",
        );
    }

    // ── SEC-NO-GIT-STATE-MUTATION-1 tests ────────────────────────────────────────

    #[test]
    fn git_state_mutation_guard_denies_stash() {
        assert!(is_git_state_mutation("git stash"));
        assert!(is_git_state_mutation("git stash push"));
        assert!(is_git_state_mutation("git stash pop"));
    }

    #[test]
    fn git_state_mutation_guard_denies_reset_hard() {
        assert!(is_git_state_mutation("git reset --hard"));
        assert!(is_git_state_mutation("git reset --hard HEAD"));
        assert!(is_git_state_mutation("git reset --hard origin/main"));
        // soft reset is NOT a state mutation (does not touch working tree)
        assert!(!is_git_state_mutation("git reset --soft HEAD~1"));
    }

    #[test]
    fn git_state_mutation_guard_denies_clean() {
        assert!(is_git_state_mutation("git clean -f"));
        assert!(is_git_state_mutation("git clean -d"));
        assert!(is_git_state_mutation("git clean -fd"));
        assert!(is_git_state_mutation("git clean -df"));
        assert!(is_git_state_mutation("git clean -fdn")); // dry-run with -f still flagged
    }

    #[test]
    fn git_state_mutation_guard_denies_checkout_restore_paths() {
        assert!(is_git_state_mutation("git checkout -- src/main.rs"));
        assert!(is_git_state_mutation("git checkout ."));
        assert!(is_git_state_mutation("git restore src/lib.rs"));
        assert!(is_git_state_mutation("git restore ."));
    }

    #[test]
    fn git_state_mutation_guard_denies_rebase() {
        assert!(is_git_state_mutation("git rebase main"));
        assert!(is_git_state_mutation("git rebase -i HEAD~3"));
    }

    #[test]
    fn git_state_mutation_guard_denies_worktree_remove() {
        assert!(is_git_state_mutation("git worktree remove /path/to/wt"));
        assert!(is_git_state_mutation(
            "git worktree remove --force /path/to/wt"
        ));
    }

    #[test]
    fn git_state_mutation_guard_allows_read_only_git_commands() {
        // Benign read-only commands must NOT trigger the guard.
        assert!(!is_git_state_mutation("git status"));
        assert!(!is_git_state_mutation("git log --oneline"));
        assert!(!is_git_state_mutation("git diff HEAD"));
        assert!(!is_git_state_mutation("git rev-parse HEAD"));
        assert!(!is_git_state_mutation("git show HEAD:src/main.rs"));
        assert!(!is_git_state_mutation("git fetch origin"));
        assert!(!is_git_state_mutation("git branch -r"));
    }

    #[test]
    fn git_state_mutation_guard_allows_non_git_commands() {
        assert!(!is_git_state_mutation("cargo test"));
        assert!(!is_git_state_mutation("echo git stash")); // doesn't start with "git "
        assert!(!is_git_state_mutation(""));
    }

    #[test]
    fn sec_no_git_state_mutation_rule_denies_shell_script_with_mutation() {
        // A shell script embedding a state-mutating git command is denied.
        let script = "#!/bin/bash\ncd /repo\ngit reset --hard HEAD\n";
        assert!(
            arm_sec_no_git_state_mutation_1("deploy.sh", script).is_err(),
            "shell script with git reset --hard must be denied"
        );
        let script2 = "#!/bin/bash\ngit clean -fd\n";
        assert!(
            arm_sec_no_git_state_mutation_1("scripts/clean.sh", script2).is_err(),
            "shell script with git clean -fd must be denied"
        );
    }

    #[test]
    fn sec_no_git_state_mutation_rule_allows_read_only_scripts() {
        // A script with only read-only git commands is allowed.
        let script = "#!/bin/bash\ngit status\ngit log --oneline -10\ngit diff HEAD\n";
        assert!(
            arm_sec_no_git_state_mutation_1("check.sh", script).is_ok(),
            "read-only git commands must be allowed"
        );
    }

    #[test]
    fn sec_no_git_state_mutation_rule_denies_makefile_with_mutation() {
        let makefile = "clean:\n\tgit clean -fd\n\tgit checkout -- .\n";
        assert!(
            arm_sec_no_git_state_mutation_1("Makefile", makefile).is_err(),
            "Makefile with git clean -fd must be denied"
        );
    }

    #[test]
    fn sec_no_git_state_mutation_rule_is_registered_in_registry() {
        let found = RULE_REGISTRY
            .iter()
            .any(|e| e.id == "SEC-NO-GIT-STATE-MUTATION-1");
        assert!(
            found,
            "SEC-NO-GIT-STATE-MUTATION-1 must be in RULE_REGISTRY"
        );
    }
}
