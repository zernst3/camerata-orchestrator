//! Audit start and rescan calls, the model list, the job polling and the deterministic progress block.

use super::*;

/// A rule the user selected to audit against, carrying its per-repo binding. An empty
/// `repos` means PROJECT-LEVEL (every repo); a non-empty `repos` scopes the rule to just
/// those repos. The backend audits each repo against only the rules that apply to it, so a
/// multi-repo scan runs each repo against its own rules ∪ the project-level set.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct SelectedAuditRule {
    pub id: String,
    pub directive: String,
    pub repos: Vec<String>,
}

/// Serialize selected rules into the audit request shape (`{id, directive, repos}` each).
pub(in crate::cockpit) fn audit_rules_json(rules: &[SelectedAuditRule]) -> Vec<serde_json::Value> {
    rules
        .iter()
        .map(|r| serde_json::json!({ "id": r.id, "directive": r.directive, "repos": r.repos }))
        .collect()
}

/// The body of an inspection request, sent to the background-job route (the only start route since
/// #829 removed the synchronous one). The retired `thorough` option is not part of it:
/// calibration runs one pass per site whatever a client sends, so nothing in the request can
/// change that. It carries no model either: every model is the project's (Inspection settings),
/// which the server resolves when the request names none.
#[allow(clippy::too_many_arguments)]
pub(in crate::cockpit) fn audit_request_json(
    repos: &[String],
    rules: &[SelectedAuditRule],
    mode: &str,
    incremental: bool,
    deep: bool,
    run_ai_review: bool,
    run_deterministic: bool,
    max_cost_usd: Option<f64>,
) -> serde_json::Value {
    serde_json::json!({
        "repos": repos,
        "rules": audit_rules_json(rules),
        "mode": mode,
        "incremental": incremental,
        "deep": deep,
        "run_ai_review": run_ai_review,
        "run_deterministic": run_deterministic,
        "max_cost_usd": max_cost_usd,
    })
}

// ── Audit-integrated alternative recommendation: batched rescan + accept ───────────────────
// docs/design/2026-09-22_audit-integrated-alternatives.md — Phase 2 (UI). The server side
// (Phase 1) is done; this is the wire contract the two endpoints already speak.

/// One staged override: force `rule_id` to `chosen_option_id` on the next batched rescan.
/// Mirrors the server's `AlternativeOverride` request-body entry
/// (`POST /api/projects/:id/rescan-alternatives`).
#[derive(Clone, PartialEq, serde::Serialize)]
pub(in crate::cockpit) struct AlternativeOverride {
    pub rule_id: String,
    pub chosen_option_id: String,
}

/// Response body of `POST /api/projects/:id/rescan-alternatives`: `{ ok, message, findings,
/// recommendations }`. `findings` + `recommendations` cover ONLY the rescanned rules — the
/// caller merges them in place over the rest of the held audit report via
/// [`merge_rescanned_alternatives`]. `ok: false` (e.g. the backend `Blocked` compliance gate,
/// or every submitted override being invalid) carries the reason in `message`; the caller
/// surfaces it rather than silently failing.
#[derive(Clone, PartialEq, Default, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct RescanAlternativesResp {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub findings: Vec<FindingView>,
    #[serde(default)]
    pub recommendations: std::collections::HashMap<String, RuleRecommendationView>,
}

/// POST the batched rescan for exactly the given overridden rules. This is an AI call (it
/// re-runs the audit for the given rules, forced to the operator's chosen options) — the guard
/// here drives the background Bombe machine for the whole round trip, same as `poll_job` and
/// `propose_rules`. Returns `None` only on a network/transport/parse failure; a
/// server-reported `{ ok: false, message }` still deserializes into `Some(..)` so the caller
/// can read `message` (see this type's doc comment).
pub(in crate::cockpit) async fn rescan_alternatives(
    folder: &AppFolder,
    project_id: &str,
    overrides: &[AlternativeOverride],
) -> Option<RescanAlternativesResp> {
    let _guard = crate::loading::LoadingGuard::new();
    crate::server_line::sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/rescan-alternatives",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "overrides": overrides })),
    )
    .await
    .ok()?
    .json::<RescanAlternativesResp>()
    .await
    .ok()
}

/// Response body of `POST /api/projects/:id/accept-alternatives`: `{ ok, message?, accepted,
/// skipped }` (`accepted` is a COUNT, not a list — mirrors the server's
/// `accept_alternatives_handler`). `ruleset` is intentionally not modeled here: the caller
/// doesn't need to re-parse the project's full ruleset shape to reflect an accept — it already
/// knows which rules it asked to accept.
#[derive(Clone, PartialEq, Default, serde::Deserialize)]
pub(in crate::cockpit) struct AcceptAlternativesResp {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub accepted: usize,
    /// The rules nothing was saved for: not one of the project's yet, or with no recommendation.
    #[serde(default)]
    pub skipped: Vec<String>,
    /// The accepted option of every rule that has one, saved or not.
    #[serde(default)]
    pub options: std::collections::BTreeMap<String, String>,
    /// The rules whose option differs between repositories: nothing is saved before the answer.
    #[serde(default)]
    pub conflicts: Vec<OptionConflict>,
}

/// POST `accept-alternatives`. `rule_ids: None` accepts EVERY rule in the project's last-scan
/// recommendations (the server's `{}` "accept all" shape); `Some(ids)` scopes to that subset.
/// `choices` answers the rules the server asked about.
/// Not an AI call (it only persists the current selection into `chosen_option`), so — unlike
/// `rescan_alternatives` — this does NOT take a `LoadingGuard`; no model runs.
pub(in crate::cockpit) async fn accept_alternatives(
    project_id: &str,
    rule_ids: Option<&[String]>,
    choices: &std::collections::HashMap<String, String>,
) -> Option<AcceptAlternativesResp> {
    let mut body = match rule_ids {
        Some(ids) => serde_json::json!({ "rule_ids": ids }),
        None => serde_json::json!({}),
    };
    if !choices.is_empty() {
        body["choices"] = serde_json::json!(choices);
    }
    reqwest::Client::new()
        .post(format!(
            "{}/api/projects/{}/accept-alternatives",
            crate::bff_base(),
            project_id
        ))
        .json(&body)
        .send()
        .await
        .ok()?
        .json::<AcceptAlternativesResp>()
        .await
        .ok()
}

/// Merge a batched rescan's updated findings + recommendations into the audit report's
/// existing findings + recommendations, replacing ONLY the rescanned rules' rows — every other
/// rule's findings and recommendations are left untouched. Pure (no signals, no Dioxus), so the
/// merge is unit-tested directly; the call site just assigns the two returned values back onto
/// the held `ScanReportView`.
pub(in crate::cockpit) fn merge_rescanned_alternatives(
    existing_findings: &[FindingView],
    existing_recommendations: &std::collections::HashMap<String, RuleRecommendationView>,
    rescanned_rule_ids: &std::collections::HashSet<String>,
    new_findings: Vec<FindingView>,
    new_recommendations: std::collections::HashMap<String, RuleRecommendationView>,
) -> (
    Vec<FindingView>,
    std::collections::HashMap<String, RuleRecommendationView>,
) {
    let mut findings: Vec<FindingView> = existing_findings
        .iter()
        .filter(|f| !rescanned_rule_ids.contains(&f.rule_id))
        .cloned()
        .collect();
    findings.extend(new_findings);
    let mut recommendations = existing_recommendations.clone();
    for (rule_id, rec) in new_recommendations {
        recommendations.insert(rule_id, rec);
    }
    (findings, recommendations)
}

/// One model entry in a selector, sourced from `GET /api/models/registry`.
///
/// `label` carries a badge-enriched display string (e.g. "DeepSeek R1  $0.55/M · tool-use · 64K · cache").
/// `provider` groups the entry in `<optgroup>` elements ("claude" | "openrouter").
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct AuditModelOption {
    /// Badge-enriched display label. Built by [`model_badge_label`] at fetch time.
    pub label: String,
    /// The model id passed to the API / CLI (stable key; stored in project settings).
    pub id: String,
    /// Provider key: "claude" or "openrouter". Used for `<optgroup>` grouping.
    #[serde(default)]
    pub provider: String,
    /// Whether the model is free to call (prompt + completion price = 0).
    #[serde(default)]
    pub free: bool,
    /// Whether the model supports tool use.
    #[serde(default)]
    pub tool_use: bool,
    /// Context window in tokens.
    #[serde(default)]
    pub context: u64,
    /// USD per million tokens (input / output). Drives the pre-audit cost estimate.
    #[serde(default)]
    pub price_in: f64,
    #[serde(default)]
    pub price_out: f64,
    /// Whether this model supports prompt caching.
    #[serde(default)]
    pub caching: bool,
    /// Whether this model supports vision / multimodal input (images).
    /// Used to filter the Designer (vision) band model selector.
    #[serde(default)]
    pub vision: bool,
    /// Whether `price_in`/`price_out` are a real, known price. `false` for a live-fetched
    /// Anthropic model (Feature A) whose id isn't in the hardcoded price table yet —
    /// `model_badge_label` shows "price unknown" instead of a `$0`/`M` badge in that case,
    /// so an un-priced model never LOOKS free. Absent in older/mocked JSON defaults to
    /// `true` (every price this endpoint ever served before Feature A was known).
    #[serde(default = "default_price_known")]
    pub price_known: bool,
}

pub(super) fn default_price_known() -> bool {
    true
}

/// Build a badge-enriched display label from registry entry fields.
///
/// Format: "<display>  FREE · tool-use · 200K · cache"
/// Or for paid: "<display>  $0.55/M · tool-use · 64K · cache"
///
/// - Price: `FREE` if free, `price unknown` if `!price_known` (a live-fetched model absent
///   from the hardcoded price table — see [`AuditModelOption::price_known`]), else
///   `$<price_out>/M` (output price, compact).
/// - `tool-use`: always shown (absence as `no-tools` for OpenRouter models lacking it).
/// - Context: `<N>K` (e.g. `200K`, `64K`).
/// - `cache`: shown only when `caching` is true.
///
/// Badges are separated by ` · ` and appended after two spaces following the display name.
pub(super) fn model_badge_label(
    display: &str,
    free: bool,
    tool_use: bool,
    context: u64,
    price_out: f64,
    caching: bool,
    price_known: bool,
) -> String {
    let mut parts = Vec::<String>::new();

    // Price badge: FREE, "price unknown" (never a misleading $0), or $<price>/M.
    if free {
        parts.push("FREE".to_string());
    } else if !price_known {
        parts.push("price unknown".to_string());
    } else if price_out > 0.0 {
        // Compact price: show 2 sig figs but strip trailing zeros.
        // e.g. 15.0 → "$15/M", 0.55 → "$0.55/M", 3.0 → "$3/M"
        let formatted = if price_out >= 10.0 {
            format!("${:.0}/M", price_out)
        } else if price_out >= 1.0 {
            // Up to 1 decimal place, strip trailing zero.
            let s = format!("{:.1}", price_out);
            format!("${}/M", s.trim_end_matches('0').trim_end_matches('.'))
        } else {
            // Small prices: 2 decimal places, strip trailing zeros.
            let s = format!("{:.2}", price_out);
            format!("${}/M", s.trim_end_matches('0').trim_end_matches('.'))
        };
        parts.push(formatted);
    }

    // Tool-use: always shown (absence flagged for OpenRouter models).
    if tool_use {
        parts.push("tool-use".to_string());
    } else {
        parts.push("no-tools".to_string());
    }

    // Context window.
    if context > 0 {
        let ctx_k = context / 1000;
        parts.push(format!("{ctx_k}K"));
    }

    // Caching tag.
    if caching {
        parts.push("cache".to_string());
    }

    if parts.is_empty() {
        display.to_string()
    } else {
        format!("{}  {}", display, parts.join(" · "))
    }
}

/// Shape of the raw registry wire response from `GET /api/models/registry`.
#[derive(serde::Deserialize)]
pub(super) struct RegistryResp {
    models: Vec<RegistryEntryWire>,
    #[serde(default)]
    openrouter_fetched: bool,
    /// The fix stage's model the server resolved for the active project (additive field).
    /// Absent from an older server: the screen then shows no fix-stage price and says the model
    /// is unknown (fail closed).
    #[serde(default)]
    fix_model: Option<String>,
}

/// One entry from the registry wire response. Mirrors `camerata_api_types::model_registry::RegistryEntry` (subset, fields tolerated absent).
#[derive(serde::Deserialize)]
pub(super) struct RegistryEntryWire {
    id: String,
    display: String,
    provider: String,
    #[serde(default)]
    free: bool,
    #[serde(default)]
    tool_use: bool,
    #[serde(default)]
    context: u64,
    #[serde(default)]
    price_in: f64,
    #[serde(default)]
    price_out: f64,
    #[serde(default)]
    caching: bool,
    /// Whether the model supports vision / multimodal input (images).
    #[serde(default)]
    vision: bool,
    /// Whether `price_in`/`price_out` are a real, known price. See
    /// [`AuditModelOption::price_known`].
    #[serde(default = "default_price_known")]
    price_known: bool,
}

impl RegistryEntryWire {
    fn to_option(&self) -> AuditModelOption {
        AuditModelOption {
            label: model_badge_label(
                &self.display,
                self.free,
                self.tool_use,
                self.context,
                self.price_out,
                self.caching,
                self.price_known,
            ),
            id: self.id.clone(),
            provider: self.provider.clone(),
            free: self.free,
            tool_use: self.tool_use,
            context: self.context,
            price_in: self.price_in,
            price_out: self.price_out,
            caching: self.caching,
            vision: self.vision,
            price_known: self.price_known,
        }
    }
}

/// One repo's size for the pre-audit estimate, from `POST /api/onboard/preflight`: what the scan
/// will read from it, or why it cannot be read.
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(in crate::cockpit) struct RepoSizeView {
    pub repo: String,
    #[serde(default)]
    pub files: usize,
    #[serde(default)]
    pub code_chars: usize,
    #[serde(default)]
    pub error: Option<String>,
    /// The agent finder's figures for this repo (the server computes them with the one estimate
    /// function the command line prints from). `None` for a repo that could not be read.
    #[serde(default)]
    pub agent_finder: Option<AgentFinderSizeView>,
    /// Files over the read limit that the project's exclusion list does not name: the pre-start
    /// check lists them as a warning and leaves Start on.
    #[serde(default)]
    pub over_limit: Vec<OverLimitSizeView>,
    /// Files that declare themselves generated, and the lines in them: not read, not billed,
    /// searched for secrets only. The pre-start check states both.
    #[serde(default)]
    pub generated_files: usize,
    #[serde(default)]
    pub generated_lines: usize,
    /// The generated files' paths, as the server names them.
    #[serde(default)]
    pub generated_paths: Vec<String>,
    /// Hand-written files of a type the inspection does not read yet, as the server names them:
    /// not read, billed or searched for secrets. The pre-start check lists them.
    #[serde(default)]
    pub not_inspected_paths: Vec<String>,
    #[serde(default)]
    pub not_inspected_versions_only_paths: Vec<String>,
    /// Smart contract files (#855), as the server names them: not read, billed or searched for
    /// secrets. The pre-start check lists them as one row that expands to the files.
    #[serde(default)]
    pub smart_contract_paths: Vec<String>,
    /// The files of a type nothing reads or lists (#855), one entry per type with its line and
    /// files, as the server words them.
    #[serde(default)]
    pub unrecognized_types: Vec<NotReadTypeView>,
    /// One line per detected stack with no rule group of its own (#855), as the server words it.
    #[serde(default)]
    pub general_rules_only: Vec<String>,
    /// The read limit as a person reads it ("1 MB"), as the engine states it.
    #[serde(default)]
    pub read_limit: String,
    /// The largest over-limit file the secret checks still search ("20 MB"), as the engine states it.
    #[serde(default)]
    pub secret_search_limit: String,
    /// Patterns of Excluded by agreement that match no file in any repo (project-wide).
    #[serde(default)]
    pub unmatched_patterns: Vec<String>,
    /// One entry per unmatched pattern: why it never can, or empty.
    #[serde(default)]
    pub unmatched_reasons: Vec<String>,
    /// Patterns naming a repo that was not read, with the reason in `unchecked_reasons`.
    #[serde(default)]
    pub unchecked_patterns: Vec<String>,
    #[serde(default)]
    pub unchecked_reasons: Vec<String>,
    /// Patterns matching only files never read: a warning, with the reason in `warned_reasons`.
    #[serde(default)]
    pub warned_patterns: Vec<String>,
    #[serde(default)]
    pub warned_reasons: Vec<String>,
}

/// One type of file nothing reads or lists, as the preflight route sends it (#855).
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(in crate::cockpit) struct NotReadTypeView {
    /// "File type not recognized (.zzz, 2 files)".
    #[serde(default)]
    pub line: String,
    #[serde(default)]
    pub paths: Vec<String>,
}

/// One file over the read limit, as the preflight route sends it.
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(in crate::cockpit) struct OverLimitSizeView {
    pub path: String,
    #[serde(default)]
    pub bytes: u64,
    /// The path as a pattern writes it, as the server states it.
    #[serde(default)]
    pub display: String,
    /// Why it cannot be read when that is not the size limit, as the server states it.
    #[serde(default)]
    pub reason: String,
}

/// The pre-start block for a project's repo sizes: every file over the read limit (a warning), the
/// patterns that match nothing or cannot be checked (holds) and the never-read patterns (a
/// warning). `None` when there is nothing to show (or the sizes are not known yet).
pub(in crate::cockpit) fn over_limit_block_of(
    sizes: &Option<Vec<RepoSizeView>>,
) -> Option<camerata_ui_core::readiness::OverLimitBlock> {
    let sizes = sizes.as_ref()?;
    let limit = sizes
        .iter()
        .map(|s| s.read_limit.as_str())
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let files: Vec<camerata_ui_core::readiness::OverLimitFile> = sizes
        .iter()
        .flat_map(|s| {
            s.over_limit
                .iter()
                .map(|f| camerata_ui_core::readiness::OverLimitFile {
                    repo: s.repo.clone(),
                    path: f.path.clone(),
                    display: f.display.clone(),
                    reason: f.reason.clone(),
                    bytes: f.bytes,
                })
        })
        .collect();
    let unmatched = sizes
        .iter()
        .find(|s| !s.unmatched_patterns.is_empty())
        .map(|s| s.unmatched_patterns.clone())
        .unwrap_or_default();
    let notes = sizes
        .iter()
        .find(|s| !s.unmatched_patterns.is_empty())
        .map(|s| s.unmatched_reasons.clone())
        .unwrap_or_default();
    let unchecked: Vec<String> = sizes
        .iter()
        .find(|s| !s.unchecked_patterns.is_empty())
        .map(|s| {
            s.unchecked_patterns
                .iter()
                .zip(
                    s.unchecked_reasons
                        .iter()
                        .chain(std::iter::repeat(&String::new())),
                )
                .map(|(p, r)| {
                    if r.is_empty() {
                        p.clone()
                    } else {
                        format!("{p} ({r})")
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let warned: Vec<(String, String)> = sizes
        .iter()
        .find(|s| !s.warned_patterns.is_empty())
        .map(|s| {
            s.warned_patterns
                .iter()
                .cloned()
                .zip(
                    s.warned_reasons
                        .iter()
                        .cloned()
                        .chain(std::iter::repeat(String::new())),
                )
                .collect()
        })
        .unwrap_or_default();
    let secret_limit = sizes
        .iter()
        .map(|s| s.secret_search_limit.as_str())
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let generated_files: usize = sizes.iter().map(|s| s.generated_files).sum();
    let generated_lines: usize = sizes.iter().map(|s| s.generated_lines).sum();
    let generated_paths: Vec<String> = sizes
        .iter()
        .flat_map(|s| s.generated_paths.iter().cloned())
        .collect();
    let not_inspected_paths: Vec<String> = sizes
        .iter()
        .flat_map(|s| s.not_inspected_paths.iter().cloned())
        .collect();
    let versions_only_paths: Vec<String> = sizes
        .iter()
        .flat_map(|s| s.not_inspected_versions_only_paths.iter().cloned())
        .collect();
    // #855: smart contract code as one row, then each type nothing reads or lists, every row
    // expanding to its files; and the stacks read under the general rules only, named with their
    // repo when several are read.
    let smart_contract_paths: Vec<String> = sizes
        .iter()
        .flat_map(|s| s.smart_contract_paths.iter().cloned())
        .collect();
    let mut not_read_rows: Vec<camerata_ui_core::readiness::NotReadRow> =
        camerata_ui_core::readiness::smart_contract_row(smart_contract_paths)
            .into_iter()
            .collect();
    let several = sizes.len() > 1;
    not_read_rows.extend(sizes.iter().flat_map(|s| {
        s.unrecognized_types
            .iter()
            .map(move |t| camerata_ui_core::readiness::NotReadRow {
                line: if several {
                    format!("{}, {}", s.repo, t.line)
                } else {
                    t.line.clone()
                },
                paths: t.paths.clone(),
            })
    }));
    let general_rules_only: Vec<String> = sizes
        .iter()
        .flat_map(|s| {
            s.general_rules_only.iter().map(move |line| {
                if several {
                    format!("{}, {line}", s.repo)
                } else {
                    line.clone()
                }
            })
        })
        .collect();
    camerata_ui_core::readiness::over_limit_block(limit, files, unmatched, notes, unchecked, warned)
        // Generated files, files of a type not inspected yet or not recognized, or a stack read
        // under the general rules only, alone still make a block: it is a statement, not a hold.
        .or_else(|| {
            (generated_files > 0
                || !not_inspected_paths.is_empty()
                || !versions_only_paths.is_empty()
                || !not_read_rows.is_empty()
                || !general_rules_only.is_empty())
            .then(camerata_ui_core::readiness::OverLimitBlock::default)
        })
        .map(|block| {
            block
                .with_secret_limit(secret_limit)
                .with_generated(generated_files, generated_lines)
                .with_generated_paths(generated_paths)
                .with_not_inspected_paths(not_inspected_paths)
                .with_not_inspected_versions_only_paths(versions_only_paths)
                .with_not_read_rows(not_read_rows)
                .with_general_rules_only(general_rules_only)
        })
}

/// Remove one pattern from Excluded by agreement (`POST /api/projects/:id/scan-exclusions/remove`).
pub(in crate::cockpit) async fn remove_exclusion_pattern(
    project_id: &str,
    pattern: &str,
) -> Result<Vec<String>, String> {
    let resp = reqwest::Client::new()
        .post(format!(
            "{}/api/projects/{}/scan-exclusions/remove",
            crate::bff_base(),
            project_id
        ))
        .json(&serde_json::json!({ "pattern": pattern }))
        .send()
        .await
        .map_err(|_| "The server could not be reached.".to_string())?;
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|_| "The server's answer could not be read.".to_string())?;
    if body.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Ok(body
            .get("project")
            .and_then(|p| p.get("scan_exclusions"))
            .and_then(|l| serde_json::from_value::<Vec<String>>(l.clone()).ok())
            .unwrap_or_default())
    } else {
        Err(body
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("The pattern could not be removed.")
            .to_string())
    }
}

/// Exclude one file by agreement: add its exact path to the project's exclusion list
/// (`POST /api/projects/:id/scan-exclusions/add`). The server's reason on a refusal, else `Ok`.
pub(in crate::cockpit) async fn exclude_file_by_agreement(
    project_id: &str,
    repo: &str,
    path: &str,
) -> Result<Vec<String>, String> {
    let resp = reqwest::Client::new()
        .post(format!(
            "{}/api/projects/{}/scan-exclusions/add",
            crate::bff_base(),
            project_id
        ))
        .json(&serde_json::json!({ "repo": repo, "path": path }))
        .send()
        .await
        .map_err(|_| "The server could not be reached.".to_string())?;
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|_| "The server's answer could not be read.".to_string())?;
    if body.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Ok(body
            .get("project")
            .and_then(|p| p.get("scan_exclusions"))
            .and_then(|l| serde_json::from_value::<Vec<String>>(l.clone()).ok())
            .unwrap_or_default())
    } else {
        Err(body
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("The file could not be excluded.")
            .to_string())
    }
}

/// The agent finder's pre-flight figures for one repo, as the preflight route sends them.
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(in crate::cockpit) struct AgentFinderSizeView {
    pub pieces: usize,
    /// The extra calls across the pieces: one for a repository cut into two or more.
    #[serde(default)]
    pub joints_calls: usize,
    pub expected_usd: f64,
    pub low_usd: f64,
    pub high_usd: f64,
    /// The Finder model has too few recorded runs for a token fit of its own (GitHub #715).
    #[serde(default)]
    pub less_certain: bool,
    /// The registry has no prices for the Finder model, so the default model's prices were used.
    #[serde(default)]
    pub default_prices: bool,
}

/// Ask the server how big each repo is as the scan will read it. The scan chunks and calibrates
/// every repo on its own, so a project of several repos is estimated repo by repo, not as one
/// stream of code. `None` when the server cannot be reached (the caller falls back to the one
/// total it already has).
pub(in crate::cockpit) async fn fetch_repo_sizes(repos: &[String]) -> Option<Vec<RepoSizeView>> {
    reqwest::Client::new()
        .post(format!("{}/api/onboard/preflight", crate::bff_base()))
        .json(&serde_json::json!({ "repos": repos }))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct AuditModelsResp {
    pub models: Vec<AuditModelOption>,
    /// The default model id to pre-select. For the registry this is the first Claude model.
    #[serde(default)]
    pub default: String,
    /// Whether the OpenRouter portion of the registry has been fetched.
    #[serde(default)]
    pub openrouter_fetched: bool,
    /// The fix stage's model the server resolved for the active project with the same resolver
    /// and `fix_on_haiku` setting the run reads. The estimate names and prices only this model;
    /// `None` (an older server or a missing field) shows no fix-stage price and says the model
    /// is unknown.
    #[serde(default)]
    pub fix_model: Option<String>,
}

impl AuditModelsResp {
    /// Return models grouped by provider for `<optgroup>` rendering.
    /// Each group is `(group_label, entries)`. Claude always comes first.
    pub fn grouped(&self) -> Vec<(&'static str, Vec<&AuditModelOption>)> {
        let claude: Vec<&AuditModelOption> = self
            .models
            .iter()
            .filter(|m| m.provider == "claude")
            .collect();
        let openrouter: Vec<&AuditModelOption> = self
            .models
            .iter()
            .filter(|m| m.provider == "openrouter")
            .collect();
        let mut groups = Vec::new();
        if !claude.is_empty() {
            groups.push(("Claude (subscription)", claude));
        }
        if !openrouter.is_empty() {
            groups.push(("OpenRouter", openrouter));
        }
        groups
    }

    /// Return only vision-capable models, grouped by provider.
    // dead_code: the Designer (vision) band selector now lists ALL models (06003633), so the
    // vision-only grouping is unwired; kept (with its tests) because
    // The UI-core extraction notes list it among the pure logic to extract.
    #[allow(dead_code)]
    pub fn vision_grouped(&self) -> Vec<(&'static str, Vec<&AuditModelOption>)> {
        let claude: Vec<&AuditModelOption> = self
            .models
            .iter()
            .filter(|m| m.provider == "claude" && m.vision)
            .collect();
        let openrouter: Vec<&AuditModelOption> = self
            .models
            .iter()
            .filter(|m| m.provider == "openrouter" && m.vision)
            .collect();
        let mut groups = Vec::new();
        if !claude.is_empty() {
            groups.push(("Claude (subscription)", claude));
        }
        if !openrouter.is_empty() {
            groups.push(("OpenRouter", openrouter));
        }
        groups
    }
}

/// Fetch the model registry (`GET /api/models/registry`) and map entries to selector options.
///
/// Falls back gracefully: if OpenRouter key is not set, only Claude entries are returned.
/// Returns `None` only when the server is unreachable.
pub(in crate::cockpit) async fn fetch_audit_models() -> Option<AuditModelsResp> {
    let resp = reqwest::get(format!("{}/api/models/registry", crate::bff_base()))
        .await
        .ok()?
        .json::<RegistryResp>()
        .await
        .ok()?;

    let models: Vec<AuditModelOption> = resp.models.iter().map(|e| e.to_option()).collect();
    // Default = first Claude model (Opus), or first model overall if no Claude entries.
    let default = models
        .iter()
        .find(|m| m.provider == "claude")
        .or_else(|| models.first())
        .map(|m| m.id.clone())
        .unwrap_or_default();

    Some(AuditModelsResp {
        models,
        default,
        openrouter_fetched: resp.openrouter_fetched,
        fix_model: resp.fix_model,
    })
}

/// The live deterministic panel over a moving job (#198), from the real inspection screen.
#[cfg(test)]
#[path = "det_panel_truth_tests.rs"]
mod det_panel_truth_tests;

/// A wait the provider asked for shows in place of the stall warning (#948), from the real
/// inspection screen.
#[cfg(test)]
#[path = "provider_wait_tests.rs"]
mod provider_wait_tests;

/// One deterministic-scan tool's live progress (mirror of the server's `DetToolProgress`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct DetToolProgressView {
    #[serde(default)]
    pub tool: String,
    /// `starting` (queued) | `running` | `done` | `not_checked`.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub findings: usize,
    /// Why a `not_checked` tool checked nothing, in the run record's words (#198).
    #[serde(default)]
    pub reason: Option<String>,
}

/// How one tool's row reads on the deterministic panel (#198): its class, its glyph and the
/// words beside its name. A tool the server has not started is queued; a tool that ended without
/// checking anything says so and never shows a findings count, so it cannot read as a clean
/// zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::cockpit) struct DetToolRow {
    pub class: &'static str,
    pub glyph: &'static str,
    pub state: String,
    pub reason: Option<String>,
}

pub(in crate::cockpit) fn det_tool_row(t: &DetToolProgressView) -> DetToolRow {
    match t.status.as_str() {
        "done" => DetToolRow {
            class: "det-tool det-tool-done",
            glyph: "\u{2713}",
            state: format!("{} finding(s)", t.findings),
            reason: None,
        },
        "running" => DetToolRow {
            class: "det-tool det-tool-running",
            glyph: "\u{2026}",
            state: "running".to_string(),
            reason: None,
        },
        "not_checked" => DetToolRow {
            class: "det-tool det-tool-not-checked",
            glyph: "\u{25cb}",
            state: "not checked".to_string(),
            reason: t.reason.clone().filter(|r| !r.trim().is_empty()),
        },
        // `starting` is the server's word for a tool registered and not started yet; any word
        // this build does not know is not shown as progress either.
        _ => DetToolRow {
            class: "det-tool det-tool-starting",
            glyph: "\u{00b7}",
            state: "queued".to_string(),
            reason: None,
        },
    }
}

/// The panel's count: the tools that ended out of all of them, and how many of those checked
/// nothing (#198), so "2/2 tools" never hides a tool that did not check anything.
pub(in crate::cockpit) fn det_progress_count(progress: &DetProgressView) -> String {
    let not_checked = progress
        .tools
        .iter()
        .filter(|t| t.status == "not_checked")
        .count();
    if not_checked == 0 {
        format!("{}/{} tools", progress.done, progress.total)
    } else {
        format!(
            "{}/{} tools, {not_checked} not checked",
            progress.done, progress.total
        )
    }
}

/// The deterministic pass's progress (mirror of the server's `DetProgress`): per-tool rows
/// plus an overall done/total. Drives the "Deterministic scan" progress component.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct DetProgressView {
    #[serde(default)]
    pub tools: Vec<DetToolProgressView>,
    #[serde(default)]
    pub done: usize,
    #[serde(default)]
    pub total: usize,
}

/// A polled async-audit job (`GET /api/onboard/audit/job/:id`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct JobStateView {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub done: usize,
    #[serde(default)]
    pub total: usize,
    /// Passes refused (spend limit) that did not run; not part of `done`.
    #[serde(default)]
    pub not_run: usize,
    #[serde(default)]
    pub findings: Vec<FindingView>,
    /// Live deterministic-pass progress (floor + preview tools). Empty until a tool registers.
    #[serde(default)]
    pub deterministic: DetProgressView,
    #[serde(default)]
    pub report: Option<ScanReportView>,
    #[serde(default)]
    pub message: Option<String>,
    /// Batch mode (#61): the Anthropic Message Batch id currently being processed
    /// (`msgbatch_01...`). Surfaced in the job-progress status line so the user can
    /// look it up in the Anthropic console. `None` for parallel/sequential mode jobs.
    #[serde(default)]
    pub batch_id: Option<String>,
    /// The cost checkpoint of a run with a spend limit: spent against the approved amount, and
    /// the pause when the run stopped before going over. `None` for a run with no limit.
    #[serde(default)]
    pub cost_checkpoint: Option<camerata_api_types::cost_checkpoint::CostCheckpoint>,
    /// The rule file a start was refused on (#816): the rule library did not load in full and
    /// this is the first rule file the refusal names. `None` for any other failure, and when the
    /// refusal names only the library folder.
    #[serde(default)]
    pub rule_file: Option<RuleFileProblemView>,
}

/// One rule file that did not load, as a refused start names it (`camerata_server::RuleFileProblem`):
/// what the Start inspection error band's **Show** opens the Rules screen at.
#[derive(Clone, PartialEq, Eq, Debug, Default, serde::Deserialize, serde::Serialize)]
pub(crate) struct RuleFileProblemView {
    /// The file's full path.
    #[serde(default)]
    pub path: String,
    /// What is wrong with it, in one line.
    #[serde(default)]
    pub problem: String,
}

/// The rule file the Rules screen opens at (#816): set by the Start inspection error band's
/// **Show**, read by the Rules screen, which shows the file and its problem at its top. Provided
/// by the cockpit; `None` when nothing was shown.
#[derive(Clone, Copy)]
pub(crate) struct RuleFileFocus(pub Signal<Option<RuleFileProblemView>>);

/// Forget the last start's failure when a new start (or a resume) begins: the failure banner's
/// message and file, and the Rules screen's band for that file, so no band outlives the start
/// that showed it.
pub(crate) fn forget_job_failure(
    mut message: Signal<Option<String>>,
    mut file: Signal<Option<RuleFileProblemView>>,
    focus: Option<RuleFileFocus>,
) {
    message.set(None);
    file.set(None);
    if let Some(RuleFileFocus(mut focus)) = focus {
        focus.set(None);
    }
}

/// Full envelope for `GET /api/onboard/audit/job/:id` — the server wraps
/// `JobState` under a `job:` key alongside stall/cancel metadata.
#[derive(Clone, serde::Deserialize, Default)]
pub(in crate::cockpit) struct JobStatusEnvelope {
    pub job: JobStateView,
    /// Milliseconds since last job progress update. `None` if no activity recorded yet.
    #[serde(default)]
    pub idle_ms: Option<u128>,
    /// True if a cancel has been requested for this job.
    // dead_code: part of the documented `GET .../job/:id` wire contract, deserialized "for
    // future use" (docs/decisions/2026-06-23_stall_ui_warn_stop_thresholds.md); the UI does
    // not yet surface a "cancelling" state. Only tests read it today.
    #[allow(dead_code)]
    #[serde(default)]
    pub cancel_requested: bool,
    /// A wait the provider asked for, while one runs (#948): the live view shows it in place of
    /// the stall warning. Absent when the job is not waiting on the provider.
    #[serde(default)]
    pub provider_wait: Option<ProviderWaitView>,
}

/// A wait the provider asked for, as the job poll serves it (#948): a rate limit or an overload
/// the scan is waiting out, and how long until the retry goes out.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub(in crate::cockpit) struct ProviderWaitView {
    /// `rate_limit` or `overload`.
    pub reason: String,
    /// Milliseconds until the retry goes out, as of the poll.
    pub retry_in_ms: u128,
}

/// The live view's line for a wait the provider asked for: "Waiting on the provider's rate
/// limit, retrying in 3m 20s". An overload says so; a reason this screen does not know reads as
/// the provider asking to wait, never as a rate limit it may not be.
pub(in crate::cockpit) fn provider_wait_line(wait: &ProviderWaitView) -> String {
    let what = match wait.reason.as_str() {
        "rate_limit" => "Waiting on the provider's rate limit",
        "overload" => "Waiting out a provider overload",
        _ => "Waiting on the provider",
    };
    if wait.retry_in_ms < 1_000 {
        format!("{what}, retrying now")
    } else {
        format!(
            "{what}, retrying in {}",
            crate::cockpit::format_idle(wait.retry_in_ms)
        )
    }
}

/// The execution mode a scan job is started with for the picked scan mode. "Background job" is
/// the server's default (`auto`); every other pick is kept, because it decides how the model is
/// called. EVERY pick runs as a saved job (see `ScanResults`): the plain request path saved no
/// run, so its incomplete result could not be resumed, and the server no longer has it (#829).
pub(in crate::cockpit) fn job_exec_mode(picked: &str) -> String {
    if picked == "job" {
        "auto".to_string()
    } else {
        picked.to_string()
    }
}

/// Mode 3: START an async audit job, returning its id (the request returns immediately), or why it
/// did not start.
/// `deep` forwards the opt-in deep compliance & security tier (#55); the server
/// runs the three lenses after the standard audit completes and attaches the result
/// to the final job report's `deep` field.
#[allow(clippy::too_many_arguments)]
pub(in crate::cockpit) async fn audit_job_start(
    folder: &AppFolder,
    repos: &[String],
    rules: &[SelectedAuditRule],
    exec_mode: &str,
    incremental: bool,
    deep: bool,
    run_ai_review: bool,
    run_deterministic: bool,
    max_cost_usd: Option<f64>,
) -> Result<String, String> {
    let body = audit_request_json(
        repos,
        rules,
        exec_mode,
        incremental,
        deep,
        run_ai_review,
        run_deterministic,
        max_cost_usd,
    );
    let request = reqwest::Client::new()
        .post(format!("{}/api/onboard/audit/start", crate::bff_base()))
        .json(&body);
    let resp = crate::server_line::sent(folder, request).await?;
    let answer: serde_json::Value = resp.json().await.unwrap_or_default();
    match answer["job_id"].as_str() {
        Some(id) => Ok(id.to_string()),
        None => Err(crate::server_line::refusal(&answer)
            .unwrap_or("the request to submit it failed.")
            .to_string()),
    }
}

/// Recommend a scan mode by the scanned codebase's SCALE (the design's auto-select):
/// multi-repo or a large codebase → Background job (decoupled, walk-away); otherwise
/// `auto`, the server's default (a Message Batch on the API backend, real time on the CLI
/// backend; `camerata_server::ai_audit::resolve_scan_mode`). Parallel and Sequential are never
/// auto-recommended: picking one forces real time. The user can always change it.
pub(in crate::cockpit) fn recommend_scan_mode(report: &ScanReportView) -> String {
    if report.repos.len() > 1 || report.files_scanned > 150 {
        "job".to_string()
    } else {
        "auto".to_string()
    }
}

/// Poll an async audit job for progress + incremental findings + the final report.
/// What "Run what remains" would do: shown before it starts (mirror of the server's preview).
#[derive(Clone, PartialEq, serde::Deserialize, Default, Debug)]
pub(in crate::cockpit) struct ResumePlanView {
    /// The parts that remain, the stored and unsent calls and the estimate, ready to show.
    #[serde(default)]
    pub text: String,
    /// Why the resume cannot start now, in plain words; `None` when it can.
    #[serde(default)]
    pub refusal: Option<String>,
    /// The spend limit the run was saved with; `None` when it had none. The confirmation
    /// prefills its limit field with it.
    #[serde(default)]
    pub saved_limit_usd: Option<f64>,
}

/// Fetch the resume plan of a saved run.
pub(in crate::cockpit) async fn resume_plan(run_id: &str) -> Result<ResumePlanView, String> {
    let resp = reqwest::get(format!(
        "{}/api/inspections/{run_id}/plan",
        crate::bff_base()
    ))
    .await
    .map_err(|e| format!("could not reach the app's server: {e}"))?;
    if !resp.status().is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        return Err(body["error"]
            .as_str()
            .unwrap_or("that run is not saved any more")
            .to_string());
    }
    resp.json::<ResumePlanView>()
        .await
        .map_err(|e| format!("the plan could not be read: {e}"))
}

/// The resume route of a saved run, with the spend limit the operator approved when there is one.
pub(in crate::cockpit) fn resume_url(base: &str, run_id: &str, limit: Option<f64>) -> String {
    let route = format!("{base}/api/inspections/{run_id}/resume");
    match limit {
        Some(usd) => format!("{route}?max_cost_usd={usd:.2}"),
        None => route,
    }
}

/// Start the resume of a saved run as a background job; returns the job id, or the plain reason.
pub(in crate::cockpit) async fn resume_start(
    folder: &AppFolder,
    run_id: &str,
) -> Result<String, String> {
    resume_start_at(folder, run_id, None).await
}

/// [`resume_start`] at a raised spend limit (the operator approved a paused run's new estimate).
pub(in crate::cockpit) async fn resume_start_at(
    folder: &AppFolder,
    run_id: &str,
    limit: Option<f64>,
) -> Result<String, String> {
    let resp = crate::server_line::sent(
        folder,
        reqwest::Client::new().post(resume_url(&crate::bff_base(), run_id, limit)),
    )
    .await
    .map_err(|e| format!("could not reach the app's server: {e}"))?;
    let ok = resp.status().is_success();
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    if ok {
        body["job_id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "the server did not return a job".to_string())
    } else {
        Err(crate::server_line::refusal(&body)
            .unwrap_or("the run could not be resumed")
            .to_string())
    }
}

/// A diagnostic bundle the app made for a saved inspection (mirror of the server's answer to
/// `POST /api/inspections/:id/diagnostic-bundle`).
#[derive(Clone, PartialEq, serde::Deserialize, Default, Debug)]
pub(in crate::cockpit) struct DiagnosticBundleView {
    /// What the bundle holds, in plain words, to read before passing it on.
    #[serde(default)]
    pub preview: String,
    /// Where the bundle was saved on this computer.
    #[serde(default)]
    pub json: String,
    /// Plain notes (a part of the inspection that could not be included, a folder others can
    /// read).
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Make the diagnostic bundle of a saved inspection; the bundle, or the server's plain reason.
pub(in crate::cockpit) async fn make_diagnostic_bundle(
    run_id: &str,
) -> Result<DiagnosticBundleView, String> {
    let resp = reqwest::Client::new()
        .post(format!(
            "{}/api/inspections/{run_id}/diagnostic-bundle",
            crate::bff_base()
        ))
        .send()
        .await
        .map_err(|e| format!("could not reach the app's server: {e}"))?;
    if !resp.status().is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        return Err(body["error"]
            .as_str()
            .unwrap_or("the bundle could not be made")
            .to_string());
    }
    resp.json::<DiagnosticBundleView>()
        .await
        .map_err(|e| format!("the bundle's answer could not be read: {e}"))
}

/// The whole of "Run what remains" for one run, with the Bombe held from the first request to the
/// end of the polling: the guard is the first thing built, so it covers the start request, the
/// job's whole run (`poll`) and every early return. `start` and `poll` are the requests, passed in
/// so the flow is testable without a server.
pub(in crate::cockpit) async fn run_what_remains<S, SF, P, PF>(
    loading_count: crate::loading::LoadingCount,
    start: S,
    poll: P,
) -> Result<(), String>
where
    S: FnOnce() -> SF,
    SF: std::future::Future<Output = Result<String, String>>,
    P: FnOnce(String) -> PF,
    PF: std::future::Future<Output = ()>,
{
    let _guard = crate::loading::LoadingGuard::from_count(loading_count);
    let job_id = start().await?;
    poll(job_id).await;
    Ok(())
}

/// What one poll of a job came back with.
pub(in crate::cockpit) enum PollAnswer {
    /// The job's state.
    Status(Box<JobStatusEnvelope>),
    /// A definite answer that the server does not know this job (a 200 with null: the server
    /// restarted, so the job is certainly not running).
    Unknown,
    /// No usable answer (a network error, a bad status, a body that is not a job): the job may be
    /// fine.
    NoAnswer,
}

pub(in crate::cockpit) async fn audit_job_poll_answer(job_id: &str) -> PollAnswer {
    let Ok(resp) = reqwest::get(format!(
        "{}/api/onboard/audit/job/{}",
        crate::bff_base(),
        job_id
    ))
    .await
    else {
        return PollAnswer::NoAnswer;
    };
    if !resp.status().is_success() {
        return PollAnswer::NoAnswer;
    }
    match resp.json::<Option<JobStatusEnvelope>>().await {
        Ok(Some(env)) => PollAnswer::Status(Box::new(env)),
        Ok(None) => PollAnswer::Unknown,
        Err(_) => PollAnswer::NoAnswer,
    }
}

pub(in crate::cockpit) async fn audit_job_poll(job_id: &str) -> Option<JobStatusEnvelope> {
    match audit_job_poll_answer(job_id).await {
        PollAnswer::Status(env) => Some(*env),
        PollAnswer::Unknown | PollAnswer::NoAnswer => None,
    }
}

/// Drive an async audit job to completion: poll every ~1.5s, update progress + (on done) the
/// final report, clearing the shared `active_audit_job` so a later mount doesn't re-resume.
/// Shared by the manual start AND the resume-on-mount path. It ends when the server says how the
/// job ended or that it does not know it (it restarted). Without an answer it says so and goes on.
///
/// SILENT-DEATH FIX: `failed` used to clear the spinner and stop, with nothing else — the
/// job's `message` (the server's `jobs.fail` reason) was read off the wire but never shown
/// anywhere, so a failed background scan looked EXACTLY like nothing had happened. Same gap
/// on the "job vanished" path: no report, no message, no signal it even ran.
/// Both paths now set `job_failed_message`, which `ScanJobFailedBanner` renders
/// unconditionally (not gated on a report existing, since a failed/vanished job never
/// produces one).
///
/// BOMBE-SILENT-MISS FIX: this used to take its guard via `LoadingGuard::new()`, resolving the
/// `LoadingCount` context from WITHIN this function's own body — which runs inside a detached
/// `spawn`ed task (both call sites `.await` this from inside `spawn(async move { .. })` / a
/// `use_future`). Context resolution there is not reliable (see the pitfall note on
/// `LoadingGuard::new`), so the guard could silently no-op and the Bombe would never animate for
/// a running scan. `loading_count` is now REQUIRED and must be captured by the caller in its own
/// render-scope body (`use_context::<LoadingCount>()`) before the `spawn`/`use_future`, then
/// passed straight through here.
#[allow(clippy::too_many_arguments)]
pub(in crate::cockpit) async fn poll_job(
    jid: String,
    mut audit: Signal<Option<ScanReportView>>,
    mut auditing: Signal<bool>,
    mut job_progress: Signal<Option<(usize, usize, usize, usize)>>,
    // Live DETERMINISTIC-pass progress (floor + preview tools), rendered by the
    // "Deterministic scan" component above the AI agent-activity drawer. `None` clears it.
    mut det_progress: Signal<Option<DetProgressView>>,
    // The run's cost checkpoint as of the latest poll. Kept after the job ends so the panel
    // shows a pause the run stopped on; a poll without one leaves the last in place.
    mut cost_checkpoint: Signal<Option<camerata_api_types::cost_checkpoint::CostCheckpoint>>,
    mut active_audit_job: Signal<Option<String>>,
    mut scan_idle_ms: Signal<Option<u128>>,
    // The wait the provider asked for as of the latest poll (#948), shown in place of the stall
    // warning; cleared when the poll ends.
    mut scan_provider_wait: Signal<Option<ProviderWaitView>>,
    // Set on `failed` (with the server's reason) or when the job vanishes mid-poll; cleared
    // by the caller when a fresh scan starts. `None` renders nothing (`ScanJobFailedBanner`).
    mut job_failed_message: Signal<Option<String>>,
    // The rule file a refused start names (#816), set beside the message on `failed` (and
    // cleared on every other end), for the banner's Show.
    mut job_failed_rule_file: Signal<Option<RuleFileProblemView>>,
    // Captured by the CALLER in its component render scope (never resolved from context in
    // here) — see the BOMBE-SILENT-MISS note above.
    loading_count: crate::loading::LoadingCount,
) {
    // Loading guard held for the ENTIRE poll loop so the Bombe machine stays
    // active until the background job reports done/failed/cancelled.
    let _guard = crate::loading::LoadingGuard::from_count(loading_count);
    let mut misses = 0u32;
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        let answer = audit_job_poll_answer(&jid).await;
        match answer {
            PollAnswer::Unknown => {
                // The server answered, and it does not know the job: it restarted, so the job is
                // certainly not running. Nothing to wait for and nothing to keep.
                job_failed_message.set(Some(JOB_GONE_MESSAGE.to_string()));
                job_failed_rule_file.set(None);
                auditing.set(false);
                job_progress.set(None);
                det_progress.set(None);
                active_audit_job.set(None);
                break;
            }
            PollAnswer::Status(js) => {
                if misses >= LOST_AFTER {
                    job_failed_message.set(None);
                }
                misses = 0;
                scan_idle_ms.set(js.idle_ms);
                scan_provider_wait.set(js.provider_wait.clone());
                job_progress.set(Some((
                    js.job.done,
                    js.job.total,
                    js.job.findings.len(),
                    js.job.not_run,
                )));
                // Surface the deterministic progress whenever any tool has registered, so the
                // component appears the moment the floor starts (not only once findings land).
                if js.job.deterministic.total > 0 {
                    det_progress.set(Some(js.job.deterministic.clone()));
                }
                if js.job.cost_checkpoint.is_some() {
                    cost_checkpoint.set(js.job.cost_checkpoint.clone());
                }
                match js.job.status.as_str() {
                    "done" => {
                        audit.set(js.job.report);
                        auditing.set(false);
                        job_progress.set(None);
                        det_progress.set(None);
                        active_audit_job.set(None);
                        break;
                    }
                    "failed" => {
                        job_failed_message.set(Some(js.job.message.clone().unwrap_or_else(|| {
                            "The scan failed for an unspecified reason.".to_string()
                        })));
                        job_failed_rule_file.set(js.job.rule_file.clone());
                        auditing.set(false);
                        job_progress.set(None);
                        det_progress.set(None);
                        active_audit_job.set(None);
                        break;
                    }
                    "cancelled" => {
                        auditing.set(false);
                        job_progress.set(None);
                        det_progress.set(None);
                        active_audit_job.set(None);
                        break;
                    }
                    _ => {}
                }
            }
            PollAnswer::NoAnswer => {
                misses += 1;
                if misses == LOST_AFTER {
                    // Every scan is a saved job, so failed polls prove nothing about the job: it
                    // may well still be running (and paying) on the server. The screen says so and
                    // goes on asking, because the app starts a server that is gone again. The scan
                    // still counts as running here, so no second paid run can be started.
                    job_failed_message.set(Some(LOST_CONTACT_MESSAGE.to_string()));
                    job_failed_rule_file.set(None);
                    job_progress.set(None);
                    det_progress.set(None);
                }
            }
        }
    }
    // A wait shows only while the job is followed: a later scan never starts on this one's.
    scan_provider_wait.set(None);
}

/// What the screen says when the server answers that it does not know the scan's job: it was
/// restarted, so the job is certainly dead. The scan itself is saved.
pub(in crate::cockpit) const JOB_GONE_MESSAGE: &str = "The scan is no longer running: the server was restarted and lost the job. It is saved. Open it from the saved inspections and use Run what remains.";

/// After how many polls in a row without an answer the screen says so.
pub(super) const LOST_AFTER: u32 = 3;

/// What the screen says when the scan's status cannot be read [`LOST_AFTER`] times in a row. The
/// scan is saved and may still be running on the server, so it must not be started again.
pub(in crate::cockpit) const LOST_CONTACT_MESSAGE: &str = "Lost contact with the scan. It may still be running on the server, and it is saved, so do not start it again. The app keeps asking and shows here where it stands as soon as the server answers.";

/// The "Deterministic scan" progress component — rendered ABOVE the AI agent-activity drawer.
/// Shows the deterministic pass's per-tool state (start/run/done + findings count) and an
/// overall done/total bar. It's the PRIMARY progress view in deterministic-only mode, where
/// the AI drawer is empty. Styled to match the existing job-progress UI.
#[component]
pub(in crate::cockpit) fn DeterministicProgress(progress: DetProgressView) -> Element {
    let pct = (progress.done * 100)
        .checked_div(progress.total)
        .unwrap_or(0)
        .min(100);
    rsx! {
        div { class: "det-progress",
            div { class: "det-progress-head",
                span { class: "det-progress-title", "Deterministic scan" }
                span { class: "det-progress-count", "{det_progress_count(&progress)}" }
            }
            div { class: "det-progress-track",
                div { class: "det-progress-fill", style: "width: {pct}%" }
            }
            div { class: "det-progress-tools",
                for t in progress.tools.iter() {
                    {
                        let label = det_tool_label(&t.tool);
                        let row = det_tool_row(t);
                        rsx! {
                            div { key: "{t.tool}", class: "{row.class}", "data-status": "{t.status}",
                                span { class: "det-tool-glyph", "{row.glyph}" }
                                span { class: "det-tool-name", "{label}" }
                                if t.status == "done" {
                                    span { class: "det-tool-findings", "{row.state}" }
                                } else {
                                    span { class: "det-tool-state", "{row.state}" }
                                }
                                if let Some(reason) = row.reason {
                                    span { class: "det-tool-reason", "{reason}" }
                                }
                            }
                        }
                    }
                }
            }
            span { class: "det-progress-note",
                "Deterministic scans run locally: no model call and no tokens. The security floor is always on; preview tools (clippy, ruff, eslint and semgrep) run for your selected mechanical rules. A tool that checked nothing says so, with the reason the run records."
            }
        }
    }
}
