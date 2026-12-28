//! Save dialogs, the CSV export, the project ruleset and adoption calls, the scan report view types and the onboarding draft and decision sync.

use super::*;

/// Pop a native save dialog and write `content`. Returns true on success.
pub(in crate::cockpit) async fn save_csv(default_name: &str, content: String) -> bool {
    save_text(default_name, content).await == Some(true)
}

/// [`save_csv`] that tells a cancelled dialog (`None`) from a failed write (`Some(false)`), for
/// callers that report a failure.
pub(in crate::cockpit) async fn save_text(default_name: &str, content: String) -> Option<bool> {
    use camerata_ui::platform::SaveOutcome;
    match camerata_ui::platform::current()
        .save_file(default_name, content.as_bytes())
        .await
    {
        SaveOutcome::Saved => Some(true),
        SaveOutcome::Failed => Some(false),
        SaveOutcome::Cancelled => None,
    }
}

/// Build CSV for the audit findings table.
pub(in crate::cockpit) fn findings_csv(findings: &[FindingView]) -> String {
    // Flat + lossless: one row per finding, every column. NOT grouped/merged — a machine
    // consumer (script, pivot, SIEM, compliance pipeline) groups/filters itself and needs
    // full fidelity. `also_matches` carries the other rule ids the location-merge folded in,
    // so no rule is dropped from the export (space-separated; the grouping the UI shows is
    // recoverable from rule_id + also_matches + path + line).
    // `snippet` is the code the screens show: on a linter's row the line it named, and the
    // linter's message is in `detail`.
    // `preview`/`preview_tool` carry the scan-time deterministic-preview provenance (Part B):
    // a preview finding is deterministic but NOT enforced until the CI story wires it.
    let mut out = String::from(
        "repo,severity,status,rule_id,also_matches,path,line,snippet,detail,preview,preview_tool\n",
    );
    for f in findings {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_field(&f.repo),
            csv_field(&f.severity),
            csv_field(&f.status),
            csv_field(&f.rule_id),
            csv_field(&f.also_matches.join(" ")),
            csv_field(&f.path),
            f.line,
            csv_field(f.code_shown()),
            csv_field(&f.detail),
            f.preview,
            csv_field(f.preview_tool.as_deref().unwrap_or("")),
        ));
    }
    out
}

// ── `split_needs_review` IN THE UI: what §9.3 retires, and the two uses that survive ──
//
// §9.3 asks for "the `split_needs_review` prose-parsing path in the UI ... retired entirely
// ONCE THE STRUCTURED FIELD IS UNIVERSAL". It is not universal: `FindingView::confidence` is
// `Option<String>`, and a row serialized before the field existed carries the `[needs review:
// …]` marker and nothing else. So the retirement is partial, and the line it is drawn on is
// the one the principle is actually about — prose must not DECIDE anything:
//
//   RETIRED (this commit): the Queue's hedging column. Its cell value, and therefore its
//   filter vocabulary and its sort key, were derived in part by regex over `f.detail`. That is
//   a UI classifying a row on the strength of a sentence, which is what "structured identity,
//   never prose" forbids. `confidence_tag` reads structured fields only.
//
//   KEPT, deliberately: `DetailPaneRow::from_finding` and the finding modal. Both call it to
//   SPLIT text the producer already wrote into body + marker so the marker can be bolded for a
//   human reader. Nothing is classified, filtered, counted or sorted by the result, and §9.3's
//   own next clause — "the reason text lives in the detail pane" — is satisfied by exactly
//   these two call sites. Deleting them would silently drop a legacy row's only disclosure of
//   its hedge, which is the capability loss this sweep is supposed to avoid, not cause.
//
// When `confidence` becomes universal upstream, the two survivors become deletable and the
// retirement completes. Until then they are the honest half.

// ── The convention commit's two HTTP calls (design §3; owner's Q3/Q4) ─────────
//
// THERE IS NO NEW SERVER SURFACE HERE, and that is deliberate. Both routes already exist and
// already do exactly this; the only thing Pass 2 adds is the curator's decision about WHICH
// rules travel them.
//
//   1. `GET  /api/projects/:id/ruleset`     — `export_project_ruleset`
//   2. `POST /api/projects/:id/ruleset`     — `import_project_ruleset` -> `upsert_base_rules`
//   3. `POST /api/projects/:id/emit-local`  — `emit_project_local` -> `camerata_server::arm`,
//      which renders AGENTS.md / CONVENTIONS.md / the gate config into the repo's local
//      checkout. The cascade is all-false: write the files in place, no branch, no push, no
//      PR. Adoption is a decision about what the standard IS; shipping it is a separate act
//      with its own controls on the Rules screen.
//
// Step 1 exists because step 2 REPLACES `selections` wholesale (`upsert_base_rules` assigns
// the three lists). Posting only the adopted rules would delete every other selection the
// project has. The read-modify-write is therefore not an optimization, it is the contract.

/// Read the project's current base ruleset (`GET /api/projects/:id/ruleset`), and the project's
/// repositories.
///
/// `None` on a transport/parse failure or an `ok: false` body — the caller must not proceed
/// to the write, because a merge against a default (empty) ruleset would erase the project's
/// selections.
pub(in crate::cockpit) async fn fetch_project_ruleset(
    folder: &AppFolder,
    project_id: &str,
) -> Option<(ProjectRulesetView, Vec<String>)> {
    let url = format!("{}/api/projects/{project_id}/ruleset", crate::bff_base());
    let answer = sent(folder, reqwest::Client::new().get(url));
    let v: serde_json::Value = answer.await.ok()?.json().await.ok()?;
    if !v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
        return None;
    }
    let repos = v.get("repos").cloned().unwrap_or_default();
    Some((
        serde_json::from_value(v.get("ruleset")?.clone()).ok()?,
        serde_json::from_value(repos).unwrap_or_default(),
    ))
}

/// Write the merged base ruleset back (`POST /api/projects/:id/ruleset`).
///
/// The body carries no `custom` key, so the server's `merge_custom` sees nothing and every
/// architect-authored custom rule stays exactly where it is. See [`ProjectRulesetView`].
pub(in crate::cockpit) async fn save_project_ruleset(
    folder: &AppFolder,
    project_id: &str,
    ruleset: &ProjectRulesetView,
) -> bool {
    let Ok(resp) = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/ruleset",
                crate::bff_base(),
                project_id
            ))
            .json(ruleset),
    )
    .await
    else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    resp.json::<serde_json::Value>()
        .await
        .map(|v| v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false))
        .unwrap_or(false)
}

/// COMMIT the curator's adopted rules into one destination repository's `AGENTS.md`.
///
/// Read, merge, write, emit — in that order, and it STOPS at the first failure rather than
/// pressing on. A failed read followed by a write would post a merge built on an empty
/// ruleset, which is the one failure mode here that destroys data rather than merely not
/// doing anything.
///
/// With `write_files` false (writing rules into repositories is switched off) it ends once the
/// project's ruleset is saved.
///
/// An adoption that would change a rule for another repository is refused with the question which
/// option to keep, before anything is saved ([`saved_elsewhere`]). `answered` holds the rules the
/// reviewer has answered it for; `rules` are the scan's proposals, which name the options.
///
/// Returns one sentence for the toast.
pub(in crate::cockpit) async fn commit_adoptions(
    folder: &AppFolder,
    project_id: &str,
    destination_repo: &str,
    adopted: &[AdoptedRule],
    answered: &std::collections::HashMap<String, String>,
    rules: &[ProposedRuleView],
    write_files: bool,
) -> Result<String, CompleteRefusal> {
    if adopted.is_empty() {
        return Err(CompleteRefusal::of("Nothing selected to write."));
    }
    let Some((current, project_repos)) = fetch_project_ruleset(folder, project_id).await else {
        return Err(CompleteRefusal::of(
            "Could not read the project's current ruleset, so nothing was written. \
             (Writing without it would have erased the project's other rule selections.)",
        ));
    };
    let open: Vec<AdoptedRule> = adopted
        .iter()
        .filter(|r| !answered.contains_key(&r.rule_id))
        .cloned()
        .collect();
    let default_of = |id: &str| proposed(rules, id)?.default_option.clone();
    let elsewhere = saved_elsewhere(
        &current,
        &project_repos,
        destination_repo,
        &open,
        default_of,
    );
    if !elsewhere.is_empty() {
        return Err(adoption_question(
            &elsewhere,
            destination_repo,
            &open,
            rules,
        ));
    }
    let merged = merge_adoptions(&current, destination_repo, adopted);
    if !save_project_ruleset(folder, project_id, &merged).await {
        return Err(CompleteRefusal::of(
            "Could not save the project's ruleset. Nothing was written to the repository.",
        ));
    }
    let n = adopted.len();
    if !write_files {
        return Ok(format!(
            "Saved {n} to this project's rules for {destination_repo}."
        ));
    }
    let (ok, emit_msg) = super::rules::emit_project_local(folder, project_id, false, false, false)
        .await
        .into_line();
    if ok {
        Ok(format!("Wrote {n} into {destination_repo}. {emit_msg}"))
    } else {
        Err(CompleteRefusal::of(&format!(
            "Saved {n} to the project's ruleset, but writing the governance files failed: \
             {emit_msg}"
        )))
    }
}

/// Which panel raised the commit dialog, where it is writing, and what has been typed.
///
/// Session state. The typed destination is deliberately NOT persisted anywhere: a half-typed
/// confirmation restored from a draft would be a gate the curator did not pass.
#[derive(Clone, PartialEq, Debug)]
pub(in crate::cockpit) struct CommitDialogState {
    /// `KindSurface::Conventions` or `KindSurface::NoConvention` — which plan to rebuild.
    pub surface: KindSurface,
    /// The destination repository. The string the curator has to type.
    pub destination: String,
    /// What has been typed so far.
    pub typed: String,
    /// Which option to keep, for the rules that another repository has saved with another one.
    pub question: Option<CompleteRefusal>,
    /// The answers: rule id to option id.
    pub answers: std::collections::HashMap<String, String>,
    /// The repositories the questions named: an answer is for them too.
    pub asked_repos: Vec<String>,
}

impl CommitDialogState {
    pub(in crate::cockpit) fn open(surface: KindSurface, destination: String) -> Self {
        Self {
            surface,
            destination,
            typed: String::new(),
            question: None,
            answers: std::collections::HashMap::new(),
            asked_repos: Vec::new(),
        }
    }
}

/// Durable ignore: record the findings as reasoned baseline suppressions (governed PR).
/// Returns the PR URL.
pub(in crate::cockpit) async fn ignore_findings(
    folder: &AppFolder,
    repo: &str,
    findings: &[FindingView],
    reason: &str,
    ticket: Option<String>,
) -> crate::delivery_notice::Delivery<String> {
    use crate::delivery_notice::Delivery;
    let answer: Option<serde_json::Value> = async {
        sent(folder, reqwest::Client::new()
            .post(format!("{}/api/onboard/ignore", crate::bff_base()))
            .json(&serde_json::json!({ "repo": repo, "findings": findings, "reason": reason, "ticket": ticket }))).await
            .ok()?
            .json()
            .await
            .ok()
    }
    .await;
    let Some(v) = answer else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        if !v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
            return None;
        }
        v.get("url").and_then(|u| u.as_str()).map(String::from)
    })
}

/// Real audit usage from the server (the actual half of actual-vs-estimated).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct ActualUsageView {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    pub calls: u64,
    /// False when some calls didn't report a cost (the dollar figure is a partial sum).
    #[serde(default)]
    pub cost_complete: bool,
    /// Tokens served from the prompt cache (billed at ~0.1x input). Nonzero only when
    /// the API backend ran with prompt caching active (multi-batch parallel scans).
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    /// Tokens written to the prompt cache (billed at ~1.25x input, one-time per TTL).
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
}

/// One SOC-2 control gap entry from the deep tier, mirroring `DeepReport.soc2_gaps`.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct Soc2GapView {
    pub control: String,
    #[serde(default)]
    pub title: String,
    /// One of "met" | "partial" | "gap" | "unknown".
    pub status: String,
    #[serde(default)]
    pub observed: String,
    #[serde(default)]
    pub gap: String,
}

/// One deep-tier lens result (SOC-2 gap / deep-security / threat-model).
/// Mirrors `ai_audit::DeepLensResult` on the wire.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct DeepLensResultView {
    /// Stable id: "soc2-gap" | "deep-security" | "threat-model".
    pub lens: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub soc2_gaps: Vec<Soc2GapView>,
    /// Extra security / threat findings (deep-security + threat-model free-text content).
    #[serde(default)]
    pub detail: String,
    /// Always `true` for the deep tier — the whole tier is model-inferred, advisory.
    #[serde(default)]
    pub advisory: bool,
    /// Per-lens honesty disclaimer surfaced in the UI.
    #[serde(default)]
    pub disclaimer: String,
}

/// The top-level deep-tier output attached to a scan report when `deep: true` was sent.
/// Mirrors `ai_audit::DeepReport` on the wire.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct DeepReportView {
    pub lenses: Vec<DeepLensResultView>,
    /// Always `true` — the whole tier is advisory.
    #[serde(default)]
    pub advisory: bool,
    /// Honesty disclaimer for the whole tier.
    #[serde(default)]
    pub disclaimer: String,
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct CoverageNoteView {
    pub tool: String,
    pub message: String,
    /// The repository the note is about (`CoverageNote::repo`), so the scan results panel can say
    /// which one on a scan of several (#894). `None` for a note about the whole scan, or one
    /// stored before notes carried their repository.
    #[serde(default)]
    pub repo: Option<String>,
}

impl CoverageNoteView {
    /// The repository the panel names on this note: `None` when the note carries none (a blank one
    /// is none), so the panel never shows an empty or guessed name.
    pub fn named_repo(&self) -> Option<&str> {
        self.repo
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
    }
}

/// One audited repo's git identity, mirroring `camerata_server::onboard::AuditedRef` on the
/// wire. Not yet rendered (that's the PDF-export pass); the fields are mirrored now so a
/// server-side addition is never silently dropped by serde here (see the round-trip contract
/// tests at the bottom of this module).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct AuditedRefView {
    pub repo: String,
    #[serde(default)]
    pub sha: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub dirty: bool,
    /// The origin remote as observed at scan time (tokenless). Informational.
    #[serde(default)]
    pub origin_url: Option<String>,
    /// The origin's default branch (`main` / `master`), when the clone knew it.
    #[serde(default)]
    pub default_branch: Option<String>,
}

/// The scan's provenance stamp, mirroring `camerata_server::onboard::ScanProvenance` on the
/// wire. Not yet rendered in the cockpit (Pass B / the PDF export reads it); mirrored here so
/// the wire contract stays in sync.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct ScanProvenanceView {
    #[serde(default)]
    pub audited_refs: Vec<AuditedRefView>,
    #[serde(default)]
    pub audit_model: Option<String>,
    #[serde(default)]
    pub calibration_model: Option<String>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub thorough: bool,
    #[serde(default)]
    pub deep: bool,
    #[serde(default)]
    pub rules_fingerprint: String,
    #[serde(default)]
    pub audited_rule_ids: Vec<String>,
    #[serde(default)]
    pub camerata_version: String,
    #[serde(default)]
    pub osv_scanner_version: Option<String>,
    #[serde(default)]
    pub started_at: String,
    #[serde(default)]
    pub finished_at: String,
}

/// One rule's alternative recommendation, as surfaced by the audit-integrated
/// alternative-recommendation feature (docs/design/2026-09-22_audit-integrated-alternatives.md).
/// Mirrors `camerata_server::ai_audit::RuleRecommendation` (minus its own `rule_id` field,
/// since the UI reaches this through `ScanReportView::recommendations`, a map ALREADY keyed by
/// rule id). Present only for multi-option semantic rules; single-option / mechanical /
/// deterministic-floor rules never get an entry.
#[derive(Clone, PartialEq, Default, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct RuleRecommendationView {
    /// The option id violations were (or will be) reported against.
    #[serde(default)]
    pub recommended_option_id: String,
    /// The repo this recommendation was made for. Empty for a report from before the field.
    #[serde(default)]
    pub repo: String,
    /// 1-3 sentences explaining the pick, grounded in the codebase evidence the model saw (or,
    /// for an operator-forced pick, a short fixed note instead of a model explanation).
    #[serde(default)]
    pub recommendation_reasoning: String,
    /// True when the model's raw answer wasn't a real option on this rule (or was
    /// missing/unparseable) and `recommended_option_id` is therefore a FALLBACK, not what the
    /// model actually said. The UI shows a note rather than presenting the fallback as genuine.
    #[serde(default)]
    pub hallucinated: bool,
    /// True when this entry reflects the OPERATOR's explicit choice (via `rescan-alternatives`
    /// or `accept-alternatives`), not the AI's own pick. Drives "your choice" vs "AI
    /// recommended" in the review panel.
    #[serde(default)]
    pub operator_chosen: bool,
    /// The `file:line` (or `file:line — short note`) citation in the repo the model grounded its
    /// pick in (P7, the codebase-inspection hardening notes). `None` when the
    /// model gave no evidence for this rule (or, for an operator-forced pick, no evidence is
    /// expected). Mirrors `camerata_server::ai_audit::RuleRecommendation::evidence`.
    /// `#[serde(default)]` so a report from before this field existed still deserializes as
    /// `None` (no evidence line shown, not an error).
    #[serde(default)]
    pub evidence: Option<String>,
    /// False when the model itself judged this rule NOT applicable to the repo (e.g. a rule
    /// aimed at a stack the codebase doesn't use) — surfaced as "Not applicable to this repo" so
    /// a wrong pick costs a glance rather than reading as a real finding. Mirrors
    /// `camerata_server::ai_audit::RuleRecommendation::applicable`, whose own default is `true`
    /// (`default_recommendation_applicable`): a report from before this field existed carries no
    /// applicability signal at all, and defaulting THAT case to `false` would wrongly flag every
    /// legacy recommendation as not-applicable, so the UI default matches the server's `true`
    /// rather than `bool`'s own `false` default.
    #[serde(default = "default_recommendation_applicable")]
    pub applicable: bool,
}

pub(super) fn default_recommendation_applicable() -> bool {
    true
}

/// A pass or stage that failed or did not run (mirror of the server's `FailedPass`). Before this
/// the desktop app dropped the whole list, so a scan the spend limit cut short, or a pass that
/// failed, looked complete.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default, Debug)]
pub(in crate::cockpit) struct FailedPassView {
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub pass: String,
    #[serde(default)]
    pub reason: String,
    /// Why the part failed (transport, auth_or_billing, content, spend_limit, outage_stop, io).
    /// Empty for a report from before the class existed.
    #[serde(default)]
    pub class: String,
    /// How many files the part was to review and did not. Zero for a part that is not over files.
    #[serde(default)]
    pub files_not_reviewed: usize,
    /// The files the part was shown and did not review.
    #[serde(default)]
    pub files: Vec<String>,
    /// What each attempt got back. Operator only; the cockpit shows it, no export carries it.
    #[serde(default)]
    pub attempts: Vec<AttemptView>,
    /// A disclosed limit of the scope, not a failed part.
    #[serde(default)]
    pub scope_note: bool,
}

/// One attempt at a failed part (mirror of the transport's attempt record).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default, Debug)]
pub(in crate::cockpit) struct AttemptView {
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub backend: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub http_status: Option<u16>,
    #[serde(default)]
    pub error_type: Option<String>,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub retry_after_secs: Option<u64>,
    #[serde(default)]
    pub wait_secs: Option<u64>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub stderr_tail: Option<String>,
    #[serde(default)]
    pub second_try: bool,
    /// Why each reply of the part was turned down (empty when none came back to turn down).
    #[serde(default)]
    pub rejections: Vec<String>,
}

impl AttemptView {
    /// The one-line form shown in the failure panel.
    pub(in crate::cockpit) fn line(&self) -> String {
        let mut out = format!("{} {} {}", self.at, self.backend, self.model);
        if self.second_try {
            out.push_str(" (second try)");
        }
        if let Some(s) = self.http_status {
            out.push_str(&format!(", HTTP {s}"));
        }
        if let Some(t) = &self.error_type {
            out.push_str(&format!(", {t}"));
        }
        if let Some(r) = &self.request_id {
            out.push_str(&format!(", request {r}"));
        }
        if let Some(r) = self.retry_after_secs {
            out.push_str(&format!(", retry-after {r}s"));
        }
        if let Some(w) = self.wait_secs {
            out.push_str(&format!(", waited {w}s"));
        }
        if let Some(c) = self.exit_code {
            out.push_str(&format!(", exit {c}"));
        }
        if !self.message.is_empty() {
            out.push_str(&format!(": {}", self.message));
        }
        if let Some(t) = &self.stderr_tail {
            out.push_str(&format!(" [stderr: {t}]"));
        }
        out
    }
}

/// Which proposal this version shows: not the integration contract while governed development is
/// off, and no rule of a language whose rules are off (#1787).
fn shown_proposals() -> impl Fn(&ProposedRuleView) -> bool {
    let contract = crate::features::on(crate::features::Feature::GovernedDevelopment);
    let parking = crate::features::language_parking();
    move |r| {
        (contract
            || !camerata_api_types::features::is_proposed_integration_contract(&r.id, &r.scope))
            && parking.language_of(&r.domain).is_none()
    }
}

impl ScanReportView {
    /// The report as this version offers it: a draft or an imported inspection saved by an engine
    /// with every part on may still propose the integration contract of governed development.
    ///
    /// For what is DRAWN only. What is saved is always the report as it was received, or opening a
    /// draft would drop the proposal from it for good.
    pub(in crate::cockpit) fn without_switched_off_proposals(mut self) -> Self {
        let shown = shown_proposals();
        self.proposed_rules.retain(|r| shown(r));
        self
    }

    /// The rules the results of an inspection are read with: the ones this version shows, and
    /// every other one that `findings` name. An earlier inspection keeps the text and the options
    /// of its rules, whatever was switched off since (#1787).
    pub(in crate::cockpit) fn rules_of_results(
        &self,
        findings: &[FindingView],
    ) -> Vec<ProposedRuleView> {
        let shown = shown_proposals();
        self.proposed_rules
            .iter()
            .filter(|r| shown(r) || findings.iter().any(|f| f.rule_id == r.id))
            .cloned()
            .collect()
    }

    /// How many proposals this version shows.
    pub(in crate::cockpit) fn shown_proposal_count(&self) -> usize {
        let shown = shown_proposals();
        self.proposed_rules.iter().filter(|r| shown(r)).count()
    }
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct ScanReportView {
    /// Every pass or stage that failed or did not run. Non-empty means the scan is INCOMPLETE.
    #[serde(default)]
    pub failed_passes: Vec<FailedPassView>,
    /// The saved run this scan is; "Run what remains" resumes it. `None` for a scan that could
    /// not be saved.
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub repos: Vec<String>,
    #[serde(default)]
    pub stacks: Vec<StackView>,
    pub files_scanned: usize,
    #[serde(default)]
    pub files_excluded: usize,
    #[serde(default)]
    pub code_chars: usize,
    /// Mechanical rule ids dropped from the code-only scan (enforced in CI instead).
    #[serde(default)]
    pub excluded_mechanical_rules: Vec<String>,
    #[serde(default)]
    pub actual_usage: Option<ActualUsageView>,
    pub findings: Vec<FindingView>,
    pub proposed_rules: Vec<ProposedRuleView>,
    /// The rules the project had saved when the scan ran: a new scan opens with them ticked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_rules: Vec<SavedRuleView>,
    pub gated: bool,
    /// Feature B compliance block: the scan was REFUSED (API-only project, no Anthropic key).
    /// Set explicitly by the server (a `BackendResolution::Blocked`) so we render the block
    /// under its own heading rather than inferring it from the report's shape. `serde(default)`
    /// so reports persisted before this field existed still deserialize (as `false`).
    #[serde(default)]
    pub blocked: bool,
    /// Set when the compliance backend gate was `Blocked` for this run but a local pass
    /// (the deterministic floor and/or preview linters / dep-audit) was requested and DID
    /// run anyway — so this report carries real (partial) findings, not a silent empty
    /// table. Distinct from `blocked`: `blocked` means nothing ran at all; this means the
    /// AI review specifically did not run. Mirrors
    /// `camerata_server::onboard::ScanReport::ai_blocked_reason`. `#[serde(default)]` so a
    /// report from before this field existed still deserializes as `None`.
    #[serde(default)]
    pub ai_blocked_reason: Option<String>,
    /// Set when the AI review was requested (not compliance-blocked) but every pass failed
    /// with a real error (bad model id, an API/transport error, an auth failure, …), so the
    /// AI review produced no findings. Carries the first such error's text verbatim. Mirrors
    /// `camerata_server::onboard::ScanReport::ai_error`. `#[serde(default)]` for the same
    /// back-compat reason as `ai_blocked_reason`.
    #[serde(default)]
    pub ai_error: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    /// OPT-IN deep compliance & security tier output (#55). `None` unless the audit
    /// request sent `deep: true`. Everything inside is ADVISORY + model-inferred.
    #[serde(default)]
    pub deep: Option<DeepReportView>,
    /// Coverage notes from the scan preview (tools skipped or unavailable).
    #[serde(default)]
    pub coverage_notes: Vec<CoverageNoteView>,
    /// What was actually audited: git refs, models/mode/rule-selection, tool versions.
    /// Mirrors `camerata_server::onboard::ScanReport::provenance`. Additive
    /// (`#[serde(default)]`) so a report from before this field existed still
    /// deserializes, with an empty/default stamp.
    #[serde(default)]
    pub provenance: ScanProvenanceView,
    /// Per-rule alternative recommendations (audit-integrated alternative recommendation,
    /// docs/design/2026-09-22_audit-integrated-alternatives.md), keyed by rule id. Present for
    /// every multi-option semantic rule that was part of this audit, REGARDLESS of whether it
    /// produced any findings (so the review panel can list zero-violation rules too).
    /// `#[serde(default)]` so a report from before this field existed still deserializes, with
    /// an empty map (no recommendations to show — matches the pre-feature UI exactly).
    #[serde(default)]
    pub recommendations: std::collections::HashMap<String, RuleRecommendationView>,
    /// Where the services of a multi-repo project differ on a rule: an observation, read-only,
    /// shown in its own tab. Mirrors `camerata_server::onboard::ScanReport::
    /// patterns_across_services`; empty (no tab) for a project of one repo.
    #[serde(default)]
    pub patterns_across_services: camerata_ui_core::patterns::PatternsView,
    /// One convention record for each rule with options the agent finder judged (convention
    /// model design 2026-11-20). Empty for a report saved before the model.
    #[serde(default)]
    pub conventions: Vec<camerata_api_types::audit::RuleConvention>,
    /// The Run figures panel's report source (#293): the report's line total, its per-language
    /// volumes and its ledger, kept as the server sent them so a saved draft round-trips them
    /// unchanged. Read only through [`Self::run_figures_report`], which keeps counts and
    /// timings and nothing else. `None` for a report saved before they existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_lines: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_lines_by_language: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ledger: Option<serde_json::Value>,
}

impl ScanReportView {
    /// The report's part of the run figures: counts and timings only. A field that does not
    /// read as its figure is left not recorded.
    pub(in crate::cockpit) fn run_figures_report(
        &self,
    ) -> camerata_ui_core::run_figures::ReportFigures {
        fn read<T: serde::de::DeserializeOwned>(v: &Option<serde_json::Value>) -> Option<T> {
            v.as_ref()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
        }
        camerata_ui_core::run_figures::ReportFigures {
            code_lines: read(&self.code_lines),
            code_lines_by_language: read(&self.code_lines_by_language),
            files_scanned: Some(self.files_scanned as u64),
            ledger: read(&self.ledger),
            not_reviewed: camerata_ui_core::run_figures::NotReviewed::of(
                self.failed_passes
                    .iter()
                    .map(|p| camerata_ui_core::run_figures::FailedPart {
                        repo: &p.repo,
                        part: &p.pass,
                        files_not_reviewed: p.files_not_reviewed,
                        files: &p.files,
                        scope_note: p.scope_note,
                    }),
            ),
        }
    }
}

/// `GET /api/projects/:id/standards`: the active rulings on the standards of the latest
/// inspection. `None` when the server could not be reached (the screen then shows the records as
/// they are).
pub(in crate::cockpit) async fn fetch_rulings(
    project_id: &str,
) -> Option<Vec<camerata_api_types::decisions::StandardRuling>> {
    let resp = reqwest::Client::new()
        .get(format!(
            "{}/api/projects/{project_id}/standards",
            crate::bff_base()
        ))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json().await.ok()
}

/// `POST /api/projects/:id/standards` or the revoke route: the reviewer's ruling on the standard of
/// one rule. `Err` carries the server's reason for a refusal, or why it could not be
/// reached.
pub(in crate::cockpit) async fn post_ruling(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    rule_id: &str,
    action: &super::queue_table::RulingAction,
    seen: Option<String>,
) -> Result<(), String> {
    use super::queue_table::RulingAction;
    use camerata_api_types::decisions::{PostStandardReq, StandardChoice};
    let base = crate::bff_base();
    let client = reqwest::Client::new();
    let request = match action {
        RulingAction::Withdraw(id) => client.post(format!(
            "{base}/api/projects/{project_id}/standards/{id}/revoke"
        )),
        other => {
            let choice = match other {
                RulingAction::Accept(option_id) => StandardChoice::Accept {
                    option_id: option_id.clone(),
                },
                _ => StandardChoice::LeaveToClient,
            };
            client
                .post(format!("{base}/api/projects/{project_id}/standards"))
                .json(&PostStandardReq {
                    repo: repo.to_string(),
                    rule_id: rule_id.to_string(),
                    choice,
                    reason: String::new(),
                    seen_ruling: seen,
                })
        }
    };
    let resp = sent(folder, request)
        .await
        .map_err(|e| format!("The ruling could not be saved: {e}"))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        let v: serde_json::Value = resp.json().await.unwrap_or_default();
        Err(v["message"]
            .as_str()
            .unwrap_or("The ruling was refused.")
            .to_string())
    }
}

/// The persisted in-flight onboarding state (issue #27). Saved continuously so a brownfield
/// onboarding survives an app restart — the architect doesn't re-scan to keep testing the
/// post-scan features. The scan + audit (the expensive artifacts) plus the per-repo rule
/// selection, triage dispositions, and view state are all sticky.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::cockpit) struct OnboardingDraft {
    pub scan: ScanReportView,
    #[serde(default)]
    pub audit: Option<ScanReportView>,
    #[serde(default)]
    pub repo_selection: std::collections::HashMap<String, Vec<String>>,
    // The architect's chosen alternative per rule (rule id -> option id). Persisted so a
    // non-default option survives reload — without this the choices reset to defaults.
    #[serde(default)]
    pub chosen: std::collections::HashMap<String, String>,
    // User-authored custom rules created during onboarding (Custom + Custom Global). Persisted
    // so they survive reload; written to the project's ruleset.custom on apply/complete.
    #[serde(default)]
    pub custom: Vec<CustomRuleView>,
    /// OLD DRAFTS ONLY. The reviewer's decisions live on the server now (the decision store). A
    /// draft saved before that holds them here; the first load after the upgrade migrates them
    /// to the store and the draft is saved blank from then on (it is written empty, never with
    /// the live dispositions, except when the migration failed and they must not be lost).
    #[serde(default)]
    pub dispositions: std::collections::HashMap<String, Disposition>,
    /// The decision store's state as of the last time it could be read, so a load that cannot
    /// reach it still shows what was decided and can queue an undo. `None`: never read.
    #[serde(default)]
    pub last_known: Option<std::collections::HashMap<String, Disposition>>,
    /// When (and on which inspection) each queued change in `dispositions` was decided, so a
    /// change stored late still carries its own run and moment.
    #[serde(default)]
    pub pending_stamps: std::collections::HashMap<String, camerata_ui_core::decisions::Stamp>,
    /// Requests to the decision store nobody knows the outcome of yet, by row. After a restart the
    /// store is asked, so a decision it took is not mistaken for one made elsewhere. Read
    /// leniently: what a newer build wrote here must not fail the whole draft.
    #[serde(
        default,
        deserialize_with = "camerata_ui_core::lenient::deserialize_or_default"
    )]
    pub unanswered: std::collections::HashMap<String, Vec<camerata_ui_core::decisions::Unanswered>>,
    /// Requests to the decision store that wait as they were sent: a group decision, a merge, a row
    /// put back, the undo of a decision with another one under it. Read leniently as well.
    #[serde(
        default,
        deserialize_with = "camerata_ui_core::lenient::deserialize_or_default"
    )]
    pub waiting_asks: Vec<camerata_ui_core::decision_queue::WaitingAsk>,
    #[serde(default)]
    pub viewed_repo: String,
    // Read leniently: a view setting a newer build wrote must not fail the whole draft.
    #[serde(default, deserialize_with = "camerata_ui_core::lenient::deserialize")]
    pub triage_view: TriageState,
    /// How the Queue is cut (work order B.4): sticky view state, like `triage_view`. A draft
    /// saved before presets existed reads as the curated order.
    #[serde(default, deserialize_with = "camerata_ui_core::lenient::deserialize")]
    pub order_preset: OrderPreset,
    /// The review timer's saved record: per-group active time and the per-row "reviewed" record
    /// (step 7a). INTERNAL ONLY: it lives in the draft and in the internal stats view and is
    /// never part of an export request (`export_product_zip` sends the dispositions and the
    /// report options only; the server's release-gate tests inspect every client artifact for its
    /// field names). A draft saved before it existed reads as an empty log, and a log of a shape
    /// this build does not know reads as an empty log, so the scan and the dispositions still load.
    #[serde(default)]
    pub review_log: camerata_ui_core::review_timer::SavedReviewLog,
}

impl OnboardingDraft {
    /// What it keeps of the decisions on their way to the store.
    pub(super) fn waiting(&self) -> camerata_ui_core::decisions::DraftQueue {
        camerata_ui_core::decisions::DraftQueue {
            pending: self.dispositions.clone(),
            last_known: self.last_known.clone(),
            stamps: self.pending_stamps.clone(),
            unanswered: self.unanswered.clone(),
            asks: self.waiting_asks.clone(),
        }
    }
}

/// Why the saved onboarding draft could not be loaded, in words for the operator.
#[derive(Debug, Clone)]
pub(in crate::cockpit) struct DraftLoadError {
    pub message: String,
    pub kind: DraftLoadKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::cockpit) enum DraftLoadKind {
    /// Nobody knows whether there is a draft, so nothing may be saved in its place. Read it again.
    NotRead,
    /// There is a draft this build cannot read. Nothing may be written over it.
    Unparseable,
    /// The server put a file it could not read aside, untouched, and says so once. Saving goes on.
    SetAside,
}

impl DraftLoadError {
    fn not_read(why: impl std::fmt::Display) -> Self {
        Self {
            message: format!("The saved onboarding draft could not be loaded: {why}"),
            kind: DraftLoadKind::NotRead,
        }
    }
}

/// Load the saved onboarding draft: `Ok(None)` when nothing is in progress, `Err` when the server
/// could not be reached, refused the read, or sent a draft this build cannot read. A draft with a
/// part it cannot read is NEVER turned into "no draft" or into a draft with that part blank: the
/// saved review is the one thing that must not vanish quietly. The read names the folder: what is
/// read here is saved again later, and the draft of another folder must not become this one's.
pub(in crate::cockpit) async fn load_onboarding_draft(
    folder: &AppFolder,
) -> Result<Option<OnboardingDraft>, DraftLoadError> {
    // A server that takes the request and never answers counts as one that is away.
    let request = HttpDecisions::client().get(format!("{}/api/onboard/draft", crate::bff_base()));
    let resp = sent(folder, request)
        .await
        .map_err(DraftLoadError::not_read)?;
    let status = resp.status();
    if !status.is_success() {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        let why = body["message"].as_str().map(str::to_string);
        let why = why.unwrap_or_else(|| format!("the server answered {status}."));
        return Err(if body["code"] == "draft_unreadable" {
            DraftLoadError {
                message: why,
                kind: DraftLoadKind::SetAside,
            }
        } else {
            DraftLoadError::not_read(why)
        });
    }
    let value = resp
        .json::<Option<serde_json::Value>>()
        .await
        .map_err(|e| DraftLoadError::not_read(format!("{e}.")))?;
    let Some(value) = value else { return Ok(None) };
    serde_json::from_value::<OnboardingDraft>(value.clone())
        .map(Some)
        .map_err(|e| {
            let part = if value.get("audit").is_some_and(|a| !a.is_null())
                && serde_json::from_value::<ScanReportView>(value["audit"].clone()).is_err()
            {
                "The saved review in your onboarding draft"
            } else {
                "Your saved onboarding draft"
            };
            DraftLoadError {
                message: format!(
                    "{part} could not be read ({e}). It is kept as it is on this machine and nothing was deleted."
                ),
                kind: DraftLoadKind::Unparseable,
            }
        })
}

/// [`load_onboarding_draft`], again every few seconds until a server has said what is saved.
/// Meanwhile `waits` holds the reason, for the screen to say; it is `None` again on return.
pub(in crate::cockpit) async fn read_onboarding_draft(
    folder: &AppFolder,
    mut waits: Signal<Option<String>>,
) -> Result<Option<OnboardingDraft>, DraftLoadError> {
    loop {
        match load_onboarding_draft(folder).await {
            Err(e) if e.kind == DraftLoadKind::NotRead => waits.set(Some(e.message)),
            read => {
                if waits.peek().is_some() {
                    waits.set(None);
                }
                return read;
            }
        }
        tokio::time::sleep(DECISION_RETRY).await;
    }
}

/// What a screen says in place of the saved draft while it could not be read.
#[component]
pub(in crate::cockpit) fn DraftWaits(why: String) -> Element {
    rsx! {
        div { class: "decisions-banner", role: "alert",
            span {
                "{why} Nothing is saved until it is read, so what was saved before stays as it is. \
                 Camerata reads it again every few seconds. Keep this window open."
            }
        }
    }
}

/// The decision store over HTTP: the one place the UI talks to the decision routes.
pub(super) struct HttpDecisions {
    pub(super) folder: AppFolder,
    pub(super) project_id: String,
}

impl HttpDecisions {
    /// A server that takes the request and never answers counts as one that is away.
    pub(super) fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .unwrap_or_default()
    }

    async fn sent(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, camerata_ui_core::decision_sync::OpError> {
        let answer = sent(&self.folder, request).await;
        answer.map_err(camerata_ui_core::decision_sync::OpError::Unreachable)
    }

    fn url(&self, tail: &str) -> String {
        format!(
            "{}/api/projects/{}/decisions{}",
            crate::bff_base(),
            self.project_id,
            tail
        )
    }
}

/// What a refusing response says, in the server's own words when it sent any.
pub(super) async fn refusal_of(
    resp: reqwest::Response,
) -> camerata_ui_core::decision_sync::OpError {
    use camerata_ui_core::decision_sync::OpError;
    let status = resp.status();
    if status == reqwest::StatusCode::INTERNAL_SERVER_ERROR {
        // It is there and failed at this one, in its own words when it has any.
        let body = resp.json::<serde_json::Value>().await.unwrap_or_default();
        let words = body["message"].as_str().filter(|m| !m.trim().is_empty());
        let answered = || format!("the server answered {status}");
        return OpError::Failed(words.map_or_else(answered, str::to_string));
    }
    if status.is_server_error() {
        return OpError::Unreachable(format!("the server answered {status}"));
    }
    let body = resp
        .json::<camerata_api_types::decisions::DecisionError>()
        .await
        .ok();
    use camerata_api_types::decisions::{ALREADY_TAKEN_BACK_CODE, DECISION_CHANGED_CODE};
    // Decided elsewhere since, or taken back since: what is there now stands.
    let changed = [DECISION_CHANGED_CODE, ALREADY_TAKEN_BACK_CODE];
    if body
        .as_ref()
        .is_some_and(|e| changed.contains(&e.code.as_str()))
    {
        return OpError::Changed(body.map(|e| e.message).unwrap_or_default());
    }
    // Not this app's server: the decision waits for its own.
    if let Some(e) = body.as_ref().filter(|e| e.code == OTHER_DATA_FOLDER) {
        return OpError::Unreachable(e.message.clone());
    }
    if status == reqwest::StatusCode::CONFLICT && body.as_ref().is_some_and(|e| e.code == "no_rows")
    {
        return OpError::NoRows(body.map(|e| e.message).unwrap_or_default());
    }
    let message = body
        .map(|e| e.message)
        .unwrap_or_else(|| format!("the server answered {status}"));
    OpError::Refused {
        status: status.as_u16(),
        message,
    }
}

impl camerata_ui_core::decision_sync::DecisionTransport for HttpDecisions {
    async fn fetch(&self) -> Option<camerata_api_types::decisions::DecisionsResp> {
        let resp = self.sent(Self::client().get(self.url(""))).await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json().await.ok()
    }

    async fn migrate(
        &self,
        req: &camerata_api_types::decisions::MigrateDraftReq,
    ) -> Result<(), camerata_ui_core::decision_sync::OpError> {
        let resp = self
            .sent(Self::client().post(self.url("")).json(req))
            .await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(refusal_of(resp).await)
        }
    }

    async fn post(
        &self,
        req: &camerata_api_types::decisions::NewDecisionReq,
    ) -> Result<camerata_ui_core::decision_sync::Stored, camerata_ui_core::decision_sync::OpError>
    {
        use camerata_ui_core::decision_sync::OpError;
        let resp = self
            .sent(Self::client().post(self.url("")).json(req))
            .await?;
        if !resp.status().is_success() {
            return Err(refusal_of(resp).await);
        }
        let done: camerata_api_types::decisions::DecisionRecorded = resp
            .json()
            .await
            .map_err(|e| OpError::Unreachable(e.to_string()))?;
        // A site decision replaces at most one stale decision (#798); the reply counts it.
        Ok(camerata_ui_core::decision_sync::Stored {
            id: done.decision.id,
            replaced: done.replaced > 0,
        })
    }

    async fn revoke(
        &self,
        decision_id: &str,
        whole_row: bool,
    ) -> Result<(), camerata_ui_core::decision_sync::OpError> {
        use camerata_ui_core::decision_sync::OpError;
        let revoke = self.url(&format!("/{decision_id}/revoke"));
        let req = camerata_api_types::decisions::RevokeReq {
            whole_row,
            ..Default::default()
        };
        let resp = self.sent(Self::client().post(revoke).json(&req)).await?;
        if !resp.status().is_success() {
            return Err(refusal_of(resp).await);
        }
        let done: Option<camerata_api_types::decisions::RevokeResp> = resp.json().await.ok();
        let since = done.map(|d| d.decided_since).unwrap_or_default();
        match camerata_api_types::decisions::decided_since_words(&since) {
            Some(words) => Err(OpError::Changed(words)),
            None => Ok(()),
        }
    }

    async fn apply(
        &self,
        decision_id: &str,
        req: &camerata_api_types::decisions::ApplyKeptReq,
    ) -> Result<(), camerata_ui_core::decision_sync::OpError> {
        let apply = self.url(&format!("/{decision_id}/apply-to-kept"));
        let resp = self.sent(Self::client().post(apply).json(req)).await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(refusal_of(resp).await)
        }
    }
}

/// The sites whose decision, as the store last recorded it from this screen, replaced a stale
/// decision that was waiting on the row (#1007). The results screen keeps it from each sync; the
/// Queue table's undo bar reads it to say how many of the rows it decided replaced one.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct ReplacedKeys(pub Signal<std::collections::HashSet<String>>);

impl ReplacedKeys {
    /// Take in what one sync stored: a key whose new record replaced one is in, any other out.
    pub(in crate::cockpit) fn note(mut self, posted: &[(String, bool)]) {
        if posted.is_empty() {
            return;
        }
        let mut keys = self.0.peek().clone();
        for (key, replaced) in posted {
            if *replaced {
                keys.insert(key.clone());
            } else {
                keys.remove(key);
            }
        }
        if *self.0.peek() != keys {
            self.0.set(keys);
        }
    }
}

/// Shown while a decision could not be stored because the server does not answer.
pub(in crate::cockpit) const UNSENT_DECISIONS: &str =
    "Your last decisions are not stored yet: the Camerata server does not answer. Keep the app \
open. Camerata sends them again every few seconds.";

/// How long an unsent decision waits before it is sent again (short under test).
pub(in crate::cockpit) const DECISION_RETRY: std::time::Duration =
    std::time::Duration::from_millis(if cfg!(test) { 200 } else { 3_000 });

/// The store when there is no active project: it cannot be reached.
pub(super) struct NoProject;

impl camerata_ui_core::decision_sync::DecisionTransport for NoProject {
    async fn fetch(&self) -> Option<camerata_api_types::decisions::DecisionsResp> {
        None
    }
    async fn migrate(
        &self,
        _: &camerata_api_types::decisions::MigrateDraftReq,
    ) -> Result<(), camerata_ui_core::decision_sync::OpError> {
        Err(camerata_ui_core::decision_sync::OpError::Unreachable(
            "no active project".to_string(),
        ))
    }
    async fn post(
        &self,
        _: &camerata_api_types::decisions::NewDecisionReq,
    ) -> Result<camerata_ui_core::decision_sync::Stored, camerata_ui_core::decision_sync::OpError>
    {
        Err(camerata_ui_core::decision_sync::OpError::Unreachable(
            "no active project".to_string(),
        ))
    }
    async fn apply(
        &self,
        _: &str,
        _: &camerata_api_types::decisions::ApplyKeptReq,
    ) -> Result<(), camerata_ui_core::decision_sync::OpError> {
        Err(camerata_ui_core::decision_sync::OpError::Unreachable(
            "no active project".to_string(),
        ))
    }
    async fn revoke(
        &self,
        _: &str,
        _: bool,
    ) -> Result<(), camerata_ui_core::decision_sync::OpError> {
        Err(camerata_ui_core::decision_sync::OpError::Unreachable(
            "no active project".to_string(),
        ))
    }
}

/// Persist the current onboarding draft. `Err` is the one-line reason it was not saved: the
/// server's own words when it refused (a draft over the route's body limit names its size and
/// the limit, #1579), else the status, else why the server could not be reached. The screen
/// shows it; a failed save is never dropped silently.
///
/// It names the data folder and the project it belongs to: a server that runs on another folder or
/// has another project open does not take it.
pub(in crate::cockpit) async fn save_onboarding_draft(
    folder: &AppFolder,
    project_id: &str,
    draft: &OnboardingDraft,
) -> Result<(), DraftNotSaved> {
    let request = reqwest::Client::new()
        .post(format!("{}/api/onboard/draft", crate::bff_base()))
        .query(&[("project_id", project_id)])
        .json(draft);
    let resp = sent(folder, request).await.map_err(DraftNotSaved::Waits)?;
    let status = resp.status();
    let answer = resp.json::<serde_json::Value>().await.ok();
    let message = answer
        .as_ref()
        .and_then(|v| v.get("message"))
        .and_then(|m| m.as_str())
        .map(str::to_string);
    let refused = answer
        .as_ref()
        .and_then(|v| v.get("ok"))
        .and_then(|b| b.as_bool())
        == Some(false);
    if status.is_success() && !refused {
        return Ok(());
    }
    let why = message.unwrap_or_else(|| format!("the server answered {status}."));
    let code = answer.as_ref().and_then(|a| a["code"].as_str());
    if matches!(
        code,
        Some(camerata_api_types::DRAFT_OF_ANOTHER_PROJECT | OTHER_DATA_FOLDER)
    ) {
        return Err(DraftNotSaved::Waits(why));
    }
    Err(DraftNotSaved::Refused(why))
}

/// Why a draft was not saved, in one line for the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::cockpit) enum DraftNotSaved {
    /// No server that has its project open took it. It is sent again.
    Waits(String),
    /// The server answered and will not save it.
    Refused(String),
}

/// Save the draft through `queue` so saves cannot cross: the server replaces the whole blob on
/// every save, so with two in flight an older draft could land after a newer one and undo a
/// decision. Only one save is out at a time; a draft submitted while one is out replaces any
/// older one waiting, and the newest is sent when the save finishes. `after_each` runs after each
/// completed request with the draft it carried and its outcome. A draft no server took is sent again every few seconds,
/// unless a newer one waits. `project_id` is asked before each request. THE one way the draft is
/// auto-saved.
pub(in crate::cockpit) async fn save_onboarding_draft_ordered(
    queue: &DraftSaves,
    folder: &AppFolder,
    project_id: impl AsyncFn() -> String,
    draft: OnboardingDraft,
    mut after_each: impl FnMut(&OnboardingDraft, Result<(), String>),
) {
    let first = queue.borrow_mut().submit(draft);
    let Some(mut next) = first else { return };
    loop {
        let outcome = save_onboarding_draft(folder, &project_id().await, &next).await;
        let again = matches!(outcome, Err(DraftNotSaved::Waits(_)));
        let outcome = outcome.map_err(|why| match why {
            DraftNotSaved::Waits(why) | DraftNotSaved::Refused(why) => why,
        });
        after_each(&next, outcome);
        if again {
            tokio::time::sleep(DECISION_RETRY).await;
        }
        let mut queue = queue.borrow_mut();
        let following = match queue.complete() {
            None if again => queue.submit(next),
            following => following,
        };
        match following {
            Some(following) => next = following,
            None => break,
        }
    }
}

/// The queue the draft is auto-saved through.
pub(in crate::cockpit) type DraftSaves =
    std::rc::Rc<std::cell::RefCell<camerata_ui_core::save_queue::SaveQueue<OnboardingDraft>>>;

/// Wait until the server has the newest draft. It completes onboarding and accepts alternatives by
/// the draft it holds, so the last tick and the last pick have to be in it. `too_long` is true from
/// [`SAY_THE_WAIT`] on, for the screen to say [`WAITS_FOR_THE_DRAFT`].
pub(in crate::cockpit) async fn draft_is_saved(saves: &DraftSaves, mut too_long: Signal<bool>) {
    let since = std::time::Instant::now();
    while !saves.borrow().is_idle() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        if since.elapsed() >= SAY_THE_WAIT && !*too_long.peek() {
            too_long.set(true);
        }
    }
    too_long.set(false);
}

/// How long the draft may be on its way before the screen says that something waits for it.
const SAY_THE_WAIT: std::time::Duration =
    std::time::Duration::from_millis(if cfg!(test) { 500 } else { 10_000 });

/// What the screen says beside a button that waits for the draft.
pub(in crate::cockpit) const WAITS_FOR_THE_DRAFT: &str =
    "This waits until a server has saved the draft of this screen, and then goes on by itself. \
     Keep this window open.";

/// Drop the saved draft (a fresh scan starts a new session; clearing avoids re-seeding the
/// previous run's audit/dispositions onto it). `Err` is the sentence for the screen: the server is
/// gone, or is not the one that has this draft, and nothing was cleared.
pub(in crate::cockpit) async fn clear_onboarding_draft(
    folder: &AppFolder,
    project_id: &str,
) -> Result<(), String> {
    let request = reqwest::Client::new()
        .post(format!("{}/api/onboard/draft/clear", crate::bff_base()))
        .query(&[("project_id", project_id)]);
    let refused = match sent(folder, request).await {
        Ok(resp) if resp.status().is_success() => return Ok(()),
        Ok(resp) => {
            let status = resp.status();
            let answer: serde_json::Value = resp.json().await.unwrap_or_default();
            let why = answer["message"].as_str().map(str::to_string);
            why.unwrap_or_else(|| format!("the server answered {status}."))
        }
        Err(why) => why,
    };
    Err(format!("The saved draft was not cleared: {refused}"))
}

/// Finish onboarding for the active project: marks its repos onboarded and clears the
/// draft. The post-scan steps (audit / triage / apply / wire-CI) are all optional, so this
/// is the explicit "I'm done" action. `Err` says why it was not done.
pub(in crate::cockpit) async fn complete_onboarding(
    folder: &AppFolder,
) -> Result<(), CompleteRefusal> {
    let url = format!("{}/api/onboard/complete", crate::bff_base());
    let answer: serde_json::Value = match sent(folder, reqwest::Client::new().post(url)).await {
        Ok(resp) => resp.json().await.unwrap_or_default(),
        Err(why) => {
            serde_json::json!({ "message": format!("Onboarding was not completed: {why}") })
        }
    };
    if answer["ok"] == true {
        return Ok(());
    }
    let mut refusal: CompleteRefusal = serde_json::from_value(answer).unwrap_or_default();
    if refusal.message.is_empty() {
        refusal.message = "Could not complete onboarding.".to_string();
    }
    Err(refusal)
}
