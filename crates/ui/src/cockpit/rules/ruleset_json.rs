use super::*;

/// Import a ruleset JSON (upsert base rules; the server preserves custom).
pub(in crate::cockpit) async fn import_ruleset(
    folder: &AppFolder,
    project_id: &str,
    json: String,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/ruleset",
                crate::bff_base(),
                project_id
            ))
            .header("content-type", "application/json")
            .body(json),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Fetch ALL corpus rules (the full rule library, with full context).
pub(in crate::cockpit) async fn fetch_corpus_rules() -> Option<Vec<ProposedRuleView>> {
    reqwest::get(format!("{}/api/corpus-rules", crate::bff_base()))
        .await
        .ok()?
        .json::<Vec<ProposedRuleView>>()
        .await
        .ok()
}

/// Persist a full ruleset (read-modify-write). Always includes the existing `custom` array
/// unchanged — callers must pass it through from the current project.
pub(in crate::cockpit) async fn save_ruleset(
    folder: &AppFolder,
    project_id: &str,
    ruleset: serde_json::Value,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/ruleset",
                crate::bff_base(),
                project_id
            ))
            .json(&ruleset),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// The project Rules-management screen: the active project's ruleset (repo-local,
/// cross-repo, process, custom) + export/import. The full per-rule editor + re-emit
/// is phased (see the ADR); this is the project-scoped management surface and the
/// home for the non-repo rules.
/// One suppression in the audit registry (`GET /api/projects/:id/suppressions`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct SuppressionView {
    pub rule_id: String,
    pub path: String,
    #[serde(default)]
    pub line: Option<usize>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub ticket: Option<String>,
    pub source: String,
    #[serde(default)]
    pub accepted_by: Option<String>,
    pub stale: bool,
    /// The repo (`owner/repo`) the suppression was found in.
    #[serde(default)]
    pub repo: String,
}

/// `GET /api/projects/:id/suppressions`: the waivers found in the repos whose source is on this
/// machine, plus the date a repo's source was deleted when one was (its waivers cannot be read).
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(in crate::cockpit) struct SuppressionsListing {
    #[serde(default)]
    pub entries: Vec<SuppressionView>,
    /// RFC3339 time the first deleted repo's source was removed; `None` when none was.
    #[serde(default)]
    pub deleted_at: Option<String>,
}

pub(in crate::cockpit) async fn fetch_suppressions(
    project_id: &str,
) -> Option<SuppressionsListing> {
    reqwest::get(format!(
        "{}/api/projects/{}/suppressions",
        crate::bff_base(),
        project_id
    ))
    .await
    .ok()?
    .json::<SuppressionsListing>()
    .await
    .ok()
}

/// The central suppression audit view: an INFORMATIONAL, read-only listing of everything waived
/// across the project's repos (inline waivers + baseline), with stale ones flagged. Hidden until
/// the user hits Refresh, which re-reads each repo's code on this machine and lists (read-only).
#[component]
pub(in crate::cockpit) fn SuppressionsPanel(project_id: String) -> Element {
    let pid = project_id;
    // Hidden by default: nothing is fetched until Refresh is pressed. `requested` gates the
    // fetch; `refresh_tick` re-runs it on each subsequent press.
    let mut requested = use_signal(|| false);
    let mut refresh_tick = use_signal(|| 0u32);
    let sups = use_resource(move || {
        let pid = pid.clone();
        let req = requested();
        let _ = refresh_tick();
        async move {
            if !req {
                return None;
            }
            fetch_suppressions(&pid).await
        }
    });
    let state = sups.read().clone();

    rsx! {
        div { class: "sups-panel",
            div { class: "sups-head",
                p { class: "section-label", "Suppressions (waived findings)" }
                button {
                    class: "btn-edit-sm",
                    onclick: move |_| {
                        requested.set(true);
                        refresh_tick += 1;
                    },
                    "Refresh"
                }
            }
            p { class: "section-hint",
                "Informational and read-only. Findings the team has waived across this project's repos — inline waivers (// camerata:allow) and baseline entries. Refresh re-reads each repo's code on this machine (it never changes it; use Clone / update in Repository Workspace to refresh the code itself). \"stale\" = the waiver no longer matches any live finding (a dead waiver, safe to remove)."
            }
            if !requested() {
                p { class: "section-hint", "Press Refresh to list the waivers in the code on this machine." }
            } else {
                match state {
                    None => rsx! { p { class: "section-hint", "Refreshing… (reading the repos)" } },
                    Some(None) => rsx! { p { class: "section-hint", "Couldn't read suppressions (no local clones, or repos unreadable)." } },
                    Some(Some(listing)) if listing.entries.is_empty() => rsx! {
                        if let Some(at) = &listing.deleted_at {
                            p { class: "section-hint",
                                {format!("Source deleted on {}. Waivers live in the code, so they can be listed again once the source is re-fetched.", camerata_ui_core::source::format_date(at))}
                            }
                        } else {
                            p { class: "section-hint", "No suppressions recorded." }
                        }
                    },
                    Some(Some(listing)) => rsx! {
                        if let Some(at) = &listing.deleted_at {
                            p { class: "section-hint",
                                {format!("Some source was deleted on {}; only the repos still on this machine are listed.", camerata_ui_core::source::format_date(at))}
                            }
                        }
                        div { class: "sups-scroll",
                            table { class: "sups-table",
                                thead {
                                    tr {
                                        th { "Rule" }
                                        th { "Repo" }
                                        th { "Source" }
                                        th { "Location" }
                                        th { "Reason" }
                                        th { "Accepted by" }
                                        th { "Status" }
                                    }
                                }
                                tbody {
                                    for (i , s) in listing.entries.iter().enumerate() {
                                        tr { key: "{i}", class: if s.stale { "sup-row stale" } else { "sup-row" },
                                            td { class: "sup-rule", "{s.rule_id}" }
                                            td { class: "sup-repo", "{s.repo}" }
                                            td { span { class: "sup-source {s.source}", "{s.source}" } }
                                            td { class: "sup-loc",
                                                {
                                                    match s.line {
                                                        Some(l) => format!("{}:{}", s.path, l),
                                                        None => s.path.clone(),
                                                    }
                                                }
                                            }
                                            td { class: "sup-reason",
                                                {s.reason.clone().unwrap_or_default()}
                                                if let Some(t) = &s.ticket {
                                                    span { class: "sup-ticket", " ({t})" }
                                                }
                                            }
                                            td { class: "sup-who", {s.accepted_by.clone().unwrap_or_default()} }
                                            td {
                                                if s.stale {
                                                    span { class: "sup-stale-tag", title: "The waiver no longer matches any live finding — safe to remove.", "stale" }
                                                } else {
                                                    span { class: "sup-active-tag", "active" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

/// Build the ruleset JSON body for a `POST /api/projects/{id}/ruleset` call.
/// Merges the current project's selections with the provided override and
/// always preserves the custom rules array unchanged.
pub(in crate::cockpit) fn build_ruleset_json(project: &ProjectView) -> serde_json::Value {
    // Resolve the single-repo sentinel to the project's real repo at THIS persist boundary — it
    // is a valid internal selection-map key but must never be written into the saved ruleset (it
    // reaches the server clone path and fails as `git clone "\0__single_repo__"`).
    let all_repos = &project.repos;
    serde_json::json!({
        "selections": project.ruleset.selections.iter().map(|s| serde_json::json!({
            "rule_id": s.rule_id, "chosen_option": s.chosen_option, "repos": resolve_selection_repos(&s.repos, all_repos)
        })).collect::<Vec<_>>(),
        "cross_repo": project.ruleset.cross_repo.iter().map(|s| serde_json::json!({
            "rule_id": s.rule_id, "chosen_option": s.chosen_option, "repos": resolve_selection_repos(&s.repos, all_repos)
        })).collect::<Vec<_>>(),
        "process": project.ruleset.process.iter().map(|s| serde_json::json!({
            "rule_id": s.rule_id, "chosen_option": s.chosen_option, "repos": resolve_selection_repos(&s.repos, all_repos)
        })).collect::<Vec<_>>(),
        "custom": project.ruleset.custom.iter().map(|c| serde_json::json!({
            "name": c.name, "body": c.body, "domain": c.domain
        })).collect::<Vec<_>>(),
    })
}

/// Apply a single chosen option `(rule_id, option)` to a project's ruleset IN PLACE,
/// adopting the rule when it is not yet present.
///
/// This is the one authoritative "adopt an option" transform, shared by BOTH persist
/// paths so they can never diverge:
///   * the immediate `on_option_picked` handler in `RulesView` (fires on the modal click), and
///   * the `chosen_ctx` watcher effect in `ProjectRulesTable` (the safety net).
///
/// Behaviour:
///   * If `rule_id` is already in ANY bucket, set its `chosen_option` (idempotent).
///   * If `rule_id` is ABSENT and `bucket_of(corpus_rule)` is PROJECT-LEVEL
///     (process / cross-repo), ADOPT it: push a new selection scoped to the project's
///     real repos (so it survives the repos-empty GC) with the chosen option. This is
///     the fix for "picking an option on a not-yet-selected process rule never
///     appeared in the Project Rules (Applied) table."
///   * Repo-local `Selections` rules are NEVER auto-added from an option pick (which
///     repo would it target?), and an empty project-repos list skips the project-level
///     add — both via `project_level_insert` returning `None`.
///
/// `corpus` maps `rule_id -> ProposedRuleView` so the scope can be classified; if the
/// rule id is absent from the corpus (not loaded / custom / unknown) the adopt is
/// skipped. Returns `true` when the ruleset was mutated (a save is warranted).
///
/// Pure (no signals, no async, no rendering) so it is unit-testable without a Dioxus
/// context — the regression guard for the adopt→persist chain drives it directly.
pub(in crate::cockpit) fn apply_chosen_option(
    project: &mut ProjectView,
    rule_id: &str,
    option: &str,
    corpus: &std::collections::HashMap<String, ProposedRuleView>,
) -> bool {
    // Update-in-place: if the rule is already selected in any bucket, just set its option.
    for sel in project
        .ruleset
        .selections
        .iter_mut()
        .chain(project.ruleset.cross_repo.iter_mut())
        .chain(project.ruleset.process.iter_mut())
    {
        if sel.rule_id == rule_id {
            if sel.chosen_option.as_deref() == Some(option) {
                return false; // already exactly this — no change, no save.
            }
            sel.chosen_option = Some(option.to_string());
            return true;
        }
    }
    // Insert-if-absent for PROJECT-LEVEL rules (process / cross-repo). An option pick on
    // such a rule is an unambiguous adopt.
    let Some(corpus_rule) = corpus.get(rule_id) else {
        // Unknown scope (corpus not loaded / custom / unknown id) — cannot classify; skip.
        return false;
    };
    let Some((bucket, repos)) = project_level_insert(bucket_of(corpus_rule), &project.repos) else {
        // Repo-local, or the project has no repos — nothing to adopt here.
        return false;
    };
    let new_sel = RuleSelectionView {
        rule_id: rule_id.to_string(),
        chosen_option: Some(option.to_string()),
        repos,
    };
    match bucket {
        SelectionBucket::Process => project.ruleset.process.push(new_sel),
        SelectionBucket::CrossRepo => project.ruleset.cross_repo.push(new_sel),
        // Selections is never returned by project_level_insert; guard anyway.
        SelectionBucket::Selections => return false,
    }
    true
}

/// Add or remove a single `repo` from a REPO-LOCAL rule's selection IN PLACE, returning
/// `true` when the ruleset changed (a save is warranted).
///
/// This is the pure transform behind the rule-detail modal's "Applies to repos" picker.
/// It is the repo-scoping counterpart to `apply_chosen_option`: both are the single
/// authoritative transforms so the UI and any future persist path can't diverge, and both
/// are pure (no signals, no async, no rendering) so they're unit-testable without a Dioxus
/// context.
///
/// Model (see `bucket_of`):
///   * REPO-LOCAL (`Selections`) rules are emitted into each chosen repo's files, scoped by
///     the selection's `repos`. This function is the ONLY way to change that repo list from
///     the modal. `repo` is a real `owner/repo` string — never a sentinel.
///   * PROJECT-LEVEL rules (`cross_repo` / `process`) apply project-wide and are NOT scoped
///     to specific repos from this picker. This transform leaves them untouched and returns
///     `false` — enforcing "never scope a project-level rule to specific repos."
///
/// Behaviour for a repo-local rule:
///   * `add = true`: ensure a `selections` entry for `rule_id` exists (creating it with
///     `chosen_option`, the caller's current pick or the corpus default) and that it
///     includes `repo`. Idempotent: adding an already-present repo is a no-op (`false`).
///   * `add = false`: remove `repo` from the entry's `repos`; if that empties the list,
///     DROP the whole selection (removing the last repo = unselecting the rule, matching
///     the repos-empty GC). Idempotent: removing a repo the rule isn't scoped to (or a
///     rule with no selection) is a no-op (`false`).
///
/// `corpus` maps `rule_id -> ProposedRuleView` so the scope can be classified and the
/// default option resolved when creating a fresh selection. A rule id absent from the
/// corpus (unknown / not loaded) is treated conservatively: it can still have an EXISTING
/// repo-local selection edited, but a fresh add is skipped (its scope can't be confirmed
/// repo-local, and we must never scope a project-level rule here).
pub(in crate::cockpit) fn apply_repo_scope(
    project: &mut ProjectView,
    rule_id: &str,
    repo: &str,
    add: bool,
    corpus: &std::collections::HashMap<String, ProposedRuleView>,
) -> bool {
    // A repo-local rule can only ever live in the `selections` bucket. If the rule is
    // already present in a PROJECT-LEVEL bucket, this picker must never touch it.
    let in_project_level = project
        .ruleset
        .cross_repo
        .iter()
        .chain(project.ruleset.process.iter())
        .any(|s| s.rule_id == rule_id);
    if in_project_level {
        return false;
    }

    // Locate any existing repo-local selection for this rule.
    let existing_idx = project
        .ruleset
        .selections
        .iter()
        .position(|s| s.rule_id == rule_id);

    if add {
        if let Some(idx) = existing_idx {
            let sel = &mut project.ruleset.selections[idx];
            if sel.repos.iter().any(|r| r == repo) {
                return false; // already scoped to this repo — no-op.
            }
            sel.repos.push(repo.to_string());
            return true;
        }
        // No selection yet — create one, but only for a rule the corpus confirms is
        // repo-local (never adopt a project-level or unknown-scope rule via this path).
        let Some(corpus_rule) = corpus.get(rule_id) else {
            return false;
        };
        if bucket_of(corpus_rule) != SelectionBucket::Selections {
            return false;
        }
        project.ruleset.selections.push(RuleSelectionView {
            rule_id: rule_id.to_string(),
            chosen_option: corpus_rule.default_option.clone(),
            repos: vec![repo.to_string()],
        });
        true
    } else {
        let Some(idx) = existing_idx else {
            return false; // nothing to remove from.
        };
        let sel = &mut project.ruleset.selections[idx];
        let before = sel.repos.len();
        sel.repos.retain(|r| r != repo);
        if sel.repos.len() == before {
            return false; // repo wasn't scoped — no-op.
        }
        // Removing the last repo drops the whole selection (repos-empty GC): unselecting.
        if sel.repos.is_empty() {
            project.ruleset.selections.remove(idx);
        }
        true
    }
}

// SelectionBucket, bucket_of moved to camerata-ui-core::rules (re-exported above).

/// True when this rule id is a *truly inline* rule built by `propose_rules` and is
/// therefore legitimately ABSENT from the corpus TOML (so `AppliedRuleRow.corpus`
/// being `None` is expected, not a bug). These are the deterministic security-floor
/// content rules, the cross-repo API-contract rule, and the conventional-commit
/// process rule. Every OTHER rule id is a real corpus rule and MUST resolve a corpus
/// entry — if it doesn't, the corpus simply hasn't loaded yet (a timing bug), not an
/// inline rule, and it must not fall through to the single-variant stub.
///
/// Kept in sync with `AUDIT_RULES` + the two inline ids in
/// `crates/server/src/onboard/propose.rs::propose_rules`.
/// Pure, so it is unit-testable without a Dioxus context.
pub(in crate::cockpit) fn is_inline_only_rule_id(rule_id: &str) -> bool {
    // A bare `SEC-` prefix is not enough: model-read security rules such as
    // SEC-NO-UNSAFE-HTML-SINK-1 are real corpus rules. The floor ids live in ui-core and the
    // server pins them equal to `onboard::AUDIT_RULES`.
    camerata_ui_core::rules::INLINE_AUDIT_RULE_IDS.contains(&rule_id)
        || rule_id == "INTEGRATION-API-CONTRACT-1"
        || rule_id == "PROCESS-CONVENTIONAL-COMMIT-1"
}

/// Derive a display domain from a rule ID prefix when the rule has no corpus entry.
///
/// Inline rules produced by `propose_rules` (security audit rules, the cross-repo
/// contract rule, and the process rule) are not present in the corpus TOML files
/// and therefore do not appear in the `/api/corpus-rules` response. For those rules
/// `AppliedRuleRow.corpus` is `None` and we fall back to this function so the Domain
/// column shows a meaningful value rather than the generic "general" sentinel.
///
/// The mapping mirrors the `domain` field that `propose_rules` hard-codes on each
/// inline rule:
///   - `SEC-*` / `ARCH-NO-SECRETS-*` → "security"
///   - `INTEGRATION-*`               → "integration"
///   - `PROCESS-*`                   → "process"
///   - `ARCH-*`                      → "architecture"
///   - `RUST-*`                      → "rust"
///   - `CICD-*`                      → "ci-cd"
///   - everything else               → first dash-segment lowercased
///
/// Kept pure so it can be tested without a running Dioxus context.
pub(in crate::cockpit) fn domain_from_rule_id(rule_id: &str) -> String {
    // Fast path: check known inline-rule prefixes first (SEC, ARCH-NO-SECRETS, etc.).
    if rule_id.starts_with("SEC-") {
        return "security".to_string();
    }
    if rule_id.starts_with("INTEGRATION-") {
        return "integration".to_string();
    }
    if rule_id.starts_with("PROCESS-") {
        return "process".to_string();
    }
    // General path: map the first dash-segment (uppercased) to its corpus folder name.
    let prefix = rule_id.split('-').next().unwrap_or(rule_id);
    match prefix {
        "ARCH" => "architecture".to_string(),
        "RUST" => "rust".to_string(),
        "CICD" => "ci-cd".to_string(),
        "SQL" => "sql".to_string(),
        "UI" => "ui".to_string(),
        "TESTING" => "testing".to_string(),
        "ORCH" => "agentic".to_string(),
        "SPIRIT" => "agentic".to_string(),
        "GO" => "go".to_string(),
        "JAVA" => "java".to_string(),
        "JAVASCRIPT" => "javascript".to_string(),
        "PYTHON" => "python".to_string(),
        "RUBY" => "ruby".to_string(),
        "CSHARP" => "csharp".to_string(),
        "PROC" => "process".to_string(),
        // Unknown prefix: lowercase the full id prefix as a best-effort label.
        _ => prefix.to_lowercase(),
    }
}
