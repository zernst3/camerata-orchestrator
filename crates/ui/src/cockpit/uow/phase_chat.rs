//! Phase chat: the grounded Investigation and Development chat prompts and the `/api/chat` call.

use super::*;

// ── Phase chat: real LLM plumbing (GAP-4) ─────────────────────────────────────
//
// The Investigation and Development phase chats are grounded, live AI conversations
// (NOT stubs). Both reuse the SAME `POST /api/chat` endpoint the global assistant uses
// (see `crates/ui/src/chat.rs`): a single-shot completion with a `system` grounding
// prompt + a `history` transcript. The difference is the grounding:
//
//   * Investigation chat grounds on the story id, the investigation note (the agent's
//     written findings), and the approved decisions — so the architect can interrogate
//     the refinement (why a decision was made, what a note means, what is still open).
//   * Development chat grounds on the story id + the approved decisions — the decisions
//     the development run is bound to build under — so "why did the build do X?" gets a
//     decision-grounded answer.
//
// Both persist the REAL AI turn to the phase transcript via `append_investigation_chat`
// / `append_development_chat` (which already persist the user turn), so the conversation
// round-trips on reload exactly like the stub did.

/// One prior phase-chat turn sent to `/api/chat` as history. Mirrors the server's
/// `ChatTurn` ({ role: "user" | "assistant", content }).
#[derive(Clone, serde::Serialize, PartialEq, Debug)]
pub(in crate::cockpit) struct PhaseChatHistoryTurn {
    pub role: String,
    pub content: String,
}

/// Convert the phase chat's local `(role, text)` messages into the `/api/chat` history
/// wire shape. The local role is "user" | "assistant"; the persisted transcript uses
/// "agent" for the AI turn, so normalize anything non-"user" to "assistant". The NEW
/// message being sent is NOT included here (it is `prompt` on the request).
pub(in crate::cockpit) fn phase_history_from_messages(
    msgs: &[(String, String)],
) -> Vec<PhaseChatHistoryTurn> {
    msgs.iter()
        .map(|(role, text)| PhaseChatHistoryTurn {
            role: if role == "user" {
                "user".to_string()
            } else {
                "assistant".to_string()
            },
            content: text.clone(),
        })
        .collect()
}

/// Build the grounding system prompt for the INVESTIGATION phase chat. Grounds the agent
/// in the story, the investigation note, and the approved decisions so it answers about
/// THIS refinement, not Camerata in general. `note`/`decisions` are the persisted
/// investigation artifacts (may be empty pre-run).
pub(in crate::cockpit) fn investigation_chat_system_prompt(
    story_id: &str,
    note: Option<&str>,
    approved_decisions: &[String],
) -> String {
    let mut p = format!(
        "You are Camerata's investigation & refinement agent for story {story_id}. You help \
         the architect refine this story: explain the investigation findings, discuss the \
         decisions and their trade-offs, and answer clarifying questions about scope. Answer \
         ONLY from the story context below plus general engineering judgment; do NOT invent \
         findings or decisions that are not present. Be concise and concrete.\n\n\
         === STORY ===\n{story_id}\n\n"
    );
    p.push_str("=== INVESTIGATION NOTE ===\n");
    match note {
        Some(n) if !n.trim().is_empty() => {
            p.push_str(n.trim());
            p.push('\n');
        }
        _ => p.push_str("(no investigation note recorded yet)\n"),
    }
    p.push_str("\n=== APPROVED DECISIONS ===\n");
    if approved_decisions.is_empty() {
        p.push_str("(no decisions approved yet)\n");
    } else {
        for d in approved_decisions {
            p.push_str(&format!("- {d}\n"));
        }
    }
    p
}

/// Build the grounding system prompt for the DEVELOPMENT phase chat. Grounds the agent in
/// the story + the approved decisions the development run is bound to, so the architect can
/// add context / ask about the run against the decisions it must build under.
pub(in crate::cockpit) fn development_chat_system_prompt(
    story_id: &str,
    approved_decisions: &[String],
) -> String {
    let mut p = format!(
        "You are Camerata's development agent for story {story_id}. You are implementing this \
         story under a governed run, bound to the approved decisions below. Help the architect \
         by answering questions about the work and taking additional context they provide into \
         account. Answer ONLY from the story context below plus general engineering judgment; \
         do NOT invent decisions that are not present. Be concise and concrete.\n\n\
         === STORY ===\n{story_id}\n\n\
         === APPROVED DECISIONS (this run is bound to these) ===\n"
    );
    if approved_decisions.is_empty() {
        p.push_str("(no decisions approved yet)\n");
    } else {
        for d in approved_decisions {
            p.push_str(&format!("- {d}\n"));
        }
    }
    p
}

/// Build the JSON body for a phase-chat `POST /api/chat` request. Pure (no I/O) so the
/// request shape is unit-testable without a live model call. Mirrors the global
/// assistant's body: `{ prompt, model, system, project_id, history }`. `project_id` names the
/// project whose story data the system prompt carries, so the server applies THAT project's
/// client-engagement lock (a phase chat carries the story and its investigation note).
pub(in crate::cockpit) fn phase_chat_body(
    prompt: &str,
    model: &str,
    system: &str,
    project_id: Option<&str>,
    history: &[PhaseChatHistoryTurn],
) -> serde_json::Value {
    serde_json::json!({
        "prompt": prompt,
        "model": model,
        "system": system,
        "project_id": project_id,
        "history": history,
    })
}

/// One phase-chat turn for the project open on screen: resolves that project's id and sends it
/// with the request. Both phase chats (investigation and development) call this. With no
/// project id the request names none, and the server refuses a system prompt that carries story
/// data (nothing is sent to a model).
pub(in crate::cockpit) async fn phase_chat_turn(
    folder: &AppFolder,
    prompt: &str,
    model: &str,
    system: &str,
    history: Vec<PhaseChatHistoryTurn>,
) -> Result<String, String> {
    let project_id = super::fetch_active_project().await.map(|p| p.id);
    send_phase_chat(
        folder,
        prompt,
        model,
        system,
        project_id.as_deref(),
        history,
    )
    .await
}

/// The AI reply text returned by `/api/chat` (`crate::llm::LlmResponse`); only `text` is
/// needed here.
#[derive(serde::Deserialize)]
struct PhaseChatResp {
    #[serde(default)]
    text: String,
}

/// Send one phase-chat turn to the SHARED `POST /api/chat` endpoint (the same one the
/// global assistant uses) with a phase-grounded `system` prompt + prior `history`. Returns
/// the AI reply text on success, or an `Err(message)` the caller surfaces as a toast.
///
/// This is the ONE LLM call for both phase chats; the grounding differs by which
/// `system` prompt the caller built (`investigation_chat_system_prompt` /
/// `development_chat_system_prompt`).
pub(in crate::cockpit) async fn send_phase_chat(
    folder: &AppFolder,
    prompt: &str,
    model: &str,
    system: &str,
    project_id: Option<&str>,
    history: Vec<PhaseChatHistoryTurn>,
) -> Result<String, String> {
    let body = phase_chat_body(prompt, model, system, project_id, &history);
    let resp = crate::server_line::sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/chat", crate::bff_base()))
            .json(&body),
    )
    .await
    .map_err(|e| format!("request to /api/chat failed: {e}"))?;
    let status = resp.status();
    // Read the body as text first so a non-2xx error body is preserved verbatim instead of
    // being swallowed by a failed deserialize (mirrors the global assistant's send_chat).
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("backend error {status}: {text}"));
    }
    let parsed: PhaseChatResp = serde_json::from_str(&text)
        .map_err(|e| format!("could not parse chat response ({e}); raw body: {text}"))?;
    if parsed.text.trim().is_empty() {
        return Err("the model returned an empty response".to_string());
    }
    Ok(parsed.text)
}
