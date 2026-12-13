use super::*;

// ── system prompt assembly ────────────────────────────────────────────────────

/// The exact phrase the assistant must say when none of the four context layers
/// cover the question. Hard-coded so tests can assert it survives prompt
/// construction unchanged — updating the wording requires updating both the
/// prompt builder and the tests.
pub(crate) const UNIFIED_NOT_COVERED_PHRASE: &str =
    "I don't have that in any of my current context layers.";

/// Build the unified system prompt from all context layers.
///
/// Layer ordering:
///
/// 1. Preamble + honesty guardrail (always first — the model encounters the
///    constraint before reading the grounding data).
/// 2. TECHNICAL_DOC (static, compile-time).
/// 3. USER_GUIDE (static, compile-time).
/// 4. Rules catalog (static per session, fetched once from `/api/corpus-rules`).
/// 5. Development state (per-turn, from `/api/uow` or `/api/development/context`).
/// 6. Focused finding (optional additive lens, present when the architect asked
///    about a specific finding).
///
/// Additionally:
/// - Layer 3b: pulled issue spine (optional, from GitHub issues pulled this session).
/// - Layer 3c: scan results (optional, from `GET /api/projects/active/context`).
///   Contains severity/status totals, by-rule breakdown, and a capped finding list
///   so the assistant can answer "what are my critical findings?", "which file has
///   the most violations?", etc. The snippet field is NEVER included (server-side
///   guarantee — snippets may contain credential-shaped values).
///
/// The first three layers are stable across turns within a session, giving
/// Anthropic's automatic system-prompt caching a large stable prefix.
/// Layers 3, 3b, and 3c are appended after the stable prefix so they don't
/// disturb the cached portion.
// too_many_arguments: one optional context layer per parameter, assembled in a fixed order; a
// struct of eight `Option<&str>` layers would just rename the same call-site arguments.
#[allow(clippy::too_many_arguments)]
pub(crate) fn unified_system_prompt(
    rules_catalog: &str,
    uow_section: &str,
    pulled_issues_section: Option<&str>,
    finding: Option<&FindingContext>,
    scan_results_section: Option<&str>,
    selected_rules_section: Option<&str>,
    project_ruleset_section: Option<&str>,
    project_name: Option<&str>,
) -> String {
    let not_covered = UNIFIED_NOT_COVERED_PHRASE;
    let mut p = format!(
        "You are Camerata's in-app AI assistant. You answer questions about Camerata's \
         internals (how it works, crates, modules), how to USE Camerata (onboarding, \
         scanning, rules), which governance rules exist and what they mean, the \
         current development state of tracked stories, and the active project's scan \
         findings. You answer from the context layers provided below — ONLY from those \
         layers. CRITICAL: if a question cannot be answered from any of the layers, \
         respond with exactly \"{not_covered}\" followed by a brief statement of what \
         IS available. Never fabricate facts about Camerata's code, architecture, rules, \
         story states, or scan findings that are not present in the layers. Each dynamic \
         layer below (Layers 3, 3c, 3d) ALWAYS appears; when its body reads \"NONE\" the \
         value is definitively empty/zero, NOT unknown — answer accordingly and never \
         infer or invent values from any other layer. In particular, the Layer 2 catalog \
         lists rules that EXIST in Camerata, NOT rules the user has selected; never derive \
         selected-rule names or counts from it. If asked which rules are selected and \
         Layer 3d reads NONE, state plainly that none are currently selected. These \
         dynamic layers are re-read FRESH every turn and reflect the state at THAT moment; \
         the user changes selections, scans, and stories over time, so a value that differs \
         from an earlier turn is a normal live update, NOT a contradiction and NOT a prior \
         mistake — report the current value WITHOUT apologizing for, retracting, or \
         second-guessing earlier answers, and do NOT describe trends or extrapolate (e.g. \
         'a big increase since last time'). When stating a selection count, quote the exact \
         'Total selected: N' figure from Layer 3d; never estimate or round. Be concise and \
         concrete.\n\n"
    );

    // ── Layers 1, 1b, 2: the static prefix (stable, benefits from prompt caching) ──
    push_static_layers(&mut p, rules_catalog);

    // ── Layer 3: live development state (UoW snapshot) ────────────────────────
    // Refreshed per turn — appended as the tail so it does not disturb the
    // stable cached prefix formed by Layers 1 and 2.
    match project_name {
        Some(name) if !name.trim().is_empty() => {
            p.push_str(&format!(
                "=== LAYER 3: LIVE DEVELOPMENT STATE (project: {name}, refreshed this turn) ===\n"
            ));
        }
        _ => {
            p.push_str(
                "=== LAYER 3: LIVE DEVELOPMENT STATE (all tracked stories, refreshed this turn) ===\n",
            );
        }
    }
    p.push_str(uow_section);
    p.push('\n');

    // ── Layer 3b: pulled issue spine (optional) ───────────────────────────────
    // Present when the architect has pulled issues from GitHub this session.
    // Shows Epic → child structure so the model can answer "what issues are open?",
    // "what does #42 track?", "what's under the auth Epic?" etc.
    // Appended after the UoW tail so it doesn't disturb the stable cached prefix.
    if let Some(sec) = pulled_issues_section {
        if !sec.trim().is_empty() {
            p.push_str(
                "=== LAYER 3b: PULLED ISSUES (open GitHub issues pulled this session) ===\n",
            );
            p.push_str(sec);
            p.push('\n');
        }
    }

    // ── Layer 3c: active project scan results (optional) ─────────────────────
    // Present when the active project has a scan report. Contains severity/status
    // totals, by-rule breakdown, and a capped finding list. Snippet is NEVER
    // included (server-side guarantee); only rule + location + gate detail appear.
    // Always rendered (absence is meaningful): an empty body must read as an
    // explicit NONE so the model never invents findings.
    p.push_str(
        "=== LAYER 3c: ACTIVE PROJECT SCAN RESULTS (from /api/projects/active/context) ===\n",
    );
    match scan_results_section {
        Some(sec) if !sec.trim().is_empty() => p.push_str(sec),
        _ => p.push_str(
            "NONE — the active project has no scan results (not scanned yet, or zero \
             findings). Do NOT infer or invent any findings.\n",
        ),
    }
    p.push('\n');

    // ── Layer 3d: selected rules & options (optional) ────────────────────────
    // Present as soon as the user has selected rules in the onboarding draft —
    // available pre-scan. Shows total selected count, rule ids, and any non-default
    // chosen options. Lets the architect ask "which rules did I select?" at any point.
    // Always rendered (absence is meaningful): an empty body must read as an
    // explicit ZERO so the model never fabricates a selection count from Layer 2.
    match project_name {
        Some(name) if !name.trim().is_empty() => {
            p.push_str(&format!(
                "=== LAYER 3d: SELECTED RULES & OPTIONS (from {name} onboarding draft) ===\n"
            ));
        }
        _ => {
            p.push_str(
                "=== LAYER 3d: SELECTED RULES & OPTIONS (this project, from onboarding draft) ===\n",
            );
        }
    }
    match selected_rules_section {
        Some(sec) if !sec.trim().is_empty() => p.push_str(sec),
        _ => p.push_str(
            "NONE — the user currently has ZERO rules selected for this project. Do NOT \
             infer, estimate, or invent any selected-rule names or counts (the Layer 2 \
             catalog lists rules that EXIST, not rules the user selected). If asked which \
             rules are selected, state plainly that none are currently selected.\n",
        ),
    }
    p.push('\n');

    // ── Layer 3e: project committed ruleset (optional) ───────────────────────
    // The project's APPLIED/governing ruleset (post-onboard), distinct from the
    // Layer 3d onboarding-draft selection and the Layer 2 catalog of all rules
    // that exist. Always rendered (absence is meaningful): an empty body must
    // read as an explicit NONE so the model never infers the governing rules
    // from the Layer 2 catalog.
    p.push_str("=== LAYER 3e: PROJECT RULESET (committed rules governing this project) ===\n");
    match project_ruleset_section {
        Some(sec) if !sec.trim().is_empty() => p.push_str(sec),
        _ => p.push_str(
            "NONE — no committed ruleset for this project yet (not onboarded, or no \
             rules applied). Do NOT infer the governing rules from the Layer 2 catalog.\n",
        ),
    }
    p.push('\n');

    // ── Layer 4: focused finding (optional) ───────────────────────────────────
    if let Some(f) = finding {
        if !f.rule_id.is_empty() {
            p.push_str(
                "=== LAYER 4: FOCUSED FINDING (the architect is asking about this specific finding) ===\n",
            );
            p.push_str(&format!("Rule: {}\n", f.rule_id));
            p.push_str(&format!("Severity: {}\n", f.severity));
            p.push_str(&format!("Repo: {}\n", f.repo));
            p.push_str(&format!("File: {} (line {})\n", f.path, f.line));
            if !f.snippet.is_empty() {
                p.push_str(&format!("Snippet: {}\n", f.snippet));
            }
            if !f.detail.is_empty() {
                p.push_str(&format!("Gate detail: {}\n", f.detail));
            }
            if !f.focused.trim().is_empty() {
                p.push_str("\nEverything the review holds about this row:\n");
                p.push_str(f.focused.trim_end());
                p.push('\n');
            }
            p.push_str(FOCUSED_FINDING_GUIDE);
        }
    }

    p
}

// ── one context for the panel and the prompt ────────────────────────────────

/// One line of the "what this assistant can see" panel.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct ContextRow {
    pub label: String,
    /// True when the layer is in the next message. Only the rules catalog is ever dim: it is
    /// still loading, so it is NOT sent yet and the row says so.
    pub lit: bool,
}

/// Everything the next message's system prompt is built from. The panel rows and the prompt are
/// BOTH made from this one value, so the panel cannot claim a layer that is not sent or hide one
/// that is. `project` is the project open on screen: with `None` (home screen) every project
/// layer is dropped here, whatever was passed in, and the request names no project.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct ChatContext {
    pub rules_catalog: String,
    /// Whether the cockpit has a project open on screen (even if its context has not loaded).
    pub project_open: bool,
    /// Whether the project context fetch has finished (successfully or not).
    pub context_resolved: bool,
    pub project: Option<OpenProject>,
    pub uow: Vec<UowSnapshot>,
    pub pulled_issues: Option<String>,
    pub finding: Option<FindingContext>,
    pub scan: Option<String>,
    pub selected_rules: Option<String>,
    pub ruleset: Option<String>,
}

impl ChatContext {
    /// Assemble the context. `project_open` is whether a project is open on screen; only then are
    /// `fetched` (the project context), `uow`, `pulled_issues` and `finding` used.
    pub(crate) fn assemble(
        project_open: bool,
        rules_catalog: String,
        fetched: Option<ProjectCtx>,
        uow: Option<Vec<UowSnapshot>>,
        pulled_issues: Option<String>,
        finding: Option<FindingContext>,
    ) -> Self {
        let blank = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
        let fetched = if project_open { fetched } else { None };
        let Some(f) = fetched else {
            return Self {
                rules_catalog,
                project_open,
                ..Self::default()
            };
        };
        // The finding and the pulled issues belong to the project they came from: any that do
        // not belong to the open project are dropped here.
        let finding = finding.filter(|fi| !fi.rule_id.is_empty() && fi.project_id == f.project.id);
        Self {
            rules_catalog,
            project_open,
            context_resolved: true,
            project: Some(f.project),
            uow: uow.unwrap_or_default(),
            pulled_issues: blank(pulled_issues),
            finding,
            scan: f.scan,
            selected_rules: f.selected_rules,
            ruleset: f.ruleset,
        }
    }

    /// Record whether the project context fetch has finished, so the panel can tell "still
    /// loading" from "could not load".
    pub(crate) fn with_context_resolved(mut self, resolved: bool) -> Self {
        self.context_resolved = resolved;
        self
    }

    /// The id the chat request names (the project whose data the prompt carries), or `None`.
    pub(crate) fn project_id(&self) -> Option<&str> {
        self.project.as_ref().map(|p| p.id.as_str())
    }

    /// The system prompt for the next message.
    pub(crate) fn system_prompt(&self) -> String {
        match &self.project {
            None => no_project_system_prompt(&self.rules_catalog),
            Some(p) => unified_system_prompt(
                &self.rules_catalog,
                &render_uow_section(&self.uow),
                self.pulled_issues.as_deref(),
                self.finding.as_ref(),
                self.scan.as_deref(),
                self.selected_rules.as_deref(),
                self.ruleset.as_deref(),
                Some(&p.name),
            ),
        }
    }

    /// The panel's one-line statement of which project (if any) the answers come from.
    pub(crate) fn project_line(&self) -> String {
        match &self.project {
            None if !self.project_open => {
                "No project open: answers come from the guides and the rules catalog".to_string()
            }
            // A project is open but its context is not here (yet): say so, never "No project open".
            None if self.context_resolved => {
                "Could not load this project's context: answers come from the guides and the rules catalog"
                    .to_string()
            }
            None => "Loading this project's context".to_string(),
            Some(p) => format!("Project open: {}", p.name),
        }
    }

    /// The panel rows: the layers in the next message, in prompt order, each with content. The
    /// first three (technical reference, user guide, rules catalog) are always shown.
    pub(crate) fn rows(&self) -> Vec<ContextRow> {
        let lit = |label: String| ContextRow { label, lit: true };
        let mut rows = vec![
            lit("Technical reference (docs/TECHNICAL.md)".to_string()),
            lit("User guide (docs/USER_GUIDE.md)".to_string()),
        ];
        if rules_catalog_loaded(&self.rules_catalog) {
            rows.push(lit("Governance rules catalog (live)".to_string()));
        } else {
            rows.push(ContextRow {
                label: "Governance rules catalog (loading\u{2026})".to_string(),
                lit: false,
            });
        }
        let Some(p) = &self.project else {
            return rows;
        };
        let name = &p.name;
        if !self.uow.is_empty() {
            rows.push(lit(format!(
                "Development state ({} stories, {name})",
                self.uow.len()
            )));
        }
        if let Some(sec) = self.pulled_issues.as_deref() {
            // An issue spine renders each item on a line starting with "#" or "- ".
            let n = sec
                .lines()
                .map(|l| l.trim_start())
                .filter(|l| l.starts_with('#') || l.starts_with("- "))
                .count();
            rows.push(lit(if n > 0 {
                format!("Pulled issues ({n})")
            } else {
                "Pulled issues (loaded)".to_string()
            }));
        }
        // The scan layer is the server's `scan_results_section` (the sealed review report when an
        // inspection exists). The per-finding summary is not sent, so it is not claimed.
        if self.scan.is_some() {
            rows.push(lit(format!("Scan results ({name})")));
        }
        if let Some(sec) = &self.selected_rules {
            // The first line is "Total selected: N rule(s)".
            let n = sec
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("Total selected: "))
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0);
            rows.push(lit(format!("Selected rules ({n} selected, {name})")));
        }
        if self.ruleset.is_some() {
            rows.push(lit(format!("Project ruleset (committed, {name})")));
        }
        if let Some(f) = &self.finding {
            rows.push(lit(format!(
                "Focused finding ({} at {}:{})",
                f.rule_id, f.path, f.line
            )));
        }
        rows
    }

    /// Why Send must be disabled, or `None`. While a project is open the chat follows the
    /// project's own Backend setting, the rule its inspection follows (#454): a client engagement
    /// runs only on the API, so with the project's backend on `cli` the server would refuse
    /// (409), and the panel says so before the operator types. An unknown backend is left to the
    /// server.
    pub(crate) fn send_block(&self) -> Option<String> {
        let p = self.project.as_ref()?;
        if p.client_engagement && p.backend.trim().eq_ignore_ascii_case("cli") {
            Some(
                "This project is a client engagement: the chat runs only on the API, like the \
                 project's inspection. Set this project's Backend to API in its Settings, or \
                 turn off Client engagement there."
                    .to_string(),
            )
        } else {
            None
        }
    }
}

/// The system prompt when NO project is open: the guides and the rules catalog only. It carries
/// no project layer (no development state, pulled issues, scan results, selected rules, ruleset
/// or focused finding), so nothing of any client's can ride into a chat started on the home screen.
pub(crate) fn no_project_system_prompt(rules_catalog: &str) -> String {
    let not_covered = UNIFIED_NOT_COVERED_PHRASE;
    let mut p = format!(
        "You are Camerata's in-app AI assistant. No project is open, so you answer ONLY about \
         Camerata's internals (how it works, crates, modules), how to USE Camerata (onboarding, \
         scanning, rules), and which governance rules exist, from the context layers below and \
         nothing else. If a question cannot be answered from those layers, respond with exactly \
         \"{not_covered}\" followed by a brief statement of what IS available. You have NO \
         information about any project's scan findings, selected rules, ruleset or development \
         state: if asked, say that no project is open and that the user can open one to ask \
         about it. The Layer 2 catalog lists rules that EXIST in Camerata, not rules anyone has \
         selected. Never fabricate facts. Be concise and concrete.\n\n"
    );
    push_static_layers(&mut p, rules_catalog);
    p
}

/// Layers 1, 1b and 2: the static prefix shared by every prompt.
fn push_static_layers(p: &mut String, rules_catalog: &str) {
    p.push_str("=== LAYER 1: CAMERATA TECHNICAL REFERENCE ===\n");
    p.push_str(TECHNICAL_DOC);
    p.push_str("\n\n");
    p.push_str("=== LAYER 1b: CAMERATA USER GUIDE ===\n");
    p.push_str(USER_GUIDE);
    p.push_str("\n\n");
    if !rules_catalog.trim().is_empty() {
        p.push_str(
            "=== LAYER 2: GOVERNANCE RULES CATALOG (every rule: domain · scope · enforcement kind, alternatives) ===\n",
        );
        p.push_str(rules_catalog);
        p.push_str("\n\n");
    }
}

/// Build the context for a send: the project context and development state are fetched fresh,
/// but only when a project is open on screen; then the same [`ChatContext::assemble`] the panel
/// uses. Both send paths (Enter and the Send button) call this.
pub(super) async fn build_send_context(
    project_open: bool,
    rules_catalog: String,
    finding: Option<FindingContext>,
) -> ChatContext {
    let fetched = if project_open {
        fetch_project_context().await
    } else {
        None
    };
    let uow = if fetched.is_some() {
        fetch_uow_snapshot().await
    } else {
        None
    };
    let pulled_issues = pulled_for(&fetched);
    ChatContext::assemble(
        project_open,
        rules_catalog,
        fetched,
        uow,
        pulled_issues,
        finding,
    )
}

/// The pulled-issues section for the project in `fetched` only (the app-lifetime pull cache is
/// keyed by project id); `None` when nothing was pulled for that project.
pub(super) fn pulled_for(fetched: &Option<ProjectCtx>) -> Option<String> {
    let id = &fetched.as_ref()?.project.id;
    crate::cockpit::pulled_issues_chat_section_for(id)
}

// ── #454: the focused context of an asked-about row ──────────────────────────────────────

/// The key that tells one ask from another: the row and which click it is. A new key opens the
/// panel on a fresh conversation; the same key (a re-render) changes nothing.
pub(crate) fn injection_key(f: &FindingContext) -> String {
    format!(
        "{}\u{0}{}\u{0}{}\u{0}{}\u{0}{}",
        f.rule_id, f.path, f.line, f.site_key, f.serial
    )
}

/// One read of a row's focused context, with the ask it answers (so a slow answer for an earlier
/// row is never taken for the row asked about now).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FocusFetch {
    pub site_key: String,
    pub serial: u64,
    pub result: Result<String, String>,
}

/// Where the focused context of the asked-about row stands.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FocusRead {
    /// No row is asked about, or the finding carries no site key (nothing to read).
    NotAsked,
    /// The read has not answered yet.
    Reading,
    /// The server's focused context of the row.
    Ready(String),
    /// The read failed, with the reason.
    Failed(String),
}

/// What the chat shows while the focused context is being read.
pub(crate) const FOCUS_READING: &str = "Reading everything the review holds about this row\u{2026}";

/// Where the read stands for the finding asked about now, given the last read that answered.
pub(crate) fn focus_read(
    asked: Option<&FindingContext>,
    fetched: Option<&FocusFetch>,
) -> FocusRead {
    let Some(f) = asked.filter(|f| !f.site_key.is_empty()) else {
        return FocusRead::NotAsked;
    };
    match fetched {
        Some(r) if r.site_key == f.site_key && r.serial == f.serial => match &r.result {
            Ok(text) if !text.trim().is_empty() => FocusRead::Ready(text.clone()),
            Ok(_) => FocusRead::Failed("the server sent an empty context".to_string()),
            Err(e) => FocusRead::Failed(e.clone()),
        },
        _ => FocusRead::Reading,
    }
}

/// The finding to put in the prompt: the asked-about finding with the server's focused context
/// in it once it is read. Before then (or after a failed read) the send is blocked, so the
/// finding without its context never reaches the model.
pub(crate) fn with_focus(
    asked: Option<FindingContext>,
    read: &FocusRead,
) -> Option<FindingContext> {
    let mut f = asked?;
    if let FocusRead::Ready(text) = read {
        f.focused.clone_from(text);
    }
    Some(f)
}

/// Why Send is disabled because of the focused context, or `None`.
pub(crate) fn focus_block(read: &FocusRead) -> Option<String> {
    match read {
        FocusRead::Reading => Some(
            "Reading this row's focused context first: nothing is sent about the row without it."
                .to_string(),
        ),
        FocusRead::Failed(_) => focus_failure(read),
        FocusRead::NotAsked | FocusRead::Ready(_) => None,
    }
}

/// The line the chat shows when the focused context could not be read, or `None`.
pub(crate) fn focus_failure(read: &FocusRead) -> Option<String> {
    match read {
        FocusRead::Failed(why) => Some(format!(
            "The focused context of this row could not be read ({why}), so nothing was sent about \
             it. Click Ask on the row again to retry, or start a new chat to ask without it."
        )),
        _ => None,
    }
}
