//! The AI lane's seeds (`--variant ai` and `--variant no-ai`, #759): the projects the AI lane's
//! click-through tests open.
//!
//! Both are the `clean` project (one inspection, every held row released). The inspection's stack
//! is detected by the inspection's own detector over the clone's files, and its AI map is built by
//! the inspection's own entry point ([`crate::ai_inventory::repo_map`]), so the seeded run records
//! exactly what an inspection of the same files would. No model is called.
//!
//! - `ai`: the clone also holds a made-up browser package that calls a model ([`AI_FILES`]): one
//!   call with a literal model id and, inside the same function, a finding of the browser rule
//!   ([`AI_SITE_ID`]); one call whose model id the caller passes, so it is not determined. The
//!   browser package builds its client with a made-up key that is put together when the seed
//!   runs ([`made_up_key`]), so no secret-shaped text sits in this file and the lane's test can
//!   check the key never shows.
//! - `no-ai`: the clone as `clean` has it. Stack detection finds no AI library, so the run
//!   records no map and the review screen has no AI lane.
//!
//! Every name is made up. The key is the same on every seed, so two seeds give the same commit id
//! and the same stores.

use super::{DecisionSpec, DecisionState, Fixture, SiteSpec};

/// The site id of the browser rule's finding inside the literal call's function.
pub const AI_SITE_ID: &str = "ai-browser-key";

/// The rule the seeded AI finding is of: the browser rule of the `ai-app` domain.
pub const AI_RULE: &str = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";

/// The browser package's manifest: the AI library stack detection arms the domain on.
const PACKAGE_JSON: &str = "{\n  \"name\": \"acme-portal-web\",\n  \"private\": true,\n  \"dependencies\": {\n    \"openai\": \"^4.0.0\"\n  }\n}\n";

/// The literal call: the client is built in the browser with the key, inside the function that
/// calls the model. `KEY` is replaced with [`made_up_key`].
const ASSISTANT_TS: &str = "// The Acme portal's reply helper: a made-up browser module.\n\
import OpenAI from \"openai\";\n\
\n\
export async function suggestReply(question: string) {\n\
  const client = new OpenAI({ apiKey: \"KEY\", dangerouslyAllowBrowser: true });\n\
  return client.chat.completions.create({\n\
    model: \"acme-chat-small-3\",\n\
    messages: [{ role: \"user\", content: `Suggest a reply to: ${question}` }],\n\
  });\n\
}\n";

/// The call whose model id the caller passes: the code does not settle it.
const TRANSLATE_TS: &str = "// The Acme portal's translator: a made-up browser module.\n\
import OpenAI from \"openai\";\n\
\n\
const client = new OpenAI({ baseURL: \"/api/model\", dangerouslyAllowBrowser: false });\n\
\n\
export async function translate(model: string, text: string) {\n\
  return client.chat.completions.create({\n\
    model,\n\
    messages: [{ role: \"user\", content: `Translate to French: ${text}` }],\n\
  });\n\
}\n";

/// The paths of the browser package's files.
pub const PACKAGE_JSON_PATH: &str = "web/package.json";
pub const ASSISTANT_PATH: &str = "web/src/assistant.ts";
pub const TRANSLATE_PATH: &str = "web/src/translate.ts";

/// The prompt words of the two calls: what the lane must never show.
pub const PROMPT_WORDS: [&str; 2] = ["Suggest a reply to", "Translate to French"];

/// The made-up key the browser client is built with, put together here so no secret-shaped text
/// sits in the source. The same on every seed.
pub fn made_up_key() -> String {
    let body: String = (0..32)
        .map(|i| char::from(b"0123456789abcdef"[(i * 7 + 3) % 16]))
        .collect();
    ["sk", "proj", "acme", body.as_str()].join("-")
}

/// The browser package's files, path and text, with the key put in.
pub fn ai_files() -> Vec<(String, String)> {
    vec![
        (PACKAGE_JSON_PATH.to_string(), PACKAGE_JSON.to_string()),
        (
            ASSISTANT_PATH.to_string(),
            ASSISTANT_TS.replace("KEY", &made_up_key()),
        ),
        (TRANSLATE_PATH.to_string(), TRANSLATE_TS.to_string()),
    ]
}

/// The line of the client built with the key in [`ASSISTANT_TS`], 1-based: where the browser
/// rule's finding is, inside `suggestReply`.
fn key_line() -> usize {
    ASSISTANT_TS
        .lines()
        .position(|l| l.contains("dangerouslyAllowBrowser: true"))
        .map_or(1, |i| i + 1)
}

/// Add the browser rule's finding at the client built with the key: the site the AI lane links
/// to the literal call. It is rated high, so it carries the owner's decision (#1133): the seed
/// is the `clean` project and the gate holds nothing.
pub(super) fn adopt(fixture: &mut Fixture) {
    let line = key_line();
    let snippet = ASSISTANT_TS
        .lines()
        .nth(line - 1)
        .unwrap_or_default()
        .replace("KEY", "<the app's key>");
    fixture.run.sites.push(SiteSpec {
        id: AI_SITE_ID.to_string(),
        path: ASSISTANT_PATH.to_string(),
        line,
        rule_id: AI_RULE.to_string(),
        severity: "high".to_string(),
        title: "The browser builds a model client with the app's key".to_string(),
        body: "The key ships to every visitor of the page. Call the model from the app's server \
               and send the browser only the answer."
            .to_string(),
        snippet,
        effort: None,
        confidence: None,
        category: None,
        stage1: None,
        evidence_unverified: None,
        duplicate_of: None,
        flagged_by: Vec::new(),
        merged_into: None,
        reason: None,
    });
    fixture.overlays.decisions.push(DecisionSpec {
        site: Some(AI_SITE_ID.to_string()),
        node_of: None,
        level: None,
        state: DecisionState::Confirmed,
        reason: String::new(),
        decided_by: "reviewer".to_string(),
        decided_at: "2026-11-03T09:30:00Z".to_string(),
        needed_me: None,
    });
}
