//! Whose key it is: the designs the rule text calls correct are never accused, and the app's own
//! key still is, however it reaches the client. Made-up code; every key is a fake.

use super::*;
use crate::arch_checker::ViolationGrade;

const COMPONENT: &str = "web/src/components/Chat.tsx";

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    BrowserProviderChecker.check(&RepoView {
        spec: "acme/acme-chat",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn grades(content: &str) -> Vec<ViolationGrade> {
    rows(COMPONENT, content)
        .into_iter()
        .map(|v| v.grade)
        .collect()
}

fn assert_all(grade: ViolationGrade, samples: &[&str]) {
    for sample in samples {
        let got = grades(sample);
        assert_eq!(got, vec![grade], "expected {grade:?} for:\n{sample}");
    }
}

// ── Correct designs: held for a person, never accused ───────────────────────────────────────

/// Each sample is one held row that says the rule text calls it correct.
fn assert_called_correct(samples: &[&str]) {
    for path in [COMPONENT, "src/lib/ai.ts"] {
        for sample in samples {
            let v = rows(path, sample);
            assert_eq!(v.len(), 1, "{path}: {sample}");
            assert_eq!(v[0].grade, ViolationGrade::Review, "{path}: {sample}");
            let said = "The rule text calls this correct because";
            assert!(v[0].message.contains(said), "{}", v[0].message);
        }
    }
}

#[test]
fn a_client_of_the_apps_own_server_with_a_stand_in_key_is_held_as_correct() {
    assert_called_correct(
        &[
            "const c = new OpenAI({ baseURL: \"/api/ai\", apiKey: \"unused\", dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ baseURL: `${window.location.origin}/api/ai`, apiKey: \"placeholder\", dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ baseURL: window.location.origin + \"/api/ai\", apiKey: \"\", dangerouslyAllowBrowser: true });\n",
            "const c = new Anthropic({ baseURL: \"/api/claude\", dangerouslyAllowBrowser: true });\n",
            "import { GoogleGenAI } from \"@google/genai\";\nconst c = new GoogleGenAI({ apiKey: \"unused\", httpOptions: { baseUrl: \"/api/gemini\" } });\n",
        ],
    );
}

#[test]
fn a_model_on_the_visitors_own_computer_is_held_as_correct() {
    assert_called_correct(
        &[
            "const c = new OpenAI({ baseURL: \"http://localhost:11434/v1\", apiKey: \"ollama\", dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ baseURL: \"http://127.0.0.1:1234/v1\", apiKey: \"lm-studio\", dangerouslyAllowBrowser: true });\n",
        ],
    );
}

#[test]
fn a_key_that_visitors_type_in_is_held_not_accused() {
    assert_all(
        ViolationGrade::Review,
        &[
            "export function Chat({ userKey }) {\n  const c = new OpenAI({ apiKey: userKey, dangerouslyAllowBrowser: true });\n}\n",
            "const apiKey = localStorage.getItem(\"openai-api-key\") ?? \"\";\nconst c = new Anthropic({ apiKey, dangerouslyAllowBrowser: true });\n",
            "const [apiKey, setApiKey] = useState(\"\");\nconst c = new OpenAI({ apiKey, dangerouslyAllowBrowser: true });\n",
            // The input's sample text shows what a key looks like; it is not one.
            "const [apiKey, setApiKey] = useState(\"\");\nconst c = new OpenAI({ apiKey, dangerouslyAllowBrowser: true });\nexport const F = () => <KeyInput apiKey={apiKey} placeholder=\"sk-...\" onChange={setApiKey} />;\n",
            "export const ask = (key) => fetch(\"https://api.openai.com/v1/responses\", { headers: { Authorization: `Bearer ${key}` } });\n",
            "import { GoogleGenAI } from \"@google/genai\";\nexport const make = (visitorKey) => new GoogleGenAI({ apiKey: visitorKey });\n",
        ],
    );
}

#[test]
fn a_short_lived_token_from_the_apps_server_is_held_not_accused() {
    assert_all(
        ViolationGrade::Review,
        &[
            "const data = await (await fetch(\"/session\")).json();\nconst EPHEMERAL_KEY = data.value;\nawait fetch(\"https://api.openai.com/v1/realtime/calls\", { method: \"POST\", body: sdp, headers: { Authorization: `Bearer ${EPHEMERAL_KEY}`, \"Content-Type\": \"application/sdp\" } });\n",
            "import { GoogleGenAI } from \"@google/genai\";\nconst token = await (await fetch(`${import.meta.env.VITE_API_URL}/live-token`)).json();\nconst c = new GoogleGenAI({ apiKey: token.name });\n",
        ],
    );
}

#[test]
fn a_session_for_the_apps_own_server_is_held_not_accused() {
    assert_all(
        ViolationGrade::Review,
        &[
            "const c = new OpenAI({ baseURL: \"/api/ai\", apiKey: session.access_token, dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ baseURL: `${import.meta.env.VITE_SUPABASE_URL}/functions/v1/ai`, apiKey: import.meta.env.VITE_SUPABASE_ANON_KEY, dangerouslyAllowBrowser: true });\n",
        ],
    );
}

#[test]
fn a_held_row_names_the_correct_designs_and_the_fix() {
    let samples = [
        "const c = new OpenAI({ apiKey: userKey, dangerouslyAllowBrowser: true });\n",
        "export const ask = (key) => fetch(\"https://api.openai.com/v1/responses\", { headers: { Authorization: key } });\n",
        "const c = new GoogleGenAI({ apiKey: userKey });\n",
    ];
    for sample in samples {
        let v = rows(COMPONENT, sample);
        assert_eq!(v.len(), 1, "{sample}");
        for part in ["type in", "short-lived token", "server endpoint", "rotate"] {
            assert!(v[0].message.contains(part), "{part}: {}", v[0].message);
        }
        assert!(!v[0].message.contains('\u{2014}'), "{}", v[0].message);
    }
}

#[test]
fn the_switch_in_a_file_whose_runtime_is_not_shown_is_held() {
    let literal = "export const c = new OpenAI({ apiKey: \"acme-demo-key\", dangerouslyAllowBrowser: true });\n";
    let v = rows("src/lib/ai.ts", literal);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Review);
    assert!(
        v[0].message.contains(super::super::runtime::NOT_SHOWN),
        "{}",
        v[0].message
    );
    // A public-prefixed key says the same thing the switch does: it is meant for the browser.
    let public = "export const c = new OpenAI({ apiKey: import.meta.env.VITE_OPENAI_KEY, dangerouslyAllowBrowser: true });\n";
    let v = rows("src/lib/ai.ts", public);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
}

// ── The app's own key: still accused ────────────────────────────────────────────────────────

#[test]
fn the_apps_own_key_is_a_defect_however_it_is_bound() {
    assert_all(
        ViolationGrade::Defect,
        &[
            "const c = new OpenAI({ apiKey: process.env.OPENAI_API_KEY, dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ apiKey: process.env.EXPO_PUBLIC_OPENAI, dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ apiKey: \"sk-proj-abc\", dangerouslyAllowBrowser: true });\n",
            "const a = import.meta.env.VITE_OPENAI_KEY;\nconst b = a;\nconst d = b;\nconst c = new OpenAI({ apiKey: d, dangerouslyAllowBrowser: true });\n",
            "const config = {\n  openai: { url: \"/x\" },\n  key: import.meta.env.VITE_OPENAI_KEY,\n};\nconst c = new OpenAI({ apiKey: config.key, dangerouslyAllowBrowser: true });\n",
            "let key = \"\";\nkey = import.meta.env.VITE_OPENAI_KEY;\nconst c = new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ dangerouslyAllowBrowser: true });\nc.apiKey = import.meta.env.VITE_OPENAI_KEY;\n",
            "const opts = { apiKey: import.meta.env.VITE_OPENAI_KEY };\nopts.dangerouslyAllowBrowser = true;\nconst c = new OpenAI(opts);\n",
            "const h = new Headers([[\"Authorization\", \"Bearer \" + import.meta.env.VITE_OPENAI_KEY]]);\nfetch(\"https://api.openai.com/v1/responses\", { headers: h });\n",
        ],
    );
}

// Hostile: a real fault shaped to look like one of the correct designs.
#[test]
fn the_apps_own_key_behind_a_correct_looking_design_is_still_a_defect() {
    assert_all(
        ViolationGrade::Defect,
        &[
            // The visitor's key with the app's key as the fallback.
            "const c = new OpenAI({ apiKey: userKey || import.meta.env.VITE_OPENAI_KEY, dangerouslyAllowBrowser: true });\n",
            // A name that claims a short-lived token over a key in the code.
            "const ephemeralToken = \"sk-ant-api03-abc\";\nfetch(\"https://api.anthropic.com/v1/messages\", { headers: { \"x-api-key\": ephemeralToken } });\n",
            // The app's own server, and the provider's key shipped to call it.
            "const c = new OpenAI({ baseURL: \"/api/ai\", apiKey: import.meta.env.VITE_OPENAI_KEY, dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ baseURL: \"/api/ai\", apiKey: \"unused\", defaultHeaders: { Authorization: `Bearer ${import.meta.env.VITE_OPENAI_KEY}` }, dangerouslyAllowBrowser: true });\n",
            "const key = import.meta.env.VITE_OPENAI_KEY;\nconst c = new OpenAI({ baseURL: \"/api/ai\", apiKey: key, dangerouslyAllowBrowser: true });\n",
            // The app's own server, and a real key where the stand-in belongs.
            "const c = new OpenAI({ baseURL: \"/api/ai\", apiKey: \"sk-proj-abc\", dangerouslyAllowBrowser: true });\n",
            "const c = new Anthropic({ baseURL: \"http://localhost:8080\", apiKey: \"unused\", authToken: import.meta.env.VITE_ANTHROPIC_KEY, dangerouslyAllowBrowser: true });\n",
            // A key put together from parts, and one hidden in a call.
            "const c = new OpenAI({ apiKey: [\"sk-\", \"abc\", \"def\"].join(\"\"), dangerouslyAllowBrowser: true });\n",
            "const c = new OpenAI({ apiKey: atob(\"c2stcHJvai1hYmNkZWZnaGlqa2xtbm9wcXJzdHV2d3h5ejEy\"), dangerouslyAllowBrowser: true });\n",
            // ANON in the name does not make a secret public.
            "const c = new OpenAI({ apiKey: process.env.NEXT_PUBLIC_ANON_SECRET_KEY, dangerouslyAllowBrowser: true });\n",
            // The visitor's key in a comment only.
            "const c = new OpenAI({ /* userKey */ apiKey: \"acme-demo-key\", dangerouslyAllowBrowser: true });\n",
        ],
    );
}

// Hostile: a client that only looks like one of the app's own server never goes silent.
#[test]
fn a_client_whose_address_only_looks_like_the_apps_own_is_never_silent() {
    for sample in [
        "const c = new OpenAI({ baseURL: \"//api.openai.com/v1\", apiKey: \"abcd\", dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ baseURL: \"http://localhost.example.com/v1\", apiKey: \"abcd\", dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ baseURL: \"http://localhost:80@example.com/v1\", apiKey: \"abcd\", dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ baseURL: `${window.location.origin}.example.com/v1`, apiKey: \"abcd\", dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ baseURL: dev ? \"/api\" : \"https://api.openai.com/v1\", apiKey: \"abcd\", dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ baseURL: \"/api\", apiKey: \"abcd\", ...rest, dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ /* baseURL: \"/api\", */ apiKey: \"abcd\", dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ meta: { baseURL: \"/api\" }, apiKey: \"abcd\", dangerouslyAllowBrowser: true });\n",
        "const proxy = { baseURL: \"/api\" };\nconst c = new OpenAI({ apiKey: \"abcd\", dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ baseURL: \"/api\", apiKey: \"abcd\", dangerouslyAllowBrowser: true });\nc.baseURL = provider;\n",
    ] {
        assert_eq!(grades(sample).len(), 1, "{sample}");
    }
}
