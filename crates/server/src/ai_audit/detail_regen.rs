//! Rank 4 (`terse_output`): the full `detail` of a finding, written once for the findings that
//! survive the first merge, after a scan that only asked for a one-sentence one.
//!
//! # Where this runs, and why there
//!
//! In `audit_repo`, between `collapse_identical` and `verify_findings` (calibration). That is the
//! earliest point at which "the findings that survive" is known, and the latest point at which
//! every consumer that decides something from the free text can still be handed the full text:
//!
//! | consumer | runs | on |
//! |---|---|---|
//! | `collapse_identical` (exact `(path, line)` merge, `primary_rank`) | before | short: it reads path, line, snippet, rule id, severity, never `detail` |
//! | calibration prompt, `apply_verdicts` precondition check, D5 floor, D6 ceiling | after | full: verdicts are judged from the explanation |
//! | `group_semantic` (`same_cause_signal`: prose overlap, object veto) | after | full: the signals are lexical overlap and named objects in the prose |
//! | `fix_evidence_blob` (the fix self-check's grounding set) | after | full: a fix may name anything the explanation names |
//!
//! The reasons and the tests that pin each row are in `docs/TECHNICAL.md`, "Terse scan output".
//!
//! # The reply is not trusted
//!
//! The regenerated text feeds severity decisions, so a reply is accepted per finding, and only
//! when it passes the checks of [`accept_entry`]. It is addressed by an opaque id alone, one of
//! the batch's (a reply numbered from 1, or reordered, cannot land on a neighbour), and echoes
//! nothing Camerata already knows: the finding's path and line are attached from the finding. It
//! must keep every path or identifier the short statement named; it must not add
//! an exploit precondition that neither the statement nor the code shown makes (the same phrase
//! list calibration's raise-block uses, [`mentions_exploit_precondition`]); and a borderline
//! statement stays borderline. An entry that fails is simply not written, exactly like one the
//! model left out.
//!
//! # One attempt, then a flag
//!
//! The checks of [`accept_entry`] judge wording, and a reviewer reads every row, so a reply that
//! fails one gets exactly ONE re-ask (with the check's feedback line). If the second reply fails
//! too, the better of the two ships and the failure is recorded on the row as a review flag
//! (`precondition_added`, `unverified_name:<token>`; see [`crate::review_flags`]). A reply that
//! adds an exploit precondition is never the text that ships (it would silently stop
//! calibration raising a severity on a claim nobody made): when no reply is free of one, the
//! scan's own statement plus the checked fix direction ships. Never a third round for wording,
//! never a held run.
//!
//! # Never short, never dropped
//!
//! A finding the regeneration could not rewrite for a reason that is not wording (the call
//! failed, the spend limit stopped the stage, the model left it out) stays in the result with its
//! short detail and a visible [`DETAIL_INCOMPLETE_MARKER`], and the run reports a `FailedPass`,
//! the same path every other degraded stage uses. So the export can hold a short detail only with
//! the marker beside it.

use super::stage_batch::{
    mode_and_api, resume_held, run_stage, HeldReply, HeldRows, ItemReject, MemberState, StageCtx,
    StageItems, StageRoute, StageSettings,
};
use super::*;
use crate::checkpoint::BatchMember;
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::stage_telemetry::DetailRejections;

/// The marker appended to a finding whose full detail could not be written. Two words on
/// purpose: it reaches `description_overlap_score`, and a longer marker shared by two failed
/// findings would raise their prose overlap and could fuse them.
pub(crate) const DETAIL_INCOMPLETE_MARKER: &str = "[detail incomplete]";

// How many findings one regeneration call covers is `camerata_ui_core::scan::REGEN_BATCH_SIZE`
// (batched, not one call per finding: see "Cost arithmetic" in `docs/TECHNICAL.md` and
// `batching_beats_one_call_per_finding`); the rounds' sizes come from `regen_round_batch_size`.

/// Lines of code either side of the finding the regeneration shows. Smaller than the fix prompt's
/// 8: this call is paid for on every survivor, and the window is its main input.
const DETAIL_CONTEXT_RADIUS: usize = 6;

/// Lines either side of the first occurrence of a token the statement names in ANOTHER place
/// (a flag defined in a different file, a helper whose body decides the case).
const EXCERPT_RADIUS: usize = 3;

/// The most excerpt lines one finding gets from the files its statement names.
const EXCERPT_LINE_BUDGET: usize = 20;

/// The most tokens of one statement that are looked up in the file set.
const MAX_LOOKUP_TOKENS: usize = 6;

/// Attempts per finding: the first, a repeat in half-size batches for what the first left out,
/// failed a check on, or lost to a cut-off reply, and a last round of one finding to a call for
/// any straggler. Each call still passes the spend-limit check.
const DETAIL_ROUNDS: usize = camerata_ui_core::scan::REGEN_ROUNDS;

/// The batch size of round `round` (0-based): the full batch, half of it, then one at a time.
fn round_batch_size(round: usize) -> usize {
    camerata_ui_core::scan::regen_round_batch_size(round)
}

/// The system prompt of the regeneration call.
pub(crate) fn detail_regen_system_prompt() -> String {
    r#"You write the full explanation for audit findings that were reported in one short sentence. A human architect reads it to decide what to do, so it must be specific to the code shown.

Each finding below starts with an opaque id in square brackets, then its rule and severity; its location and evidence follow inside its delimited block, starting with the line `Location: path:line`. For each finding write two fields, two to four sentences in all: `why`, saying why THIS code is a problem (what is wrong, and nothing about the fix), and `fix_direction`, saying in a sentence or two which way the fix goes. The two are joined into the explanation the architect reads.

Rules, every finding:
- Keep every fact the short statement already makes. Never contradict it. Each finding's block has a `Names to keep:` line: the exact names (files, symbols, flags) your explanation must contain, spelled as listed. An explanation missing one of them is discarded; no other name is required, so write everything else in your own words.
- Ground the rest in the evidence given for that finding (its rule, snippet, the surrounding code and the excerpts from the files it names). NEVER state a fact about code you were not shown.
- Do not add conditions the statement does not make. In `why`, do not write that exploiting it requires, depends on, is contingent on, assumes, or needs an attacker to do something unless the statement or the code shown says so; the rule is about exploitation (who must be logged in, what must be enabled, what an attacker must do), and saying in ordinary terms what a value or behaviour depends on is fine. `fix_direction` may say what the fix needs (a `to authenticated` clause, a confirmed default); that is not a condition on the problem.
- If the statement says the case is borderline, start `why` with "Borderline:", keep saying so, and say what would settle it.
- A name the statement joins with a slash or a dot (created_by/modified_by, audit_log.action) is listed as its separate parts when a part is itself a name (snake_case or camelCase): write each listed part. A plain member access such as supabase.from is listed whole and stays as written.
- Do not repeat the statement word for word and do not restate the rule's text.
- Say WHAT is wrong and the DIRECTION of the fix. Do not mention Camerata, a scanner, the audit or any detection mechanism.
- NEVER repeat a credential value, not even partly. Name the variable and the line instead.

Return ONLY JSON, no prose:
{"details":{"<the finding's id, copied exactly>":{"why":"...","fix_direction":"..."}}}
One entry for EVERY finding, keyed by its id alone: its location is already known, do not repeat it. A finding with no entry is asked about again; an entry whose key is not one of the findings' ids is discarded."#
        .to_string()
        + crate::client_wording::WORDING_PARAGRAPH
        + crate::onboard::redact::MODEL_REDACTION_NOTICE
}

/// The one-line statement at the front of `Finding::detail`: the part [`parse_ai_findings`]
/// wrote from the model's `title`, before the first [`HEADLINE_SEP`] (the parser keeps the title
/// free of one, so the first is the boundary). A text with no separator is a title on its own
/// (or, rarely, a detail with no title); either way the whole text is kept as the headline so
/// nothing the scan said is lost.
fn headline_of(detail: &str) -> &str {
    detail
        .split_once(HEADLINE_SEP)
        .map_or(detail, |(headline, _)| headline)
}

/// The scan's own explanation: everything after the headline (the whole text when there is none).
fn short_statement_of(detail: &str) -> &str {
    detail
        .split_once(HEADLINE_SEP)
        .map_or(detail, |(_, short)| short)
}

/// The detail a regenerated explanation produces: the finding's headline, then the explanation.
fn compose_detail(old_detail: &str, full: &str) -> String {
    let headline = headline_of(old_detail).trim();
    if headline.is_empty() {
        full.to_string()
    } else {
        format!("{headline}{HEADLINE_SEP}{full}")
    }
}

/// Put the visible incomplete marker on a finding that kept its short detail. Idempotent.
pub(crate) fn mark_detail_incomplete(f: &mut Finding) {
    if f.detail.contains(DETAIL_INCOMPLETE_MARKER) {
        return;
    }
    if f.detail.trim().is_empty() {
        f.detail = DETAIL_INCOMPLETE_MARKER.to_string();
    } else {
        f.detail = format!("{} {DETAIL_INCOMPLETE_MARKER}", f.detail.trim_end());
    }
}

// ── tokens a statement names ────────────────────────────────────────────────────────────────

/// The kinds of token a statement can name that the regenerated text must keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NamedToken {
    pub text: String,
    /// A file path or file name (`src/config.rs`, `webhook.rs`), as opposed to a symbol.
    pub is_path: bool,
    /// For a compound token (`audit_log.action`, `getAuthenticatorAssuranceLevel/aal2`): its
    /// parts of three or more characters, each of which the text must contain. Empty for a path
    /// or a single symbol, which the text must contain whole.
    pub parts: Vec<String>,
}

/// Strip the punctuation a token picks up from the sentence around it.
fn trim_token(raw: &str) -> &str {
    raw.trim_matches(|c: char| {
        matches!(
            c,
            '`' | '"'
                | '\''
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | ','
                | ';'
                | ':'
                | '.'
                | '!'
                | '?'
        )
    })
}

/// `name.ext` with a plausible extension: a stem of two or more characters, an extension of one
/// to five alphanumerics starting with a letter (`config.rs`, `app.tsx`; not `e.g`, not `3.5`).
fn looks_like_file_name(token: &str) -> bool {
    let Some((stem, ext)) = token.rsplit_once('.') else {
        return false;
    };
    stem.chars().count() >= 2
        && (1..=5).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && ext.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '.'))
}

/// Extensions that make a `name.ext` token a file name (`seed.sql`, `actions.ts`) rather than a
/// member access (`supabase.from`, `audit_log.action`), unless the token resolves in the file set.
const KNOWN_FILE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "json", "sql", "md", "yml", "yaml", "toml", "py",
    "rb", "go", "java", "kt", "cs", "css", "scss", "html", "sh", "lock", "txt", "conf", "cfg",
    "ini", "xml", "env", "local", "example", "svg", "vue", "php", "swift", "c", "h", "cpp", "hpp",
    "proto", "graphql", "tf", "csv", "gradle", "lua", "dart", "ex", "exs", "mdx",
];

/// Whether `token`'s last extension is one of [`KNOWN_FILE_EXTENSIONS`].
fn has_known_extension(token: &str) -> bool {
    token
        .rsplit_once('.')
        .is_some_and(|(_, ext)| KNOWN_FILE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Whether `token` names a file in `files`, or a directory holding one: exact, a trailing part of
/// a path, or a path leading to it.
fn resolves_in_files(files: &[(String, String)], token: &str) -> bool {
    let token = token.trim_start_matches("./").trim_end_matches('/');
    if token.is_empty() {
        return false;
    }
    files.iter().any(|(p, _)| {
        p == token
            || p.ends_with(&format!("/{token}"))
            || token.ends_with(&format!("/{p}"))
            || p.starts_with(&format!("{token}/"))
            || p.contains(&format!("/{token}/"))
    })
}

/// `WebhookPayload`, `parseURL`: a lowercase letter followed later by an uppercase one, in a
/// token long enough to be an identifier rather than a word.
fn looks_like_camel_case(token: &str) -> bool {
    token.chars().count() >= 4
        && token.chars().all(|c| c.is_alphanumeric())
        && token
            .chars()
            .zip(token.chars().skip(1))
            .any(|(a, b)| a.is_lowercase() && b.is_uppercase())
}

/// An identifier-shaped word: `snake_case` or `camelCase`.
fn looks_like_symbol_word(part: &str) -> bool {
    part.contains('_') || looks_like_camel_case(part)
}

/// Every path-like or identifier-like token of `text`, in order of appearance, without repeats.
///
/// * A path is a token with a known file extension (`src/config.rs`, `seed.sql`), a slash token
///   with such a part, or a token that resolves in `files` (a file, or a directory holding one).
///   A slash-joined pair of plain words (`collisions/overwrites`) is prose, not a path.
/// * A compound token (`audit_log.action`, `created_by/modified_by`, `Supabase/PostgREST`) that
///   is not a path and has a symbol-shaped part is kept as its parts: the text must contain each
///   part of three or more characters, not the spelling that joined them.
/// * A dotted token of plain words (`supabase.from`, `req.json`) is a member access, one symbol
///   the text must contain whole: split, its parts ("from", "json") are words every text has.
/// * Otherwise a token containing `::`, `_` or CamelCase is a symbol the text must contain whole.
pub(super) fn named_tokens(text: &str, files: &[(String, String)]) -> Vec<NamedToken> {
    let mut out: Vec<NamedToken> = Vec::new();
    for raw in text.split_whitespace() {
        let token = trim_token(raw);
        if token.is_empty() {
            continue;
        }
        let file_shaped = looks_like_file_name(token);
        let is_path = (file_shaped
            && (has_known_extension(token) || resolves_in_files(files, token)))
            || (token.contains('/')
                && (token
                    .split('/')
                    .any(|part| looks_like_file_name(part) && has_known_extension(part))
                    || resolves_in_files(files, token)));
        let mut parts: Vec<String> = Vec::new();
        let is_symbol = if is_path {
            false
        } else if token.contains("::") {
            true
        } else if token.contains('/') || file_shaped || token.contains('.') {
            let pieces: Vec<&str> = token
                .split(['/', '.'])
                .filter(|p| p.chars().count() >= 3)
                .collect();
            if pieces.iter().any(|p| looks_like_symbol_word(p)) {
                // `audit_log.action`, `created_by/modified_by`, `Supabase/PostgREST`: a name
                // that joins names; each part is asked for.
                parts = pieces.iter().map(|p| (*p).to_string()).collect();
                true
            } else if token.contains('/') {
                // `collisions/overwrites`, `event/log`: plain words joined by a slash, prose.
                false
            } else {
                // `supabase.from`, `req.json`, `error.message`: a member access of plain words
                // is ONE symbol, asked for whole; split, its parts are words every text has.
                // `e.g`/`i.e` are not file-shaped and so not symbols.
                file_shaped
            }
        } else {
            token.contains('_') || looks_like_camel_case(token)
        };
        if !(is_path || is_symbol) {
            continue;
        }
        if out.iter().any(|t| t.text == token) {
            continue;
        }
        out.push(NamedToken {
            text: token.to_string(),
            is_path,
            parts,
        });
    }
    out
}

// ── the evidence a finding is regenerated from ──────────────────────────────────────────────

/// The file whose path is `token` (exact, or `token` is a trailing path of it, or it is a
/// trailing path of `token`).
fn file_named<'a>(files: &'a [(String, String)], token: &str) -> Option<&'a (String, String)> {
    let token = token.trim_start_matches("./");
    files.iter().find(|(p, _)| p == token).or_else(|| {
        files
            .iter()
            .find(|(p, _)| p.ends_with(&format!("/{token}")) || token.ends_with(&format!("/{p}")))
    })
}

/// The 1-based line of the first occurrence of `symbol` in `content`.
fn first_line_with(content: &str, symbol: &str) -> Option<usize> {
    content
        .lines()
        .position(|l| l.contains(symbol))
        .map(|i| i + 1)
}

/// `radius` lines either side of `line` (1-based) of `content`, numbered, as
/// `(first_line, last_line, text)`.
fn numbered_excerpt(content: &str, line: usize, radius: usize) -> (usize, usize, String) {
    let lines: Vec<&str> = content.lines().collect();
    let idx = line.saturating_sub(1).min(lines.len().saturating_sub(1));
    let start = idx.saturating_sub(radius);
    let end = (idx + radius + 1).min(lines.len());
    let text: String = lines[start..end]
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{}: {l}\n", start + i + 1))
        .collect();
    (start + 1, end, text)
}

/// Add a file's repo-map line to `lines` once.
fn push_map_line(lines: &mut Vec<String>, path: &str, content: &str) {
    let line = repo_map_line(path, content);
    if !lines.contains(&line) {
        lines.push(line);
    }
}

/// Excerpts from the OTHER files a finding's headline and statement name: for each path token the
/// file's repo-map line, and for each symbol token the first place it occurs (the files the
/// statement names first, then the rest) with a few lines around it. At most
/// [`EXCERPT_LINE_BUDGET`] lines, and never a place the finding's own window already shows.
/// Empty when the statement names nothing that resolves. This is what keeps a cross-file
/// finding (a flag set in one file, trusted in another) explainable on an incremental run,
/// where the file it names is not among the files scanned.
fn named_file_excerpts(f: &Finding, files: &[(String, String)]) -> String {
    let tokens = named_tokens(&f.detail, files);
    let named_files: Vec<&(String, String)> = tokens
        .iter()
        .filter(|t| t.is_path)
        .filter_map(|t| file_named(files, &t.text))
        .collect();
    let mut shown: Vec<(String, usize, usize)> = Vec::new();
    let mut body = String::new();
    let mut map_lines: Vec<String> = Vec::new();
    let mut budget = EXCERPT_LINE_BUDGET;
    for (path, content) in &named_files {
        push_map_line(&mut map_lines, path, content);
    }
    for token in tokens.iter().filter(|t| !t.is_path).take(MAX_LOOKUP_TOKENS) {
        if budget == 0 {
            break;
        }
        let hit = named_files
            .iter()
            .copied()
            .chain(files.iter())
            .find_map(|(p, c)| first_line_with(c, &token.text).map(|l| (p, c, l)));
        let Some((path, content, line)) = hit else {
            continue;
        };
        // The finding's own window already shows this place.
        if *path == f.path && line.abs_diff(f.line) <= DETAIL_CONTEXT_RADIUS {
            continue;
        }
        let (first, last, text) = numbered_excerpt(content, line, EXCERPT_RADIUS);
        if shown
            .iter()
            .any(|(p, a, b)| p == path && first <= *b && last >= *a)
        {
            continue;
        }
        let n = last + 1 - first;
        if n > budget {
            break;
        }
        budget -= n;
        push_map_line(&mut map_lines, path, content);
        shown.push((path.clone(), first, last));
        body.push_str(&format!("{path}:\n{text}"));
    }
    // A named file with no symbol excerpt still shows its first lines, within the budget.
    for (path, content) in &named_files {
        if budget < 4 || shown.iter().any(|(p, _, _)| p == path) {
            continue;
        }
        let (first, last, text) = numbered_excerpt(content, 1, EXCERPT_RADIUS);
        let n = last + 1 - first;
        if n > budget {
            continue;
        }
        budget -= n;
        shown.push((path.clone(), first, last));
        body.push_str(&format!("{path}:\n{text}"));
    }
    if body.is_empty() && map_lines.is_empty() {
        return String::new();
    }
    format!(
        "Files the statement names (repo map, then excerpts):\n{}{body}",
        map_lines.concat()
    )
}

/// One finding's prompt block, and the text of the code it shows (the evidence an exploit
/// precondition must be found in to be allowed).
struct Block {
    prompt: String,
    code_shown: String,
}

fn build_block(
    id: &str,
    f: &Finding,
    files: &[(String, String)],
    directives: &std::collections::HashMap<String, String>,
    nonce: &crate::prompt_frame::FrameNonce,
    prior_rejection: Option<&str>,
) -> Block {
    let mut prompt = format!("[{id}] rule {} — severity {}\n", f.rule_id, f.severity);
    if let Some(directive) = directives.get(&f.rule_id.to_ascii_uppercase()) {
        prompt.push_str(&format!(
            "Rule: {}\n",
            camerata_secrets::redact_str(directive)
        ));
    }
    // Everything that derives from the client's files (location, the short statement the scan
    // wrote from them, quoted code, captured names, the windows and excerpts) sits in one frame.
    let mut evidence = format!("Location: {}:{}\n", f.path, f.line);
    evidence.push_str(&format!(
        "Short statement: {}\n",
        camerata_secrets::redact_str(&f.detail)
    ));
    if !f.snippet.is_empty() {
        evidence.push_str(&format!(
            "Code: {}\n",
            camerata_secrets::redact_str(&f.snippet)
        ));
    }
    // The names the check requires the explanation to keep, printed so the model is told what is
    // checked ([`names_to_keep`] is also what the check reads).
    let keep = names_to_keep(f, files);
    if !keep.is_empty() {
        evidence.push_str(&format!(
            "Names to keep: {}\n",
            keep.iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    evidence.push_str(&captured_objects_line(f));
    let mut code_shown = f.snippet.clone();
    let window = fix_context_window(files, &f.path, f.line, DETAIL_CONTEXT_RADIUS);
    if !window.is_empty() {
        evidence.push_str(&format!("Surrounding code:\n{window}"));
        code_shown.push('\n');
        code_shown.push_str(&window);
    }
    let excerpts = named_file_excerpts(f, files);
    if !excerpts.is_empty() {
        evidence.push_str(&excerpts);
        code_shown.push('\n');
        code_shown.push_str(&excerpts);
    }
    prompt.push_str(&crate::prompt_frame::frame_untrusted(
        nonce,
        &format!("finding {id}"),
        &evidence,
    ));
    // A retry is not the same prompt again: the finding's block says why the last answer was
    // turned down (model-agnostic wording; the reason is Camerata's own check, secrets redacted).
    // Round one has no prior answer, so its prompt is unchanged.
    if let Some(reason) = prior_rejection {
        prompt.push_str(&format!(
            "Your previous answer was turned down because: {}.\n",
            camerata_secrets::redact_str(reason.trim().trim_end_matches('.'))
        ));
    }
    prompt.push('\n');
    Block { prompt, code_shown }
}

// ── the reply ───────────────────────────────────────────────────────────────────────────────

/// One entry of the reply, before any check. Addressed by the opaque id alone: Camerata knows the
/// finding's path and line, so a model that still echoes them (a reply from a backend that never
/// saw the schema) has them ignored.
///
/// The reply splits the explanation from the fix direction (`why`, `fix_direction`); `detail` is
/// the two joined with a space, the text that is written, so a client reads exactly what a single
/// `detail` field of the same words would have said. `why` is `Some` when the reply split them:
/// the exploit-precondition check reads that part alone. A reply that gave one `detail` field (a
/// backend that never saw the schema) has `why: None` and is read as it always was, by sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub id: String,
    pub detail: String,
    pub why: Option<String>,
}

/// A reply read entry by entry: the usable entries, and how many array members were not one
/// (no id, or no text).
#[derive(Debug, Default)]
pub(super) struct ParsedReply {
    pub entries: Vec<Entry>,
    pub unusable: usize,
}

fn entry_of(value: &serde_json::Value) -> Option<Entry> {
    let id = value["id"].as_str()?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    // Prose the model wrote reaches the client, so it is rewritten as it is read: no em dash, no
    // en dash, no multiplication sign.
    let field = |name: &str| {
        crate::client_text::plain(value[name].as_str().map(str::trim).unwrap_or_default())
            .into_owned()
    };
    let (why, direction) = (field("why"), field("fix_direction"));
    if !why.is_empty() {
        let detail = if direction.is_empty() {
            why.clone()
        } else {
            format!("{why} {direction}")
        };
        return Some(Entry {
            id,
            detail,
            why: Some(why),
        });
    }
    // One `detail` field, or a fix direction with no explanation: read as the single text it is.
    let single = field("detail");
    let detail = if single.is_empty() { direction } else { single };
    if detail.is_empty() {
        return None;
    }
    Some(Entry {
        id,
        detail,
        why: None,
    })
}

/// Entries keyed by finding id (`{"<id>":{"why","fix_direction"}}`) as the array entries
/// `entry_of` reads: the key becomes the `id`. A keyed value that is not an object has no text,
/// so it reads as an entry with an id only and is counted unusable.
fn keyed_entries(pairs: Vec<(String, serde_json::Value)>) -> Vec<serde_json::Value> {
    pairs
        .into_iter()
        .map(|(id, value)| match value {
            serde_json::Value::Object(mut map) => {
                map.insert("id".to_string(), serde_json::Value::String(id));
                serde_json::Value::Object(map)
            }
            _ => serde_json::json!({ "id": id }),
        })
        .collect()
}

/// Parse `{"details":{"<id>":{"why","fix_direction"}}}` (or the array `{"details":[{"id","why","fix_direction"}]}`` (or the single `detail` field a backend that
/// never saw the schema may still send). Malformed output, a missing array or an
/// entry without an id or text yields nothing for it; the caller treats a missing entry as "not
/// written", never as an empty explanation.
///
/// A reply `cut_off` at the output limit is read one entry at a time with the scan's salvage
/// walker ([`complete_array_objects`]): every complete, well-formed entry is kept, the unfinished
/// last one and anything after it are not guessed at.
pub(super) fn parse_detail_reply(raw: &str, cut_off: bool) -> ParsedReply {
    let values: Vec<serde_json::Value> = if cut_off {
        let array: Vec<serde_json::Value> = complete_array_objects(raw, "details")
            .into_iter()
            .filter_map(|o| serde_json::from_str(o).ok())
            .collect();
        if array.is_empty() {
            keyed_entries(
                complete_keyed_objects(raw, "details")
                    .into_iter()
                    .filter_map(|(id, o)| serde_json::from_str(o).ok().map(|v| (id, v)))
                    .collect(),
            )
        } else {
            array
        }
    } else {
        let Some(json) = extract_json_object(raw) else {
            return ParsedReply::default();
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return ParsedReply::default();
        };
        match &v["details"] {
            serde_json::Value::Array(arr) => arr.clone(),
            // The shape the schema produces: one property per finding id.
            serde_json::Value::Object(map) => keyed_entries(
                map.iter()
                    .map(|(id, value)| (id.clone(), value.clone()))
                    .collect(),
            ),
            _ => return ParsedReply::default(),
        }
    };
    let mut out = ParsedReply::default();
    for value in &values {
        match entry_of(value) {
            Some(e) => out.entries.push(e),
            None => out.unusable += 1,
        }
    }
    out
}

/// Why a reply entry was not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Reject {
    /// A path or identifier the statement named is missing from the text.
    DropsNamedToken(String),
    /// The text makes an exploit precondition that neither the statement nor the code shown makes.
    InventedPrecondition,
    /// The text uses a word of the framework wording contract's list 1 (#1111).
    ClaimWord(String),
}

impl Reject {
    /// The review flag this failure leaves on a row that ships despite it.
    pub(super) fn flag(&self) -> String {
        match self {
            Self::DropsNamedToken(token) => {
                format!("{}:{token}", crate::review_flags::UNVERIFIED_NAME)
            }
            Self::InventedPrecondition => crate::review_flags::PRECONDITION_ADDED.to_string(),
            Self::ClaimWord(word) => format!("{}:{word}", crate::review_flags::CLAIM_WORD),
        }
    }

    /// The reason in words, for the saved reply and the failure report.
    pub(super) fn reason(&self) -> String {
        match self {
            Self::DropsNamedToken(token) => {
                format!("dropped `{token}`, which the one-sentence statement named")
            }
            Self::InventedPrecondition => {
                "added an exploit precondition that neither the statement nor the code shown makes"
                    .to_string()
            }
            Self::ClaimWord(word) => {
                format!("used the word `{word}`, which a client document never carries")
            }
        }
    }
}

/// Whether a statement is marked borderline (`Borderline: ...`, any case).
fn is_borderline(statement: &str) -> bool {
    statement
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("borderline:")
}

/// Words that put a sentence about how the problem is EXPLOITED, which the precondition check
/// always reads, whatever else the sentence says.
const EXPLOIT_WORDS: &[&str] = &["exploit", "attack", "abus", "adversar", "malicious"];

/// Leading words of a fix-direction sentence ("Replace the policy with ...", "To fix this, ...",
/// "The fix is ..."): what the sentence tells the reader to DO, not how the problem is exploited.
const FIX_DIRECTION_LEADS: &[&str] = &[
    "fix",
    "fixing",
    "to fix",
    "the fix",
    "a fix",
    "to address",
    "to resolve",
    "to close",
    "to remedy",
    "remediation",
    "replace",
    "add",
    "move",
    "change",
    "use",
    "wrap",
    "remove",
    "set",
    "enable",
    "restrict",
    "validate",
    "verify",
    "switch",
    "update",
    "rotate",
    "store",
    "keep",
    "limit",
    "scope",
    "check",
    "ensure",
    "make",
    "put",
    "pass",
    "call",
    "apply",
    "configure",
    "rename",
    "split",
    "extract",
    "require",
    "drop",
    "delete",
    "gate",
    "guard",
    "sanitize",
    "escape",
    "hash",
    "encode",
    "reject",
    "deny",
    "constrain",
    "tighten",
    "harden",
    "mask",
    "redact",
    "bind",
    "pin",
    "load",
    "write",
    "read",
    "return",
    "create",
];

/// Words and phrases that put a precondition sentence about EXPLOITING the problem: who must be
/// logged in or hold what, what must be enabled, what the attacker must do, or the same told
/// from the other side (the attack, the victim, a forged or stolen credential, a compromised
/// account). A "depends on" with none of them ("depends on the runtime's locale") is an
/// ordinary explanation, not a condition on whether the problem can be exploited. Word stems,
/// matched as substrings of the lowercased sentence ("attack" covers "attacker").
const EXPLOIT_CONTEXT: &[&str] = &[
    "attack",
    "adversar",
    "malicious",
    "exploit",
    "abus",
    "victim",
    "forged",
    "forging",
    "stolen",
    "steal",
    "compromis",
    "hijack",
    "spoof",
    "logged in",
    "logged-in",
    "signed in",
    "signed-in",
    "authenticated",
    "valid session",
    "valid token",
    "valid credential",
    "session cookie",
    "privileged",
    "the caller",
    "a caller",
    "any user",
    "a user",
    "an admin",
    "enabled",
    "turned on",
];

/// Whether the explanation (`why`) makes an EXPLOIT precondition: a sentence that carries one of
/// [`EXPLOIT_PRECONDITION_PHRASES`] ("requires", "depends on", "only if", "assuming", ...) and is
/// about who must be logged in, what must be enabled or what an attacker must do
/// ([`EXPLOIT_CONTEXT`]). The shared predicate calibration's raise-block uses
/// ([`mentions_exploit_precondition`]) fires on the bare phrase anywhere, which turned down
/// "depends on the runtime's locale" and "requires confirming the defaults" as invented
/// conditions; this one is for the acceptance of a regenerated explanation only, and the text
/// that is written still goes through calibration's own guard, which is unchanged.
pub(super) fn why_makes_exploit_precondition(why: &str) -> bool {
    sentences(why).into_iter().any(|sentence| {
        let lower = sentence.to_ascii_lowercase();
        let phrase = contains_non_negated_requires(&lower)
            || EXPLOIT_PRECONDITION_PHRASES
                .iter()
                .filter(|p| **p != "requires ")
                .any(|p| lower.contains(*p));
        phrase && EXPLOIT_CONTEXT.iter().any(|c| lower.contains(c))
    })
}

/// The sentences of `text`, split at a full stop, `!` or `?` followed by white space, and at a
/// line break.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let end_of_sentence = match b {
            b'\n' => true,
            b'.' | b'!' | b'?' => bytes.get(i + 1).is_none_or(u8::is_ascii_whitespace),
            _ => false,
        };
        if end_of_sentence {
            let s = text[start..=i].trim();
            if !s.is_empty() {
                out.push(s);
            }
            start = i + 1;
        }
    }
    let rest = text[start..].trim();
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

/// Whether `sentence` opens with one of [`FIX_DIRECTION_LEADS`] as a whole word (phrase).
fn is_fix_direction(sentence: &str) -> bool {
    let lower = sentence.trim_start().to_ascii_lowercase();
    FIX_DIRECTION_LEADS.iter().any(|lead| {
        lower.strip_prefix(lead).is_some_and(|rest| {
            rest.chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
        })
    })
}

/// `text` with a "requires" removed when its object is a backticked code construct ("the
/// policy requires a `to authenticated` clause"): that is what the CODE needs, not a condition
/// on exploiting it.
fn without_code_requirements(sentence: &str) -> String {
    let re = regex::Regex::new(r"(?i)\brequires\s+(?:(?:a|an|the|its|that)\s+)?`[^`]*`")
        .expect("static regex");
    re.replace_all(sentence, "").into_owned()
}

/// The shortest "requires" object that can count as restated from the code shown.
const MIN_RESTATED_OBJECT_CHARS: usize = 6;

/// Whether a "requires" object is an expression rather than a bare word: more than one word, or
/// holding a character that is not a letter, digit or underscore (`auth.role() = 'x'`). A bare
/// word that is itself an exploit-context word ("authenticated") says nothing about the code
/// just because the word occurs in it.
fn is_expression(object: &str) -> bool {
    object.split_whitespace().count() > 1
        || object
            .chars()
            .any(|c| !c.is_ascii_alphanumeric() && c != '_')
}

/// `sentence` with every "requires <object>" removed whose object is the code's own condition,
/// restated: the object (the rest of the clause, up to a comma or "so") appears verbatim in
/// `code_shown`, the code and excerpts the model was given. "messages_select only requires
/// auth.role() = 'authenticated', so any signed-in user can read ..." says what the policy in
/// the code shown says; it is a description of the code, not a condition on exploiting it. A
/// requirement that is not in the code shown is left in place and read as before. An object
/// shorter than [`MIN_RESTATED_OBJECT_CHARS`] proves nothing (it occurs in any code) and never
/// counts as restated.
fn without_restated_requirements(sentence: &str, code_shown: &str) -> String {
    if code_shown.is_empty() {
        return sentence.to_string();
    }
    let re = regex::Regex::new(r"(?i)\brequires\s+([^,]*?)(,|\s+so\b|$)").expect("static regex");
    re.replace_all(sentence, |caps: &regex::Captures| {
        let object = caps[1]
            .trim()
            .trim_end_matches(['.', ';', ':', '!', '?'])
            .trim();
        let bare = object.trim_matches(['`', '\'', '"']);
        let restated = [object, bare].iter().any(|o| {
            o.chars().count() >= MIN_RESTATED_OBJECT_CHARS
                && is_expression(o)
                && code_shown.contains(*o)
        });
        if restated {
            caps[2].to_string()
        } else {
            caps[0].to_string()
        }
    })
    .into_owned()
}

/// The part of one sentence the exploit-precondition check reads: a "requires" the code shown
/// itself makes is removed ([`without_restated_requirements`]), and, in a sentence that says
/// nothing about exploiting the problem, so is a "requires" whose object is a backticked code
/// construct ([`without_code_requirements`]).
fn sentence_scope(sentence: &str, code_shown: &str, about_exploitation: bool) -> String {
    let restated = without_restated_requirements(sentence, code_shown);
    if about_exploitation {
        restated
    } else {
        without_code_requirements(&restated)
    }
}

fn is_about_exploitation(sentence: &str) -> bool {
    let lower = sentence.to_ascii_lowercase();
    EXPLOIT_WORDS.iter().any(|w| lower.contains(w))
}

/// The part of the `why` field the exploit-precondition check reads: every sentence, with the
/// requirements the code shown makes itself removed ([`sentence_scope`]).
pub(super) fn why_scope(why: &str, code_shown: &str) -> String {
    sentences(why)
        .into_iter()
        .map(|s| sentence_scope(s, code_shown, is_about_exploitation(s)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The part of a regenerated text the exploit-precondition check reads: the explanation, not the
/// fix direction. A sentence is left out when it opens with a fix verb ("Replace ...", "To fix
/// this, ...") and says nothing about exploiting the problem; a "requires" whose object is a
/// backticked code construct is not counted, in a sentence that says nothing about exploiting
/// it either, and a "requires" whose object the code shown makes itself is not counted anywhere
/// ([`without_restated_requirements`]). Every other sentence is read in full, so "exploitation
/// requires a valid session" is still a precondition wherever it stands.
pub(super) fn precondition_scope(text: &str, code_shown: &str) -> String {
    let mut kept: Vec<String> = Vec::new();
    for sentence in sentences(text) {
        let about_exploitation = is_about_exploitation(sentence);
        if !about_exploitation && is_fix_direction(sentence) {
            continue;
        }
        kept.push(sentence_scope(sentence, code_shown, about_exploitation));
    }
    kept.join(" ")
}

/// The names a finding's regenerated explanation must contain: every path or identifier its
/// one-sentence statement names (after the secret redaction both sides go through), a compound
/// name (`audit_log.action`, `created_by/modified_by`) as its parts. ONE function for the prompt
/// (each block lists these under `Names to keep:`) and for the check ([`accept_entry`]), so the
/// model is told exactly what is checked.
pub(super) fn names_to_keep(f: &Finding, files: &[(String, String)]) -> Vec<String> {
    let redacted_short = camerata_secrets::redact_str(short_statement_of(&f.detail));
    let mut out: Vec<String> = Vec::new();
    for token in named_tokens(&redacted_short, files) {
        let names = if token.parts.is_empty() {
            vec![token.text]
        } else {
            token.parts
        };
        for name in names {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// The checks one entry must pass to be written (the id match is done by the caller, which
/// knows the batch; the entry carries no location, because Camerata attaches the finding's).
/// Returns the text to write: the model's, with `Borderline: ` put back at the
/// front when the statement was borderline and the text lost it, and EVERY check the text
/// failed, in the order the checks run (dropped names, then an invented precondition).
/// `files` is the file set a named path is looked up in (see [`named_tokens`]).
pub(super) fn check_entry(
    f: &Finding,
    entry: &Entry,
    code_shown: &str,
    files: &[(String, String)],
) -> Checked {
    let text =
        crate::onboard::redact::mask_model_written(&camerata_secrets::redact_str(&entry.detail))
            .into_owned();
    let short = short_statement_of(&f.detail);
    let mut failures: Vec<Reject> = Vec::new();
    // Every path or identifier the statement named stays; a compound name stays as its parts.
    // The list is the one the prompt printed under `Names to keep:` ([`names_to_keep`]). Both
    // sides go through the same secret redaction: the text is what would be written, and a
    // name the redactor rewrites in the statement is rewritten the same way in the text, so a
    // kept secret-shaped name is not mistaken for a dropped one.
    for missing in names_to_keep(f, files)
        .into_iter()
        .filter(|name| !text.contains(name.as_str()))
    {
        failures.push(Reject::DropsNamedToken(missing));
    }
    // No new exploit precondition. The same phrase list as calibration's raise-block and the D5
    // cap (`mentions_exploit_precondition`): a regenerated "requires a valid session" would
    // silently stop calibration raising a critical, on a claim nobody made. A borderline
    // statement is exempt (the prompt orders the model to say what would settle it, and
    // calibration already reads borderline as low confidence). The check reads the explanation
    // alone: the `why` field when the reply split it from the fix direction, else (a single
    // `detail`) the sentences that are not a fix direction ([`precondition_scope`]).
    let explanation = match &entry.why {
        Some(why) => why_scope(&camerata_secrets::redact_str(why), code_shown),
        None => precondition_scope(&text, code_shown),
    };
    if !is_borderline(short)
        && why_makes_exploit_precondition(&explanation)
        && !mentions_exploit_precondition(short)
        && !mentions_exploit_precondition(code_shown)
    {
        failures.push(Reject::InventedPrecondition);
    }
    failures.extend(
        crate::client_wording::RowWording::of([f])
            .words_in(&text)
            .into_iter()
            .map(Reject::ClaimWord),
    );
    // A borderline statement stays borderline, deterministically.
    let text = if is_borderline(short) && !is_borderline(&text) {
        format!("Borderline: {text}")
    } else {
        text
    };
    Checked { text, failures }
}

/// What [`check_entry`] found: the text that would be written and the checks it failed (none: it
/// passes).
pub(super) struct Checked {
    pub text: String,
    pub failures: Vec<Reject>,
}

/// [`check_entry`] as a pass or fail: the text to write, or the FIRST check the text failed.
#[cfg(test)]
pub(super) fn accept_entry(
    f: &Finding,
    entry: &Entry,
    code_shown: &str,
    files: &[(String, String)],
) -> Result<String, Reject> {
    let checked = check_entry(f, entry, code_shown, files);
    match checked.failures.into_iter().next() {
        Some(reject) => Err(reject),
        None => Ok(checked.text),
    }
}

/// One reply that failed a wording check, kept until the finding is settled: the text that would
/// have been written, the checks it failed and, for a split reply, the fix direction when that
/// direction passed the same precondition check (the part of an engine fallback that may ship).
#[derive(Debug, Clone)]
struct FailedReply {
    text: String,
    failures: Vec<Reject>,
    direction: Option<String>,
}

impl FailedReply {
    /// Whether this reply may ship: it adds no exploit precondition.
    fn shippable(&self) -> bool {
        !self.failures.contains(&Reject::InventedPrecondition)
    }

    fn reasons(&self) -> String {
        self.failures
            .iter()
            .map(Reject::reason)
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// The replies that failed a wording check, by finding. A finding is in here from its first
/// failed reply until it is written (a later reply passed) or settled ([`settle_wording`]). Its
/// presence in a call's batch is what makes that call the finding's one re-ask.
#[derive(Debug, Default)]
struct WordingLedger {
    replies: std::collections::HashMap<usize, Vec<FailedReply>>,
}

/// Decide what a finding whose replies all failed a wording check ships, write it onto `f` and
/// return the review flags that record the failure. No reply ever blocks the run.
///
/// * The best reply that adds no exploit precondition ships: the one that dropped the fewest
///   names, the later one on a tie. Its flags are `unverified_name:<token>` for each dropped name.
/// * When every reply added a precondition, none ships: the scan's own statement plus the latest
///   checked fix direction does (the engine's existing text), marked as the scan's statement for
///   the operator report. The flag is `precondition_added`.
fn settle_wording(f: &mut Finding, replies: &[FailedReply]) -> Vec<String> {
    let best = replies
        .iter()
        .rev()
        .filter(|r| r.shippable())
        .min_by_key(|r| r.failures.len());
    if let Some(best) = best {
        f.detail = compose_detail(&f.detail, &best.text);
        // A claim word is read again at seal, from the text that ships (`client_wording`).
        return best
            .failures
            .iter()
            .filter(|r| !matches!(r, Reject::ClaimWord(_)))
            .map(Reject::flag)
            .collect();
    }
    if let Some(direction) = replies.iter().rev().find_map(|r| r.direction.as_deref()) {
        f.detail = format!("{} {direction}", f.detail.trim_end());
    }
    let reason = replies.last().map(FailedReply::reasons).unwrap_or_default();
    crate::report_export::mark_scan_detail(f, &reason);
    vec![Reject::InventedPrecondition.flag()]
}

/// The reply's fix direction, when it is one the fallback may ship: non-empty, secrets redacted,
/// and itself free of an exploit precondition by the same reading the explanation gets.
pub(super) fn checked_fix_direction(entry: &Entry, code_shown: &str) -> Option<String> {
    let why = entry.why.as_deref()?;
    let direction = entry.detail.strip_prefix(why)?.trim();
    if direction.is_empty() {
        return None;
    }
    let direction =
        crate::onboard::redact::mask_model_written(&camerata_secrets::redact_str(direction))
            .into_owned();
    let scope = precondition_scope(&direction, code_shown);
    if why_makes_exploit_precondition(&scope) {
        return None;
    }
    Some(direction)
}

/// An opaque per-finding id for one batch: not its position, so a reply numbered from 1 or
/// reordered cannot land on a neighbour. Six hex digits of a hash of the finding's place in the
/// run, re-hashed on the rare collision within the batch.
pub(super) fn opaque_id(repo: &str, idx: usize, f: &Finding, taken: &[String]) -> String {
    let mut salt = 0u32;
    loop {
        let h = crate::suppression::fnv1a(&format!(
            "{repo}\u{1f}{idx}\u{1f}{}\u{1f}{}\u{1f}{salt}",
            f.path, f.line
        ));
        let id = format!("{:06x}", h & 0xff_ffff);
        if !taken.contains(&id) {
            return id;
        }
        salt += 1;
    }
}

/// One batch of a round: the findings it asks about and everything its reply is read against.
struct DetailBatch {
    batch: Vec<usize>,
    ids: Vec<String>,
    blocks: Vec<Block>,
    /// Per finding: it already has a reply turned down for its wording, so this call is its one
    /// re-ask.
    reasking: Vec<bool>,
    request_key: String,
    req: LlmRequest,
    /// What a resume reads the reply by: each finding's site key, the id it was asked under and
    /// the round.
    members: Vec<BatchMember>,
    /// Ids a stored reply also answered whose findings are done or gone: their entries are
    /// ignored. Empty for a call of this round.
    ignore: Vec<String>,
    /// How many findings the call asked about in all (the share of a reply that bought nothing
    /// is counted against this). `batch.len()` for a call of this round.
    asked: usize,
}

/// The calls of one detail round in the shape the shared batch runner takes: one item per batch,
/// named by the round and the site keys of the findings it covers. The stage's own state (the
/// findings, the wording ledger, the reasons) is carried here so that reading a reply is the same
/// code whether the reply is fresh or replayed from a checkpoint.
struct DetailRound<'a> {
    llm: &'a dyn LlmPort,
    meter: Option<&'a UsageMeter>,
    files: &'a [(String, String)],
    findings: &'a mut [Finding],
    batches: std::collections::BTreeMap<String, DetailBatch>,
    order: Vec<String>,
    still_pending: Vec<usize>,
    rejections: &'a mut DetailRejections,
    why: &'a mut std::collections::HashMap<usize, String>,
    wording: &'a mut WordingLedger,
    /// What a stored reply is read against on resume (see [`HeldRows`]); unused by a round.
    resume: Option<ResumeState<'a>>,
}

/// What reading a stored reply for its findings needs beyond a round's own state.
struct ResumeState<'a> {
    directives: &'a std::collections::HashMap<String, String>,
    nonce: &'a crate::prompt_frame::FrameNonce,
    /// Site key to the finding's index in the run.
    index: std::collections::HashMap<String, usize>,
    /// The findings in the run that have no explanation yet.
    open: std::collections::BTreeSet<usize>,
}

/// The key a stored reply is read under (never an item of a round).
const HELD_KEY: &str = "held";

impl HeldRows for DetailRound<'_> {
    fn member_state(&self, member: &BatchMember) -> MemberState {
        let Some(state) = &self.resume else {
            return MemberState::Gone;
        };
        match state.index.get(&member.key) {
            Some(&idx) if self.findings[idx].line == member.line => {
                if state.open.contains(&idx) {
                    MemberState::Open
                } else {
                    MemberState::Done
                }
            }
            _ => MemberState::Gone,
        }
    }

    fn absorb_held(&mut self, held: HeldReply<'_>, resp: LlmResponse) {
        let Some(state) = &self.resume else {
            return;
        };
        let (directives, nonce) = (state.directives, state.nonce);
        let batch: Vec<usize> = held
            .open
            .iter()
            .filter_map(|m| state.index.get(&m.key).copied())
            .collect();
        let ids: Vec<String> = held.open.iter().map(|m| m.tag.clone()).collect();
        // A finding that failed a wording check in an earlier reply is on its one re-ask.
        let reasking: Vec<bool> = batch
            .iter()
            .map(|idx| self.wording.replies.contains_key(idx))
            .collect();
        let blocks: Vec<Block> = batch
            .iter()
            .zip(&ids)
            .map(|(&idx, id)| {
                build_block(
                    id,
                    &self.findings[idx],
                    self.files,
                    directives,
                    nonce,
                    self.why.get(&idx).map(String::as_str),
                )
            })
            .collect();
        self.batches.insert(
            HELD_KEY.to_string(),
            DetailBatch {
                batch: batch.clone(),
                ids,
                blocks,
                reasking,
                request_key: String::new(),
                req: LlmRequest::new(String::new()),
                members: held.open.to_vec(),
                ignore: held.ignore.iter().map(|m| m.tag.clone()).collect(),
                asked: held.asked,
            },
        );
        let _ = self.absorb(&HELD_KEY.to_string(), resp);
        self.batches.remove(HELD_KEY);
        // The reply settled these findings: what it wrote leaves the open set; what it left
        // unwritten (and not settled from its wording replies) stays open, to be asked.
        if let Some(state) = self.resume.as_mut() {
            for idx in &batch {
                state.open.remove(idx);
            }
            state.open.extend(self.still_pending.drain(..));
        }
    }
}

impl StageItems for DetailRound<'_> {
    type Id = String;

    fn members(&self, key: &String) -> Vec<BatchMember> {
        self.batches
            .get(key)
            .map(|b| b.members.clone())
            .unwrap_or_default()
    }

    fn items(&self) -> Vec<(String, LlmRequest)> {
        self.order
            .iter()
            .map(|k| (k.clone(), self.batches[k].req.clone()))
            .collect()
    }

    // The stage runs its own rounds and its own end-of-run second try.
    fn resends(&self) -> bool {
        false
    }

    fn absorb(&mut self, key: &String, resp: LlmResponse) -> Result<(), ItemReject> {
        let Some(bctx) = self.batches.get(key) else {
            return Err(ItemReject::new(
                "the reply names a batch this round did not ask",
            ));
        };
        let batch = &bctx.batch;
        let ids = &bctx.ids;
        let blocks = &bctx.blocks;
        let reasking = &bctx.reasking;
        let request_key = &bctx.request_key;
        let (ignore, asked) = (&bctx.ignore, bctx.asked);
        let findings = &mut *self.findings;
        let files = self.files;
        let meter = self.meter;
        let llm = self.llm;
        let still_pending = &mut self.still_pending;
        let rejections = &mut *self.rejections;
        let why = &mut *self.why;
        let wording = &mut *self.wording;
        // A reply cut off at the output limit is still a billed, partly wasted call, counted as
        // waste as before; but every complete entry in it is kept (read one by one), and only
        // the findings it lost go to the next round.
        if resp.truncated {
            if let Some(m) = meter {
                m.record_wasted(Stage::DetailRegeneration, &resp);
            }
        }
        let parsed = parse_detail_reply(&resp.text, resp.truncated);
        // Entries that name no finding of the batch (no usable id or text, or an id that is not
        // the batch's). Each is charged below to one finding the reply did not answer, so a
        // finding's attempt is counted once, under one reason.
        let mut stray = parsed.unusable;
        // An entry for a finding the reply was also written for that is done or gone belongs to
        // neither this batch's findings nor the stray count.
        let entries: Vec<Entry> = parsed
            .entries
            .into_iter()
            .filter(|e| !ignore.contains(&e.id))
            .collect();
        // An id the reply uses twice is ambiguous: neither entry is written.
        let used_twice: Vec<&str> = entries
            .iter()
            .map(|e| e.id.as_str())
            .filter(|id| entries.iter().filter(|e| e.id == *id).count() > 1)
            .collect();
        // Why each entry of THIS reply was turned down, by finding.
        let mut turned_down: Vec<(usize, String)> = Vec::new();
        let mut written = vec![false; batch.len()];
        // A finding some entry of the reply was addressed to (whatever became of it).
        let mut answered = vec![false; batch.len()];
        // A finding whose id the reply used twice.
        let mut ambiguous = vec![false; batch.len()];
        for entry in &entries {
            // An id that is not this batch's is ignored, never matched by position.
            let Some(pos) = ids.iter().position(|id| *id == entry.id) else {
                stray += 1;
                continue;
            };
            answered[pos] = true;
            if used_twice.contains(&entry.id.as_str()) {
                ambiguous[pos] = true;
                continue;
            }
            let idx = batch[pos];
            let checked = check_entry(&findings[idx], entry, &blocks[pos].code_shown, files);
            match checked.failures.first() {
                None => {
                    findings[idx].detail = compose_detail(&findings[idx].detail, &checked.text);
                    written[pos] = true;
                    why.remove(&idx);
                    wording.replies.remove(&idx);
                    // A row that passes carries no detail flag from an earlier attempt or run.
                    if !crate::review_flags::flags_of(&findings[idx]).is_empty() {
                        crate::review_flags::set_stage_flags(
                            &mut findings[idx],
                            crate::review_flags::FlagStage::Detail,
                            Vec::new(),
                        );
                    }
                }
                Some(first) => {
                    // One count per entry, under the first check it failed.
                    match first {
                        Reject::DropsNamedToken(_) => rejections.drops_named_token += 1,
                        Reject::InventedPrecondition => rejections.invented_precondition += 1,
                        Reject::ClaimWord(_) => {}
                    }
                    // Only a split reply (`why` and `fix_direction`) has a fix direction to ship
                    // apart from the rejected explanation; a single `detail` reply falls back to
                    // the scan statement alone.
                    let reply = FailedReply {
                        text: checked.text.clone(),
                        failures: checked.failures.clone(),
                        direction: checked_fix_direction(entry, &blocks[pos].code_shown),
                    };
                    turned_down.push((idx, reply.reasons()));
                    wording.replies.entry(idx).or_default().push(reply);
                }
            }
        }
        for (pos, &idx) in batch.iter().enumerate() {
            if !written[pos] {
                // One count per finding per attempt. An entry that failed a check was counted
                // above under its reason; the rest are counted here.
                if ambiguous[pos] {
                    rejections.missing_id += 1;
                    turned_down.push((idx, "the reply used this finding's id twice".to_string()));
                } else if !answered[pos] {
                    if stray > 0 {
                        stray -= 1;
                        rejections.missing_id += 1;
                        turned_down.push((idx, "no entry carried this finding's id".to_string()));
                    } else if resp.truncated {
                        rejections.truncated += 1;
                        turned_down.push((
                            idx,
                            "the reply was cut off before this finding's entry".to_string(),
                        ));
                    } else {
                        rejections.left_out += 1;
                        turned_down.push((idx, "the reply left this finding out".to_string()));
                    }
                }
                // A finding that failed a wording check and has now had its one re-ask is settled
                // from the replies it has, whatever this call returned for it; it is not asked a
                // third time. Everything else is asked again in the next round.
                if !(reasking[pos] && wording.replies.contains_key(&idx)) {
                    still_pending.push(idx);
                }
            }
        }
        // The share of this reply that bought nothing: the findings of the batch with no
        // written explanation. A cut-off reply was counted whole above, so it is not counted
        // again for the entries it lost.
        if !resp.truncated {
            let unwritten = written.iter().filter(|w| !**w).count();
            if unwritten > 0 {
                if let Some(m) = meter {
                    m.record_wasted_share(
                        Stage::DetailRegeneration,
                        &resp,
                        unwritten as f64 / asked as f64,
                    );
                }
            }
        }
        // The reply records the reasons, and only this reply. It is set aside only when NOTHING
        // in it was written: a reply with a written explanation stays good, so a resume replays
        // that explanation instead of paying for the whole batch again.
        if !turned_down.is_empty() {
            let whole = written.iter().all(|w| !*w);
            let lines: Vec<String> = turned_down
                .iter()
                .map(|(idx, reason)| {
                    format!("{}:{} {reason}", findings[*idx].path, findings[*idx].line)
                })
                .collect();
            llm.note_rejected_reply(
                request_key,
                &format!(
                    "{} of {} detail(s) turned down: {}",
                    lines.len(),
                    batch.len(),
                    lines.join("; ")
                ),
                whole,
            );
            for (idx, reason) in turned_down {
                why.insert(idx, reason);
            }
        }
        Ok(())
    }

    fn retry(&self, _key: &String, _reject: &ItemReject) -> Option<LlmRequest> {
        None
    }
}

/// One round: the `pending` findings in batches of `batch_size`, sent through the shared batch
/// runner. Writes the regenerated detail into `findings` and returns the indices still without
/// one. `last_error` keeps the text of the most recent failed call, for the failed pass's reason;
/// `rejections` counts why entries were turned down; `transport_failed` holds the findings whose
/// latest attempt failed in transport (the only ones the end-of-run second try sends again);
/// `held` maps a finding to the batch that carries it when that batch was accepted but its results
/// could not be fetched (D4): the finding is never sent again, because the batch may still be
/// running and billed, and a resume polls it;
/// `why` keeps, per finding, the reason its latest reply was turned down. `round` names the round
/// for the checkpoint, so a restart replays a round's finished batches and asks the rest.
#[allow(clippy::too_many_arguments)]
async fn run_detail_round(
    llm: &dyn LlmPort,
    repo: &str,
    system: &str,
    nonce: &crate::prompt_frame::FrameNonce,
    model: Option<&str>,
    meter: Option<&UsageMeter>,
    files: &[(String, String)],
    directives: &std::collections::HashMap<String, String>,
    findings: &mut [Finding],
    pending: &[usize],
    batch_size: usize,
    round: &str,
    last_error: &mut Option<String>,
    rejections: &mut DetailRejections,
    trail: &mut super::StageTrail,
    transport_failed: &mut std::collections::HashSet<usize>,
    held: &mut std::collections::HashMap<usize, String>,
    why: &mut std::collections::HashMap<usize, String>,
    wording: &mut WordingLedger,
    second_try: bool,
    route: StageRoute<'_>,
) -> Vec<usize> {
    let keys = crate::inspections::site_keys_of(findings);
    let mut batches = std::collections::BTreeMap::new();
    let mut order = Vec::new();
    for batch in pending.chunks(batch_size.max(1)) {
        // This attempt decides how each finding of the batch last failed.
        for idx in batch {
            transport_failed.remove(idx);
        }
        // A finding that already has a reply turned down for its wording is asked again in this
        // call: this is its one re-ask, and whatever comes back settles it.
        let reasking: Vec<bool> = batch
            .iter()
            .map(|idx| wording.replies.contains_key(idx))
            .collect();
        let mut ids: Vec<String> = Vec::with_capacity(batch.len());
        let mut blocks: Vec<Block> = Vec::with_capacity(batch.len());
        for &idx in batch {
            let id = opaque_id(repo, idx, &findings[idx], &ids);
            blocks.push(build_block(
                &id,
                &findings[idx],
                files,
                directives,
                nonce,
                why.get(&idx).map(String::as_str),
            ));
            ids.push(id);
        }
        let prompt = format!(
            "Repository: {repo}\n\nWrite the full detail for each finding below:\n\n{}",
            blocks.iter().map(|b| b.prompt.as_str()).collect::<String>()
        );
        let req = super::with_stage_effort(
            LlmRequest::new(prompt)
                .with_system(system.to_string())
                .with_max_tokens(camerata_ui_core::scan::regen_call_max_tokens_at(
                    batch.len(),
                    super::run_stage_effort(
                        camerata_api_types::limits::InspectionStage::DetailRegeneration,
                    ),
                ))
                .with_response_schema(super::reply_schemas::detail_reply_schema(&ids))
                .with_model(super::stage_model(model)),
            Stage::DetailRegeneration,
        );
        let request_key = crate::run_store::journal::request_key(&req);
        let key = crate::checkpoint::batch_key(round, batch.iter().map(|&i| keys[i].as_str()));
        order.push(key.clone());
        let members = batch
            .iter()
            .zip(&ids)
            .map(|(&i, id)| BatchMember {
                key: keys[i].clone(),
                line: findings[i].line,
                tag: id.clone(),
                round: round.to_string(),
            })
            .collect();
        batches.insert(
            key,
            DetailBatch {
                batch: batch.to_vec(),
                ids,
                blocks,
                reasking,
                request_key,
                req,
                members,
                ignore: Vec::new(),
                asked: batch.len(),
            },
        );
    }
    let mut stage = DetailRound {
        llm,
        meter,
        files,
        findings,
        batches,
        order,
        still_pending: Vec::new(),
        rejections,
        why,
        wording,
        resume: None,
    };
    let checkpoint = crate::checkpoint::stage_checkpoint(&format!("detail_{repo}"));
    // The round goes out as a Message Batch when the run is a batch run and the seam has a batch
    // API (chosen per round, as stage 1 does); a real-time run stays real time.
    let (mode, batch_api) = mode_and_api(llm, route.batch, super::PARALLEL_CONCURRENCY);
    let ctx = StageCtx {
        repo,
        model: &super::stage_model(model),
        realtime: llm,
        batch: batch_api,
        meter,
        job: route.job,
        checkpoint: checkpoint.as_ref(),
        settings: StageSettings::default(),
        feedback: route.feedback_for("Detail rewrite"),
    };
    let outcome = run_stage(Stage::DetailRegeneration, &mut stage, mode, &ctx).await;
    // What the runner could not get a reply for: those findings stay pending. A refusal by the
    // spend limit or the outage stop is recorded by the meter; any other failure is on the
    // stage's trail, and a transport failure is the only one the second try sends again.
    let mut still_pending = std::mem::take(&mut stage.still_pending);
    let outage = meter.is_some_and(UsageMeter::outage_stopped);
    for f in &outcome.failed {
        let Some(bctx) = stage.batches.get(&f.id) else {
            continue;
        };
        still_pending.extend(bctx.batch.iter().copied());
        if matches!(f.class, FailureClass::SpendLimit | FailureClass::OutageStop) {
            continue;
        }
        let attempts: Vec<AttemptRecord> = f
            .attempts
            .iter()
            .cloned()
            .map(|mut r| {
                r.second_try = second_try;
                r
            })
            .collect();
        trail.note_failed_item(f.class, &f.reason, &attempts);
        *last_error = Some(f.reason.clone());
        if let Some(batch_id) = &f.live_batch {
            // The batch may still be running and billed: no round and no second try sends these
            // findings again. They stay pending and the failed part names the batch.
            for &idx in &bctx.batch {
                held.insert(idx, batch_id.clone());
                stage.why.insert(
                    idx,
                    format!(
                        "batch {batch_id} was submitted and its results could not be fetched; it \
                         may still be running and billed, so it was not submitted again"
                    ),
                );
            }
        } else if f.class.is_retried_at_end() && !outage {
            transport_failed.extend(bctx.batch.iter().copied());
        }
    }
    if let Some(cancelled) = &outcome.cancelled {
        for id in &cancelled.not_sent {
            if let Some(bctx) = stage.batches.get(id) {
                still_pending.extend(bctx.batch.iter().copied());
            }
        }
    }
    still_pending.sort_unstable();
    still_pending.dedup();
    still_pending
}

/// Resume, before the first round: every reply an earlier process stored and every batch it left
/// live is read finding by finding (see [`HeldRows`]), so a reply reaches its findings whatever
/// batches this run would build. Returns the findings still without an explanation, for the
/// rounds to ask. A batch that cannot be fetched now holds its findings in `held`: they are not
/// asked again while it may still be billed.
#[allow(clippy::too_many_arguments)]
async fn resume_held_details(
    llm: &dyn LlmPort,
    repo: &str,
    nonce: &crate::prompt_frame::FrameNonce,
    model: Option<&str>,
    meter: Option<&UsageMeter>,
    files: &[(String, String)],
    directives: &std::collections::HashMap<String, String>,
    findings: &mut [Finding],
    pending: Vec<usize>,
    last_error: &mut Option<String>,
    rejections: &mut DetailRejections,
    trail: &mut super::StageTrail,
    held: &mut std::collections::HashMap<usize, String>,
    why: &mut std::collections::HashMap<usize, String>,
    wording: &mut WordingLedger,
    route: StageRoute<'_>,
) -> Vec<usize> {
    let Some(checkpoint) = crate::checkpoint::stage_checkpoint(&format!("detail_{repo}")) else {
        return pending;
    };
    let index: std::collections::HashMap<String, usize> =
        crate::inspections::site_keys_of(findings)
            .into_iter()
            .enumerate()
            .map(|(i, key)| (key, i))
            .collect();
    let (_, batch_api) = mode_and_api(llm, route.batch, super::PARALLEL_CONCURRENCY);
    let ctx = StageCtx {
        repo,
        model: &super::stage_model(model),
        realtime: llm,
        batch: batch_api,
        meter,
        job: route.job,
        checkpoint: Some(&checkpoint),
        settings: StageSettings::default(),
        // resume_held replays stored replies and ignores this row; the rounds that follow show their own.
        feedback: None,
    };
    let mut stage = DetailRound {
        llm,
        meter,
        files,
        findings,
        batches: std::collections::BTreeMap::new(),
        order: Vec::new(),
        still_pending: Vec::new(),
        rejections,
        why,
        wording,
        resume: Some(ResumeState {
            directives,
            nonce,
            index: index.clone(),
            open: pending.into_iter().collect(),
        }),
    };
    let resumed = resume_held(Stage::DetailRegeneration, &mut stage, &ctx).await;
    let open: Vec<usize> = stage
        .resume
        .take()
        .map(|r| r.open.into_iter().collect())
        .unwrap_or_default();
    drop(stage);
    for live in resumed.live {
        for key in &live.keys {
            if let Some(&idx) = index.get(key) {
                held.insert(idx, live.batch_id.clone());
                why.insert(idx, live.reason.clone());
            }
        }
        trail.note_failed_item(live.class, &live.reason, &live.attempts);
        *last_error = Some(live.reason);
    }
    open
}

/// The sentence a failed part adds for findings held by batches that were accepted but whose
/// results could not be fetched (D4): the batch ids, and that they were not submitted again.
/// Empty when no batch holds a finding.
pub(super) fn held_batches_sentence<'a>(batch_ids: impl Iterator<Item = &'a String>) -> String {
    let ids: std::collections::BTreeSet<&String> = batch_ids.collect();
    if ids.is_empty() {
        return String::new();
    }
    let list = ids
        .into_iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "; findings in batch {list} were not submitted again, because that batch was accepted \
         and may still be running and billed; a resume polls it"
    )
}

/// Why each of `pending` still has no explanation, as the failed part records it: the place of
/// the finding and the reason its latest reply was turned down, or that its last call failed in
/// transport.
fn detail_rejections(
    findings: &[Finding],
    pending: &[usize],
    why: &std::collections::HashMap<usize, String>,
    transport_failed: &std::collections::HashSet<usize>,
) -> Vec<String> {
    pending
        .iter()
        .map(|&i| {
            let f = &findings[i];
            let reason = if transport_failed.contains(&i) {
                "the last call failed in transport".to_string()
            } else {
                why.get(&i)
                    .cloned()
                    .unwrap_or_else(|| "no reply came back for it".to_string())
            };
            format!("{}:{} {reason}", f.path, f.line)
        })
        .collect()
}

/// Write the full `detail` of every finding in `findings`, which the scan wrote as one short
/// sentence. `files` is the WHOLE model-facing (redacted) file set of the repo, not only the
/// files this run scanned, so a file the statement names is found even on an incremental run;
/// `directives` maps an uppercase rule id to the directive the scan checked it against.
///
/// Never drops a finding. Returns the findings, each with its regenerated detail or, when that
/// failed, its short detail plus [`DETAIL_INCOMPLETE_MARKER`], and one `FailedPass` naming how
/// many.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn regenerate_full_details(
    llm: &dyn LlmPort,
    repo: &str,
    findings: Vec<Finding>,
    files: &[(String, String)],
    directives: &[(String, String)],
    nonce: &crate::prompt_frame::FrameNonce,
    model: Option<&str>,
    meter: Option<&UsageMeter>,
) -> (Vec<Finding>, Vec<FailedPass>) {
    regenerate_full_details_in(
        llm,
        repo,
        findings,
        files,
        directives,
        nonce,
        model,
        meter,
        StageRoute::default(),
    )
    .await
}

/// [`regenerate_full_details`] on a run's route: as Message Batches when the run's scan mode is
/// Batch and the model seam has a batch API (chosen per round), reporting to the run's job.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn regenerate_full_details_in(
    llm: &dyn LlmPort,
    repo: &str,
    mut findings: Vec<Finding>,
    files: &[(String, String)],
    directives: &[(String, String)],
    nonce: &crate::prompt_frame::FrameNonce,
    model: Option<&str>,
    meter: Option<&UsageMeter>,
    route: StageRoute<'_>,
) -> (Vec<Finding>, Vec<FailedPass>) {
    if findings.is_empty() {
        return (findings, Vec::new());
    }
    let directives: std::collections::HashMap<String, String> = directives
        .iter()
        .map(|(id, directive)| (id.to_ascii_uppercase(), directive.clone()))
        .collect();
    let system = crate::prompt_frame::with_untrusted_clause(detail_regen_system_prompt(), nonce);
    let total = findings.len();
    let mut pending: Vec<usize> = (0..total).collect();
    let mut last_error: Option<String> = None;
    let mut rejections = DetailRejections::default();
    let mut trail = super::StageTrail::default();
    // Findings whose latest attempt failed in transport: the only ones the second try re-sends.
    let mut transport_failed: std::collections::HashSet<usize> = std::collections::HashSet::new();
    // Why each finding's latest reply was turned down, for the failed part's record.
    let mut why: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
    let mut wording = WordingLedger::default();
    // Findings whose batch may still be running and billed (D4), by the batch that carries them.
    let mut held: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
    // The stage boundary check: stopped by the spend limit before it began, every finding keeps
    // its short detail, marked.
    let blocked = meter.is_some_and(|m| {
        m.stage_blocked_unless_stored(
            repo,
            STAGE_DETAIL,
            crate::checkpoint::stage_has_stored_work(&format!("detail_{repo}")),
        )
    });
    if !blocked {
        // What an earlier process stored (replies, batches left live) reaches its findings first.
        pending = resume_held_details(
            llm,
            repo,
            nonce,
            model,
            meter,
            files,
            &directives,
            &mut findings,
            pending,
            &mut last_error,
            &mut rejections,
            &mut trail,
            &mut held,
            &mut why,
            &mut wording,
            route,
        )
        .await;
        for round in 0..DETAIL_ROUNDS {
            // A finding held by a live batch is not asked again: the batch may still be billed.
            let ask: Vec<usize> = pending
                .iter()
                .copied()
                .filter(|i| !held.contains_key(i))
                .collect();
            if ask.is_empty() {
                break;
            }
            let mut next = run_detail_round(
                llm,
                repo,
                &system,
                nonce,
                model,
                meter,
                files,
                &directives,
                &mut findings,
                &ask,
                // Each round is smaller: a cut-off or a muddled long reply is the usual reason a
                // batch fails, and a smaller one is both shorter and easier to keep straight.
                round_batch_size(round),
                &format!("r{round}"),
                &mut last_error,
                &mut rejections,
                &mut trail,
                &mut transport_failed,
                &mut held,
                &mut why,
                &mut wording,
                false,
                route,
            )
            .await;
            next.extend(held.keys().copied());
            next.sort_unstable();
            next.dedup();
            pending = next;
        }
        // END-OF-RUN SECOND TRY, for transport trouble only: a finding whose last attempt could
        // not reach the provider gets one more try, one at a time (the smallest prompt), through
        // the same admission and spend checks. A finding the model answered and a check turned
        // down is not sent again: the rounds already changed the request (a smaller batch) for
        // it, and the same request a third time pays twice for the same answer. A stopped run
        // sends nothing.
        // A finding with a reply turned down for its wording is settled below, not unusable.
        let unsettled: Vec<usize> = pending
            .iter()
            .copied()
            .filter(|i| !wording.replies.contains_key(i))
            .collect();
        if !unsettled.is_empty() {
            trail.note_unusable(
                "no usable explanation was written after the stage's own rounds",
                false,
                detail_rejections(&findings, &unsettled, &why, &transport_failed),
            );
        }
        let retry: Vec<usize> = pending
            .iter()
            .copied()
            .filter(|i| transport_failed.contains(i))
            .collect();
        if !retry.is_empty() && !meter.is_some_and(UsageMeter::outage_stopped) {
            let left_alone: Vec<usize> = pending
                .iter()
                .copied()
                .filter(|i| !transport_failed.contains(i))
                .collect();
            let still = run_detail_round(
                llm,
                repo,
                &system,
                nonce,
                model,
                meter,
                files,
                &directives,
                &mut findings,
                &retry,
                1,
                "second",
                &mut last_error,
                &mut rejections,
                &mut trail,
                &mut transport_failed,
                &mut held,
                &mut why,
                &mut wording,
                true,
                route,
            )
            .await;
            if !still.is_empty() {
                trail.note_unusable(
                    "no usable explanation was written on the second try",
                    true,
                    detail_rejections(&findings, &still, &why, &transport_failed),
                );
            }
            pending = left_alone;
            pending.extend(still);
            pending.sort_unstable();
        }
    }
    if rejections.total() > 0 {
        if let Some(m) = meter {
            m.record_detail_rejections(rejections);
        }
    }
    // WORDING NEVER BLOCKS (M4). A finding with a reply that failed a wording check is settled
    // from the replies it has: the best one ships, or the scan's own statement when every reply
    // added an exploit precondition, and the failure is recorded on the row as a review flag.
    // That holds whether its one re-ask was answered, left out, refused by the spend limit or lost
    // to transport: the stage did run on it, and a reviewer reads the flag. Only work that never
    // produced a reply stays pending: incomplete and resumable.
    let mut to_settle: Vec<usize> = wording.replies.keys().copied().collect();
    to_settle.sort_unstable();
    let mut engine_text = 0usize;
    for idx in to_settle {
        let Some(replies) = wording.replies.remove(&idx) else {
            continue;
        };
        let flags = settle_wording(&mut findings[idx], &replies);
        if !replies.iter().any(FailedReply::shippable) {
            engine_text += 1;
        }
        let recorded = crate::review_flags::set_stage_flags(
            &mut findings[idx],
            crate::review_flags::FlagStage::Detail,
            flags,
        );
        if let Some(m) = meter {
            m.record_review_flags(crate::review_flags::FlagStage::Detail, &recorded);
        }
        pending.retain(|i| *i != idx);
    }
    if engine_text > 0 {
        eprintln!(
            "[camerata-server] detail regeneration: {engine_text} finding(s) in {repo} had no \
             explanation pass the exploit-precondition check in either attempt; each ships the \
             scan's own statement plus the accepted fix direction as its detail, flagged \
             `precondition_added`. The run is complete."
        );
    }
    let mut failed_passes = Vec::new();
    if !pending.is_empty() {
        for &idx in &pending {
            mark_detail_incomplete(&mut findings[idx]);
        }
        failed_passes.push(FailedPass {
            repo: repo.to_string(),
            pass: STAGE_DETAIL.to_string(),
            reason: format!(
                "the full explanation could not be written for {} of {total} finding(s) this \
                 run{}; they are in the report with the one-sentence detail the scan wrote and \
                 the {DETAIL_INCOMPLETE_MARKER} marker",
                pending.len(),
                if blocked {
                    " (the spend limit set for this run stopped the step before it began)"
                } else {
                    ""
                },
            ) + &(if rejections.total() > 0 {
                // The total only, in plain words: the breakdown by reason is operator telemetry.
                let n = rejections.total();
                format!(
                    "; the model's replies fell short {n} {} across the attempts (an entry failed \
                     a check, was left out or was cut off)",
                    if n == 1 { "time" } else { "times" }
                )
            } else {
                String::new()
            }) + &last_error
                .as_deref()
                .map(|e| {
                    format!(
                        "; a regeneration call failed with: {}",
                        batch_mode::disclosable_error(e)
                    )
                })
                .unwrap_or_default()
                + &held_batches_sentence(pending.iter().filter_map(|i| held.get(i))),
            files_not_reviewed: 0,
            class: trail.class(),
            files: Vec::new(),
            attempts: trail.attempts.clone(),
            scope_note: false,
        });
    }
    (findings, failed_passes)
}
