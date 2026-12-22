use super::*;

/// Build a human-readable tooltip string from a list of sources.
/// Returns an empty string when sources is empty (badge has no hover text in that case).
pub(in crate::cockpit) fn verif_sources_tooltip(sources: &[RuleSourceView]) -> String {
    if sources.is_empty() {
        return String::new();
    }
    sources
        .iter()
        .map(|s| {
            if let Some(ref linter) = s.linter {
                format!("{} [{}]", s.title, linter)
            } else {
                s.title.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct StackView {
    pub repo: String,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub frameworks: Vec<String>,
    /// Why the `AI app` framework is there (#370, #723): the server's evidence, shown as the
    /// "Found in" line under the chip. Empty for a stack without AI use or saved before the
    /// server sent it.
    #[serde(default)]
    pub ai_signals: Vec<camerata_ui_core::scan::ai_app::AiSignalView>,
    /// The blockchain client libraries behind a `Blockchain client` framework (#856 story 1),
    /// shown with it: "Blockchain client (ethers)". Empty otherwise.
    #[serde(default)]
    pub chain_libraries: Vec<String>,
}

/// True when a rule id is a user-authored custom rule (so apply routes it through the project's
/// `ruleset.custom` / CUSTOM-block emit, not the regular arm-request path).
pub(in crate::cockpit) fn is_custom_rule_id(id: &str) -> bool {
    id.starts_with("CUSTOM-")
}

/// A fully-resolved rule sent to arm (the chosen directive + where it installs).
#[derive(Clone, serde::Serialize)]
pub(in crate::cockpit) struct ArmRuleReq {
    pub id: String,
    pub title: String,
    pub directive: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option: Option<String>,
    pub enforcement: String,
    pub scope: String,
    pub repos: Vec<String>,
}

#[derive(Clone, serde::Deserialize)]
pub(in crate::cockpit) struct ArmResultView {
    pub repo: String,
    pub ok: bool,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    /// Local working-copy path the governance files were written into (Apply step).
    #[serde(default)]
    pub path: Option<String>,
    /// The governance branch created/pushed (Apply step).
    #[serde(default)]
    pub branch: Option<String>,
    /// `client_delivery` when the server refused this repository on a client engagement (#814),
    /// `key_values` when its governance update holds a key value the secret search found (#1006):
    /// the screen shows `message` as the notice under the control, not as a failure.
    #[serde(default)]
    pub refused: Option<String>,
}

impl ArmResultView {
    /// Whether this repository was refused by the delivery guard (#814) or the key-value check
    /// (#1006).
    pub(in crate::cockpit) fn is_refused(&self) -> bool {
        crate::delivery_notice::is_refused(self.refused.as_deref())
    }

    /// The notice to show for a refused repository: the server's sentence, else the fallback of
    /// its kind.
    pub(in crate::cockpit) fn notice(&self) -> String {
        self.message
            .clone()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| {
                crate::delivery_notice::fallback_notice(self.refused.as_deref()).to_string()
            })
    }
}

/// Apply: write the selected rules onto a governance branch in each repo's LOCAL clone and
/// push it to origin — NO pull request. The architect opens the PR separately.
///
/// A delivery refusal of the whole request (a client engagement, #785) is `Refused` with the
/// notice to show under Apply (#814); every other answer is `Done((ok, message, results))`, and a
/// transport or parse failure is `Failed`.
pub(in crate::cockpit) async fn apply_rules(
    rules: &[ArmRuleReq],
    custom: &[CustomRuleView],
    findings: &[FindingView],
) -> crate::delivery_notice::Delivery<(bool, String, Vec<ArmResultView>)> {
    use crate::delivery_notice::Delivery;
    let Some(v) = post_json(
        "/api/onboard/apply",
        &serde_json::json!({ "rules": rules, "custom": custom, "findings": findings }),
    )
    .await
    else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        let ok = v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        let message = v
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or_default()
            .to_string();
        let results = v
            .get("results")
            .cloned()
            .and_then(|r| serde_json::from_value(r).ok())
            .unwrap_or_default();
        Some((ok, message, results))
    })
}

/// One repo's set of governance files that ALREADY EXIST and would be OVERWRITTEN by Apply.
#[derive(Clone, serde::Deserialize)]
pub(in crate::cockpit) struct ApplyPreflightRepo {
    pub repo: String,
    #[serde(default)]
    pub existing_files: Vec<String>,
}

/// Preflight for Apply: ask the server which governance files Camerata is about to write
/// ALREADY EXIST in each repo's local clone (and would be clobbered). Returns the per-repo
/// list (empty when Apply is safe). `None` only on a transport/parse failure — the caller
/// treats that as "could not check" and falls through to the normal apply path rather than
/// blocking the architect on a preflight outage.
pub(in crate::cockpit) async fn preflight_apply(
    rules: &[ArmRuleReq],
    custom: &[CustomRuleView],
    findings: &[FindingView],
) -> Option<Vec<ApplyPreflightRepo>> {
    let v: serde_json::Value = reqwest::Client::new()
        .post(format!("{}/api/onboard/apply/preflight", crate::bff_base()))
        .json(&serde_json::json!({ "rules": rules, "custom": custom, "findings": findings }))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    if !v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
        return None;
    }
    v.get("repos")
        .cloned()
        .and_then(|r| serde_json::from_value(r).ok())
}

/// Open the governance PR for each repo from the already-applied branch (separate step).
pub(in crate::cockpit) async fn open_governance_pr(
    repos: &[String],
) -> crate::delivery_notice::Delivery<Vec<ArmResultView>> {
    use crate::delivery_notice::Delivery;
    let Some(v) = post_json(
        "/api/onboard/open-pr",
        &serde_json::json!({ "repos": repos }),
    )
    .await
    else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        if !v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
            return None;
        }
        serde_json::from_value(v.get("results").cloned()?).ok()
    })
}

/// POST `body` to `route` on the server and read the JSON answer whatever the status (a delivery
/// refusal is a 409 with a body the screen shows).
async fn post_json(route: &str, body: &serde_json::Value) -> Option<serde_json::Value> {
    reqwest::Client::new()
        .post(format!("{}{route}", crate::bff_base()))
        .json(body)
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()
}

/// Accept selected findings as tech debt: open a GitHub issue (the story). `title` lets the
/// caller distinguish resolve-later from resolve-now; `None` uses the server default.
pub(in crate::cockpit) async fn create_ticket(
    repo: &str,
    findings: &[FindingView],
    title: Option<&str>,
) -> crate::delivery_notice::Delivery<String> {
    use crate::delivery_notice::Delivery;
    let Some(v) = post_json(
        "/api/onboard/ticket",
        &serde_json::json!({ "repo": repo, "findings": findings, "title": title }),
    )
    .await
    else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        if v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
            v.get("url").and_then(|u| u.as_str()).map(|s| s.to_string())
        } else {
            None
        }
    })
}

/// The deterministic security-floor rule ids — the gate's content arms. A finding carrying one
/// of these is ENFORCED: pure regex/logic, repeatable (same code → same id, same line), gateable,
/// and its id is canonical. EVERYTHING else is ADVISORY — whether an AI-invented `AI-*` id OR the
/// AI judging code against a corpus rule (e.g. `RUST-DIOXUS-11`). Advisory findings are
/// model-inferred and their id / severity / very presence can drift run-to-run, so the UI must not
/// present them as fixed, enforced rules. (Keep in sync with the gate's content arms server-side.)
pub(in crate::cockpit) const FLOOR_RULE_IDS: &[&str] = &[
    "SEC-NO-HARDCODED-SECRETS-1",
    "SEC-NO-RAW-SQL-CONCAT-1",
    "ARCH-NO-SECRETS-IN-URL-1",
];

/// True when a finding is from the deterministic floor (enforced/stable) vs the AI audit (advisory).
pub(in crate::cockpit) fn is_enforced_floor(rule_id: &str) -> bool {
    FLOOR_RULE_IDS.contains(&rule_id)
}

pub(in crate::cockpit) fn rule_columns(domains: Vec<String>) -> Vec<ColumnDef<ProposedRuleView>> {
    // The enforcement LANE (coarse automated-vs-human axis): mechanical/architectural
    // rules are CI-enforced ("Automated (CI)"), prose/structured are human-reviewed.
    // Labels deliberately avoid reusing "Mechanical" so this column doesn't collide
    // with the four-modality "Type" column.
    let kind = BadgeVariantMap::new()
        .with("mechanical", BadgeVariant::new("Automated (CI)", "green"))
        .with("review", BadgeVariant::new("Human review", "yellow"));
    let scope = BadgeVariantMap::new()
        .with("repo-local", BadgeVariant::new("Repo-local", "green"))
        .with("cross-repo", BadgeVariant::new("Cross-repo", "yellow"))
        .with("process", BadgeVariant::new("Process", "gray"));
    // Verification badge map: four rungs of the provenance ladder.
    // `verified`      -> green  (human-confirmed, most trusted)
    // `grounded`      -> blue   (cited source, machine-grounded)
    // `needs_recheck` -> yellow (was verified; source drifted)
    // `draft`         -> gray   (AI-generated, not yet grounded; default)
    let verif_badges = BadgeVariantMap::new()
        .with("verified", BadgeVariant::new("\u{2713} Verified", "green"))
        .with("grounded", BadgeVariant::new("\u{29bf} Grounded", "blue"))
        .with(
            "needs_recheck",
            BadgeVariant::new("Needs re-check", "yellow"),
        )
        .with("draft", BadgeVariant::new("Draft", "gray"));
    vec![
        // The group-by column (the table groups on this). A rule's corpus domain —
        // sql / api-layer / ui / security / architecture / process / integration.
        ColumnDef::new(ColumnId("domain"), "Domain", |r: &ProposedRuleView| {
            CellValue::Text(if r.domain.is_empty() {
                "general".to_string()
            } else {
                r.domain.clone()
            })
        })
        .sortable()
        // Multi-select: a rule has exactly one domain, so exact-match MultiSelect lets the
        // architect tick the domains they care about (sql + api-layer, say) and see only those.
        .filter(FilterKind::MultiSelect { options: domains })
        .initial_width(150.0),
        // Auto-recommend status: `recommended` = grounded/verified rules pre-checked for
        // this stack; `available` = draft/needs_recheck rules listed but unchecked.
        // The badge makes the provenance tier immediately visible alongside the rule row.
        ColumnDef::new(
            ColumnId("suggested"),
            "Recommendation",
            |r: &ProposedRuleView| {
                CellValue::Text(if r.effective_auto_recommended() {
                    "recommended".to_string()
                } else {
                    "available".to_string()
                })
            },
        )
        .sortable()
        .render_kind(RenderKind::Badge(
            BadgeVariantMap::new()
                .with(
                    "recommended",
                    BadgeVariant::new("\u{2713} Recommended", "green"),
                )
                .with("available", BadgeVariant::new("Available", "gray")),
        ))
        .initial_width(150.0),
        ColumnDef::new(ColumnId("id"), "Rule", |r: &ProposedRuleView| {
            CellValue::Text(r.id.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(280.0),
        // Type (enforcement modality): prose / structured / mechanical / architectural —
        // WHAT kind of conformance check the rule needs. The RowCellRenderer below adds a
        // `title` tooltip with the modality definition; see `enforcement_tooltip()`.
        ColumnDef::new(ColumnId("enf_type"), "Type", |r: &ProposedRuleView| {
            CellValue::Text(r.enforcement.clone())
        })
        .sortable()
        .render_kind(RenderKind::Badge(enforcement_badges()))
        .initial_width(130.0),
        // Provenance / verification state — displayed next to the rule name so the
        // architect immediately sees whether a rule is human-verified, grounded in a
        // cited source, a draft (AI-generated, not yet grounded), or flagged for
        // re-check. See `verif_badge()` and `docs/decisions/2026-06-20_ui_verification_badges.md`.
        ColumnDef::new(ColumnId("verif"), "Provenance", |r: &ProposedRuleView| {
            CellValue::Text(r.verification.clone())
        })
        .sortable()
        .render_kind(RenderKind::Badge(verif_badges))
        .initial_width(140.0),
        ColumnDef::new(ColumnId("scope"), "Scope", |r: &ProposedRuleView| {
            CellValue::Text(r.scope.clone())
        })
        .sortable()
        .render_kind(RenderKind::Badge(scope))
        .initial_width(130.0),
        // (The "Applies to" column was removed: the repo this ruleset is for is already
        // chosen in the "Repo ruleset" selector above the table, so per-row repo was redundant.)
        ColumnDef::new(
            ColumnId("placement"),
            "Where enforced",
            |r: &ProposedRuleView| CellValue::Text(r.placement.clone()),
        )
        .initial_width(300.0),
        ColumnDef::new(ColumnId("kind"), "Enforced by", |r: &ProposedRuleView| {
            CellValue::Text(r.kind.clone())
        })
        .sortable()
        .render_kind(RenderKind::Badge(kind))
        .initial_width(120.0),
        // Internal-only column backing the "Needs option" filter toggle. Never shown
        // (hidden via `set_column_visibility` right after the table is constructed) and
        // never surfaced in the per-column filter row — it exists purely so the toggle
        // can drive chorale's OWN filter pipeline (AND-composing with the domain/search
        // filters for free) via `handle.set_filter(ColumnId("needs_option"), ...)`. The
        // cell value is just the rule id; the toggle sets a `FilterValue::MultiSelect`
        // of exactly the ids from `rules_needing_option_chosen`.
        ColumnDef::new(
            ColumnId("needs_option"),
            "Needs option",
            |r: &ProposedRuleView| CellValue::Text(r.id.clone()),
        ),
    ]
}

/// Composite key for the per-repo "chosen alternative" map. Option choices are INDEPENDENT
/// per repo: picking an alternative for a rule while viewing one repo must not change another
/// repo's choice for the same rule. The NUL byte separates the parts (it can't appear in an
/// `owner/repo` or a rule id), and the key stays a plain string so the map still serializes to
/// JSON for the auto-saved draft.
pub(in crate::cockpit) fn chosen_key(repo: &str, rule_id: &str) -> String {
    format!("{repo}\u{0}{rule_id}")
}

/// Sentinel key under which the SINGLE-repo scan stores its rule selection in the lifted
/// `repo -> selected rule ids` map. A real `owner/repo` can never contain a NUL byte, so this
/// can't collide with a multi-repo entry. Using a stable map key (instead of skipping the map
/// entirely when `view_repo` is empty) is what lets a single-repo selection survive a remount:
/// the map is what's serialized into the auto-saved onboarding draft, so without an entry here
/// the architect's manual (non-recommended) picks were dropped on navigate-away-and-back and
/// the table re-seeded to recommended-only. See `docs/decisions/2026-06-20_ui_bugfixes.md`.
pub(in crate::cockpit) const SINGLE_REPO_SELECTION_KEY: &str = "\u{0}__single_repo__";

/// The map key a `ProposedRulesTable` reads/writes its selection under. Multi-repo tables key
/// by their `view_repo`; the single-repo case (`view_repo` empty) uses the sentinel so its
/// picks persist through the draft like every other repo's do. Pure + unit-tested.
pub(in crate::cockpit) fn selection_key(view_repo: &str) -> String {
    if view_repo.is_empty() {
        SINGLE_REPO_SELECTION_KEY.to_string()
    } else {
        view_repo.to_string()
    }
}

/// The rule ids ticked for the repo in view: what the lifted map holds for it, or, while the map
/// holds nothing for it (a first view, or a saved draft not read yet), the recommended ones among
/// `rules`. An empty entry is a real answer: every rule unticked. The rules table opens with this
/// set and the Start panel acts on it, so the two cannot disagree. Pure + unit-tested.
pub(in crate::cockpit) fn ticked_rule_ids(
    selection: &std::collections::HashMap<String, Vec<String>>,
    view_repo: &str,
    rules: &[ProposedRuleView],
) -> Vec<String> {
    match selection.get(&selection_key(view_repo)) {
        Some(ids) => ids.clone(),
        None => rules
            .iter()
            .filter(|r| r.effective_auto_recommended())
            .map(|r| r.id.clone())
            .collect(),
    }
}

/// The ticked rules with no alternative chosen yet, sorted: `ticked` for the repo in view and, for
/// a project of several, every other repo's ticks too. Only `rules` (what the table lists) are
/// named, and the choices read are `chosen_repo`'s. The rules table's warning and the hint on the
/// Start and Add rules buttons both come from here. Pure + unit-tested.
pub(in crate::cockpit) fn unresolved_rule_ids(
    rules: &[ProposedRuleView],
    selection: &std::collections::HashMap<String, Vec<String>>,
    view_repo: &str,
    ticked: &[String],
    chosen_repo: &str,
    chosen: &std::collections::HashMap<String, String>,
) -> Vec<String> {
    let mut selected: std::collections::HashSet<String> = ticked.iter().cloned().collect();
    if !view_repo.is_empty() {
        selected.extend(
            selection
                .iter()
                .filter(|(repo, _)| repo.as_str() != view_repo)
                .flat_map(|(_, ids)| ids.iter().cloned()),
        );
    }
    let mut ids: Vec<String> = rules_needing_option_chosen(rules, &selected, |rid: &str| {
        chosen.get(&chosen_key(chosen_repo, rid)).cloned()
    })
    .into_iter()
    .collect();
    ids.sort();
    ids
}

/// Translate the single-repo sentinel out of a `repos` list at the persist / emit boundary.
///
/// [`SINGLE_REPO_SELECTION_KEY`] is a legitimate INTERNAL map key (it's what lets a
/// single-repo table's manual picks survive a remount), but it must NEVER be written into
/// the ruleset that's SAVED to the project or POSTed to the server to emit — it's NUL-prefixed
/// and reaches the clone path as `git clone "\0__single_repo__"`, which fails with "nul byte
/// found in provided data".
///
/// So at every persist/emit site, resolve any sentinel entry to the project's actual single
/// repo (`all_repos[0]` when there's exactly one repo — the only case the sentinel is ever
/// used). If `all_repos` is unexpectedly empty we DROP the sentinel entry rather than persist
/// it (persisting the raw sentinel is the bug we're fixing). Real `owner/repo` entries pass
/// through untouched; the result is deduped, order-preserving.
pub(in crate::cockpit) fn resolve_selection_repos(
    repos: &[String],
    all_repos: &[String],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(repos.len());
    for repo in repos {
        if repo == SINGLE_REPO_SELECTION_KEY {
            // Sentinel → the project's single real repo (its only meaning). Empty all_repos →
            // drop it (never persist the raw sentinel).
            if let Some(real) = all_repos.first() {
                if !out.contains(real) {
                    out.push(real.clone());
                }
            }
        } else if !out.contains(repo) {
            out.push(repo.clone());
        }
    }
    out
}
