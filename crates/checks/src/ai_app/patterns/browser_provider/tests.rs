//! Tests for the browser rule (#371): each planted case with its negative twin. Made-up repos
//! only (`acme-*`); every key is a fake.

use super::*;
use crate::arch_checker::{ViolationGrade, SEVERITY_HIGH};

fn check(pairs: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    BrowserProviderChecker.check(&RepoView {
        spec: "acme/acme-chat",
        files: &files,
    })
}

fn one(path: &str, content: &str) -> Vec<ArchViolation> {
    check(&[(path, content)])
}

const CLIENT_FLAG: &str = "\"use client\";\n\
import OpenAI from \"openai\";\n\
\n\
const acmeKey = \"acme-demo-key\";\n\
export const client = new OpenAI({ apiKey: acmeKey, dangerouslyAllowBrowser: true });\n";

// ── Case 1: the SDK switch ──────────────────────────────────────────────────────────────────

#[test]
fn a_client_component_with_the_flag_is_caught_on_the_flag_line() {
    let v = one("web/src/components/ChatBox.tsx", CLIENT_FLAG);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].rule_id, RULE_BROWSER_PROVIDER_CALLS);
    assert_eq!(v[0].file, "web/src/components/ChatBox.tsx");
    assert_eq!(v[0].line, 5);
    assert_eq!(v[0].severity, SEVERITY_HIGH);
    assert_eq!(v[0].grade, ViolationGrade::Defect);
    assert!(
        v[0].message.contains("dangerouslyAllowBrowser"),
        "{}",
        v[0].message
    );
}

#[test]
fn the_flag_on_its_own_line_of_a_multi_line_constructor_is_reported_there() {
    let src = "import Anthropic from \"@anthropic-ai/sdk\";\n\
const client = new Anthropic({\n\
  apiKey: acmeKey,\n\
  dangerouslyAllowBrowser:\n    true,\n\
});\n";
    let v = one("src/lib/acme-ai.ts", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 4);
}

#[test]
fn a_quoted_option_name_is_the_same_switch() {
    let src = "const c = new OpenAI({ \"dangerouslyAllowBrowser\": true });\n";
    assert_eq!(one("src/lib/acme-ai.ts", src).len(), 1);
}

#[test]
fn the_flag_in_a_file_that_is_not_server_only_is_caught() {
    // `src/lib/` decides nothing by itself: the switch says the client is meant for a browser.
    let src = "export const c = new OpenAI({ apiKey: k, dangerouslyAllowBrowser: true });\n";
    assert_eq!(one("src/lib/acme-ai.ts", src).len(), 1);
}

#[test]
fn the_flag_in_a_comment_or_a_string_is_not_caught() {
    for src in [
        "\"use client\";\n// never set dangerouslyAllowBrowser: true\nexport {};\n",
        "\"use client\";\n/* dangerouslyAllowBrowser: true */\nexport {};\n",
        "\"use client\";\nconst tip = \"dangerouslyAllowBrowser: true is unsafe\";\n",
        "\"use client\";\nconst tip = `dangerouslyAllowBrowser: true`;\n",
    ] {
        let v = one("web/src/components/Notes.tsx", src);
        assert!(v.is_empty(), "{src}: {v:?}");
    }
}

#[test]
fn the_flag_assigned_true_after_construction_is_caught() {
    let v = one(
        "web/src/components/ChatBox.tsx",
        "const opts = {};\nopts.dangerouslyAllowBrowser = true;\n",
    );
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 2);
}

/// A file cut off inside the constructor (no closing parenthesis): the call runs to the end of
/// the file, so the key is still read.
#[test]
fn a_constructor_left_open_still_reads_its_key() {
    let v = one(
        "web/src/components/ChatBox.tsx",
        "const c = new OpenAI({\n  apiKey: process.env.NEXT_PUBLIC_OPENAI_KEY,\n  dangerouslyAllowBrowser: true,\n",
    );
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(
        v[0].message.contains(RULE_PUBLIC_ENV_PREFIX),
        "{}",
        v[0].message
    );
}

/// The same for a fetch cut off before its closing parenthesis: the header is still read.
#[test]
fn a_fetch_left_open_still_reads_its_header() {
    let v = one(
        "web/src/components/QuickAsk.tsx",
        "\"use client\";\nfetch(\"https://api.openai.com/v1/responses\", {\n  headers: { Authorization: key },\n",
    );
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 2);
}

#[test]
fn the_checker_answers_for_its_rule_over_js_and_ts_files() {
    use crate::arch_checker::ArchChecker;
    assert_eq!(
        BrowserProviderChecker.rule_ids(),
        &[RULE_BROWSER_PROVIDER_CALLS]
    );
    assert_eq!(
        BrowserProviderChecker.interest_globs(),
        crate::ai_app::patterns::JS_TS_GLOBS
    );
}

#[test]
fn the_flag_set_to_false_or_to_a_variable_is_not_caught() {
    for src in [
        "const c = new OpenAI({ dangerouslyAllowBrowser: false });\n",
        "const c = new OpenAI({ dangerouslyAllowBrowser: isDemo });\n",
        "const c = new OpenAI({ dangerouslyAllowBrowser: trueish });\n",
        "if (opts.dangerouslyAllowBrowser === true) {}\n",
    ] {
        let v = one("web/src/components/ChatBox.tsx", src);
        assert!(v.is_empty(), "{src}: {v:?}");
    }
}

#[test]
fn the_same_constructor_in_server_code_is_not_caught() {
    let body = "import OpenAI from \"openai\";\n\
export const client = new OpenAI({ apiKey: process.env.ACME_KEY, dangerouslyAllowBrowser: true });\n";
    for path in [
        "web/pages/api/chat.ts",
        "web/app/api/chat/route.ts",
        "server/ai.ts",
        "supabase/functions/chat/index.ts",
    ] {
        let v = one(path, body);
        assert!(v.is_empty(), "{path}: {v:?}");
    }
    let directive = format!("\"use server\";\n{body}");
    assert!(one("web/src/components/Act.tsx", &directive).is_empty());
}

#[test]
fn test_code_is_not_read() {
    for path in [
        "web/src/components/ChatBox.test.tsx",
        "web/__tests__/ChatBox.tsx",
        "web/e2e/chat.ts",
    ] {
        assert!(one(path, CLIENT_FLAG).is_empty(), "{path}");
    }
    assert!(one("node_modules/acme-sdk/index.js", CLIENT_FLAG).is_empty());
}

// ── Double reporting with JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 ─────────────────────────────

#[test]
fn a_key_from_a_public_prefixed_variable_gets_one_finding_that_points_to_the_other_rule() {
    let src = "\"use client\";\n\
const key = process.env.NEXT_PUBLIC_ACME_OPENAI_KEY;\n\
export const client = new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true });\n";
    let v = one("web/src/components/ChatBox.tsx", src);
    assert_eq!(v.len(), 1, "one finding, for the switch only: {v:?}");
    assert_eq!(v[0].line, 3);
    assert_eq!(v[0].rule_id, RULE_BROWSER_PROVIDER_CALLS);
    assert!(
        v[0].message
            .contains("JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1"),
        "{}",
        v[0].message
    );
    // Nothing on the key's own line: that is the other rule's finding.
    assert!(v.iter().all(|f| f.line != 2), "{v:?}");
}

#[test]
fn every_public_prefix_that_rule_lists_is_pointed_to() {
    for var in [
        "process.env.NEXT_PUBLIC_K",
        "import.meta.env.VITE_K",
        "process.env.REACT_APP_K",
        "process.env.VUE_APP_K",
        "process.env.GATSBY_K",
        "PUBLIC_K",
    ] {
        let src =
            format!("const c = new OpenAI({{ apiKey: {var}, dangerouslyAllowBrowser: true }});\n");
        let v = one("web/src/components/A.tsx", &src);
        assert_eq!(v.len(), 1, "{var}");
        assert!(
            v[0].message
                .contains("JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1"),
            "{var}"
        );
    }
}

#[test]
fn a_plain_key_gets_no_pointer() {
    let v = one("web/src/components/ChatBox.tsx", CLIENT_FLAG);
    assert!(
        !v[0]
            .message
            .contains("JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1"),
        "{}",
        v[0].message
    );
}

// ── Case 2: a direct call to a model host ───────────────────────────────────────────────────

const CLIENT_FETCH: &str = "\"use client\";\n\
export async function ask(q: string) {\n\
  const res = await fetch(\"https://api.anthropic.com/v1/messages\", {\n\
    method: \"POST\",\n\
    headers: { \"x-api-key\": acmeKey, \"content-type\": \"application/json\" },\n\
    body: JSON.stringify({ q }),\n\
  });\n\
  return res.json();\n\
}\n";

#[test]
fn a_use_client_fetch_to_a_model_host_with_an_auth_header_is_caught_at_the_host() {
    let v = one("web/src/components/QuickAsk.tsx", CLIENT_FETCH);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 3);
    assert_eq!(v[0].rule_id, RULE_BROWSER_PROVIDER_CALLS);
    assert!(
        v[0].message.contains("api.anthropic.com"),
        "{}",
        v[0].message
    );
}

#[test]
fn the_same_fetch_without_an_auth_header_is_not_caught() {
    let src = "\"use client\";\n\
export const ask = () => fetch(\"https://api.anthropic.com/v1/messages\", {\n\
  method: \"POST\",\n\
  headers: { \"content-type\": \"application/json\" },\n\
});\n";
    let v = one("web/src/components/QuickAsk.tsx", src);
    assert!(v.is_empty(), "{v:?}");
}

#[test]
fn every_auth_header_shape_counts() {
    for header in [
        "Authorization: `Bearer ${k}`",
        "authorization: k",
        "\"Authorization\": k",
        "'x-api-key': k",
        "\"api-key\": k",
        "\"x-goog-api-key\": k",
    ] {
        let src = format!(
            "\"use client\";\nfetch(\"https://api.openai.com/v1/chat/completions\", {{ headers: {{ {header} }} }});\n"
        );
        let v = one("web/src/components/A.tsx", &src);
        assert_eq!(v.len(), 1, "{header}: {v:?}");
    }
}

#[test]
fn an_axios_call_counts_like_a_fetch() {
    for call in [
        "axios.post(\"https://api.openai.com/v1/chat/completions\", body, { headers: { Authorization: k } })",
        "axios({ url: \"https://api.mistral.ai/v1/chat/completions\", headers: { Authorization: k } })",
        "axios.create({ baseURL: \"https://api.groq.com/openai/v1\", headers: { Authorization: k } })",
        "window.fetch(\"https://api.openai.com/v1/responses\", { headers: { Authorization: k } })",
    ] {
        let src = format!("\"use client\";\nexport const r = {call};\n");
        let v = one("web/src/components/A.tsx", &src);
        assert_eq!(v.len(), 1, "{call}: {v:?}");
        assert_eq!(v[0].line, 2);
    }
}

#[test]
fn a_url_and_headers_held_in_same_file_constants_are_followed_one_step() {
    let src = "\"use client\";\n\
const ACME_URL = \"https://api.openai.com/v1/chat/completions\";\n\
const headers = { Authorization: `Bearer ${acmeKey}` };\n\
export const ask = () => fetch(ACME_URL, { method: \"POST\", headers });\n";
    let v = one("web/src/components/A.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 2, "reported at the host literal");
}

/// The whole call is read, up to its closing parenthesis: a binding passed as the last
/// argument is followed like any other.
#[test]
fn the_options_passed_last_are_followed_one_step() {
    let src = "\"use client\";\n\
const options = { method: \"POST\", headers: { \"x-api-key\": acmeKey } };\n\
export const ask = () => fetch(\"https://api.anthropic.com/v1/messages\", options);\n";
    let v = one("web/src/components/A.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 3);
}

/// The same for the switch: the call it sits in is read whole, so a public key passed after
/// it, last, is still pointed to.
#[test]
fn the_key_passed_last_in_the_switchs_call_is_pointed_to() {
    let src = "\"use client\";\n\
const keyConfig = { apiKey: process.env.VITE_ACME_OPENAI_KEY };\n\
export const client = new OpenAI(Object.assign({ dangerouslyAllowBrowser: true }, keyConfig));\n";
    let v = one("web/src/components/ChatBox.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(
        v[0].message.contains(RULE_PUBLIC_ENV_PREFIX),
        "{}",
        v[0].message
    );
}

#[test]
fn a_client_calling_its_own_endpoint_is_not_caught() {
    let src = "\"use client\";\n\
// The server route talks to api.openai.com; the browser only calls our own endpoint.\n\
export const ask = (t: string) => fetch(\"/api/chat\", {\n\
  method: \"POST\",\n\
  headers: { Authorization: `Bearer ${sessionToken}` },\n\
});\n";
    let v = one("web/src/components/ChatPanel.tsx", src);
    assert!(v.is_empty(), "{v:?}");
}

#[test]
fn a_host_that_only_appears_in_a_comment_inside_the_call_is_not_caught() {
    let src = "\"use client\";\n\
fetch(\"/api/chat\", { // proxies https://api.openai.com\n\
  headers: { Authorization: k },\n\
});\n";
    assert!(one("web/src/components/A.tsx", src).is_empty());
}

#[test]
fn a_model_host_fetch_from_server_code_is_not_caught() {
    for path in [
        "supabase/functions/greeting/index.ts",
        "web/app/api/chat/route.ts",
        "web/pages/api/chat.ts",
    ] {
        let src = CLIENT_FETCH.trim_start_matches("\"use client\";\n");
        assert!(one(path, src).is_empty(), "{path}");
    }
}

#[test]
fn a_model_host_fetch_needs_the_file_to_be_browser_code() {
    // Unlike the switch, a plain fetch says nothing about where it runs: an undecided file is
    // never a Defect, but it is not silent either. It is one Not assessed row at the host, with
    // the reason the runtime is not determined.
    let src = CLIENT_FETCH.trim_start_matches("\"use client\";\n");
    let v = one("src/lib/acme-ask.ts", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::NotAssessed);
    assert_eq!(v[0].rule_id, RULE_BROWSER_PROVIDER_CALLS);
    assert_eq!(v[0].line, 2);
    assert!(
        v[0].message.contains(super::super::runtime::NOT_SHOWN),
        "{}",
        v[0].message
    );
    assert!(
        v[0].message.contains("api.anthropic.com"),
        "{}",
        v[0].message
    );
    assert!(v.iter().all(|f| f.grade != ViolationGrade::Defect));
    assert_eq!(
        one("web/pages/index.tsx", src).len(),
        1,
        "pages/ is browser code"
    );
    assert_eq!(one("web/src/components/Ask.tsx", src).len(), 1);
}

#[test]
fn an_undecided_file_with_no_auth_header_has_no_row() {
    let src = "export async function ask(q: string) {\n\
  return fetch(\"https://api.anthropic.com/v1/messages\", {\n\
    method: \"POST\",\n\
    body: JSON.stringify({ q }),\n\
  });\n\
}\n";
    let v = one("src/lib/acme-ask.ts", src);
    assert!(v.is_empty(), "{v:?}");
}

#[test]
fn a_file_the_highlighter_cannot_read_is_one_not_assessed_row() {
    // A line longer than the highlighter reads: the file is skipped, so nothing in it is known.
    let pad = "x".repeat(25_000);
    let src = format!(
        "const pad = \"{pad}\";\nexport const ask = () => fetch(\"https://api.openai.com/v1/chat\", {{ headers: {{ Authorization: k }} }});\n"
    );
    for path in ["web/src/components/Ask.tsx", "src/lib/acme-ask.ts"] {
        let v = one(path, &src);
        assert_eq!(v.len(), 1, "{path}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{path}");
        assert_eq!(v[0].line, 1, "{path}");
        assert!(
            v[0].message.contains("could not be read"),
            "{}",
            v[0].message
        );
    }
    // Server code is not this rule's to read, readable or not.
    assert!(one("web/app/api/chat/route.ts", &src).is_empty());
    // Nothing worth reading: no row.
    let plain = format!("const pad = \"{pad}\";\n");
    assert!(one("src/lib/pad.ts", &plain).is_empty());
}

#[test]
fn a_fetch_inside_a_pages_server_data_function_is_server_code() {
    // getServerSideProps, getStaticProps and getStaticPaths run only on the server and are
    // removed from the client bundle.
    for head in [
        "export async function getServerSideProps(ctx) {\n",
        "export const getStaticProps = async ({ params }) => {\n",
        "export const getStaticPaths: GetStaticPaths = async () => {\n",
    ] {
        let src = format!(
            "export default function Page() {{ return null; }}\n\
{head}\
  const res = await fetch(\"https://api.openai.com/v1/chat/completions\", {{\n\
    headers: {{ Authorization: `Bearer ${{process.env.ACME_OPENAI_KEY}}` }},\n\
  }});\n\
  return {{ props: {{}} }};\n\
}}\n"
        );
        let v = one("web/pages/chat.tsx", &src);
        assert!(v.is_empty(), "{head}: {v:?}");
    }
}

#[test]
fn the_same_fetch_in_the_page_component_of_a_pages_file_is_caught() {
    // The twin: the page component itself ships to the browser.
    let src = "export default function Page() {\n\
  const ask = () => fetch(\"https://api.openai.com/v1/chat/completions\", {\n\
    headers: { Authorization: acmeKey },\n\
  });\n\
  return null;\n\
}\n\
export async function getServerSideProps() {\n\
  return { props: {} };\n\
}\n";
    let v = one("web/pages/chat.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
    assert_eq!(v[0].line, 2);
    // A call to a function of that name is not its definition.
    let src = "export default function Page() {\n\
  getServerSideProps();\n\
  const ask = () => fetch(\"https://api.openai.com/v1/chat/completions\", {\n\
    headers: { Authorization: acmeKey },\n\
  });\n\
  return null;\n\
}\n";
    let v = one("web/pages/chat.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
}

const COMPONENT_FETCH: &str = "export function Ask() {\n\
  const go = () => fetch(\"https://api.openai.com/v1/chat/completions\", {\n\
    headers: { Authorization: acmeKey },\n\
  });\n\
  return null;\n\
}\n";

#[test]
fn a_components_file_in_an_app_router_repo_is_not_decided_by_its_path() {
    // In an app-router repo a component without "use client" is a server component unless a
    // client component imports it, so its path decides nothing: Not assessed, never a Defect.
    let v = check(&[
        (
            "web/app/layout.tsx",
            "export default function L() { return null; }\n",
        ),
        (
            "web/app/page.tsx",
            "import { Ask } from \"../src/components/Ask\";\n",
        ),
        ("web/src/components/Ask.tsx", COMPONENT_FETCH),
    ]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].file, "web/src/components/Ask.tsx");
    assert_eq!(v[0].grade, ViolationGrade::NotAssessed);
    assert_eq!(v[0].line, 2);
}

#[test]
fn a_client_components_file_in_an_app_router_repo_is_still_caught() {
    // The twin: the directive decides, and a component a client component imports is browser
    // code through the imports.
    let client = format!("\"use client\";\n{COMPONENT_FETCH}");
    let v = check(&[
        (
            "web/app/page.tsx",
            "export default function P() { return null; }\n",
        ),
        ("web/src/components/Ask.tsx", &client),
    ]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
    assert_eq!(v[0].line, 3);
    let v = check(&[
        (
            "web/app/page.tsx",
            "export default function P() { return null; }\n",
        ),
        (
            "web/src/components/Box.tsx",
            "\"use client\";\nimport { Ask } from \"./Ask\";\n",
        ),
        ("web/src/components/Ask.tsx", COMPONENT_FETCH),
    ]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].file, "web/src/components/Ask.tsx");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
    // With no app router, src/components is browser code by its path, as before.
    let v = one("web/src/components/Ask.tsx", COMPONENT_FETCH);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
}

#[test]
fn a_helper_imported_only_by_a_client_component_is_browser_code() {
    let helper = CLIENT_FETCH.trim_start_matches("\"use client\";\n");
    let v = check(&[
        (
            "web/app/chat/Box.tsx",
            "\"use client\";\nimport { ask } from \"../../lib/ask\";\nexport const Box = () => ask(\"hi\");\n",
        ),
        ("web/lib/ask.ts", helper),
    ]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].file, "web/lib/ask.ts");
    // The same helper also imported by a route handler is not browser-only: its runtime is
    // not determined, so it is Not assessed, never a Defect.
    let v = check(&[
        (
            "web/app/chat/Box.tsx",
            "\"use client\";\nimport { ask } from \"../../lib/ask\";\n",
        ),
        (
            "web/app/api/chat/route.ts",
            "import { ask } from \"../../../lib/ask\";\n",
        ),
        ("web/lib/ask.ts", helper),
    ]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].file, "web/lib/ask.ts");
    assert_eq!(v[0].grade, ViolationGrade::NotAssessed);
}

#[test]
fn two_calls_through_one_host_constant_are_one_finding() {
    let src = "\"use client\";\n\
const ACME_URL = \"https://api.openai.com/v1/chat/completions\";\n\
const headers = { Authorization: k };\n\
export const a = () => fetch(ACME_URL, { headers });\n\
export const b = () => fetch(ACME_URL, { headers });\n";
    assert_eq!(one("web/src/components/A.tsx", src).len(), 1);
}

// ── Client-read text ────────────────────────────────────────────────────────────────────────

#[test]
fn the_finding_text_follows_the_client_text_rules() {
    let mut texts: Vec<String> = one("web/src/components/ChatBox.tsx", CLIENT_FLAG)
        .into_iter()
        .chain(one("web/src/components/QuickAsk.tsx", CLIENT_FETCH))
        .map(|v| v.message)
        .collect();
    let public =
        "const c = new OpenAI({ apiKey: process.env.VITE_K, dangerouslyAllowBrowser: true });\n";
    texts.extend(
        one("web/src/components/A.tsx", public)
            .into_iter()
            .map(|v| v.message),
    );
    assert_eq!(texts.len(), 3);
    for text in texts {
        assert!(
            !text.contains('\u{2014}') && !text.contains('\u{2013}'),
            "{text}"
        );
        assert!(!text.to_lowercase().contains("camerata"), "{text}");
        assert!(!text.to_lowercase().contains("scan"), "{text}");
        assert!(text.contains("server endpoint"), "names the fix: {text}");
        assert!(text.contains("rotate"), "{text}");
    }
}
