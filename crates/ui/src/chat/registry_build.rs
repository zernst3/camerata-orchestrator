//! The chat's one registry (#1136): every source the assistant can draw on is registered here,
//! once, and nowhere else. The panel rows, the router's directory and every piece that reaches
//! the prompt all come from [`ChatContext::registry`].

use super::*;
use camerata_ui_core::chat_router::{
    split_lines, split_markdown, PieceSpec, Registry, Source, MAX_PIECE_TOKENS,
};
use std::sync::OnceLock;

/// The operator docs the chat can read: (source id, panel label, file name under `docs/`, text).
/// Every file in `docs/` is either here or in [`CHAT_DOCS_EXCLUDED`]; a test fails when a new
/// doc is neither.
pub(crate) const CHAT_DOCS: &[(&str, &str, &str, &str)] = &[
    (
        "technical",
        "Technical reference (docs/TECHNICAL.md)",
        "TECHNICAL.md",
        include_str!("../../../../docs/TECHNICAL.md"),
    ),
    (
        "user-guide",
        "User guide (docs/USER_GUIDE.md)",
        "USER_GUIDE.md",
        include_str!("../../../../docs/USER_GUIDE.md"),
    ),
    (
        "client-package",
        "Client package (docs/CLIENT_PACKAGE.md)",
        "CLIENT_PACKAGE.md",
        include_str!("../../../../docs/CLIENT_PACKAGE.md"),
    ),
    (
        "architecture",
        "Architecture (docs/ARCHITECTURE.md)",
        "ARCHITECTURE.md",
        include_str!("../../../../docs/ARCHITECTURE.md"),
    ),
    (
        "enforcement",
        "Enforcement (docs/ENFORCEMENT.md)",
        "ENFORCEMENT.md",
        include_str!("../../../../docs/ENFORCEMENT.md"),
    ),
    (
        "enforcement-model",
        "Enforcement model (docs/ENFORCEMENT_MODEL.md)",
        "ENFORCEMENT_MODEL.md",
        include_str!("../../../../docs/ENFORCEMENT_MODEL.md"),
    ),
    (
        "github-setup",
        "GitHub setup (docs/GITHUB_SETUP.md)",
        "GITHUB_SETUP.md",
        include_str!("../../../../docs/GITHUB_SETUP.md"),
    ),
    (
        "grouping-key",
        "Grouping key (docs/GROUPING_KEY.md)",
        "GROUPING_KEY.md",
        include_str!("../../../../docs/GROUPING_KEY.md"),
    ),
    (
        "hardening",
        "Hardening (docs/HARDENING.md)",
        "HARDENING.md",
        include_str!("../../../../docs/HARDENING.md"),
    ),
    (
        "overview",
        "Overview (docs/OVERVIEW.md)",
        "OVERVIEW.md",
        include_str!("../../../../docs/OVERVIEW.md"),
    ),
    (
        "po-mode",
        "PO mode (docs/PO_MODE.md)",
        "PO_MODE.md",
        include_str!("../../../../docs/PO_MODE.md"),
    ),
    (
        "project-context-layers",
        "Project context layers (docs/PROJECT_CONTEXT_LAYERS.md)",
        "PROJECT_CONTEXT_LAYERS.md",
        include_str!("../../../../docs/PROJECT_CONTEXT_LAYERS.md"),
    ),
    (
        "provider-neutrality",
        "Provider neutrality (docs/PROVIDER_NEUTRALITY.md)",
        "PROVIDER_NEUTRALITY.md",
        include_str!("../../../../docs/PROVIDER_NEUTRALITY.md"),
    ),
    (
        "rationale",
        "Rationale (docs/RATIONALE.md)",
        "RATIONALE.md",
        include_str!("../../../../docs/RATIONALE.md"),
    ),
    (
        "routines-design",
        "Routines design (docs/ROUTINES_DESIGN.md)",
        "ROUTINES_DESIGN.md",
        include_str!("../../../../docs/ROUTINES_DESIGN.md"),
    ),
    (
        "rules-reference",
        "Rules reference (docs/RULES_REFERENCE.md)",
        "RULES_REFERENCE.md",
        include_str!("../../../../docs/RULES_REFERENCE.md"),
    ),
    (
        "rule-authoring",
        "Rule authoring (docs/RULE_AUTHORING.md)",
        "RULE_AUTHORING.md",
        include_str!("../../../../docs/RULE_AUTHORING.md"),
    ),
    (
        "rule-coverage",
        "Rule coverage (docs/RULE_COVERAGE.md)",
        "RULE_COVERAGE.md",
        include_str!("../../../../docs/RULE_COVERAGE.md"),
    ),
    (
        "vision",
        "Vision (docs/VISION.md)",
        "VISION.md",
        include_str!("../../../../docs/VISION.md"),
    ),
    (
        "worktracker-integration",
        "Work tracker integration (docs/WORKTRACKER_INTEGRATION.md)",
        "WORKTRACKER_INTEGRATION.md",
        include_str!("../../../../docs/WORKTRACKER_INTEGRATION.md"),
    ),
];

/// What under `docs/` is NOT given to the chat, and why. An entry ending in `/` covers the whole
/// folder. A test fails when a file in `docs/` is neither in [`CHAT_DOCS`] nor covered here.
#[cfg(test)]
pub(crate) const CHAT_DOCS_EXCLUDED: &[(&str, &str)] = &[
    (
        "BACKLOG.md",
        "internal planning: the backlog is not product documentation",
    ),
    (
        "corpus-reviews/2027-Q1/fixes/architecture.md",
        "review log of the rule library, not documentation",
    ),
    (
        "corpus-reviews/2027-Q1/fixes/javascript.md",
        "review log of the rule library, not documentation",
    ),
    (
        "corpus-reviews/2027-Q1/fixes/python-ci.md",
        "review log of the rule library, not documentation",
    ),
    (
        "corpus-reviews/2027-Q1/fixes/supabase.md",
        "review log of the rule library, not documentation",
    ),
    ("reviews/", "review logs of branches, not documentation"),
    (
        "UI_BACKLOG.md",
        "internal planning: the UI backlog is not product documentation",
    ),
    ("UI_TASKS.md", "internal planning: task list"),
    (
        "PHASE0_TASKS.md",
        "internal planning: task list for a finished phase",
    ),
    (
        "PHASE0_RUST.md",
        "internal planning: notes for a finished phase",
    ),
    (
        "UI_DESIGN.md",
        "internal design notes superseded by the technical reference",
    ),
    (
        "UI_REDESIGN.md",
        "internal design notes superseded by the technical reference",
    ),
    (
        "TECH_DESIGN.md",
        "internal design notes superseded by the technical reference",
    ),
    (
        "CONSUMER_UX.md",
        "internal design notes, not how the product works today",
    ),
    (
        "ESCALATION_RESUME_DESIGN.md",
        "internal design notes for a feature the technical reference covers",
    ),
    (
        "DEMO_COMMANDED_VIOLATION.md",
        "a demo script, not documentation",
    ),
    (
        "EFFICIENCY_RESULTS.md",
        "measurement log, not documentation",
    ),
    (
        "LIVE_RUN_VERIFICATION.md",
        "verification log, not documentation",
    ),
    ("MUTATION_TESTING.md", "contributor testing notes"),
    ("EXPORT_SPEED.md", "contributor measurements of an export"),
    ("NEXTEST_GATE.md", "contributor testing notes"),
    (
        "AGENT_BUILDS.md",
        "contributor notes on the CI agent builds, not how the product works",
    ),
    (
        "PIPELINE_MODES.md",
        "contributor notes on how CI shares the runner pool, not how the product works",
    ),
    ("UI_TESTING.md", "contributor testing notes"),
    (
        "RUST_CORE_VERIFICATION.md",
        "verification log, not documentation",
    ),
    (
        "THIRD_PARTY_NOTICES.md",
        "licence notices, not documentation",
    ),
    (
        "NAVIGATION_MAP.md",
        "contributor design spec: maps screens, some of them still planned",
    ),
    ("architecture-agent-gate.svg", "an image"),
    ("enforcement-model.svg", "an image"),
    ("QA/", "internal QA records"),
    ("decisions/", "internal decision records"),
    ("design/", "internal design records and brand assets"),
    ("metrics/", "internal measurements"),
    ("plans/", "internal planning documents"),
    (
        "rule-grounding/",
        "rule authoring evidence, not documentation",
    ),
    ("reviews/", "review logs of branches, not documentation"),
    ("spikes/", "internal experiments"),
    ("tech-debt/", "internal planning: tech debt records"),
];

/// The docs sources, split once per process (the split of about two megabytes is not repeated
/// on every render of the panel).
fn docs_sources() -> &'static [Source] {
    static DOCS: OnceLock<Vec<Source>> = OnceLock::new();
    DOCS.get_or_init(|| {
        CHAT_DOCS
            .iter()
            .map(|(id, label, file, text)| {
                Source::new(
                    id,
                    label,
                    true,
                    false,
                    split_markdown(id, file, text, MAX_PIECE_TOKENS),
                )
            })
            .collect()
    })
}

/// The domain of a catalog line `- ID [domain · scope · enforcement]: title`.
fn catalog_domain(line: &str) -> &str {
    line.split_once('[')
        .and_then(|(_, rest)| rest.split(['\u{b7}', ']']).next())
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .unwrap_or("general")
}

/// The rules catalog as one piece per domain (cut into parts when a domain is large).
pub(crate) fn rules_pieces(catalog: &str) -> Vec<PieceSpec> {
    let mut domains: Vec<(String, String, usize)> = Vec::new();
    for line in catalog.lines().filter(|l| !l.trim().is_empty()) {
        let d = catalog_domain(line).to_string();
        match domains.iter_mut().find(|(name, _, _)| *name == d) {
            Some((_, text, n)) => {
                text.push_str(line);
                text.push('\n');
                *n += 1;
            }
            None => domains.push((d, format!("{line}\n"), 1)),
        }
    }
    let mut out = Vec::new();
    for (domain, text, n) in domains {
        let id = format!("rules:{}", domain.to_ascii_lowercase().replace(' ', "-"));
        let label = format!("Governance rules, domain {domain} ({n} rules)");
        if camerata_ui_core::chat_router::estimate_tokens(&text) <= MAX_PIECE_TOKENS {
            out.push(PieceSpec::new(&id, &label, &text));
        } else {
            out.extend(split_lines(&id, &label, &text, MAX_PIECE_TOKENS));
        }
    }
    out
}

/// The project's approved learnings (#112) as one source: a piece per learning, grouped by kind
/// so a crowded directory can list the four kinds instead of every learning. `None` when there is
/// nothing to read (no source, no panel row).
fn learnings_source(learnings: &[Learning], project: &str, client: bool) -> Option<Source> {
    let pieces: Vec<PieceSpec> = learnings
        .iter()
        .filter(|l| !l.text.trim().is_empty())
        .map(|l| {
            let kind = if l.kind.trim().is_empty() {
                "note"
            } else {
                l.kind.trim()
            };
            let gist: String = l.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let gist = if gist.chars().count() > 90 {
                format!("{}\u{2026}", gist.chars().take(90).collect::<String>())
            } else {
                gist
            };
            PieceSpec::new(
                &format!("learning:{}", l.id),
                &format!("Learning ({kind}): {gist}"),
                &format!("Learning {} ({kind}): {}\n", l.id, l.text.trim()),
            )
            .in_group(
                &format!("learnings:{kind}"),
                &format!("Project learnings, kind {kind}"),
            )
        })
        .collect();
    if pieces.is_empty() {
        return None;
    }
    Some(Source::new(
        "learnings",
        &format!("Project learnings ({} approved, {project})", pieces.len()),
        true,
        client,
        pieces,
    ))
}

/// The focused finding rendered as one piece of text.
fn finding_text(f: &FindingContext) -> String {
    let mut p = String::new();
    p.push_str(&format!(
        "Rule: {}\nSeverity: {}\nRepo: {}\n",
        f.rule_id, f.severity, f.repo
    ));
    // Between marks, the text below holds the place and the code too. Nothing from the repository
    // is then said outside them.
    if f.code.mark.is_empty() {
        p.push_str(&format!("File: {} (line {})\n", f.path, f.line));
        if !f.snippet.is_empty() {
            p.push_str(&format!("Snippet: {}\n", f.snippet));
        }
        if !f.detail.is_empty() {
            p.push_str(&format!("Gate detail: {}\n", f.detail));
        }
    }
    if !f.focused.trim().is_empty() {
        p.push_str("\nEverything the review holds about this row:\n");
        p.push_str(f.focused.trim_end());
        p.push('\n');
    }
    p.push_str(FOCUSED_FINDING_GUIDE);
    p.push_str(&camerata_ui_core::chat_router::look_up_guide(&f.code));
    p
}

/// The id of the focused finding's piece: always included in the prompt when present.
pub(crate) const FOCUSED_FINDING_PIECE: &str = "finding:focused";
/// What a model reads about that piece outside its text. The finding's path is not in it: whoever
/// writes the repository writes the names of its files.
pub(crate) const FOCUSED_FINDING_NAME: &str = "The focused finding";

impl ChatContext {
    /// The registry for the next message: the one list the panel, the directory and the prompt
    /// are made from. A source with nothing to say is not registered.
    pub(crate) fn registry(&self) -> Registry {
        let mut r = Registry::new();
        let mut add = |s: Source| {
            // Ids are fixed strings in this function; a duplicate is a programming error that
            // the registry tests catch, and the source is skipped rather than panicking.
            let _ = r.add_source(s);
        };
        // The first rows stay visible in the panel: the two main guides, then the rules catalog;
        // the other docs sit behind "see more".
        let docs = docs_sources();
        for s in docs.iter().take(2) {
            add(s.clone());
        }
        if rules_catalog_loaded(&self.rules_catalog) {
            add(Source::new(
                "rules",
                "Governance rules catalog (live)",
                true,
                false,
                rules_pieces(&self.rules_catalog),
            ));
        } else {
            add(Source::new(
                "rules",
                "Governance rules catalog (loading\u{2026})",
                false,
                false,
                Vec::new(),
            ));
        }
        for s in docs.iter().skip(2) {
            add(s.clone());
        }
        if let Some(src) = self.turns_source() {
            add(src);
        }
        let Some(p) = &self.project else {
            return r;
        };
        let name = &p.name;
        let client = p.client_engagement;
        if !self.uow.is_empty() {
            add(Source::new(
                "state",
                &format!("Development state ({} stories, {name})", self.uow.len()),
                true,
                client,
                split_lines(
                    "state",
                    "Development state",
                    &render_uow_section(&self.uow),
                    MAX_PIECE_TOKENS,
                ),
            ));
        }
        if let Some(sec) = self
            .pulled_issues
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            // An issue spine renders each item on a line starting with "#" or "- ".
            let n = sec
                .lines()
                .map(|l| l.trim_start())
                .filter(|l| l.starts_with('#') || l.starts_with("- "))
                .count();
            let label = if n > 0 {
                format!("Pulled issues ({n})")
            } else {
                "Pulled issues (loaded)".to_string()
            };
            add(Source::new(
                "issues",
                &label,
                true,
                client,
                split_lines("issues", "Pulled issues", sec, MAX_PIECE_TOKENS),
            ));
        }
        if let Some(sec) = self.scan.as_deref().filter(|s| !s.trim().is_empty()) {
            add(Source::new(
                "inspection",
                &format!("Inspection results ({name})"),
                true,
                client,
                split_lines("inspection", "Inspection results", sec, MAX_PIECE_TOKENS),
            ));
        }
        if let Some(sec) = self
            .selected_rules
            .as_ref()
            .filter(|s| !s.trim().is_empty())
        {
            // The first line is "Total selected: N rule(s)".
            let n = sec
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("Total selected: "))
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0);
            add(Source::new(
                "selected-rules",
                &format!("Selected rules ({n} selected, {name})"),
                true,
                client,
                split_lines("selected-rules", "Selected rules", sec, MAX_PIECE_TOKENS),
            ));
        }
        if let Some(sec) = self.ruleset.as_ref().filter(|s| !s.trim().is_empty()) {
            add(Source::new(
                "ruleset",
                &format!("Project ruleset (committed, {name})"),
                true,
                client,
                split_lines("ruleset", "Project ruleset", sec, MAX_PIECE_TOKENS),
            ));
        }
        if let Some(src) = learnings_source(&self.learnings, name, client) {
            add(src);
        }
        if let Some(f) = &self.finding {
            add(Source::new(
                "finding",
                &format!("Focused finding ({} at {}:{})", f.rule_id, f.path, f.line),
                true,
                client,
                vec![PieceSpec::new(
                    FOCUSED_FINDING_PIECE,
                    FOCUSED_FINDING_NAME,
                    &finding_text(f),
                )],
            )
            .listed_as(FOCUSED_FINDING_NAME)
            .per_question());
        }
        r
    }

    /// Whether this chat may send client material (the project's Backend rule, #454).
    pub(crate) fn client_allowed(&self) -> bool {
        self.send_block().is_none()
    }
}

/// The fixed instructions every question carries: the persona, the honesty rule, how to cite and
/// how to ask for more. Small and constant; a test holds it under its share of the budget.
#[cfg(test)]
pub(crate) fn fixed_instructions(project_name: Option<&str>) -> String {
    fixed_instructions_for(project_name, false)
}

/// The fixed instructions, with the project's name withheld when `withheld` is true: the name is
/// client text on a client engagement, so it rides only where the project's material may ride
/// (the Backend rule, #454). The instructions then say that the project's material is withheld.
pub(crate) fn fixed_instructions_for(project_name: Option<&str>, withheld: bool) -> String {
    let not_covered = UNIFIED_NOT_COVERED_PHRASE;
    let project_name = project_name.filter(|n| !n.trim().is_empty());
    let scope = match project_name {
        Some(_) if withheld => "A project is open, but its material (name, inspection results, \
             selected rules, ruleset, development state and any focused finding) is withheld by \
             the project's Backend rule, so you cannot see or name it. You answer ONLY about \
             Camerata's internals, how to USE Camerata and which governance rules exist; if asked \
             about the project, say its material is withheld and the project's Backend must be \
             set to API in its Settings to ask about it."
            .to_string(),
        Some(n) => format!(
            "The open project is {n}. You answer about Camerata's internals, how to USE Camerata, \
             which governance rules exist, the project's development state, inspection results, \
             selected rules and committed ruleset."
        ),
        None => "No project is open, so you answer ONLY about Camerata's internals, how to USE \
                 Camerata and which governance rules exist. You have NO information about any \
                 project's inspection results, selected rules, ruleset or development state: if \
                 asked, say that no project is open and the user can open one to ask about it."
            .to_string(),
    };
    format!(
        "You are Camerata's in-app AI assistant. {scope} You answer ONLY from the pieces given \
         (each starts with a line '=== <id> (<description>) ===') and the directory. CRITICAL: \
         if the pieces cannot answer the question, respond with exactly \"{not_covered}\" \
         followed by a brief statement of what IS in the directory. Never fabricate facts about \
         Camerata's code, architecture, rules, stories or findings. A source that is not in the \
         directory is empty or unavailable: say so, never infer its content from another source. \
         The rules catalog lists rules that EXIST, not rules the user selected. Pieces are read \
         fresh each question: a value that differs from an earlier turn is a normal live update, \
         not a mistake. Cite the piece ids you used, in parentheses, at the end of the answer. \
         The directory lists each source, some by their groups; naming a group or a source \
         fetches the pieces in it that match the question best. If the pieces given are not \
         enough but the directory lists something that would be, reply with ONLY a line \
         '[[fetch: id, id]]' (at most 3 ids, used once). Be concise and concrete."
    )
}
