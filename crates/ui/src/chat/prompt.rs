use super::*;
use camerata_ui_core::chat_router::{Assembled, FetchedPiece, PromptParts};

// ── system prompt assembly ────────────────────────────────────────────────────

/// The exact phrase the assistant must say when none of the four context layers
/// cover the question. Hard-coded so tests can assert it survives prompt
/// construction unchanged — updating the wording requires updating both the
/// prompt builder and the tests.
pub(crate) const UNIFIED_NOT_COVERED_PHRASE: &str =
    "I don't have that in any of my current context layers.";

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
    /// The open project's approved learnings (#112).
    pub learnings: Vec<Learning>,
    /// The finished turns of this chat, each with its summary (#1136); empty outside a send.
    pub turns: Vec<super::turn_summary::TurnRecord>,
    /// What this question looked up in the code; empty outside a send.
    pub look_ups: LookUps,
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
            learnings: f.learnings,
            turns: Vec::new(),
            look_ups: LookUps::default(),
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

    /// The context of the next message: the fixed instructions, the names of the sources and only
    /// the pieces picked (plus the focused finding when one is asked about), never over `budget`.
    /// Content enters ONLY as registry pieces.
    ///
    /// Stable text comes first ([`Assembled`]): what every question repeats, then the row and the
    /// pieces sent with it, which a further question about the row repeats, then this question's
    /// own.
    pub(crate) fn routed_prompt(
        &self,
        picked: &[String],
        question: &str,
        budget: u64,
    ) -> Assembled {
        let ids = self.registry().expand(picked, question, 3);
        if self.finding.is_some() {
            self.context_text(&ids, &[], budget)
        } else {
            self.context_text(&[], &ids, budget)
        }
    }

    /// The same context for a further question about the row, built on what an earlier answer was
    /// given: the row and the `sent` pieces as they stood, then only the pieces that are new. The
    /// start is then the text the cache already holds. `None` when there is nothing to build on
    /// or a piece would not fit whole.
    pub(crate) fn continued_prompt(
        &self,
        sent: &[String],
        picked: &[String],
        question: &str,
        budget: u64,
    ) -> Option<Assembled> {
        if self.finding.is_none() || sent.is_empty() {
            return None;
        }
        let sent: Vec<String> = sent
            .iter()
            .filter(|id| *id != FOCUSED_FINDING_PIECE)
            .cloned()
            .collect();
        let mut new = self.registry().expand(picked, question, 3);
        // The row leads the text whether or not the router names it, so it is never new.
        new.retain(|id| id != FOCUSED_FINDING_PIECE && !sent.contains(id));
        let a = self.context_text(&sent, &new, budget);
        let whole =
            a.dropped.is_empty() && a.cut.is_empty() && sent.iter().all(|id| a.shared.contains(id));
        whole.then_some(a)
    }

    fn context_text(&self, shared: &[String], fresh: &[String], budget: u64) -> Assembled {
        use camerata_ui_core::chat_router::{answer_budget, estimate_tokens};
        let registry = self.registry();
        let allowed = self.client_allowed();
        let names = registry.names_directory(allowed);
        let stable = format!(
            "{}\n\n{names}",
            fixed_instructions_for(self.project.as_ref().map(|p| p.name.as_str()), !allowed),
        );
        // The router was shown both parts.
        let directory = estimate_tokens(&registry.directory_for_budget(allowed, budget))
            + estimate_tokens(&registry.question_directory(allowed, budget));
        let mut notes = self.earlier_turns_block(budget);
        notes.push_str(&self.look_ups.note());
        let mut ids: Vec<String> = Vec::new();
        if self.finding.is_some() {
            ids.push(FOCUSED_FINDING_PIECE.to_string());
        }
        // The row asked about is sent whole: it may use what the pieces may not.
        let row: u64 = registry
            .fetch(&ids, allowed)
            .pieces()
            .iter()
            .map(|p| estimate_tokens(p.text()))
            .sum();
        ids.extend(shared.iter().cloned());
        let shared = registry.fetch(&ids, allowed);
        // What was looked up comes first, so the budget drops another piece before one of these.
        let looked_up: Vec<FetchedPiece> = if allowed {
            let done = self.look_ups.done.iter().enumerate();
            done.map(|(at, l)| FetchedPiece::looked_up(at, l)).collect()
        } else {
            Vec::new()
        };
        let row = row
            + looked_up
                .iter()
                .map(|p| estimate_tokens(p.text()))
                .sum::<u64>();
        let mut own = looked_up;
        own.extend_from_slice(registry.fetch(fresh, allowed).pieces());
        let fixed = estimate_tokens(&stable) + estimate_tokens(&notes);
        camerata_ui_core::chat_router::assemble(
            PromptParts {
                stable: &stable,
                shared: shared.pieces(),
                notes: &notes,
                fresh: &own,
            },
            answer_budget(budget, directory, estimate_tokens(&names), fixed + row),
        )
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

    /// The panel rows: generated from the registry, so the panel and the directory are the same
    /// list. A source with nothing to say has no row.
    pub(crate) fn rows(&self) -> Vec<ContextRow> {
        self.registry()
            .panel_rows()
            .into_iter()
            .map(|r| ContextRow {
                label: r.label,
                lit: r.lit,
            })
            .collect()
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
    let uow = match fetched.as_ref() {
        Some(c) => fetch_uow_snapshot(&c.project.id).await,
        None => None,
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
    pub result: Result<FocusedText, String>,
}

/// Where the focused context of the asked-about row stands.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FocusRead {
    /// No row is asked about, or the finding carries no site key (nothing to read).
    NotAsked,
    /// The read has not answered yet.
    Reading,
    /// The server's focused context of the row.
    Ready(FocusedText),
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
            Ok(read) if !read.text.trim().is_empty() => FocusRead::Ready(read.clone()),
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
    if let FocusRead::Ready(focused) = read {
        f.focused.clone_from(&focused.text);
        f.code.clone_from(&focused.code);
        f.inspection.clone_from(&focused.inspection);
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
             it. Click Ask on the row again to retry, or go to the general chat to ask without it."
        )),
        _ => None,
    }
}
