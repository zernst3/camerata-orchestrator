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

/// Only the key is read for the pointer: a public variable in another option (a proxy URL) is
/// not the key, so it gets no pointer. The shorthand `{ apiKey }` is the key.
#[test]
fn only_the_api_key_option_decides_the_pointer() {
    let other_option = "\"use client\";\n\
const acmeKey = \"acme-demo-key\";\n\
export const client = new OpenAI({ apiKey: acmeKey, baseURL: process.env.NEXT_PUBLIC_ACME_PROXY_URL, dangerouslyAllowBrowser: true });\n";
    let v = one("web/src/components/ChatBox.tsx", other_option);
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(
        !v[0].message.contains(RULE_PUBLIC_ENV_PREFIX),
        "{}",
        v[0].message
    );
    let bound_url = "\"use client\";\n\
const proxy = process.env.VITE_ACME_PROXY_URL;\n\
export const client = new OpenAI({ apiKey: acmeKey, baseURL: proxy, dangerouslyAllowBrowser: true });\n";
    let v = one("web/src/components/ChatBox.tsx", bound_url);
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(
        !v[0].message.contains(RULE_PUBLIC_ENV_PREFIX),
        "{}",
        v[0].message
    );
    for key in [
        "const apiKey = process.env.NEXT_PUBLIC_ACME_KEY;\nexport const client = new OpenAI({ apiKey, dangerouslyAllowBrowser: true });\n",
        "export const client = new OpenAI({ \"apiKey\": import.meta.env.VITE_ACME_KEY, dangerouslyAllowBrowser: true });\n",
        "export const client = new OpenAI({\n  apiKey:\n    process.env.REACT_APP_ACME_KEY,\n  dangerouslyAllowBrowser: true,\n});\n",
    ] {
        let v = one("web/src/components/ChatBox.tsx", key);
        assert_eq!(v.len(), 1, "{key}: {v:?}");
        assert!(v[0].message.contains(RULE_PUBLIC_ENV_PREFIX), "{key}: {}", v[0].message);
    }
}

/// The key's value is read whole and no further: brackets and commas inside it belong to it,
/// and it ends where its object does.
#[test]
fn the_key_value_is_read_to_its_own_end() {
    for key in [
        "pick(other, process.env.NEXT_PUBLIC_ACME_KEY)",
        "keys(cfg).find(Boolean) ?? process.env.NEXT_PUBLIC_ACME_KEY",
    ] {
        let src = format!(
            "export const c = new OpenAI({{ dangerouslyAllowBrowser: true, apiKey: {key} }});\n"
        );
        let v = one("web/src/components/ChatBox.tsx", &src);
        assert_eq!(v.len(), 1, "{key}: {v:?}");
        assert!(
            v[0].message.contains(RULE_PUBLIC_ENV_PREFIX),
            "{key}: {}",
            v[0].message
        );
    }
    let after =
        "export const c = new OpenAI({ dangerouslyAllowBrowser: true, apiKey: load(acmeKey) });\n\
const proxy = process.env.NEXT_PUBLIC_ACME_PROXY_URL;\n";
    let v = one("web/src/components/ChatBox.tsx", after);
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(
        !v[0].message.contains(RULE_PUBLIC_ENV_PREFIX),
        "{}",
        v[0].message
    );
}

/// A constructor cut off before its closing parenthesis still follows the binding it names.
#[test]
fn a_constructor_left_open_still_follows_its_key_binding() {
    let src = "\"use client\";\n\
const keyConfig = { apiKey: process.env.VITE_ACME_OPENAI_KEY };\n\
export const client = new OpenAI(Object.assign({ dangerouslyAllowBrowser: true }, keyConfig\n";
    let v = one("web/src/components/ChatBox.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(
        v[0].message.contains(RULE_PUBLIC_ENV_PREFIX),
        "{}",
        v[0].message
    );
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

/// The host is read from where the request goes: the first argument, or a `url` or `baseURL`
/// option. A provider URL in the body of a call to the app's own endpoint is data, not the
/// destination.
#[test]
fn a_provider_url_in_the_body_of_a_call_to_the_apps_own_endpoint_is_not_caught() {
    let src = "\"use client\";\n\
export const ask = (t: string) => fetch(\"/api/chat\", {\n\
  method: \"POST\",\n\
  headers: { Authorization: `Bearer ${sessionToken}` },\n\
  body: JSON.stringify({ upstream: \"https://api.openai.com/v1/chat/completions\", t }),\n\
});\n";
    assert!(one("web/src/components/ChatPanel.tsx", src).is_empty());
    let bound = "\"use client\";\n\
const payload = { upstream: \"https://api.openai.com/v1/chat/completions\" };\n\
export const ask = () => axios.post(\"/api/chat\", payload, { headers: { Authorization: k } });\n";
    assert!(one("web/src/components/ChatPanel.tsx", bound).is_empty());
    let config = "\"use client\";\n\
const request = { url: \"/api/chat\", data: { upstream: \"https://api.openai.com/v1\" }, headers: { Authorization: k } };\n\
export const ask = () => axios(request);\n";
    assert!(one("web/src/components/ChatPanel.tsx", config).is_empty());
    let inline = "\"use client\";\n\
export const ask = () => axios({ url: \"/api/chat\", data: { upstream: \"https://api.openai.com/v1\" }, headers: { Authorization: k } });\n";
    assert!(one("web/src/components/ChatPanel.tsx", inline).is_empty());
}

/// The twin: the same destination named by a `url` option, or by a bound config object's
/// `url`, is still the host.
#[test]
fn a_model_host_in_a_url_option_is_caught() {
    let src = "\"use client\";\n\
const request = {\n\
  url: \"https://api.openai.com/v1/chat/completions\",\n\
  headers: { Authorization: k },\n\
};\n\
export const ask = () => axios(request);\n";
    let v = one("web/src/components/A.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 3);
    let bound_host = "\"use client\";\n\
const ACME_BASE = \"https://api.groq.com/openai/v1\";\n\
export const api = axios.create({ baseURL: ACME_BASE, headers: { Authorization: k } });\n";
    let v = one("web/src/components/A.tsx", bound_host);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 2);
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
        // Every refusal the highlighter has is named, not only the one that applied here.
        for named in ["could not be read", "time", "line length", "nesting"] {
            assert!(v[0].message.contains(named), "{named}: {}", v[0].message);
        }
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
    // removed from the client bundle. The typed shapes the Next.js docs show put a type's `{`
    // before the body (a generic, `satisfies`, a return type); a session wrapper puts the body
    // inside a call.
    for (head, tail) in [
        ("export async function getServerSideProps(ctx) {\n", "}\n"),
        ("export const getStaticProps = async ({ params }) => {\n", "}\n"),
        ("export const getStaticPaths: GetStaticPaths = async () => {\n", "}\n"),
        (
            "export const getServerSideProps: GetServerSideProps<{ repo: Repo }> = async () => {\n",
            "}\n",
        ),
        (
            "export const getServerSideProps: GetServerSideProps<{\n  repo: Repo;\n}> = async () => {\n",
            "}\n",
        ),
        (
            "export const getServerSideProps = (async () => {\n",
            "}) satisfies GetServerSideProps<{ repo: Repo }>;\n",
        ),
        (
            "export async function getStaticProps(): Promise<{ props: Props }> {\n",
            "}\n",
        ),
        (
            "export async function getStaticProps({ params }: { params: P }): Promise<{\n  props: Props;\n}> {\n",
            "}\n",
        ),
        (
            "export const getServerSideProps = withIronSessionSsr(async (ctx) => {\n",
            "});\n",
        ),
        (
            "export async function getStaticProps (ctx): Promise<{ props: Props } | { notFound: true }> {\n",
            "}\n",
        ),
        (
            "export async function getStaticProps <P extends Params> (ctx: Ctx<P>): Promise<\n  Result<P> & { revalidate: number }\n> {\n",
            "}\n",
        ),
    ] {
        let src = format!(
            "export default function Page() {{ return null; }}\n\
{head}\
  const res = await fetch(\"https://api.openai.com/v1/chat/completions\", {{\n\
    headers: {{ Authorization: `Bearer ${{process.env.ACME_OPENAI_KEY}}` }},\n\
  }});\n\
  return {{ props: {{}} }};\n\
{tail}"
        );
        let v = one("web/pages/chat.tsx", &src);
        assert!(v.is_empty(), "{head}: {v:?}");
    }
}

/// The server range of a typed `const` ends with its statement: the page component after it is
/// still browser code, and so is a page after a bare `let` that never gets a body.
#[test]
fn the_page_component_after_a_typed_server_data_function_is_still_caught() {
    for head in [
        "export const getServerSideProps: GetServerSideProps<{ repo: Repo }> = async () => {\n  return { props: {} };\n}\n",
        "export async function getStaticProps(): Promise<{ props: Props }> {\n  return { props: {} };\n}\n",
        "let getStaticProps\n",
        // An overload signature has no body: the next function is not its body.
        "export function getStaticProps(): Promise<Result>;\n",
    ] {
        let src = format!(
            "{head}\
export default function Page() {{\n\
  const ask = () => fetch(\"https://api.openai.com/v1/chat/completions\", {{\n\
    headers: {{ Authorization: acmeKey }},\n\
  }});\n\
  return null;\n\
}}\n"
        );
        let v = one("web/pages/chat.tsx", &src);
        assert_eq!(v.len(), 1, "{head}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::Defect, "{head}");
    }
}

/// A declaration the file ends in before any body is no server range, and reading it stops at
/// the end of the file.
#[test]
fn a_server_data_function_cut_off_at_the_end_of_the_file_has_no_body() {
    let src = "export default function Page() {\n\
  const ask = () => fetch(\"https://api.openai.com/v1/chat/completions\", { headers: { Authorization: k } });\n\
  return null;\n\
}\n\
export async function getStaticProps(): Promise<Props>";
    let v = one("web/pages/chat.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 2);
}

/// Only a file under `pages/` has server data functions: the same name elsewhere is an ordinary
/// function, and a call in it is read by the file's runtime.
#[test]
fn a_server_data_function_name_outside_pages_is_not_server_code() {
    let src = "\"use client\";\n\
export async function getServerSideProps() {\n\
  return fetch(\"https://api.openai.com/v1/chat/completions\", { headers: { Authorization: k } });\n\
}\n";
    let v = one("web/src/components/Ask.tsx", src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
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
        assert!(text.contains("re-run the inspection"), "{text}");
    }
}

// ── Runtime per package and the worker runtime (#786) ──────────────────────────────────────

#[test]
fn a_switch_in_a_vite_package_beside_an_app_router_package_is_caught() {
    // The switch is caught in any file that is not server code, so this was a Defect before
    // #786 too: it pins that reading the runtime per package keeps it one.
    let body = "import OpenAI from \"openai\";\n\
export const client = new OpenAI({ apiKey: k, dangerouslyAllowBrowser: true });\n";
    let v = check(&[
        (
            "site/package.json",
            "{\"dependencies\": {\"next\": \"15.0.0\"}}",
        ),
        ("site/app/page.tsx", "export default function Page() {}\n"),
        (
            "kiosk/package.json",
            "{\"devDependencies\": {\"vite\": \"5.0.0\"}}",
        ),
        ("kiosk/src/components/Ask.tsx", body),
    ]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
    assert_eq!(v[0].file, "kiosk/src/components/Ask.tsx");
}

#[test]
fn the_switch_in_a_queue_worker_is_not_caught() {
    let body = "import { Worker } from \"bullmq\";\nimport OpenAI from \"openai\";\n\
export const client = new OpenAI({ apiKey: k, dangerouslyAllowBrowser: true });\n\
export const w = new Worker(\"acme\", async () => client);\n";
    let v = one("src/components/digest.ts", body);
    assert!(v.is_empty(), "{v:?}");
    // Twin: the same file without the worker is browser code by its path, and caught.
    let plain = "import OpenAI from \"openai\";\n\
export const client = new OpenAI({ apiKey: k, dangerouslyAllowBrowser: true });\n";
    assert_eq!(one("src/components/digest.ts", plain).len(), 1);
}

#[test]
fn a_model_host_fetch_in_a_vite_package_beside_an_app_router_package_is_a_defect() {
    // #807's known limit: an app router in one package used to open every src/components/ file
    // in the repo, so this fetch, which needs browser code, was one Not assessed row. Read per
    // package, the Vite package's component is browser code and the fetch is a Defect.
    let src = CLIENT_FETCH.trim_start_matches("\"use client\";\n");
    let v = check(&[
        (
            "site/package.json",
            "{\"dependencies\": {\"next\": \"15.0.0\"}}",
        ),
        ("site/app/page.tsx", "export default function Page() {}\n"),
        ("kiosk/package.json", "{\"name\": \"acme-kiosk\"}"),
        ("kiosk/src/components/Ask.tsx", src),
    ]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
    assert_eq!(v[0].file, "kiosk/src/components/Ask.tsx");
}

/// A model gateway is a model host like any other (#723): a key sent to it from the browser ships
/// to every visitor.
#[test]
fn a_key_sent_to_an_app_builders_gateway_from_the_browser_is_a_finding() {
    let page = "\"use client\";\nexport const ask = (m) => fetch(\"https://ai.gateway.lovable.dev/v1/chat/completions\", { method: \"POST\", headers: { Authorization: `Bearer ${KEY}` }, body: JSON.stringify({ model: \"google/gemini-2.5-flash\", messages: m }) });\n";
    let files = vec![("src/components/Ask.tsx".to_string(), page.to_string())];
    let found = BrowserProviderChecker.check(&RepoView {
        spec: "acme/acme-shop",
        files: &files,
    });
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].line, found[0].grade), (2, ViolationGrade::Defect));
}
