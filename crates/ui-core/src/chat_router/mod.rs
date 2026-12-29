//! The chat router (#1136), headless: the one registry every chat source registers in, the
//! directory generated from it, the budget and the router's pure logic. No model call is made
//! here; the UI crate makes the calls and feeds the replies to these functions.

mod look_up;
#[cfg(test)]
mod look_up_tests;
mod registry;
mod router;
mod split;
#[cfg(test)]
mod tests;

pub use look_up::{look_up_guide, look_up_note, named_places, parse_look_ups, strip_look_ups};
pub use registry::{
    look_up_piece_id, Fetched, FetchedPiece, PanelRow, PieceSpec, Registry, RegistryError, Source,
};
pub use router::{
    assemble, choose_model, keyword_in, keyword_pick, parse_followup, parse_router_reply,
    router_request, strip_followup, Assembled, Followup, PromptParts, RouterFailure, RouterPick,
    FOLLOWUP_FETCH_CAP, FOLLOWUP_MAX_PIECES,
};
pub use router::{
    initial_picker_value, is_router_choice, picker_to_choice, ROUTER_CHOICE, ROUTER_CHOICE_LABEL,
};
pub use split::{split_lines, split_markdown};

/// The "Chat context budget" default: the most tokens the app adds to one question.
pub const DEFAULT_CHAT_CONTEXT_BUDGET: u64 = 60_000;
/// The smallest "Chat context budget" the settings accept.
pub const MIN_CHAT_CONTEXT_BUDGET: u64 = 16_000;
/// The largest "Chat context budget" the settings accept. It stays below the server's default
/// per-question input limit (500,000), so a request the app allowed is never refused by the server.
pub const MAX_CHAT_CONTEXT_BUDGET: u64 = 400_000;

/// The accepted range as the settings say it: `between 16,000 and 400,000 tokens`.
pub fn chat_context_budget_range() -> String {
    format!(
        "between {} and {} tokens",
        group_thousands(MIN_CHAT_CONTEXT_BUDGET),
        group_thousands(MAX_CHAT_CONTEXT_BUDGET)
    )
}

/// Check a requested "Chat context budget". `None` means "back to the default" and passes; any
/// number outside [`MIN_CHAT_CONTEXT_BUDGET`] to [`MAX_CHAT_CONTEXT_BUDGET`] is refused with a
/// sentence that names the range.
pub fn validate_chat_context_budget(tokens: Option<u64>) -> Result<Option<u64>, String> {
    match tokens {
        None => Ok(None),
        Some(n) if (MIN_CHAT_CONTEXT_BUDGET..=MAX_CHAT_CONTEXT_BUDGET).contains(&n) => Ok(Some(n)),
        Some(n) => Err(format!(
            "The chat context budget must be {} (or blank for the default of {}); {} is outside \
             that range.",
            chat_context_budget_range(),
            group_thousands(DEFAULT_CHAT_CONTEXT_BUDGET),
            group_thousands(n),
        )),
    }
}

/// The budget in effect for a stored value: the value when it is in range, else the default.
/// A value from an older settings file that is out of range never reaches the assembler.
pub fn effective_chat_context_budget(stored: Option<u64>) -> u64 {
    match validate_chat_context_budget(stored) {
        Ok(Some(n)) => n,
        _ => DEFAULT_CHAT_CONTEXT_BUDGET,
    }
}

/// `1234567` as `1,234,567`.
fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// How long the router call may take before the question falls back to the keyword pick.
pub const ROUTER_TIMEOUT_SECS: u64 = 20;

/// The source ids a request that names no project may carry: the shipped docs and the rules
/// catalog. The server's project-less check and the UI's registry share this one list, so a new
/// doc cannot silently break the chat on the projects home. Every other source (`state`,
/// `issues`, `inspection`, `selected-rules`, `ruleset`, `finding`, `learnings`) is project data and
/// stays out. `turn` is the chat's own earlier turns (`turn:<n>`), which carry no project data.
pub const PROJECT_FREE_SOURCE_IDS: &[&str] = &[
    "technical",
    "user-guide",
    "client-package",
    "architecture",
    "enforcement",
    "enforcement-model",
    "github-setup",
    "grouping-key",
    "hardening",
    "overview",
    "po-mode",
    "project-context-layers",
    "provider-neutrality",
    "rationale",
    "routines-design",
    "rules-reference",
    "rule-authoring",
    "rule-coverage",
    "vision",
    "worktracker-integration",
    "rules",
    "turn",
];

/// True when `line` is a piece header (`=== <id> (<description>) ===`) whose id belongs to a
/// project-free source: the id is a source id exactly or a piece of one (`<source>:<rest>`).
/// Anything else, a made-up id, a lookalike prefix or a header without an id, is not.
pub fn is_project_free_piece_header(line: &str) -> bool {
    let Some(rest) = line.trim_start().strip_prefix("=== ") else {
        return false;
    };
    let id = rest.split_whitespace().next().unwrap_or_default();
    PROJECT_FREE_SOURCE_IDS.iter().any(|source| {
        id == *source
            || id
                .strip_prefix(source)
                .is_some_and(|tail| tail.starts_with(':') && tail.len() > 1)
    })
}

/// The model the router call uses until the setting says otherwise (a settable model role).
pub const DEFAULT_ROUTER_MODEL: &str = "claude-haiku-5-5";
/// The share of the budget the directory and fixed instructions may use before a test fails.
pub const DIRECTORY_BUDGET_SHARE_PERCENT: u64 = 50;
/// The share of the budget the listing of one question's own sources may use.
pub const QUESTION_DIRECTORY_SHARE_PERCENT: u64 = 20;
/// The most the answering model's list of names may take, in estimated tokens. The router reads
/// the whole directory; the answering model needs only enough to ask for one more piece.
pub const ANSWER_DIRECTORY_TOKENS: u64 = 3_000;
/// How much of the "Chat context budget" one answer's context may use. The pieces get the room
/// they had when the whole directory stood beside them: what the budget leaves after the
/// `directory` as it is really listed for this budget. The answer has the `names` in its place, so
/// a broad pick does not grow into the room the directory left. `row` is what the instructions,
/// the notes and the row asked about need: the row is sent whole while the budget holds it.
pub fn answer_budget(budget: u64, directory: u64, names: u64, row: u64) -> u64 {
    (budget.saturating_sub(directory) + names)
        .max(row + ANSWER_ROW_RESERVE_TOKENS)
        .min(budget)
}
/// Kept beside the row asked about, for its header and the note on what was left out.
const ANSWER_ROW_RESERVE_TOKENS: u64 = 400;
/// The largest single piece, in estimated tokens.
pub const MAX_PIECE_TOKENS: u64 = 4_000;

/// The same estimate the server's input limit uses: one token per four bytes, rounded up.
pub fn estimate_tokens(text: &str) -> u64 {
    u64::try_from(text.len().div_ceil(4)).unwrap_or(u64::MAX)
}

/// True when `directory` alone is over the allowed share of `budget`.
pub fn directory_over_share(directory: &str, budget: u64) -> bool {
    estimate_tokens(directory) * 100 > budget * DIRECTORY_BUDGET_SHARE_PERCENT
}
