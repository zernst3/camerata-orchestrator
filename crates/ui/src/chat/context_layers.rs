// ── Layer 2: corpus rules ─────────────────────────────────────────────────────

/// A corpus rule, trimmed to what the assistant needs to name and describe it.
#[derive(Clone, serde::Deserialize)]
struct CorpusRuleLite {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    scope: String,
    /// How the rule is enforced (#95): `mechanical`, `architectural`, `structured` or `prose`,
    /// read from the corpus so the assistant answers by tier instead of guessing from names.
    #[serde(default)]
    enforcement: String,
    #[serde(default)]
    options: Vec<CorpusOptLite>,
}

#[derive(Clone, serde::Deserialize)]
struct CorpusOptLite {
    #[serde(default)]
    label: String,
}

/// Fetch the whole rule corpus and render it as a compact catalog (one line per
/// rule). This is Layer 2 of the system prompt. Fetched once per session.
pub(crate) async fn fetch_rules_catalog() -> Option<String> {
    let mut rules: Vec<CorpusRuleLite> =
        reqwest::get(format!("{}/api/corpus-rules", crate::bff_base()))
            .await
            .ok()?
            .json()
            .await
            .ok()?;
    if rules.is_empty() {
        return None;
    }
    rules.sort_by(|a, b| (&a.domain, &a.id).cmp(&(&b.domain, &b.id)));
    let mut s = String::new();
    for r in &rules {
        let domain = if r.domain.is_empty() {
            "general"
        } else {
            r.domain.as_str()
        };
        let scope = if r.scope.is_empty() {
            "repo-local"
        } else {
            r.scope.as_str()
        };
        // The enforcement kind (#95) is the third field; a rule the corpus gives none says so
        // rather than leaving the assistant to guess.
        let enforcement = if r.enforcement.trim().is_empty() {
            "kind not stated"
        } else {
            r.enforcement.trim()
        };
        s.push_str(&format!(
            "- {} [{} · {} · {}]: {}",
            r.id, domain, scope, enforcement, r.title
        ));
        if !r.options.is_empty() {
            let labels: Vec<&str> = r
                .options
                .iter()
                .map(|o| o.label.as_str())
                .filter(|l| !l.is_empty())
                .collect();
            if !labels.is_empty() {
                s.push_str(&format!("  (alternatives: {})", labels.join(" / ")));
            }
        }
        s.push('\n');
    }
    Some(s)
}

// ── Layer 3: development state (UoW snapshot) ─────────────────────────────────

/// One story's UoW snapshot as returned by `GET /api/development/context`.
///
/// Field names match the `UnitOfWork` wire format from `crates/server/src/uow.rs`.
/// `#[serde(default)]` on every optional field lets old and future server
/// responses deserialise without error.
///
/// `gate_status` is derived client-side from `gate_provenance` presence +
/// `stage`: once a story reaches `awaiting_qa` or `signed_off` we know a run
/// completed; `gate_provenance.deny_count > 0` means the gate blocked something.
#[derive(Clone, PartialEq, serde::Deserialize, Debug)]
pub(crate) struct UowSnapshot {
    #[serde(default)]
    pub story_id: String,
    /// The governed-development lifecycle stage wire string:
    /// `intake` | `investigating` | `decisions_approved` | `development`
    /// | `awaiting_qa` | `signed_off`.
    #[serde(default)]
    pub stage: String,
    /// Whether the architect has signed off this story.
    #[serde(default)]
    pub sign_off: Option<serde_json::Value>,
    /// RFC 3339 of the last mutation to this UoW.
    #[serde(default)]
    pub updated: String,
    /// The frozen gate provenance from the most recent completed governed run.
    #[serde(default)]
    pub gate_provenance: Option<GateProvenanceLite>,
}

/// The subset of `GateProvenance` the assistant needs to describe gate status.
#[derive(Clone, PartialEq, serde::Deserialize, Debug)]
pub(crate) struct GateProvenanceLite {
    #[serde(default)]
    pub allow_count: u64,
    #[serde(default)]
    pub deny_count: u64,
    #[serde(default)]
    pub total_bounces: u64,
    #[serde(default)]
    pub rules_fired: Vec<String>,
    #[serde(default)]
    pub mode: String,
}

/// Wrapper for `GET /api/development/context`, which returns an OBJECT
/// `{"ok": bool, "units_of_work": [...]}` — NOT a bare array. Deserialising the
/// response directly as `Vec<UowSnapshot>` silently fails (object ≠ array),
/// which previously left development-state grounding empty and invited the model
/// to fabricate. This wrapper matches the server shape exactly.
#[derive(Clone, serde::Deserialize, Default)]
pub(super) struct DevelopmentContextResponse {
    #[serde(default)]
    pub(super) ok: bool,
    /// The active project the units were read for (#1218); `None` when no project is active or
    /// an older server omits the field.
    #[serde(default)]
    pub(super) project_id: Option<String>,
    #[serde(default)]
    pub(super) units_of_work: Vec<UowSnapshot>,
}

/// Why the development context cannot serve `project_id`, or `None` when it can.
pub(super) fn context_project_mismatch(project_id: &str, returned: Option<&str>) -> Option<String> {
    if project_id.is_empty() {
        return Some("the chat context names no project".to_string());
    }
    match returned.filter(|id| !id.is_empty()) {
        None => Some(format!(
            "the development context named no project, so {project_id:?} is not confirmed"
        )),
        Some(id) if id == project_id => None,
        Some(id) => Some(format!(
            "the development context is for {id:?}, not the {project_id:?} the chat context names"
        )),
    }
}

/// Derive a short `gate_status` label from a UoW snapshot for display + prompt injection.
fn gate_status_label(snap: &UowSnapshot) -> &'static str {
    match snap.gate_provenance.as_ref() {
        None => "no run yet",
        Some(gp) if gp.deny_count > 0 => "gate blocked",
        Some(_) => "gate passed",
    }
}

/// Fetch the UoW snapshots of project `project_id`.
///
/// The context response's `project_id` is checked in the same read (#1218): a mismatch, or a
/// missing id, logs the reason and returns `None`. When the context endpoint is unavailable, the
/// legacy `GET /api/uow` fallback keeps the second read of the active project (#1168, PO ruling
/// 2026-12-16).
pub(super) async fn fetch_uow_snapshot(project_id: &str) -> Option<Vec<UowSnapshot>> {
    if let Some(ctx) = read_development_context().await {
        return match context_project_mismatch(project_id, ctx.project_id.as_deref()) {
            None => Some(ctx.units_of_work),
            Some(why) => {
                eprintln!("[camerata-ui] chat: development state refused: {why}");
                None
            }
        };
    }
    let snaps = read_legacy_uow().await?;
    active_project_for("development state", project_id).await?;
    Some(snaps)
}

/// Read `GET /api/development/context`. `None` when the endpoint is unavailable or does not
/// answer `ok: true`.
async fn read_development_context() -> Option<DevelopmentContextResponse> {
    let dev_url = format!("{}/api/development/context", crate::bff_base());
    let resp = reqwest::get(&dev_url).await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let wrapped = resp.json::<DevelopmentContextResponse>().await.ok()?;
    if wrapped.ok {
        Some(wrapped)
    } else {
        None
    }
}

/// Read the legacy `GET /api/uow` bare array of the full UnitOfWork (a superset of `UowSnapshot`;
/// `serde(default)` covers extras).
async fn read_legacy_uow() -> Option<Vec<UowSnapshot>> {
    reqwest::get(format!("{}/api/uow", crate::bff_base()))
        .await
        .ok()?
        .json::<Vec<UowSnapshot>>()
        .await
        .ok()
}

/// Render the UoW snapshot as a compact section for the system prompt (Layer 3).
/// One line per story: id, stage, gate status, sign-off, last activity.
/// Capped at 100 stories to keep the prompt bounded.
pub(crate) fn render_uow_section(snaps: &[UowSnapshot]) -> String {
    if snaps.is_empty() {
        return "No development stories tracked yet.\n".to_string();
    }
    let mut s = String::new();
    for snap in snaps.iter().take(100) {
        let signed = if snap.sign_off.is_some() {
            "signed-off"
        } else {
            "not signed off"
        };
        let stage = if snap.stage.is_empty() {
            "intake"
        } else {
            snap.stage.as_str()
        };
        let gate = gate_status_label(snap);
        let updated = if snap.updated.is_empty() {
            "(unknown)"
        } else {
            snap.updated.as_str()
        };
        s.push_str(&format!(
            "- {}: stage={stage}, gate={gate}, sign-off={signed}, last-activity={updated}\n",
            snap.story_id
        ));
        // If the gate blocked, surface which rules fired so the assistant can be specific.
        if let Some(gp) = &snap.gate_provenance {
            if !gp.rules_fired.is_empty() {
                s.push_str(&format!(
                    "  rules that blocked: {}\n",
                    gp.rules_fired.join(", ")
                ));
            }
        }
    }
    s
}

// ── Layer 3c/3d: project context (scan results + selected rules) ──────────────

/// Minimal projection of `GET /api/projects/active/context` — only the fields
/// the chat module needs. Extra fields from the server are ignored by serde.
#[derive(Clone, serde::Deserialize, Default)]
struct ProjectContextLite {
    #[serde(default)]
    pub ok: bool,
    /// The active project's stable id (what the chat request names).
    #[serde(default)]
    pub project_id: Option<String>,
    /// Whether the project is a client engagement (the chat then runs only on the API).
    #[serde(default)]
    pub client_engagement: bool,
    /// The project's own Backend setting (`cli` | `api`), which the chat follows (#454).
    #[serde(default)]
    pub backend: Option<String>,
    /// The project's Chat model role (#454); absent when not set.
    #[serde(default)]
    pub chat_model: Option<String>,
    /// The active project's name (present when `ok=true`). Surfaced into the
    /// Layer 3 / Layer 3d headers so the assistant names which project it's
    /// grounded in.
    #[serde(default)]
    pub project_name: Option<String>,
    /// The compact scan-results section rendered by `render_scan_results_for_chat`
    /// on the server. Present when a scan has been run; absent otherwise.
    #[serde(default)]
    pub scan_results_section: Option<String>,
    /// The compact selected-rules section rendered by `render_selected_rules_for_chat`
    /// on the server. Present whenever the user has selected at least one rule in the
    /// onboarding draft — available pre-scan, as soon as a selection is made.
    #[serde(default)]
    pub selected_rules_section: Option<String>,
    /// The committed/governing ruleset summary rendered by `build_ruleset_summary`
    /// on the server. Present post-onboard (after rules have been applied to the
    /// project); absent when the project is not yet onboarded or has no applied rules.
    #[serde(default)]
    pub ruleset_summary: Option<String>,
}

/// The project open on screen, as the chat sees it. `id` is what the chat request names so the
/// server applies THAT project's client-engagement lock.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct OpenProject {
    pub id: String,
    pub name: String,
    pub client_engagement: bool,
    /// The project's own Backend setting (`cli` | `api`), which the chat follows while the
    /// project is open (#454). Empty when the server did not say.
    pub backend: String,
    /// The project's Chat model role (#454). Empty when not set.
    pub chat_model: String,
}

/// The project layers fetched for the open project: who it is, plus the three context sections
/// (scan results 3c, selected rules 3d, committed ruleset 3e). Blank sections are `None`.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct ProjectCtx {
    pub project: OpenProject,
    pub scan: Option<String>,
    pub selected_rules: Option<String>,
    pub ruleset: Option<String>,
    /// The project's approved learnings (#112, Layer 3), read from the existing
    /// `GET /api/projects/active`. Empty when there are none or the read failed.
    pub learnings: Vec<Learning>,
}

/// One approved project learning the chat can read (a `MemoryEntry` with status `approved`).
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Learning {
    pub id: String,
    /// `decision` | `pattern` | `gotcha` | `constraint`; blank reads as `note`.
    pub kind: String,
    pub text: String,
}

/// The slice of the active project the chat reads learnings from.
#[derive(serde::Deserialize, Default)]
pub(super) struct ActiveProjectLite {
    #[serde(default)]
    pub(super) id: String,
    #[serde(default)]
    pub(super) memory: Vec<MemoryLite>,
}

#[derive(serde::Deserialize)]
pub(super) struct MemoryLite {
    #[serde(default)]
    id: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    status: String,
}

/// What `GET /api/projects/active` answered: the active project, or none. An `Err` carries the
/// reason the read failed, for the log.
pub(super) type ActiveRead = Result<Option<ActiveProjectLite>, String>;

/// Why the active project cannot serve a project-scoped read for `project_id`, or `None` when it
/// can. The active project must be the project the chat context names (#1168). The refusals are
/// worded apart, so the log says which one happened.
pub(super) fn project_mismatch(project_id: &str, active: &ActiveRead) -> Option<String> {
    match active {
        Err(why) => Some(format!(
            "the active project could not be read, so {project_id:?} is not confirmed ({why})"
        )),
        Ok(None) => Some(format!(
            "no project is active, so {project_id:?} is not confirmed"
        )),
        Ok(Some(p)) if p.id == project_id => None,
        Ok(Some(p)) => Some(format!(
            "the active project is {:?}, not the {project_id:?} the chat context names",
            p.id
        )),
    }
}

/// Read `GET /api/projects/active`: the project the server treats as active.
async fn read_active_project() -> ActiveRead {
    let resp = reqwest::get(format!("{}/api/projects/active", crate::bff_base()))
        .await
        .map_err(|e| format!("the request failed: {e}"))?;
    resp.json::<Option<ActiveProjectLite>>()
        .await
        .map_err(|e| format!("the answer did not parse: {e}"))
}

/// The guard every project-scoped chat read passes through (#1168). Returns the active project
/// only when it is `project_id`. Any other answer logs the reason (naming the reader) and returns
/// `None`, so the caller adds no state from that read.
async fn active_project_for(reader: &str, project_id: &str) -> Option<ActiveProjectLite> {
    let active = read_active_project().await;
    match project_mismatch(project_id, &active) {
        None => active.ok().flatten(),
        Some(why) => {
            eprintln!("[camerata-ui] chat: {reader} refused: {why}");
            None
        }
    }
}

/// The approved learnings of project `project_id` from the existing `GET /api/projects/active`. A
/// failed read, or an active project that is not `project_id` (it changed between the context
/// read and this one), is an empty list: the chat then simply has no learnings source, and
/// another project's learnings are never sent under this project's id and client flag.
async fn fetch_learnings(project_id: &str) -> Vec<Learning> {
    let Some(p) = active_project_for("learnings", project_id).await else {
        return Vec::new();
    };
    p.memory
        .into_iter()
        .filter(|m| m.status == "approved" && !m.text.trim().is_empty() && !m.id.is_empty())
        .map(|m| Learning {
            id: m.id,
            kind: m.kind,
            text: m.text,
        })
        .collect()
}

/// Fetch the open project's identity and context sections from `GET /api/projects/active/context`
/// in one round-trip. The caller only asks when a project is open on screen (the open project is
/// the server's active one: opening a project makes it active). `None` when the endpoint is
/// unreachable, reports no project, or names none.
pub(super) async fn fetch_project_context() -> Option<ProjectCtx> {
    let ctx: ProjectContextLite =
        reqwest::get(format!("{}/api/projects/active/context", crate::bff_base()))
            .await
            .ok()?
            .json::<ProjectContextLite>()
            .await
            .ok()?;
    if !ctx.ok {
        return None;
    }
    let id = ctx.project_id.filter(|s| !s.trim().is_empty())?;
    let name = ctx
        .project_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| id.clone());
    let nonblank = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
    let learnings = fetch_learnings(&id).await;
    Some(ProjectCtx {
        project: OpenProject {
            id,
            name,
            client_engagement: ctx.client_engagement,
            backend: ctx.backend.unwrap_or_default(),
            chat_model: ctx.chat_model.unwrap_or_default(),
        },
        scan: nonblank(ctx.scan_results_section),
        selected_rules: nonblank(ctx.selected_rules_section),
        ruleset: nonblank(ctx.ruleset_summary),
        learnings,
    })
}

// ── Layer 4: focused finding ──────────────────────────────────────────────────

/// A specific finding the architect wants to discuss, supplied as additive
/// context so the assistant can answer "why was this flagged / how do I fix it?"
/// with concrete detail from the actual gate output.
///
/// Populated when the reviewer clicks "Ask about this finding" on a row of the review screens
/// (`cockpit::ask`), injected into the system prompt as an optional `=== FOCUSED FINDING ===`
/// section. The rest of the grounding (technical, rules, dev state) remains
/// in scope; this just adds a focused lens on top.
///
/// When `None`, the assistant answers about Camerata in general.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct FindingContext {
    /// The rule id that fired (e.g. `SEC-NO-HARDCODED-SECRETS-1`).
    pub rule_id: String,
    /// Severity: `critical` | `high` | `medium` | `low`.
    pub severity: String,
    /// File path + 1-based line.
    pub path: String,
    pub line: usize,
    /// The offending snippet (trimmed, capped).
    pub snippet: String,
    /// The gate's own explanation of the violation.
    pub detail: String,
    /// Repo (`owner/repo`) this finding came from.
    pub repo: String,
    /// The id of the project the finding came from. A finding is sent only while THAT project
    /// is the one open on screen; a blank or different id is dropped (fail closed), so a client
    /// project's finding can never ride under another project.
    pub project_id: String,
    /// The server's focused context of the row (#454, `GET /api/projects/:id/chat/finding`): the
    /// rule's full text, the evidence and fix, why it is held, the group reviewer's columns and
    /// the stage 2 verdict, duplicates and merges, earlier decisions on the rule and a wide code
    /// window read from the project's clone, redacted. Empty until it is read.
    pub focused: String,
    /// The inspection `focused` was read from. A look-up names it, so it reads the same commit
    /// also when a newer inspection ends in between.
    pub inspection: String,
    /// What may be looked up in the row's code, read together with `focused`.
    pub code: camerata_api_types::chat_look_up::CodeAccess,
    /// The row's site key: what the chat reads the focused context by (#454). Empty for a
    /// finding that did not come from a review row (it then carries no focused context).
    pub site_key: String,
    /// Which ask this is: each click on "Ask about this finding" counts up, so asking about the
    /// same row again opens the chat again.
    pub serial: u64,
}

impl FindingContext {
    /// Which row this is, whatever was read about it.
    pub(super) fn row(&self) -> String {
        let (project, repo, rule) = (&self.project_id, &self.repo, &self.rule_id);
        match self.site_key.as_str() {
            "" => format!("{project} {repo} {rule} {}:{}", self.path, self.line),
            key => format!("{project} {key}"),
        }
    }

    /// The row of a conversation kept for `project_id`, its text still to be read.
    pub(crate) fn of_row(project_id: &str, row: &camerata_api_types::row_chat::ChatRow) -> Self {
        Self {
            rule_id: row.rule_id.clone(),
            severity: row.severity.clone(),
            path: row.path.clone(),
            line: row.line,
            repo: row.repo.clone(),
            project_id: project_id.to_string(),
            site_key: row.key.clone(),
            ..Self::default()
        }
    }
}

/// How the assistant answers about a focused finding (#454): the explanation modes the reviewer
/// can ask for, honest uncertainty, and never a ruling.
pub(crate) const FOCUSED_FINDING_GUIDE: &str = "\nThe reviewer is asking about this finding. \
Answer from the focused context above and the rule context in the layers above. The reviewer may \
ask for one of these explanations:\n\
- Plain language: explain it with every term defined.\n\
- How it would break or be exploited: the concrete path from the code to the harm.\n\
- The strongest case that it is a false alarm: argue it as well as the code allows.\n\
- A short checklist to check it by hand.\n\
- What the fix changes, and its risk.\n\
- Why this severity.\n\
Say when you cannot tell from what you can see, and say what would settle it (a file, a \
config, a runtime fact). Never rule for the reviewer: give the evidence both ways and leave \
the decision to them. If you need the rule's rationale and it is not in the layers, say so \
using the not-covered phrase.\n";
