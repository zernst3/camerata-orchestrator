//! Scan entry handlers: the local-sources resolver, `onboard_scan`, the audit request
//! and corpus loading.

use crate::*;

/// Request to scan repo(s) for the brownfield audit. Accepts a SET of repos (a
/// brownfield onboarding spans inter-related repos); a single `repo` is also
/// accepted for convenience.
#[derive(serde::Deserialize)]
pub(crate) struct ScanReq {
    /// `owner/repo` entries to scan together.
    #[serde(default)]
    pub(crate) repos: Vec<String>,
    /// Convenience single repo (folded into `repos`).
    #[serde(default)]
    pub(crate) repo: Option<String>,
    /// Go ahead when some repos have no local clone; the report then lists them as not
    /// inspected. Without it the scan is refused and says which repos are missing.
    #[serde(default)]
    pub(crate) allow_partial: bool,
}

/// Brownfield scan: audit a SET of existing repos against the content rules and
/// propose a starter ruleset, aggregating across all of them. Gated on the GitHub
/// token — without it, returns a gated report (no scan) so the UI shows "connect
/// GitHub". The audit reuses the gate's own arms, so it reports exactly what the
/// gate would deny on a new write.
/// Resolve a set of repos to their LOCAL working-tree dirs for an onboarding read (scan /
/// audit / waiver registry). Local-first: a repo's dir is its per-repo path override, else
/// `<workspace_root>/<owner>/<repo>`. Repos with no local git clone are returned as NOTES
/// (not sources) so the caller can surface "browse to the repo's folder" — onboarding reads
/// code from disk, never from GitHub.
pub(crate) fn resolve_local_sources(state: &AppState, repos: &[String]) -> LocalSources {
    let workspace_root = state.settings.workspace_root();
    let mut resolved = LocalSources::default();
    for spec in repos {
        let spec = spec.trim();
        if spec.is_empty() {
            continue;
        }
        let override_path = state.settings.repo_path(spec);
        match crate::workspace::resolve_repo_dir(
            override_path.as_deref(),
            workspace_root.as_deref(),
            spec,
        ) {
            Some(dir) if dir.join(".git").exists() => {
                resolved.sources.push((spec.to_string(), dir));
            }
            Some(dir) => {
                // #834: a folder inside its repository (saved before #788) is named with its
                // root, so the refusal says what to do; a folder inside a different repository
                // is named as that; a check that cannot run says why.
                let why = if dir.is_dir() {
                    match crate::repo_path_rule::enclosing_root_blocking(&dir) {
                        Ok(Some(root)) => {
                            match crate::workspace::root_is_repo_blocking(&root, spec) {
                                Ok(()) => crate::repo_path_rule::not_root_reason(&dir, &root),
                                Err(other) => format!("{}: {other}", dir.display()),
                            }
                        }
                        Ok(None) => format!("{} is not a local git clone", dir.display()),
                        Err(e) => format!("{} cannot be checked: {e}", dir.display()),
                    }
                } else {
                    format!("{} is not a local git clone", dir.display())
                };
                resolved.unresolved.push((spec.to_string(), why));
            }
            None => resolved
                .unresolved
                .push((spec.to_string(), "no local folder is set".to_string())),
        }
    }
    resolved.notes = resolved
        .unresolved
        .iter()
        .map(|(spec, why)| format!("{spec}: {why}, browse to the repo's folder"))
        .collect();
    resolved
}

/// What [`resolve_local_sources`] found: the repos with a local clone, and the ones without.
#[derive(Default)]
pub(crate) struct LocalSources {
    /// `(spec, folder)` for every repo that has a local git clone.
    pub sources: Vec<(String, std::path::PathBuf)>,
    /// One note per repo that has none, in the words the scan message uses.
    pub notes: Vec<String>,
    /// `(spec, reason)` for every repo that has none. A run that goes ahead without them must
    /// say so in its report; one that cannot is refused ([`partial_run_refusal`]).
    pub unresolved: Vec<(String, String)>,
}

/// The refusal for a run that would inspect fewer repos than it was asked to, or `None` when
/// every repo resolved or the caller said it accepts a partial run. A project of eleven repos
/// must never produce a report for ten without anyone having said so: the default is to stop and
/// name the repos, and `allow_partial` is the explicit way to go ahead and have the report list
/// them as not inspected.
pub(crate) fn partial_run_refusal(
    unresolved: &[(String, String)],
    total: usize,
    allow_partial: bool,
) -> Option<String> {
    if unresolved.is_empty() || allow_partial {
        return None;
    }
    let list = unresolved
        .iter()
        .map(|(spec, why)| format!("{spec} ({why})"))
        .collect::<Vec<_>>()
        .join("; ");
    Some(format!(
        "Cannot inspect {} of {total} repositories: {list}. Set the folder for each one, or run \
         again with allow_partial to inspect the rest; the report then lists these as not inspected.",
        unresolved.len()
    ))
}

/// Record every repo that could not be resolved on `report` as a repo not inspected: a failed
/// `repository read` pass, a not-run row for every rule selected for it, and an entry in
/// [`crate::onboard::ScanReport::repos_not_inspected`]. Used by a run that went ahead without
/// them (`allow_partial`).
pub(crate) fn record_unresolved_repos(
    report: &mut crate::onboard::ScanReport,
    unresolved: &[(String, String)],
    selected: &[crate::onboard::SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
) {
    for (spec, why) in unresolved {
        report.note_repo_not_inspected(spec, why, selected, corpus);
    }
}

/// [`record_unresolved_repos`] for a run that has just built its incremental manifest. The
/// manifest was stamped complete or not before these repos were known, so it is corrected here,
/// before it is stored: a manifest that says the AI review covered everything, from a run that
/// never read a repo, would be reused as a complete baseline by the next scan.
pub(crate) fn record_unresolved_repos_before_storing(
    report: &mut crate::onboard::ScanReport,
    manifest: &mut crate::scan_cache::ScanManifest,
    unresolved: &[(String, String)],
    selected: &[crate::onboard::SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
) {
    record_unresolved_repos(report, unresolved, selected, corpus);
    if !report.ai_review_complete() {
        manifest.ai_covered = false;
    }
}

pub(crate) async fn onboard_scan(
    State(state): State<AppState>,
    Json(req): Json<ScanReq>,
) -> Json<ScanAnswer> {
    let report = scan_for_onboarding(&state, req).await;
    let saved_rules = state
        .projects
        .active()
        .map(|p| crate::draft_rules::saved(&p, &report.repos))
        .unwrap_or_default();
    Json(ScanAnswer {
        report,
        saved_rules,
    })
}

/// The scan's report, with the rules the project already has: the screen opens with those ticked
/// at their saved option, so completing onboarding again does not undo them.
#[derive(serde::Serialize)]
pub(crate) struct ScanAnswer {
    #[serde(flatten)]
    pub(crate) report: crate::onboard::ScanReport,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) saved_rules: Vec<crate::draft_rules::SavedRule>,
}

async fn scan_for_onboarding(state: &AppState, req: ScanReq) -> crate::onboard::ScanReport {
    let mut repos = req.repos;
    if let Some(r) = req.repo {
        repos.push(r);
    }
    repos.retain(|r| !r.trim().is_empty());
    if repos.is_empty() {
        let mut r = crate::onboard::ScanReport::gated(&repos);
        r.gated = false;
        r.message = Some("Add at least one repo (browse to its local folder) to scan.".to_string());
        return r;
    }

    // A project being deleted with all its data starts nothing.
    if let Some(why) = state
        .projects
        .active()
        .and_then(|p| state.source_ops.deleting_refusal(&p.id))
    {
        return client_lock_blocked_report(&repos, why);
    }
    // Local-first: scan reads the repos' local working trees, not GitHub. No token needed.
    // While it reads them, deleting that source is refused rather than raced (as for a job).
    let _scan_claim = state
        .projects
        .active()
        .map(|p| state.source_ops.begin_scan(&p.id));
    if let Some(why) = state
        .projects
        .active()
        .and_then(|p| crate::client_source::guard::tree_busy_refusal(state, &p.id, &repos))
    {
        return client_lock_blocked_report(&repos, why);
    }
    let LocalSources {
        sources,
        notes,
        unresolved,
    } = resolve_local_sources(state, &repos);
    if let Some(why) = partial_run_refusal(&unresolved, repos.len(), req.allow_partial) {
        // The same shape a client-engagement refusal has (`blocked`, with the reason), which the
        // desktop already renders as a refusal banner. A bare message on an otherwise empty
        // report would show as a successful scan that found nothing.
        return client_lock_blocked_report(&repos, why);
    }
    // An unusable list refuses the scan with its reason: it must never run on zero files.
    let scope = match crate::onboard::scope::ScanScope::of_project(state.projects.active().as_ref())
    {
        Ok(scope) => scope,
        Err(why) => {
            return client_lock_blocked_report(
                &repos,
                format!("Cannot start: Excluded by agreement in the inspection settings cannot be used: {why}."),
            );
        }
    };
    // A file over the 1 MB file size limit that Excluded by agreement does not name is not read
    // for the inspection; it is a warning in the report notes, never a refusal.
    let (_, file_warnings) = crate::onboard::scope::start_checks(&sources, &scope).await;
    let mut notes = notes;
    notes.extend(file_warnings);
    let parking = state.feature_flags.language_parking();
    let mut report = crate::onboard::scan_repos_parked(&sources, notes, &scope, parking).await;
    for (spec, why) in &unresolved {
        report.note_repo_not_inspected(spec, why, &[], None);
    }
    // Populate the per-project last-scan store so the chat assistant sees deterministic
    // results immediately. The async audit path (`onboard_audit_start`) already does
    // this; without it here, a floor-only `/api/onboard/scan`
    // leaves `last_scan` empty and the chat shows "no scan results yet". Fail-soft, keyed by
    // the active project (the same id `active_project_context` reads).
    //
    // A project that already has a real inspection keeps it as its current scan: a new Propose
    // rules proposes rules, it does not replace what the exports and the review read (#1189).
    if let Some(id) = state.projects.active().map(|p| p.id) {
        let has_real_inspection = state.inspections.latest(&id).is_some()
            || state
                .get_last_scan(&id)
                .is_some_and(|scan| !scan.provenance.audited_refs.is_empty());
        if !has_real_inspection {
            state.set_last_scan(id, report.clone());
        }
    }
    report
}

/// One selected rule the Phase-2 audit runs against, with its per-repo binding. An empty
/// `repos` means PROJECT-LEVEL (scanned against every repo); a non-empty `repos` scopes the
/// rule to just those repos. The UI sends each repo's selections plus the project-level set,
/// and the audit scopes each repo to the rules that apply to it.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct AuditRuleReq {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) directive: String,
    /// Repos this rule applies to. Empty = project-level (all repos). Omitted by older
    /// single-repo callers, which correctly reads as "applies to the one repo scanned".
    #[serde(default)]
    pub(crate) repos: Vec<String>,
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct AuditReq {
    /// Go ahead when some repos have no local clone; the report then lists them as not
    /// inspected and the release gate refuses to package it. Without it the audit is refused
    /// and says which repos are missing.
    #[serde(default)]
    pub(crate) allow_partial: bool,
    /// The scan settings' spend limit in US dollars (`camerata inspect --max-cost-usd`'s twin).
    /// `None` = no limit. The run stops between passes once actual spend reaches it and says
    /// what it did not run; see [`crate::cost_cap`].
    #[serde(default)]
    pub(crate) max_cost_usd: Option<f64>,
    #[serde(default)]
    pub(crate) repos: Vec<String>,
    #[serde(default)]
    pub(crate) rules: Vec<AuditRuleReq>,
    /// The model the USER picked for this audit (company-agnostic id, e.g.
    /// `claude-sonnet-5`). None / empty → the server default. The user owns the
    /// thoroughness-vs-speed trade-off by choosing here.
    #[serde(default)]
    pub(crate) model: Option<String>,
    /// The model the user picked for the CALIBRATION pass (severity recalibration +
    /// confidence tagging). Its own knob so a customer can run a cheap scan with a stronger
    /// verify (or keep it end-to-end). None / empty → falls back to the scan model.
    #[serde(default)]
    pub(crate) calibration_model: Option<String>,
    /// The execution mode: `parallel` (default) or `sequential`. Speed/scale knob,
    /// orthogonal to model + rules.
    #[serde(default)]
    pub(crate) mode: Option<String>,
    /// Thorough calibration (#51): when true, the calibration pass runs multiple times and takes
    /// a conservative consensus, plus a proportionality signal. Costs more AI; opt-in.
    #[serde(default)]
    pub(crate) thorough: bool,
    /// Incremental scan: when true (the default), the AI audit only re-scans files whose content
    /// changed since the last scan of this project, carrying forward cached findings for unchanged
    /// files. The UI's "Full scan (ignore incremental cache)" checkbox sends `false` to force a
    /// clean pass over every file. The first scan of a project is always full (no cache yet).
    #[serde(default = "default_true")]
    pub(crate) incremental: bool,
    /// OPT-IN deep compliance & security tier (#55, in-MVP per #62). When true, AFTER the
    /// standard audit Camerata runs the three deep lenses — SOC-2 readiness gap analysis, a
    /// deep security audit (beyond the deterministic floor), and a threat model — over each
    /// repo on the selected model, and attaches the result to the report's `deep` field.
    /// Defaults to FALSE: it is the MOST EXPENSIVE tier (three extra whole-repo passes) and
    /// must never run by default. Its output is ADVISORY + model-inferred (#62), not a SOC-2
    /// report and not a penetration test.
    #[serde(default)]
    pub(crate) deep: bool,
    /// Scan-type selector (Part C) — run the AI architectural review (the LLM scan of
    /// architectural/structured/prose rules, plus the deep tier when `deep`). Defaults to
    /// TRUE (today's behaviour). When false the audit makes NO model calls — the LLM passes
    /// are skipped entirely (no tokens). If BOTH this and `run_deterministic` arrive false,
    /// `effective_scan_modes` forces both back to true (never a no-op scan).
    #[serde(default = "default_true")]
    pub(crate) run_ai_review: bool,
    /// Scan-type selector (Part C) — run the DETERMINISTIC scans: the always-on security
    /// floor plus the scan-time mechanical preview pass. Defaults to TRUE. When false the
    /// floor + `merge_scan_preview` are skipped. Deterministic-only (this true, `run_ai_review`
    /// false) is fast and uses no LLM / no tokens.
    #[serde(default = "default_true")]
    pub(crate) run_deterministic: bool,
}

/// serde default for an opt-OUT boolean (defaults to `true` when the field is absent).
pub(crate) fn default_true() -> bool {
    true
}

/// Resolve the scan-type selector flags into the effective `(run_ai_review, run_deterministic)`
/// pair. Both default true; a request that turns BOTH off is a no-op scan, so we force both
/// back ON rather than do nothing (the decision: default-both over a 4xx — the scan still runs
/// useful work and the UI keeps both checked, so this is only reachable by a hand-crafted
/// request). Returns the pair plus whether a both-false coercion happened (for a note).
pub fn effective_scan_modes(run_ai_review: bool, run_deterministic: bool) -> (bool, bool, bool) {
    if !run_ai_review && !run_deterministic {
        (true, true, true)
    } else {
        (run_ai_review, run_deterministic, false)
    }
}

/// The transcript key the scan/audit AI activity registers under (the Agent-activity
/// drawer polls `/api/runs/scan-audit/agents`).
pub(crate) const SCAN_AUDIT_KEY: &str = "scan-audit";

/// Phase 2 — audit the repos AGAINST the selected rules (the deterministic security floor
/// plus the AI audit parameterized by the chosen rules). Returns the findings report. The
/// AI activity (prompts and output) registers into the transcript store so the UI can
/// show, live, that the model is actually working.
///
/// W4 (root-cause fix): this used to PARTITION selected audit rules into the ones the code-only
/// AI scan should check (prose / structured) and the CI-tier ones it should NOT (mechanical /
/// architectural), on the theory that a CI-tier declaration meant a deterministic CI gate
/// already covered the rule, so a static-code LLM pass would be redundant at best. That theory
/// was wrong: "mechanical" means "deterministically checkable IN PRINCIPLE, once someone builds
/// a repo-specific CI gate", not "actually checked, on THIS unseen repo, right now" — a rule
/// like strict layering depends on a repo-specific layer map no generic detector ships with the
/// product, so on a repo Camerata has never scanned before, no gate exists for it yet. Excluding
/// such a rule from the model AND shipping no detector for it meant NOTHING ever evaluated it,
/// while the report still called it clean — the defect this function's rename-in-place fixes.
///
/// Every selected rule is now AI-scannable (`scannable` == `selected`, unchanged); `excluded` is
/// kept, ALWAYS EMPTY, purely for tuple-shape/JSON back-compat with existing callers — nothing
/// is excluded from the semantic pass on CI-tier grounds anymore. `preview_rules` is UNRELATED
/// to AI-scannability and keeps its original, narrower meaning: the subset of CI-tier mechanical
/// rules the SCAN-TIME deterministic linter preview pass ([`crate::scan_tools::run_scan_tools`])
/// can additionally run locally (mechanical, and NOT `layer3_only` — CodeQL / paid tiers never
/// preview). The loaded `corpus` is returned so the caller can resolve each rule's linter source
/// without re-loading it.
///
/// Returns `(scannable, excluded_ci_tier_ids, preview_rules, corpus, corpus_load_failures)`.
/// `excluded_ci_tier_ids` is now always `Vec::new()`.
///
/// # The fifth element stops a run (#816)
///
/// The fifth element is every rule file (or the library folder) that did not load. Every caller
/// that goes on to start a run passes it to [`refuse_short_rule_library`] first and stops on a
/// non-empty list, before any model call and before a run record exists. A plan passes it to the
/// same check, so it says the run would not start.
///
/// `pub`: also called directly by `camerata inspect` (the headless CLI, mirroring the app's
/// scan job (`start_audit_job`) so the two never drift; see
/// `crates/cli/src/inspect_cmd.rs`).
pub async fn split_scannable_rules(
    selected: Vec<crate::onboard::SelectedRule>,
) -> (
    Vec<crate::onboard::SelectedRule>,
    Vec<String>,
    Vec<crate::onboard::SelectedRule>,
    Option<camerata_rules::RuleSet>,
    Vec<CorpusLoadFailure>,
) {
    split_scannable_rules_parked(selected, crate::parked_rules::operator_parking()).await
}

/// [`split_scannable_rules`] for an inspection that leaves the rules of `parking`'s languages out:
/// the library carries it, and no preview linter runs for such a rule.
pub async fn split_scannable_rules_parked(
    selected: Vec<crate::onboard::SelectedRule>,
    parking: crate::feature_flags::LanguageParking,
) -> (
    Vec<crate::onboard::SelectedRule>,
    Vec<String>,
    Vec<crate::onboard::SelectedRule>,
    Option<camerata_rules::RuleSet>,
    Vec<CorpusLoadFailure>,
) {
    split_scannable_rules_from(&camerata_rules::corpus_path(), selected, parking).await
}

/// [`split_scannable_rules`] against an EXPLICIT corpus directory.
///
/// The seam exists for one reason: `camerata_rules::corpus_path()` reads the process-global
/// `CAMERATA_CORPUS_PATH` env var, so a test that wanted to drive this function over a
/// deliberately-malformed synthetic corpus could only do it by mutating process state and
/// racing every other test in the binary. With the path as a parameter, the corpus load tests
/// point at a `tempfile` corpus directly and nothing global moves.
pub async fn split_scannable_rules_from(
    corpus_dir: &std::path::Path,
    selected: Vec<crate::onboard::SelectedRule>,
    parking: crate::feature_flags::LanguageParking,
) -> (
    Vec<crate::onboard::SelectedRule>,
    Vec<String>,
    Vec<crate::onboard::SelectedRule>,
    Option<camerata_rules::RuleSet>,
    Vec<CorpusLoadFailure>,
) {
    let (set, load_failures) = load_corpus_for_scan(corpus_dir).await;
    let set = set.map(|s| s.parked_by(parking));
    // A CI-tier mechanical rule is PREVIEW-runnable unless it is layer3_only. This is the ONLY
    // thing this function still partitions on — see the doc comment above for why AI-scannability
    // no longer depends on CI-tier at all.
    let is_preview_runnable = |id: &str| -> bool {
        set.as_ref()
            .and_then(|s| s.get_by_id(id))
            .map(|r| r.enforcement.is_ci_enforced() && !r.is_layer3_only())
            .unwrap_or(false)
            && !crate::parked_rules::is_parked(set.as_ref(), id)
    };
    let preview: Vec<crate::onboard::SelectedRule> = selected
        .iter()
        .filter(|r| is_preview_runnable(&r.id))
        .cloned()
        .collect();
    // Every selected rule reaches the semantic pass now — no CI-tier exclusion.
    let scannable = selected;
    let excluded: Vec<String> = Vec::new();
    (scannable, excluded, preview, set, load_failures)
}

/// Item 4: the corpus loads outside a scan run (export citations, rule proposals, drift views,
/// the alternatives rerun) cannot fail a run, but they must not drop a rule file silently either:
/// each failure is logged at error level with the file and the parser's reason. A scan run itself
/// records the same failures through [`record_corpus_load_failures`].
pub fn log_corpus_load_errors(
    site: &str,
    errors: &[(std::path::PathBuf, camerata_rules::RulesError)],
) {
    for (path, error) in errors {
        tracing::error!(
            site,
            path = %path.display(),
            error = %error,
            "a rule file did not load and is missing here",
        );
    }
}

/// ONE rule file the corpus loader could not parse (or the library folder itself), kept rather
/// than discarded.
///
/// A start refuses on any of them, naming the path and the problem to the operator
/// ([`refuse_short_rule_library`], #816). [`Self::rule_id`] is the only field a client artifact
/// may carry: [`Self::path`] names the reviewer's own filesystem and [`Self::error`] names TOML
/// internals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusLoadFailure {
    /// The rule id, derived from the file STEM by [`rule_id_from_corpus_path`] — the id
    /// declared INSIDE the file is unreadable by definition here.
    pub rule_id: String,
    /// Full path to the offending file. Operator-only; never exported.
    pub path: std::path::PathBuf,
    /// The loader's own message (`RulesError`'s `Display`), naming the TOML problem.
    /// Operator-only; never exported.
    pub error: String,
}

/// Derive the rule id for an unparseable corpus file from its FILE STEM, uppercased.
///
/// In this corpus the stem IS the lowercased rule id for every single file
/// (`principles/api-layer/arch-strict-layering-1.toml` declares `id = "ARCH-STRICT-LAYERING-1"`),
/// so the stem is the most faithful handle available — and the id inside the file cannot be
/// read, because failing to read the file is the whole problem.
///
/// `load_corpus_lenient` has one error shape that is NOT a per-file parse failure: when the
/// recursive walk itself fails it returns `(corpus_dir, err)`, i.e. a DIRECTORY. A directory's
/// stem is not a rule id, so that case gets the explicit sentinel `RULE-CORPUS` rather than a
/// plausible-looking lie (a line reading `API-LAYER: rule file could not be loaded` would send
/// a reader hunting for a rule that does not exist).
pub fn rule_id_from_corpus_path(path: &std::path::Path) -> String {
    let is_toml_file = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("toml"));
    if !is_toml_file {
        return CORPUS_FOLDER_RULE_ID.to_string();
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| CORPUS_FOLDER_RULE_ID.to_string())
}

/// The sentinel rule id a corpus load failure of the corpus folder itself is recorded under (no
/// folder, an empty folder, a walk that failed), so [`unloaded_rule_files`] names the folder and
/// never a rule that does not exist.
const CORPUS_FOLDER_RULE_ID: &str = "RULE-CORPUS";

/// A corpus load failure of the corpus folder `corpus_dir` itself, for `error`.
fn corpus_folder_failure(corpus_dir: &std::path::Path, error: String) -> CorpusLoadFailure {
    CorpusLoadFailure {
        rule_id: CORPUS_FOLDER_RULE_ID.to_string(),
        path: corpus_dir.to_path_buf(),
        error,
    }
}

/// Load the rule library for a scan: the rules that parsed, PLUS a record of every file that did
/// not.
///
/// `None` for the corpus means the directory does not exist at all; that is recorded as one
/// failure naming the folder (#628), under the `RULE-CORPUS` sentinel. A folder that exists but
/// holds no `.toml` file (a corpus path set to the wrong folder) is the same mistake and is
/// recorded the same way, as is a folder that cannot be walked (the path names a file, or it
/// cannot be read), whatever the path is called. An EMPTY failure list means the folder holds at
/// least one `.toml` file and every one of them parsed.
///
/// Every start path refuses on a non-empty list ([`refuse_short_rule_library`], #816), naming
/// every file at once: the load stays lenient so the refusal can list each problem, rather than
/// stopping at the first as `camerata_rules::load_corpus` would.
pub async fn load_corpus_for_scan(
    corpus_dir: &std::path::Path,
) -> (Option<camerata_rules::RuleSet>, Vec<CorpusLoadFailure>) {
    if !corpus_dir.exists() {
        return (
            None,
            vec![corpus_folder_failure(
                corpus_dir,
                "the rule corpus folder does not exist".to_string(),
            )],
        );
    }
    let (set, errors) = camerata_rules::load_corpus_lenient(corpus_dir).await;
    // The failure report's scrubber keeps a long rule id out of its credential redaction.
    camerata_llm::failure::register_rule_ids(set.iter().map(|r| r.id.0.clone()));
    let mut failures: Vec<CorpusLoadFailure> = errors
        .into_iter()
        .map(|(path, error)| {
            // The walk's own failure names the folder: the sentinel, even when the folder's name
            // ends in `.toml` and would otherwise read as a rule file.
            if path == corpus_dir {
                corpus_folder_failure(corpus_dir, error.to_string())
            } else {
                CorpusLoadFailure {
                    rule_id: rule_id_from_corpus_path(&path),
                    path,
                    error: error.to_string(),
                }
            }
        })
        .collect();
    if set.is_empty() && failures.is_empty() {
        failures.push(corpus_folder_failure(
            corpus_dir,
            "the rule corpus folder holds no rule files".to_string(),
        ));
    }
    (Some(set), failures)
}

/// How every refusal of a start on a short rule library begins (#816). The app matches it to show
/// the refusal under its own heading.
pub const RULE_LIBRARY_REFUSAL_PREFIX: &str =
    "Not started: the rule library could not be fully loaded.";

/// #816: an inspection run that was not started because its rule library did not load in full.
///
/// Every start path (the app's job route, also serving the resume, restart and rescan; the
/// command line's `inspect`, `--recheck-saved` and `repeatability`) asks
/// [`refuse_short_rule_library`] right after it loads the library with
/// [`load_corpus_for_scan`], before any model call and before a run record exists. A run on a
/// short library could never be exported (#628), so it would only spend time and money.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RuleLibraryRefusal {
    /// The one sentence every start path shows: "Not started: the rule library could not be
    /// fully loaded. <file or folder>: <problem>. Fix it and start again."
    pub message: String,
    /// The first rule FILE the refusal names, for the app's Show button (the Rules screen at that
    /// file). `None` when every problem is the library folder itself (missing, empty or not
    /// readable): there is no file to open.
    pub rule_file: Option<RuleFileProblem>,
}

impl std::fmt::Display for RuleLibraryRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RuleLibraryRefusal {}

/// One rule file that did not load, as the app shows it on the Rules screen.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RuleFileProblem {
    /// The file's full path.
    pub path: String,
    /// What is wrong with it, in one line.
    pub problem: String,
}

/// #816: refuse to start an inspection run when the rule library behind `failures` (the second
/// half of [`load_corpus_for_scan`]) did not load in full: a rule file that is not valid TOML,
/// lacks a required field or cannot be read, or a library folder that is missing, empty or cannot
/// be walked. `Ok` only when the list is empty, that is when the folder holds at least one rule
/// file and every one of them loaded.
///
/// This reads the loader's own record and nothing else, so a check that itself failed (the folder
/// could not be walked) is a failure in that record and refuses too: it fails closed.
pub fn refuse_short_rule_library(failures: &[CorpusLoadFailure]) -> Result<(), RuleLibraryRefusal> {
    if failures.is_empty() {
        return Ok(());
    }
    let named: Vec<String> = failures
        .iter()
        .map(|f| format!("{}: {}.", f.path.display(), plain_problem(f)))
        .collect();
    let rule_file = failures
        .iter()
        .find(|f| f.rule_id != CORPUS_FOLDER_RULE_ID)
        .map(|f| RuleFileProblem {
            path: f.path.display().to_string(),
            problem: plain_problem(f),
        });
    Err(RuleLibraryRefusal {
        message: format!(
            "{RULE_LIBRARY_REFUSAL_PREFIX} {} Fix it and start again.",
            named.join(" ")
        ),
        rule_file,
    })
}

/// The rule file the library on disk now stops a start on (#816), `None` when it loads in full or
/// only the folder is the problem. A refusal that did not carry the file asks for it here.
pub async fn current_rule_file_problem() -> Option<RuleFileProblem> {
    let (_set, failures) = load_corpus_for_scan(&camerata_rules::corpus_path()).await;
    refuse_short_rule_library(&failures)
        .err()
        .and_then(|refusal| refusal.rule_file)
}

/// The loader's reason for `failure`, in one line with no trailing period and without the path the
/// refusal already names. A TOML parse error keeps its position and its last line (what the
/// parser expected), not the source excerpt it draws between them.
fn plain_problem(failure: &CorpusLoadFailure) -> String {
    let path = failure.path.display().to_string();
    let error = failure.error.trim();
    let reason = [
        ("TOML parse error in ", "it is not valid TOML"),
        ("I/O error reading corpus at ", "it could not be read"),
    ]
    .iter()
    .find_map(|(lead, plain)| {
        error
            .strip_prefix(lead)
            .and_then(|rest| rest.strip_prefix(path.as_str()))
            .and_then(|rest| rest.strip_prefix(": "))
            .map(|detail| (plain.to_string(), detail.to_string()))
    });
    let one_line = |text: &str| -> String {
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        match lines.as_slice() {
            [] => String::new(),
            [only] => (*only).to_string(),
            [first, .., last] => {
                // A TOML parser draws the offending line between its position and its reason.
                if first.starts_with("TOML parse error") {
                    let position = first.trim_start_matches("TOML parse error").trim();
                    format!("{last} ({position})")
                } else {
                    lines.join(" ")
                }
            }
        }
    };
    let text = match reason {
        Some((plain, detail)) => {
            let detail = one_line(&detail);
            if detail.is_empty() {
                plain
            } else {
                format!("{plain}: {detail}")
            }
        }
        None => {
            let missing_field = format!("rule file {path} is missing a required field: ");
            match error.strip_prefix(missing_field.as_str()) {
                Some(field) => format!("it is missing the required field {}", field.trim()),
                // The walk's failure on a subfolder is recorded on the library folder and names
                // the subfolder in the loader's own words: "rule library", never "corpus".
                None => match error.strip_prefix("I/O error reading corpus at ") {
                    Some(rest) => {
                        format!("the rule library could not be read at {}", one_line(rest))
                    }
                    None => one_line(error),
                },
            }
        }
    };
    // The refusal names the folder by its path already: "the folder", not the loader's own name.
    text.trim_end_matches('.')
        .replace("the rule corpus folder", "the folder")
}

/// The [`crate::onboard::CoverageNote::tool`] value a corpus load failure is recorded under on a
/// report ([`record_corpus_load_failures`]).
///
/// Not a real tool name, like the `"unrouted"` sentinel. [`unloaded_rule_files`] reads these notes
/// back, and `report_export::tool_coverage_disclosures` leaves them out of what a client reads:
/// an inspection that carries one is refused by the export (#628) and no run starts on a short
/// library (#816).
pub const RULE_CORPUS_COVERAGE_TOOL: &str = "rule-corpus";

/// The [`crate::onboard::CoverageNote::tool`] value for the Firebase scope statement. Like
/// [`RULE_CORPUS_COVERAGE_TOOL`] it is not a tool name: it keys the one written client sentence
/// `report_export::tool_coverage_disclosures` renders for a repository whose stack includes
/// Firebase.
pub const FIREBASE_SCOPE_COVERAGE_TOOL: &str = "firebase-scope";

/// What "Firebase coverage" means in a report (client voice, no dashes): the honest scope of the
/// Firebase rules, so a reader never mistakes a clean Firebase section for coverage of Dart client
/// logic or of rules that live only in the console.
pub const FIREBASE_SCOPE_SENTENCE: &str = "Firebase coverage in this inspection is the security rules files in the repo (Cloud Firestore, Cloud Storage and Realtime Database), the Firebase project configuration and Cloud Functions written in JavaScript or TypeScript. Dart and Flutter client code was read for committed secrets and by the advisory review, but it was not parsed structurally and no Flutter specific rule was applied. Rules and settings that exist only in the Firebase console are not visible to a repo inspection.";

/// Record corpus load failures on a report: the shape a report saved before #816 carries when its
/// run started on a short library.
///
/// No start path calls this any more: every one refuses on a short library before a report exists
/// ([`refuse_short_rule_library`]). It stays as the one writer of the record
/// [`unloaded_rule_files`] reads, so an inspection saved before that change, which carries the
/// record, is still refused by the export, the release gate and group decisions (#628), and the
/// tests that build such a report build it the way those runs did.
///
/// Each failure lands in four places, split by audience:
///
/// 1. **The ledger** — `ran = false` with [`crate::scan_ledger::CORPUS_LOAD_FAILED_REASON`].
///    From there `excluded_rules()` carries it into the report JSON's `rules_not_run` and the
///    workbook's "Rules not run this scan" sheet, and `healthy_rule_ids()` can never call it
///    verified-clean.
/// 2. **`camerata integrity-gate`** — the ledger entry classifies as
///    [`crate::integrity_gate::SkipClass::CorpusLoadFailed`], which is never justified under
///    any profile and fails the gate with its own `corpus_load_failure` code.
/// 3. **The coverage notes**: ONE [`crate::onboard::CoverageNote`] per failure under
///    [`RULE_CORPUS_COVERAGE_TOOL`], naming the file: what [`unloaded_rule_files`] reads. The
///    note's `message` is operator detail and is never exported, and no client line is written
///    for it: the export refuses the inspection instead.
/// 4. **The operator log** — `tracing::error!` with the full path and the parser's own message.
///    `error!`, not `warn!`: a rule silently leaving the corpus degrades the engine a client is
///    paying to have run.
pub fn record_corpus_load_failures(
    report: &mut crate::onboard::ScanReport,
    failures: &[CorpusLoadFailure],
) {
    for failure in failures {
        tracing::error!(
            rule_id = %failure.rule_id,
            path = %failure.path.display(),
            error = %failure.error,
            "a rule corpus file failed to load; the rule did not run this scan and is \
             disclosed as not-run in the report, the ledger and the integrity gate",
        );
        report.ledger.record_corpus_load_failure(&failure.rule_id);
        report.coverage_notes.push(crate::onboard::CoverageNote {
            tool_failed: false,
            repo: None,
            tool: RULE_CORPUS_COVERAGE_TOOL.to_string(),
            // Operator-facing detail. See this function's doc comment, point 3, for why this
            // text reaches the UI and the ledger but never a client artifact.
            message: format!(
                "{}{NOT_LOADED_MARK}{} was not loaded and did not run: {}",
                failure.path.display(),
                failure.rule_id,
                failure.error,
            ),
        });
    }
}

/// The words between the file and the rule id in the note [`record_corpus_load_failures`]
/// writes, shared with [`unloaded_rule_files`], which reads the file back out of it.
const NOT_LOADED_MARK: &str = " did not parse, so rule ";

/// #628: the rule corpus files the inspection behind `report` recorded as not loaded when it
/// started ([`record_corpus_load_failures`]), each named by its path (the corpus folder itself
/// when the folder was missing or unreadable). Empty when its corpus loaded in full.
///
/// The one reading of that record, for every surface that must not run on a short corpus: the
/// rules an inspection ran with (its rule snapshot, #560) are the corpus it loaded, so a file
/// that failed to parse is missing from them too, and a row that rule would raise to critical
/// at export reads as an ordinary row. The export, the release gate and the decision routes
/// refuse on a non-empty answer ([`crate::run_store::rule_snapshot::refuse_unloaded_rules`]).
///
/// Read from the per-file notes, which name the file; a ledger entry marked as a corpus load
/// failure that no note names (a report edited by hand, or one whose notes were trimmed) is
/// named by its rule id, so it still refuses.
pub fn unloaded_rule_files(report: &crate::onboard::ScanReport) -> Vec<String> {
    let mut named_rules = std::collections::BTreeSet::new();
    let mut out: Vec<String> = Vec::new();
    for note in report
        .coverage_notes
        .iter()
        .filter(|n| n.tool == RULE_CORPUS_COVERAGE_TOOL)
    {
        let (file, rule_id) = match note.message.split_once(NOT_LOADED_MARK) {
            Some((file, rest)) => (
                file.to_string(),
                rest.split_once(' ').map_or(rest, |(id, _)| id).to_string(),
            ),
            None => (note.message.clone(), String::new()),
        };
        let shown = if rule_id == CORPUS_FOLDER_RULE_ID {
            format!("the rule corpus folder {file}")
        } else {
            file
        };
        named_rules.insert(rule_id);
        if !out.contains(&shown) {
            out.push(shown);
        }
    }
    for entry in report.ledger.rules().filter(|e| {
        e.coverage_note.as_deref() == Some(crate::scan_ledger::CORPUS_LOAD_FAILED_NOTE)
            || e.skip_reason.as_deref() == Some(crate::scan_ledger::CORPUS_LOAD_FAILED_REASON)
    }) {
        if named_rules.insert(entry.rule_id.clone()) {
            out.push(format!("the rule file of {}", entry.rule_id));
        }
    }
    out
}

/// The text of a caught panic (`std::panic::catch_unwind` / `futures::FutureExt::catch_unwind`'s
/// `Err` side) that may be shown: a text written in the program. A text put together at run time
/// can quote a client's code, so it is left out ([`crate::crash_text`]).
///
/// Takes the `Box<dyn Any + Send>` BY REFERENCE, deliberately, and not `&(dyn Any + Send)`: a
/// `&Box<dyn Any + Send>` passed as `&(dyn Any + Send)` would treat the box itself as the payload,
/// and the text would never be found. `payload.as_ref()` reaches into the box.
pub(crate) fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    crate::crash_text::of_payload(payload.as_ref()).to_string()
}

/// Run one job's background audit `body` to completion, guaranteeing `jid` lands in a
/// TERMINAL job state (`done` or `failed`) no matter how `body` exits.
///
/// This is the panic guard for the class of "the scan silently dies with no error" bugs:
/// `body` is expected to end by calling `jobs.finish(jid, ...)` or `jobs.fail(jid, ...)`
/// itself on every path it knows about (empty sources, a clean completion, ...). What it
/// canNOT protect against on its own is a PANIC partway through — a stuck subprocess
/// turning into an unwrap, an indexing bug, anything — which would otherwise unwind
/// straight out of the spawned task with nobody ever calling `fail`/`finish`, leaving the
/// job stuck at `running` forever and the UI watching nothing happen. Wrapping `body` in
/// `catch_unwind` here means that no matter what it does internally, EITHER it reaches its
/// own terminal call, OR this function reaches one on its behalf.
///
/// `AssertUnwindSafe` is required because `body` is expected to close over `&mut` locals
/// (an accumulating report, loop counters) that aren't automatically `UnwindSafe`. That is
/// sound here: every value that must survive a panic (the job store, scan cache, and
/// friends) is behind `Arc<Mutex<_>>`, which IS unwind-safe via mutex poisoning; everything
/// else is plain owned data that is simply dropped, unobserved, when `body` panics.
///
/// Calling `jobs.fail` after `body` already called `jobs.finish` (or `fail`) would be a
/// bug, but it can't happen: `catch_unwind` only returns `Err` when `body` panicked, and a
/// panic can only occur BEFORE `body`'s own terminal call runs (it's always the last thing
/// on every path) — never after, since there is no code left to panic in.
pub(crate) async fn run_job_body_with_panic_guard<F>(
    jobs: &crate::jobs::JobStore,
    jid: &str,
    body: F,
) where
    F: std::future::Future<Output = ()>,
{
    use futures::FutureExt;
    if let Err(panic) = std::panic::AssertUnwindSafe(body).catch_unwind().await {
        let msg = panic_message(&panic);
        jobs.fail(
            jid,
            format!(
                "The scan crashed unexpectedly: {msg}. Please retry; if it keeps happening, \
                 this is a bug worth reporting."
            ),
        );
    }
}
