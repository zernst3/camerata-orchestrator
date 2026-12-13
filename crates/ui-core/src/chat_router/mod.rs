//! The chat router (#1136), headless: the one registry every chat source registers in, the
//! directory generated from it, the budget and the router's pure logic. No model call is made
//! here; the UI crate makes the calls and feeds the replies to these functions.

mod registry;
mod router;
mod split;
#[cfg(test)]
mod tests;

pub use registry::{
    FetchedPiece, Fetched, PanelRow, PieceSpec, Registry, RegistryError, Source,
};
pub use router::{
    assemble, choose_model, keyword_in, keyword_pick, parse_followup, parse_router_reply,
    router_prompt, router_system_prompt, strip_followup, Assembled, Followup, RouterFailure,
    RouterPick, FOLLOWUP_FETCH_CAP, FOLLOWUP_MAX_PIECES,
};
pub use split::{split_lines, split_markdown};

/// The "Chat context budget" default: the most tokens the app adds to one question.
pub const DEFAULT_CHAT_CONTEXT_BUDGET: u64 = 60_000;
/// The model the router call uses until the setting says otherwise (a settable model role).
pub const DEFAULT_ROUTER_MODEL: &str = "claude-haiku-5-5";
/// The share of the budget the directory and fixed instructions may use before a test fails.
pub const DIRECTORY_BUDGET_SHARE_PERCENT: u64 = 50;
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
