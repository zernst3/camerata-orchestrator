//! The router's side (#1136): the call's prompt, reading its reply, the deterministic keyword
//! fallback, the model choice and the capped follow-up fetch.

use super::estimate_tokens;
use super::registry::{FetchedPiece, Registry, Source};

/// What the router picked.
#[derive(Clone, Debug, PartialEq)]
pub struct RouterPick {
    pub piece_ids: Vec<String>,
    pub model: Option<String>,
}

/// Why a router reply could not be used.
#[derive(Clone, Debug, PartialEq)]
pub enum RouterFailure {
    NotJson,
    OnlyUnknownIds,
}

/// The router's system prompt: pick pieces, optionally a model, reply as JSON only.
pub fn router_system_prompt(allowed_models: &[String]) -> String {
    let models = if allowed_models.is_empty() {
        "none (omit \"model\")".to_string()
    } else {
        allowed_models.join(", ")
    };
    format!(
        "You route questions for Camerata's in-app assistant. You are given a DIRECTORY of the \
         sources the assistant can read and a question. Pick the fewest directory ids that \
         answer the question (at most 8). An id may be a piece, a group or a source. Reply with \
         ONLY a JSON object: {{\"pieces\": [\"id\", ...], \"model\": \"id or omitted\"}}. \
         \"model\" picks the answering model by the question's difficulty, from: {models}. Use \
         [] when no piece is needed."
    )
}

/// The router's user prompt: the directory, a line per earlier turn, then the question.
pub fn router_prompt(directory: &str, turn_summaries: &[String], question: &str) -> String {
    let mut p = String::from(directory);
    if !turn_summaries.is_empty() {
        p.push_str("\nEARLIER TURNS (one line each):\n");
        for (i, s) in turn_summaries.iter().enumerate() {
            p.push_str(&format!("- turn {}: {}\n", i + 1, s));
        }
    }
    p.push_str("\nQUESTION:\n");
    p.push_str(question);
    p
}

/// Read the router's reply. The first `{` to the last `}` is the JSON (a fenced block or a line
/// of prose around it is fine). Unknown ids are dropped; a reply that names ids and none are
/// known is unusable. An empty list is a valid pick (nothing needed).
pub fn parse_router_reply(reply: &str, registry: &Registry) -> Result<RouterPick, RouterFailure> {
    let (Some(a), Some(b)) = (reply.find('{'), reply.rfind('}')) else {
        return Err(RouterFailure::NotJson);
    };
    if b < a {
        return Err(RouterFailure::NotJson);
    }
    let v: serde_json::Value =
        serde_json::from_str(&reply[a..=b]).map_err(|_| RouterFailure::NotJson)?;
    let named: Vec<String> = v["pieces"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .collect()
        })
        .unwrap_or_default();
    let known: Vec<String> = named
        .iter()
        .filter(|id| id_is_known(registry, id))
        .cloned()
        .collect();
    if !named.is_empty() && known.is_empty() {
        return Err(RouterFailure::OnlyUnknownIds);
    }
    let model = v["model"]
        .as_str()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty());
    Ok(RouterPick {
        piece_ids: known,
        model,
    })
}

fn id_is_known(registry: &Registry, id: &str) -> bool {
    registry.knows(id)
}

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "what", "how", "about", "tell", "this", "that", "are", "does",
    "can", "you", "show", "give", "from", "have", "has", "was", "were", "which", "who", "why",
    "when", "where", "into", "its", "any", "all", "out", "not", "but", "use", "using",
];

fn words(s: &str) -> Vec<String> {
    let mut out: Vec<String> = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|w| w.len() >= 3 && !STOPWORDS.contains(&w.as_str()))
        .collect();
    // An identifier such as `RULE-7-1` is also matched whole: it is far more specific than its parts.
    for tok in s.split(|c: char| c.is_whitespace() || ",;:()?!\"'".contains(c)) {
        let t = tok.trim_matches('.').to_ascii_lowercase();
        if t.len() >= 4 && t.contains('-') && t.chars().any(|c| c.is_ascii_digit()) {
            out.push(t);
        }
    }
    out
}

/// How much one matched term counts: an identifier counts five times a plain word.
fn weight(term: &str) -> u64 {
    if term.contains('-') {
        5
    } else {
        1
    }
}

/// Best keyword matches inside one source: score = 3 per question word in the id or description,
/// plus 1 per question word in the body; ties go to the earlier piece. Deterministic.
pub fn keyword_in(source: &Source, question: &str, max: usize) -> Vec<String> {
    let q = words(question);
    let mut scored: Vec<(u64, usize, &str)> = Vec::new();
    for (i, p) in source.pieces().iter().enumerate() {
        let head = format!("{} {}", p.id(), p.description()).to_ascii_lowercase();
        let body = p.body().to_ascii_lowercase();
        let mut seen: Vec<&str> = Vec::new();
        let mut score = 0u64;
        for w in &q {
            if seen.contains(&w.as_str()) {
                continue;
            }
            seen.push(w);
            if head.contains(w.as_str()) {
                score += 3 * weight(w);
            }
            if body.contains(w.as_str()) {
                score += weight(w);
            }
        }
        if score > 0 {
            scored.push((score, i, p.id()));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(max)
        .map(|(_, _, id)| id.to_string())
        .collect()
}

/// The fallback pick when the router call fails: the best keyword matches across every source
/// the chat may send, at most `max` pieces.
pub fn keyword_pick(
    registry: &Registry,
    question: &str,
    client_allowed: bool,
    max: usize,
) -> Vec<String> {
    let mut all: Vec<(u64, usize, String)> = Vec::new();
    let q = words(question);
    let mut order = 0usize;
    for s in registry.sources() {
        if s.client_material() && !client_allowed {
            continue;
        }
        for id in keyword_in(s, question, max) {
            // Re-score against the whole question so scores compare across sources.
            let score = s
                .pieces()
                .iter()
                .find(|p| p.id() == id)
                .map(|p| {
                    let head = format!("{} {}", p.id(), p.description()).to_ascii_lowercase();
                    let body = p.body().to_ascii_lowercase();
                    q.iter()
                        .map(|w| {
                            (u64::from(head.contains(w.as_str())) * 3
                                + u64::from(body.contains(w.as_str())))
                                * weight(w)
                        })
                        .sum::<u64>()
                })
                .unwrap_or(0);
            all.push((score, order, id));
            order += 1;
        }
    }
    all.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    all.into_iter().take(max).map(|(_, _, id)| id).collect()
}

/// The answering model: the chat header's pick always wins; else the router's pick if it is one
/// of the allowed models; else the default.
pub fn choose_model(
    header_override: Option<&str>,
    router_model: Option<&str>,
    allowed: &[String],
    default: &str,
) -> String {
    if let Some(h) = header_override.map(str::trim).filter(|h| !h.is_empty()) {
        return h.to_string();
    }
    match router_model {
        Some(m) if allowed.iter().any(|a| a == m) => m.to_string(),
        _ => default.to_string(),
    }
}

/// The chat model picker's value for "let the router choose" (#1558). It is the picker's default:
/// a new chat uses the router unless the operator picks a model.
pub const ROUTER_CHOICE: &str = "router";

/// The label the picker shows for [`ROUTER_CHOICE`].
pub const ROUTER_CHOICE_LABEL: &str = "Router (picks a model per question)";

/// True when `picker` is the router choice (or blank, which also means no pick).
pub fn is_router_choice(picker: &str) -> bool {
    let p = picker.trim();
    p.is_empty() || p.eq_ignore_ascii_case(ROUTER_CHOICE)
}

/// What the picker shows: the operator's saved pick (the open project's Chat model role first,
/// then the app-level chat model) when there is a real one, else the router. A blank or "default"
/// saved value is no pick. A project that saved "router" chose the router, so the app-level model
/// is not looked at.
pub fn initial_picker_value(project_role: Option<&str>, app_model: Option<&str>) -> String {
    if project_role.is_some_and(|r| r.trim().eq_ignore_ascii_case(ROUTER_CHOICE)) {
        return ROUTER_CHOICE.to_string();
    }
    [project_role, app_model]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|m| !is_router_choice(m) && !m.eq_ignore_ascii_case("default"))
        .map_or_else(|| ROUTER_CHOICE.to_string(), str::to_string)
}

/// What one chat turn gets from the picker: the model used when the router names none, and
/// whether the operator's pick beats the router. The router choice sends `fallback` and is no
/// override, so the router decides; any other value is an explicit pick that always wins.
pub fn picker_to_choice(picker: &str, fallback: &str) -> (String, bool) {
    if is_router_choice(picker) {
        (fallback.to_string(), false)
    } else {
        (picker.trim().to_string(), true)
    }
}

/// How many follow-up fetch rounds the answering model gets.
pub const FOLLOWUP_FETCH_CAP: usize = 1;
/// How many pieces one follow-up may ask for.
pub const FOLLOWUP_MAX_PIECES: usize = 3;
const FOLLOWUP_OPEN: &str = "[[fetch:";

/// What the answering model asked for in a follow-up.
#[derive(Clone, Debug, PartialEq)]
pub struct Followup {
    pub piece_ids: Vec<String>,
}

/// Read `[[fetch: id, id]]` from an answer: known ids only, no repeats, at most
/// [`FOLLOWUP_MAX_PIECES`]. `None` when there is no marker or nothing known is named.
pub fn parse_followup(answer: &str, registry: &Registry) -> Option<Followup> {
    let start = answer.find(FOLLOWUP_OPEN)? + FOLLOWUP_OPEN.len();
    let end = answer[start..].find("]]")? + start;
    let mut ids: Vec<String> = Vec::new();
    for raw in answer[start..end].split(',') {
        let id = raw.trim().to_string();
        if !id.is_empty() && !ids.contains(&id) && id_is_known(registry, &id) {
            ids.push(id);
        }
    }
    ids.truncate(FOLLOWUP_MAX_PIECES);
    if ids.is_empty() {
        None
    } else {
        Some(Followup { piece_ids: ids })
    }
}

/// The answer without its follow-up marker.
pub fn strip_followup(answer: &str) -> String {
    match (answer.find(FOLLOWUP_OPEN), answer.find("]]")) {
        (Some(a), Some(b)) if b > a => format!("{}{}", &answer[..a], &answer[b + 2..]),
        _ => answer.to_string(),
    }
}

/// Tokens kept free for the "not included" note and the cut marker.
const NOTE_RESERVE_TOKENS: u64 = 120;

/// The result of assembling the system prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct Assembled {
    pub system: String,
    pub included: Vec<String>,
    pub dropped: Vec<String>,
}

/// Written after a piece that was cut to fit.
const CUT_MARKER: &str = "[cut here: too long for the budget]";

/// The note naming the dropped pieces, never longer than `room` tokens (#1538). It names ids in
/// order while they fit, then counts the rest, so hundreds of dropped pieces cannot push the
/// prompt past the budget. The reserve keeps `room` at or above the bare note in practice; if even
/// the bare note does not fit, the note is left out rather than break the budget.
fn dropped_note(dropped: &[String], room: u64) -> String {
    const HEAD: &str =
        "NOTE: these pieces were not included because the chat context budget is full: ";
    const TAIL: &str = ". Say so if the answer needs them.\n";
    let note_for = |named: usize| -> String {
        let mut list = dropped[..named].join(", ");
        let left = dropped.len() - named;
        if left > 0 {
            if !list.is_empty() {
                list.push_str(", ");
            }
            list.push_str(&format!("and {left} more"));
        }
        format!("{HEAD}{list}{TAIL}")
    };
    if estimate_tokens(&note_for(dropped.len())) <= room {
        return note_for(dropped.len());
    }
    if estimate_tokens(&note_for(0)) > room {
        return String::new();
    }
    // The note grows with the number of ids named, so the largest count that fits is found by
    // halving: fast even with thousands of dropped pieces.
    let (mut fits, mut too_big) = (0_usize, dropped.len());
    while too_big - fits > 1 {
        let mid = fits + (too_big - fits) / 2;
        if estimate_tokens(&note_for(mid)) <= room {
            fits = mid;
        } else {
            too_big = mid;
        }
    }
    note_for(fits)
}

/// Build the system prompt from the fixed instructions, the directory and fetched pieces, never
/// over `budget` estimated tokens. A piece that does not fit is dropped and named; a first piece
/// that alone is too large is cut to fit.
pub fn assemble(directory: &str, fixed: &str, pieces: &[FetchedPiece], budget: u64) -> Assembled {
    let mut system = format!("{fixed}\n\n{directory}\n");
    let mut included = Vec::new();
    let mut dropped = Vec::new();
    for p in pieces {
        let head = format!("=== {} ({}) ===\n", p.id(), p.description());
        let whole = format!("{head}{}\n", p.text());
        let used = estimate_tokens(&system);
        if used + estimate_tokens(&whole) <= budget.saturating_sub(NOTE_RESERVE_TOKENS) {
            system.push_str(&whole);
            included.push(p.id().to_string());
            continue;
        }
        // The cut marker is part of what is written, so its tokens come out of the room: without
        // that the cut piece overran the budget by the marker's size.
        let room = budget
            .saturating_sub(NOTE_RESERVE_TOKENS)
            .saturating_sub(used + estimate_tokens(&head) + estimate_tokens(CUT_MARKER) + 1);
        if included.is_empty() && room > 200 {
            let max_bytes = usize::try_from(room * 4)
                .unwrap_or(usize::MAX)
                .min(p.text().len());
            let mut cut = max_bytes;
            while !p.text().is_char_boundary(cut) {
                cut -= 1;
            }
            system.push_str(&format!("{head}{}\n{CUT_MARKER}\n", &p.text()[..cut]));
            included.push(p.id().to_string());
        } else {
            dropped.push(p.id().to_string());
        }
    }
    if !dropped.is_empty() {
        system.push_str(&dropped_note(
            &dropped,
            budget.saturating_sub(estimate_tokens(&system)),
        ));
    }
    Assembled {
        system,
        included,
        dropped,
    }
}
