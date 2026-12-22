//! Tests for the browser rule's Gemini case (#810): a Gemini SDK client built with a key in code
//! that runs in the browser. Each planted case with its clean twin, both package names and the
//! common import forms. Made-up repos only (`acme-*`); every key is a fake.

use crate::ai_app::patterns::browser_provider::{
    BrowserProviderChecker, RULE_BROWSER_PROVIDER_CALLS, RULE_PUBLIC_ENV_PREFIX,
};
use crate::ai_app::patterns::runtime::NOT_SHOWN;
use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH, SEVERITY_INFO,
};

fn check(pairs: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    BrowserProviderChecker.check(&RepoView {
        spec: "acme/acme-help",
        files: &files,
    })
}

fn one(path: &str, content: &str) -> Vec<ArchViolation> {
    check(&[(path, content)])
}

/// One Defect at `line`, for this rule.
fn assert_one_defect(v: &[ArchViolation], line: usize, what: &str) {
    assert_eq!(v.len(), 1, "{what}: {v:?}");
    assert_eq!(v[0].rule_id, RULE_BROWSER_PROVIDER_CALLS, "{what}");
    assert_eq!(v[0].grade, ViolationGrade::Defect, "{what}");
    assert_eq!(v[0].severity, SEVERITY_HIGH, "{what}");
    assert_eq!(v[0].line, line, "{what}: {v:?}");
}

const COMPONENT: &str = "web/src/components/AcmeHelper.tsx";

/// The planted case: `@google/genai`, a named import, a key from a plain variable.
const GENAI_CLIENT: &str = "\"use client\";\n\
import { GoogleGenAI } from \"@google/genai\";\n\
\n\
const acmeKey = \"acme-demo-key\";\n\
const ai = new GoogleGenAI({ apiKey: acmeKey });\n\
\n\
export async function askAcme(q: string) {\n\
  return ai.models.generateContent({ model: \"acme-flash-1\", contents: q });\n\
}\n";

/// The same with the older `@google/generative-ai`, whose key is the constructor's first
/// argument.
const LEGACY_CLIENT: &str = "\"use client\";\n\
import { GoogleGenerativeAI } from \"@google/generative-ai\";\n\
\n\
const genAI = new GoogleGenerativeAI(\"acme-demo-key\");\n\
export const model = genAI.getGenerativeModel({ model: \"acme-flash-1\" });\n";

// ── Browser code: reported ──────────────────────────────────────────────────────────────────

#[test]
fn a_genai_client_with_a_key_in_a_component_is_reported_at_the_constructor() {
    let v = one(COMPONENT, GENAI_CLIENT);
    assert_one_defect(&v, 5, "@google/genai");
    assert_eq!(v[0].file, COMPONENT);
    for named in [
        "Gemini",
        "GoogleGenAI",
        "browser",
        "server endpoint",
        "rotate",
    ] {
        assert!(v[0].message.contains(named), "{named}: {}", v[0].message);
    }
}

#[test]
fn a_legacy_client_with_a_key_in_a_component_is_reported_at_the_constructor() {
    let v = one(COMPONENT, LEGACY_CLIENT);
    assert_one_defect(&v, 4, "@google/generative-ai");
    assert!(
        v[0].message.contains("GoogleGenerativeAI"),
        "{}",
        v[0].message
    );
}

/// The import forms clients write, for both packages: named (and aliased), namespace, default
/// (used as a namespace), CommonJS `require` (destructured, aliased, whole) and a dynamic
/// `import()`. The constructor is always on line 3.
#[test]
fn every_common_import_form_of_both_packages_is_read() {
    let forms = [
        "import { GoogleGenAI } from \"@google/genai\";\n\n\
         const ai = new GoogleGenAI({ apiKey: k });\n",
        "import { GoogleGenAI as Gemini } from '@google/genai';\n\n\
         const ai = new Gemini({ apiKey: k });\n",
        "import * as genai from \"@google/genai\";\n\n\
         const ai = new genai.GoogleGenAI({ apiKey: k });\n",
        "import genai from \"@google/genai\";\n\n\
         const ai = new genai.GoogleGenAI({ apiKey: k });\n",
        "const { GoogleGenAI } = require(\"@google/genai\");\n\n\
         const ai = new GoogleGenAI({ apiKey: k });\n",
        "const { GoogleGenAI: Gemini } = require(\"@google/genai\");\n\n\
         const ai = new Gemini({ apiKey: k });\n",
        "const genai = require(\"@google/genai\");\n\n\
         const ai = new genai.GoogleGenAI({ apiKey: k });\n",
        "const { GoogleGenAI } = await import(\"@google/genai\");\n\n\
         const ai = new GoogleGenAI({ apiKey: k });\n",
        "import { GoogleGenerativeAI } from \"@google/generative-ai\";\n\n\
         const g = new GoogleGenerativeAI(k);\n",
        "import { GoogleGenerativeAI as Legacy } from \"@google/generative-ai\";\n\n\
         const g = new Legacy(k);\n",
        "import * as legacy from \"@google/generative-ai\";\n\n\
         const g = new legacy.GoogleGenerativeAI(k);\n",
        "import legacy from \"@google/generative-ai\";\n\n\
         const g = new legacy.GoogleGenerativeAI(k);\n",
        "const { GoogleGenerativeAI } = require('@google/generative-ai');\n\n\
         const g = new GoogleGenerativeAI(k);\n",
        "const legacy = require(\"@google/generative-ai\");\n\n\
         const g = new legacy.GoogleGenerativeAI(k);\n",
        "import Default, { GoogleGenerativeAI as G } from \"@google/generative-ai\";\n\n\
         const g = new G(k);\n",
        "import * as $genai from \"@google/genai\";\n\n\
         const ai = new $genai.GoogleGenAI({ apiKey: k });\n",
        "const _genai = require(\"@google/genai\");\n\n\
         const ai = new _genai.GoogleGenAI({ apiKey: k });\n",
        "const $genai = require(\"@google/genai\");\n\n\
         const ai = new $genai.GoogleGenAI({ apiKey: k });\n",
        "const { GoogleGenAI: Gemini } = await import(\"@google/genai\");\n\n\
         const ai = new Gemini({ apiKey: k });\n",
        "const p = import(\"@google/genai\").then(\n  (genai) =>\n    new genai.GoogleGenAI({ apiKey: k }),\n);\n",
        "const p = import(\"@google/genai\").then(\n  genai =>\n    new genai.GoogleGenAI({ apiKey: k }),\n);\n",
        "const p = import(\"@google/genai\").then(\n  async (genai) =>\n    new genai.GoogleGenAI({ apiKey: k }),\n);\n",
        "const p = import(\"@google/genai\").then(\n  function (genai) {\n    return new genai.GoogleGenAI({ apiKey: k }); },\n);\n",
        "const p = import(\"@google/genai\").then(\n  ({ GoogleGenAI }) =>\n    new GoogleGenAI({ apiKey: k }),\n);\n",
        "const p = import(\"@google/genai\").then(\n  ({ GoogleGenAI: G }) =>\n    new G({ apiKey: k }),\n);\n",
        "const p = import(\"@google/genai\").then(\n  ({ GoogleGenAI: G, Modality }) =>\n    new G({ apiKey: k }),\n);\n",
        "const p = import(\"@google/generative-ai\").then(\n  (legacy) =>\n    new legacy.GoogleGenerativeAI(k),\n);\n",
        "const p = import(\"@google/generative-ai\").then(\n  ({ GoogleGenerativeAI: L }) =>\n    new L(k),\n);\n",
    ];
    for src in forms {
        let src = format!("\"use client\";\n{src}");
        assert_one_defect(&one(COMPONENT, &src), 4, &src);
    }
}

#[test]
fn a_key_through_a_same_file_options_binding_is_read() {
    let src = "\"use client\";\n\
import { GoogleGenAI } from \"@google/genai\";\n\
const options = { apiKey: acmeKey, apiVersion: \"v1alpha\" };\n\
export const ai = new GoogleGenAI(options);\n";
    assert_one_defect(&one(COMPONENT, src), 4, "options binding");
}

#[test]
fn a_multi_line_constructor_is_reported_at_its_first_line() {
    let src = "\"use client\";\n\
import { GoogleGenAI } from \"@google/genai\";\n\
export const ai = new GoogleGenAI({\n\
  vertexai: true,\n\
  apiKey: acmeKey,\n\
});\n";
    assert_one_defect(&one(COMPONENT, src), 3, "multi-line");
}

#[test]
fn browser_paths_and_imports_decide_as_for_the_rest_of_the_rule() {
    let body = GENAI_CLIENT.trim_start_matches("\"use client\";\n");
    // `pages/` outside `pages/api/` is browser code, and so is `src/components/` with no app
    // router: no directive needed.
    assert_one_defect(&one("web/pages/help.tsx", body), 4, "pages/");
    assert_one_defect(&one(COMPONENT, body), 4, "src/components/");
    // A file the path leaves open, imported only by a component, is browser code.
    let v = check(&[
        ("web/src/lib/acme-gemini.ts", body),
        (
            "web/src/components/Ask.tsx",
            "import { askAcme } from \"../lib/acme-gemini\";\nexport {};\n",
        ),
    ]);
    assert_one_defect(&v, 4, "imported by a component");
    assert_eq!(v[0].file, "web/src/lib/acme-gemini.ts");
}

// ── Server code: skipped ────────────────────────────────────────────────────────────────────

#[test]
fn the_same_client_in_server_code_is_not_reported() {
    let body = GENAI_CLIENT.trim_start_matches("\"use client\";\n");
    let legacy = LEGACY_CLIENT.trim_start_matches("\"use client\";\n");
    for path in [
        "web/app/api/help/route.ts",
        "web/pages/api/help.ts",
        "server/gemini.ts",
        "src/lib/gemini.server.ts",
        "supabase/functions/help/index.ts",
        "netlify/functions/help.ts",
    ] {
        assert!(one(path, body).is_empty(), "{path}");
        assert!(one(path, legacy).is_empty(), "{path}");
    }
    let directive = format!("\"use server\";\n{body}");
    assert!(one(COMPONENT, &directive).is_empty());
    // A file imported only by server code is server code.
    let v = check(&[
        ("lib/acme-gemini.ts", body),
        (
            "app/api/help/route.ts",
            "import { askAcme } from \"../../../lib/acme-gemini\";\n",
        ),
    ]);
    assert!(v.is_empty(), "{v:?}");
}

#[test]
fn a_client_inside_a_pages_server_data_function_is_not_reported() {
    let src = "import { GoogleGenAI } from \"@google/genai\";\n\
export async function getServerSideProps() {\n\
  const ai = new GoogleGenAI({ apiKey: process.env.ACME_GEMINI_KEY });\n\
  return { props: {} };\n\
}\n\
export default function Help() { return null; }\n";
    let v = one("web/pages/help.tsx", src);
    assert!(v.is_empty(), "{v:?}");
}

// ── Runtime not determined: Not assessed ────────────────────────────────────────────────────

#[test]
fn a_keyed_client_in_a_file_whose_runtime_is_not_determined_is_not_assessed() {
    for (src, line, class) in [
        (GENAI_CLIENT, 4, "GoogleGenAI"),
        (LEGACY_CLIENT, 3, "GoogleGenerativeAI"),
    ] {
        let body = src.trim_start_matches("\"use client\";\n");
        let v = one("src/lib/acme-gemini.ts", body);
        assert_eq!(v.len(), 1, "{class}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{class}");
        assert_eq!(v[0].severity, SEVERITY_INFO, "{class}");
        assert_eq!(v[0].rule_id, RULE_BROWSER_PROVIDER_CALLS, "{class}");
        assert_eq!(v[0].line, line, "{class}");
        assert!(v[0].message.starts_with("Not assessed"), "{}", v[0].message);
        assert!(v[0].message.contains(NOT_SHOWN), "{}", v[0].message);
        assert!(v[0].message.contains(class), "{}", v[0].message);
    }
}

#[test]
fn a_client_with_no_key_in_an_undecided_file_has_no_row() {
    let src = "import { GoogleGenAI } from \"@google/genai\";\nconst ai = new GoogleGenAI({});\n";
    let v = one("src/lib/acme-gemini.ts", src);
    assert!(v.is_empty(), "{v:?}");
}

// ── No key: not reported (the rule's position, #810) ────────────────────────────────────────

/// A client built with no key holds nothing to steal. In a browser the SDK has no server
/// environment to read a key from (`@google/genai` reads `GEMINI_API_KEY` and
/// `GOOGLE_API_KEY` in Node.js only), so such a client either fails or talks to an endpoint the
/// app controls, such as its own proxy. Not reported.
#[test]
fn a_client_with_no_key_in_browser_code_is_not_reported() {
    for ctor in [
        "new GoogleGenAI()",
        "new GoogleGenAI({})",
        "new GoogleGenAI({ httpOptions: { baseUrl: \"/api/gemini\" } })",
        "new GoogleGenAI({ vertexai: true, project: \"acme-help\", location: \"us-central1\" })",
        "new GoogleGenerativeAI()",
        "new GoogleGenerativeAI(\"\")",
    ] {
        let src = format!(
            "\"use client\";\n\
             import {{ GoogleGenAI }} from \"@google/genai\";\n\
             import {{ GoogleGenerativeAI }} from \"@google/generative-ai\";\n\
             export const ai = {ctor};\n"
        );
        let v = one(COMPONENT, &src);
        assert!(v.is_empty(), "{ctor}: {v:?}");
    }
    // A same-file binding with no key is settled too.
    let src = "\"use client\";\n\
import { GoogleGenAI } from \"@google/genai\";\n\
const opts = { httpOptions: { baseUrl: \"/api/gemini\" } };\n\
export const ai = new GoogleGenAI(opts);\n";
    assert!(one(COMPONENT, src).is_empty());
}

/// Options the file does not show (a parameter, a spread, an import) may hold a key: never a
/// Defect, never silent.
#[test]
fn options_the_file_does_not_show_are_not_assessed_in_browser_code() {
    for (ctor, what) in [
        ("new GoogleGenAI(config)", "a parameter"),
        ("new GoogleGenAI({ ...config })", "a spread"),
        ("new GoogleGenAI(loadOptions())", "a call"),
    ] {
        let src = format!(
            "\"use client\";\n\
             import {{ GoogleGenAI }} from \"@google/genai\";\n\
             export function make(config) {{ return {ctor}; }}\n"
        );
        let v = one(COMPONENT, &src);
        assert_eq!(v.len(), 1, "{what}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{what}");
        assert_eq!(v[0].line, 3, "{what}");
        assert!(v[0].message.contains("not shown"), "{}", v[0].message);
    }
    // The legacy client's only argument is the key, so any argument is a key.
    let src = "\"use client\";\n\
import { GoogleGenerativeAI } from \"@google/generative-ai\";\n\
export function make(key) { return new GoogleGenerativeAI(key); }\n";
    assert_one_defect(&one(COMPONENT, src), 3, "legacy key parameter");
}

// ── The public environment variable rule: pointed to, not repeated ──────────────────────────

#[test]
fn a_key_from_a_public_prefixed_variable_points_to_that_rule() {
    for src in [
        "\"use client\";\nimport { GoogleGenAI } from \"@google/genai\";\n\
         const ai = new GoogleGenAI({ apiKey: import.meta.env.VITE_ACME_GEMINI_KEY });\n",
        "\"use client\";\nimport { GoogleGenAI } from \"@google/genai\";\n\
         const apiKey = process.env.NEXT_PUBLIC_ACME_GEMINI_KEY;\n\
         const ai = new GoogleGenAI({ apiKey });\n",
        "\"use client\";\nimport { GoogleGenerativeAI } from \"@google/generative-ai\";\n\
         const g = new GoogleGenerativeAI(process.env.REACT_APP_ACME_GEMINI_KEY);\n",
    ] {
        let v = one(COMPONENT, src);
        assert_eq!(v.len(), 1, "{src}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::Defect);
        assert!(
            v[0].message.contains(RULE_PUBLIC_ENV_PREFIX),
            "{}",
            v[0].message
        );
    }
    // A plain variable is not pointed anywhere.
    let v = one(COMPONENT, GENAI_CLIENT);
    assert!(!v[0].message.contains(RULE_PUBLIC_ENV_PREFIX));
}

// ── Never read ──────────────────────────────────────────────────────────────────────────────

#[test]
fn mentions_in_comments_and_strings_are_not_read() {
    for src in [
        "\"use client\";\n// const ai = new GoogleGenAI({ apiKey: k });\nexport {};\n",
        "\"use client\";\n/* new GoogleGenerativeAI(k) */\nexport {};\n",
        "\"use client\";\nconst tip = \"new GoogleGenAI({ apiKey: k })\";\n",
        "\"use client\";\nconst tip = `new GoogleGenerativeAI(k)`;\n",
    ] {
        let v = one(COMPONENT, src);
        assert!(v.is_empty(), "{src}: {v:?}");
    }
}

#[test]
fn test_vendored_and_built_code_is_not_read() {
    for path in [
        "web/src/components/AcmeHelper.test.tsx",
        "web/__tests__/AcmeHelper.tsx",
        "node_modules/@google/genai/dist/web/index.mjs",
        "web/.next/static/chunks/help.js",
    ] {
        assert!(one(path, GENAI_CLIENT).is_empty(), "{path}");
    }
}

#[test]
fn another_class_with_an_api_key_option_is_not_a_gemini_client() {
    let src = "\"use client\";\n\
import { GoogleGenAI } from \"@google/genai\";\n\
import { AcmeSearch } from \"acme-search\";\n\
const search = new AcmeSearch({ apiKey: k });\n";
    let v = one(COMPONENT, src);
    assert!(v.is_empty(), "{v:?}");
}

/// A `new x.GoogleGenAI(..)` through a receiver the file binds to no import cannot be told from
/// a Gemini namespace the file does not show: not assessed in browser or undetermined code,
/// silent in server code. A receiver bound to another package's import is decidable and silent.
#[test]
fn a_gemini_class_through_a_receiver_bound_to_no_import_is_not_assessed() {
    for class in ["GoogleGenAI", "GoogleGenerativeAI"] {
        let src = format!(
            "\"use client\";\n\
             import {{ GoogleGenAI }} from \"@google/genai\";\n\
             const other = new acme.{class}({{ apiKey: k }});\n"
        );
        let v = one(COMPONENT, &src);
        assert_eq!(v.len(), 1, "{class}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{class}");
        assert_eq!(v[0].line, 3, "{class}");
        assert!(v[0].message.contains(class), "{}", v[0].message);
        let body = src.trim_start_matches("\"use client\";\n");
        let v = one("src/lib/acme-gemini.ts", body);
        assert_eq!(v.len(), 1, "{class} undetermined: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{class}");
        assert!(one("web/app/api/help/route.ts", body).is_empty(), "{class}");
        let bound = format!(
            "\"use client\";\n\
             import {{ GoogleGenAI }} from \"@google/genai\";\n\
             import * as acme from \"acme-sdk\";\n\
             const other = new acme.{class}({{ apiKey: k }});\n"
        );
        assert!(one(COMPONENT, &bound).is_empty(), "{class} bound elsewhere");
    }
}

#[test]
fn a_file_the_highlighter_cannot_read_that_names_a_gemini_sdk_is_one_not_assessed_row() {
    let pad = "x".repeat(25_000);
    let src = format!(
        "const pad = \"{pad}\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\nconst ai = new GoogleGenAI({{ apiKey: k }});\n"
    );
    let v = one(COMPONENT, &src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::NotAssessed);
    assert_eq!(v[0].line, 1);
    assert!(v[0].message.contains("Gemini"), "{}", v[0].message);
    assert!(one("web/app/api/help/route.ts", &src).is_empty());
}

// ── Kill tests from the mutation run (#810) ─────────────────────────────────────────────────

/// A constructor cut off before its closing parenthesis still reads the options binding it
/// names.
#[test]
fn a_constructor_left_open_still_reads_its_options_binding() {
    let src = "\"use client\";\n\
import { GoogleGenAI } from \"@google/genai\";\n\
const opts = { apiKey: acmeKey };\n\
const ai = new GoogleGenAI(opts";
    assert_one_defect(&one(COMPONENT, src), 4, "left open");
}

/// A same-file binding with no key settles the options, whatever characters its name uses.
#[test]
fn a_keyless_binding_named_with_dollar_or_underscore_is_settled() {
    for name in ["$opts", "_opts", "opts_2"] {
        let src = format!(
            "\"use client\";\n\
             import {{ GoogleGenAI }} from \"@google/genai\";\n\
             const {name} = {{ httpOptions: {{ baseUrl: \"/api/assist\" }} }};\n\
             export const ai = new GoogleGenAI({name});\n"
        );
        let v = one(COMPONENT, &src);
        assert!(v.is_empty(), "{name}: {v:?}");
    }
}

/// A same-file options binding settles "no key" only when it is declared once and never written
/// after: a later write, or a second binding of the name (a parameter), may be the one used.
#[test]
fn an_options_binding_that_may_hold_a_key_is_not_assessed() {
    for (what, body) in [
        (
            "a property written later",
            "const config = {};\nif (k) config.apiKey = k;\n",
        ),
        (
            "an index written later",
            "const config = {};\nconfig[\"apiKey\"] = k;\n",
        ),
        (
            "a name assigned later",
            "let config = {};\nconfig = { apiKey: k };\n",
        ),
        (
            "Object.assign",
            "const config = {};\nObject.assign(config, { apiKey: k });\n",
        ),
    ] {
        let src = format!(
            "\"use client\";\n\
             import {{ GoogleGenAI }} from \"@google/genai\";\n\
             {body}export const ai = new GoogleGenAI(config);\n"
        );
        let line = src.lines().count();
        let v = one(COMPONENT, &src);
        assert_eq!(v.len(), 1, "{what}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{what}");
        assert_eq!(v[0].line, line, "{what}");
    }
}

#[test]
fn an_options_binding_shadowed_by_a_parameter_is_not_assessed() {
    let src = "\"use client\";\n\
import { GoogleGenAI } from \"@google/genai\";\n\
const opts = { httpOptions: { baseUrl: \"/api/gemini\" } };\n\
export function make(opts) {\n\
  return new GoogleGenAI(opts);\n\
}\n";
    let v = one(COMPONENT, src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::NotAssessed);
    assert_eq!(v[0].line, 5);
}

/// A computed key or an `x-goog-api-key` header may carry a key: not settled as none.
#[test]
fn a_computed_key_or_a_key_header_is_not_settled_as_no_key() {
    for (what, ctor) in [
        ("a computed key", "new GoogleGenAI({ [name]: k })"),
        (
            "a key header",
            "new GoogleGenAI({ httpOptions: { headers: { \"x-goog-api-key\": k } } })",
        ),
    ] {
        let src = format!(
            "\"use client\";\n\
             import {{ GoogleGenAI }} from \"@google/genai\";\n\
             export const ai = {ctor};\n"
        );
        let v = one(COMPONENT, &src);
        assert_eq!(v.len(), 1, "{what}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{what}");
    }
}

/// The same holds one step away: a header or computed key in a same-file binding that the call
/// or the options binding names.
#[test]
fn a_key_header_bound_one_step_away_is_not_settled_as_no_key() {
    for (what, body) in [
        (
            "headers bound, named in the call",
            "const headers = { \"x-goog-api-key\": k };\n\
             export const ai = new GoogleGenAI({ httpOptions: { headers } });\n",
        ),
        (
            "headers bound, named in the options binding",
            "const headers = { \"x-goog-api-key\": k };\n\
             const opts = { httpOptions: { headers } };\n\
             export const ai = new GoogleGenAI(opts);\n",
        ),
        (
            "computed key bound",
            "const extra = { [name]: k };\n\
             export const ai = new GoogleGenAI({ httpOptions: { extra } });\n",
        ),
    ] {
        let src =
            format!("\"use client\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\n{body}");
        let line = src.lines().count();
        let v = one(COMPONENT, &src);
        assert_eq!(v.len(), 1, "{what}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{what}");
        assert_eq!(v[0].line, line, "{what}");
    }
}

/// A `require` or `import()` of another package binds its names: a receiver among them is not a
/// Gemini namespace, in a file that names a Gemini package.
#[test]
fn a_receiver_bound_by_another_packages_require_is_not_a_gemini_namespace() {
    for bind in [
        "const acme = require(\"acme-sdk\");",
        "const { acme } = require(\"acme-sdk\");",
        "const acme = await import(\"acme-sdk\");",
    ] {
        let src = format!(
            "\"use client\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\n{bind}\n\
             const other = new acme.GoogleGenAI({{ apiKey: k }});\n"
        );
        let v = one(COMPONENT, &src);
        assert!(v.is_empty(), "{bind}: {v:?}");
    }
}

/// A namespace of another package is not a Gemini namespace, even when the class name matches.
#[test]
fn a_namespace_of_another_package_is_not_read() {
    for src in [
        "\"use client\";\nimport * as acme from \"acme-sdk\";\n\
         const ai = new acme.GoogleGenAI({ apiKey: k });\n",
        "\"use client\";\nconst acme = require(\"@google/genai-acme\");\n\
         const ai = new acme.GoogleGenAI({ apiKey: k });\n",
        "\"use client\";\nconst acme = require(\"acme/@google/genai\");\n\
         const ai = new acme.GoogleGenAI({ apiKey: k });\n",
    ] {
        let v = one(COMPONENT, src);
        assert!(v.is_empty(), "{src}: {v:?}");
    }
}

#[test]
fn a_specifier_is_a_gemini_package_or_one_of_its_subpaths() {
    use super::is_gemini_specifier;
    assert!(is_gemini_specifier("@google/genai"));
    assert!(is_gemini_specifier("@google/generative-ai"));
    assert!(is_gemini_specifier("@google/genai/web"));
    assert!(!is_gemini_specifier("@google/genai-acme"));
    assert!(!is_gemini_specifier("acme/@google/genai"));
    assert!(!is_gemini_specifier("openai"));
}

#[test]
fn an_identifier_is_a_javascript_name() {
    use super::is_identifier;
    for name in ["genai", "$genai", "_genai", "g2", "$", "_"] {
        assert!(is_identifier(name), "{name}");
    }
    for text in ["", "2g", "a.b", "a b", "{ a }", "a-b", "a$-"] {
        assert!(!is_identifier(text), "{text}");
    }
}

#[test]
fn a_word_ends_the_text_only_as_a_whole_word() {
    use super::ends_with_word;
    assert!(ends_with_word("x } from", "from"));
    assert!(ends_with_word("from", "from"));
    assert!(!ends_with_word("x } afrom", "from"));
    // Shorter than the word, or not ending with it: never a panic, never a match.
    assert!(!ends_with_word("ab", "from"));
    assert!(!ends_with_word("const g = loader", "require"));
}

/// The clause of an import is read; a re-export after it binds nothing.
#[test]
fn a_re_export_has_no_import_clause() {
    use super::import_clause;
    let code = "import { a } from x;\nexport { GoogleGenAI as Gemini } from ";
    let from = code.rfind("from").unwrap();
    assert_eq!(import_clause(code, from), None);
    let code = "export const a = 1;\nimport { GoogleGenAI as Gemini } from ";
    let from = code.rfind("from").unwrap();
    assert_eq!(
        import_clause(code, from).map(str::trim),
        Some("{ GoogleGenAI as Gemini }")
    );
    assert_eq!(import_clause("x from ", 2), None);
}

#[test]
fn an_import_clause_binds_its_names() {
    use super::{read_import_clause, Bindings, GENAI_CLIENT, LEGACY_CLIENT};
    let read = |clause: &str| {
        let mut b = Bindings::default();
        read_import_clause(clause, &mut b);
        b
    };
    let b = read("{ GoogleGenAI }");
    assert_eq!(b.classes, vec![("GoogleGenAI".to_string(), GENAI_CLIENT)]);
    let b = read("Legacy, { GoogleGenerativeAI as G, type Part, Other }");
    assert_eq!(b.classes, vec![("G".to_string(), LEGACY_CLIENT)]);
    assert_eq!(b.namespaces, vec!["Legacy".to_string()]);
    let b = read("* as genai");
    assert_eq!(b.namespaces, vec!["genai".to_string()]);
    // A type-only import binds nothing a constructor can use.
    for clause in ["type { GoogleGenAI as G }", "type{ GoogleGenAI as G }"] {
        let b = read(clause);
        assert!(b.classes.is_empty() && b.namespaces.is_empty(), "{clause}");
    }
    // Brackets out of order (code the highlighter cut oddly): no panic, nothing bound.
    let b = read("} G {");
    assert!(b.classes.is_empty(), "{b:?}");
}

// ── Kill tests from the round 3 mutation run (#810) ─────────────────────────────────────────

/// A name with `_` and `$` in it is one name wherever the reading splits identifiers: a
/// namespace through `.then`, a `function` name, a whole-module `require` or an import of another
/// package and the callee of a keyless options binding.
#[test]
fn names_with_underscores_and_dollars_are_read_whole() {
    let gem = "import { GoogleGenAI } from \"@google/genai\";\n";
    // Each is a Defect on the constructor's line.
    for (what, src) in [
        (
            "namespace parameter",
            "import(\"@google/genai\").then(($g_1) => new $g_1.GoogleGenAI({ apiKey: k }));\n",
        ),
        (
            "function name",
            "import(\"@google/genai\").then(function $l_1(genai) { return new genai.GoogleGenAI({ apiKey: k }); });\n",
        ),
        (
            "a parameter that starts with async",
            "import(\"@google/genai\").then(async_x => new async_x.GoogleGenAI({ apiKey: k }));\n",
        ),
        (
            "a parameter that starts with async and a dollar",
            "import(\"@google/genai\").then(async$x => new async$x.GoogleGenAI({ apiKey: k }));\n",
        ),
    ] {
        let src = format!("\"use client\";\n{src}");
        assert_one_defect(&one(COMPONENT, &src), 2, what);
    }
    // Each is silent: the receiver is bound to another package, or the options settle as none.
    for (what, bind) in [
        ("import clause", "import * as $acme_1 from \"acme-sdk\";\n"),
        (
            "whole-module require",
            "const $acme_1 = require(\"acme-sdk\");\n",
        ),
        (
            "whole-module underscore",
            "const acme_1 = require(\"acme-sdk\");\n",
        ),
    ] {
        let recv = if bind.contains("$acme_1") {
            "$acme_1"
        } else {
            "acme_1"
        };
        let src = format!(
            "\"use client\";\n{gem}{bind}const o = new {recv}.GoogleGenAI({{ apiKey: k }});\n"
        );
        let v = one(COMPONENT, &src);
        assert!(v.is_empty(), "{what}: {v:?}");
    }
    let src = "\"use client\";\nimport * as $g_1 from \"@google/genai\";\n\
         const opts = { httpOptions: { baseUrl: \"/api/gemini\" } };\n\
         export const ai = new $g_1.GoogleGenAI(opts);\n";
    assert!(
        one(COMPONENT, src).is_empty(),
        "keyless through a namespace with $ and _"
    );
}

/// The unbound-receiver reading needs a Gemini package in the file and a Gemini class name.
#[test]
fn an_unbound_receiver_is_read_only_in_a_file_naming_a_package_and_for_a_gemini_class() {
    // The class name appears but no package does: not read.
    let src = "\"use client\";\nconst ai = new acme.GoogleGenAI({ apiKey: k });\n";
    assert!(one(COMPONENT, src).is_empty());
    // A package is named, the member is not a Gemini class: not read.
    let src = "\"use client\";\nimport { GoogleGenAI } from \"@google/genai\";\n\
               const s = new acme.AcmeSearch({ apiKey: k });\n";
    assert!(one(COMPONENT, src).is_empty());
}

// ── Round 4: survivors that were not equivalent, unseen headers, no-break space ─────────────

fn not_assessed_at(src: &str, line: usize, what: &str) {
    let v = one(COMPONENT, src);
    assert_eq!(v.len(), 1, "{what}: {v:?}");
    assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{what}");
    assert_eq!(v[0].line, line, "{what}");
}

/// A receiver bound to no import is not assessed even when the file also holds a Gemini
/// namespace (`==` to `!=` on the namespace test), when it is named `from` (the `from` word of
/// another package's import clause is not a foreign name) and when it is one letter that ends
/// the keyword before a whole-module `require` (`t` of `const`).
#[test]
fn an_unbound_receiver_is_not_assessed_beside_other_bindings() {
    not_assessed_at(
        "\"use client\";\nimport * as genai from \"@google/genai\";\n\
         const o = new acme.GoogleGenAI({ apiKey: k });\n",
        3,
        "a Gemini namespace in the file",
    );
    not_assessed_at(
        "\"use client\";\nimport { GoogleGenAI } from \"@google/genai\";\n\
         import x from \"acme-sdk\";\n\
         const o = new from.GoogleGenAI({ apiKey: k });\n",
        4,
        "a receiver named from",
    );
    not_assessed_at(
        "\"use client\";\nimport { GoogleGenAI } from \"@google/genai\";\n\
         const acme = require(\"acme-sdk\");\n\
         const o = new t.GoogleGenAI({ apiKey: k });\n",
        4,
        "a receiver named t",
    );
}

/// Header values the file does not show may carry the key: not assessed in a component. The
/// keyless twins stay silent.
#[test]
fn header_values_the_file_does_not_show_are_not_assessed() {
    for (what, body) in [
        (
            "an import",
            "import { authHeaders } from \"./auth\";\n\
             export const ai = new GoogleGenAI({ httpOptions: { headers: authHeaders } });\n",
        ),
        (
            "a call",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: buildHeaders() } });\n",
        ),
        (
            "a parameter",
            "export function Chat({ headers }) {\n\
             const ai = new GoogleGenAI({ httpOptions: { headers } });\n}\n",
        ),
        (
            "a nested option",
            "export const ai = new GoogleGenAI({ httpOptions: opts.http });\n",
        ),
        (
            "a two-step alias",
            "const base = { \"x-goog-api-key\": k };\nconst headers = base;\n\
             export const ai = new GoogleGenAI({ httpOptions: { headers } });\n",
        ),
    ] {
        let src =
            format!("\"use client\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\n{body}");
        let line = src
            .lines()
            .position(|l| l.contains("new GoogleGenAI"))
            .unwrap()
            + 1;
        not_assessed_at(&src, line, what);
    }
    for (what, body) in [
        (
            "a base url",
            "export const ai = new GoogleGenAI({ httpOptions: { baseUrl: \"/api/gemini\" } });\n",
        ),
        (
            "a literal header",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: { \"X-Trace\": id } } });\n",
        ),
    ] {
        let src = format!(
            "\"use client\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\n{body}"
        );
        let v = one(COMPONENT, &src);
        assert!(v.is_empty(), "{what}: {v:?}");
    }
}

/// A no-break space between a keyword and a name is whitespace to JavaScript and a two-byte
/// character to the reading. Each site that cuts a name out of the code gives the same result as
/// with an ordinary space, and none panics.
#[test]
fn a_no_break_space_reads_as_a_space_at_each_slice_site() {
    // read_binding_target: a whole-module require.
    let src = "\"use client\";\nconst\u{a0}genai = require(\"@google/genai\");\n\
               const ai = new genai.GoogleGenAI({ apiKey: k });\n";
    assert_one_defect(&one(COMPONENT, src), 3, "whole-module require");
    // binding_is_settled: a keyless options binding named after `new`.
    let src = "\"use client\";\nimport { GoogleGenAI } from \"@google/genai\";\n\
               const opts = { httpOptions: { baseUrl: \"/api/gemini\" } };\n\
               export const ai = new\u{a0}GoogleGenAI(opts);\n";
    assert!(one(COMPONENT, src).is_empty(), "keyless binding");
    // foreign_names: another package's whole-module require.
    let src = "\"use client\";\nimport { GoogleGenAI } from \"@google/genai\";\n\
               const\u{a0}acme = require(\"acme-sdk\");\n\
               const o = new acme.GoogleGenAI({ apiKey: k });\n";
    assert!(one(COMPONENT, src).is_empty(), "another package");
}

/// Only inline header and options literals count as shown: a bound name, a spread, a write after
/// the binding or a shadowing parameter makes the options not shown, even when every literal
/// holds nothing that looks like a key. A chain of bound keyless literals is therefore not
/// assessed too (pinned here), and the same literals written inline stay silent.
#[test]
fn only_inline_header_and_options_literals_count_as_shown() {
    for (what, body) in [
        (
            "a bound chain with a key header",
            "const headers = { \"x-goog-api-key\": key };\nconst httpOptions = { headers };\n\
             export const ai = new GoogleGenAI({ httpOptions });\n",
        ),
        (
            "a spread in a bound header literal",
            "const headers = { ...authHeaders, \"X-Client\": \"web\" };\n\
             export const ai = new GoogleGenAI({ httpOptions: { headers } });\n",
        ),
        (
            "a bound options literal with a spread",
            "const http = { ...base };\n\
             export const ai = new GoogleGenAI({ httpOptions: http });\n",
        ),
        (
            "an index write after the binding",
            "const headers = {};\nheaders[\"x-goog-api-key\"] = key;\n\
             export const ai = new GoogleGenAI({ httpOptions: { headers } });\n",
        ),
        (
            "Object.assign after the binding",
            "const headers = {};\nObject.assign(headers, authHeaders);\n\
             export const ai = new GoogleGenAI({ httpOptions: { headers } });\n",
        ),
        (
            "a reassignment",
            "let headers = {};\nheaders = authHeaders;\n\
             export const ai = new GoogleGenAI({ httpOptions: { headers } });\n",
        ),
        (
            "a parameter that shadows the binding",
            "const headers = { \"X-Trace\": id };\n\
             export function Chat({ headers }) {\n\
             const ai = new GoogleGenAI({ httpOptions: { headers } });\n}\n",
        ),
        (
            "a bound keyless chain",
            "const headers = { \"X-Trace\": id };\nconst httpOptions = { headers };\n\
             export const ai = new GoogleGenAI({ httpOptions });\n",
        ),
        (
            "a bound keyless header in the options binding",
            "const headers = { \"X-Trace\": id };\n\
             const opts = { httpOptions: { headers } };\n\
             export const ai = new GoogleGenAI(opts);\n",
        ),
        (
            "a bound keyless header at the call",
            "const headers = { \"X-Trace\": id };\n\
             export const ai = new GoogleGenAI({ httpOptions: { headers } });\n",
        ),
        (
            // A pin: this one was already not assessed before round 5.
            "a spread inside an inline header literal",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: { ...extra } } });\n",
        ),
    ] {
        let src =
            format!("\"use client\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\n{body}");
        let line = src
            .lines()
            .position(|l| l.contains("new GoogleGenAI"))
            .unwrap()
            + 1;
        not_assessed_at(&src, line, what);
    }
    // The same keyless literals written inline, at the call and in the options binding.
    for (what, body) in [
        (
            "inline at the call",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: { \"X-Trace\": id } } });\n",
        ),
        (
            "inline in the options binding",
            "const opts = { httpOptions: { headers: { \"X-Trace\": id }, baseUrl: \"/api/gemini\" } };\n\
             export const ai = new GoogleGenAI(opts);\n",
        ),
    ] {
        let src = format!(
            "\"use client\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\n{body}"
        );
        let v = one(COMPONENT, &src);
        assert!(v.is_empty(), "{what}: {v:?}");
    }
}

/// A value counts as shown only when the whole expression is one object literal whose members
/// are plain `key: value` or shorthand entries: a lookup, a member or an operator after the
/// literal, a getter, a setter, a method and a `__proto__` key all read a name the file does not
/// show. The inline twins stay silent.
#[test]
fn only_a_whole_plain_object_literal_counts_as_shown() {
    for (what, body) in [
        (
            "a lookup table for the headers",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: { dev: devHeaders, prod: prodHeaders }[mode] } });\n",
        ),
        (
            "a lookup table for httpOptions",
            "export const ai = new GoogleGenAI({ httpOptions: { dev: devHttp, prod: prodHttp }[mode] });\n",
        ),
        (
            "a lookup table for the whole options",
            "export const ai = new GoogleGenAI({ dev: devOpts, prod: prodOpts }[mode]);\n",
        ),
        (
            "a bound lookup table for the whole options",
            "const opts = { dev: devOpts, prod: prodOpts }[mode];\n\
             export const ai = new GoogleGenAI(opts);\n",
        ),
        (
            "a member after the literal",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: { a: authHeaders }.a } });\n",
        ),
        (
            "an operator after the literal",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: {} && authHeaders } });\n",
        ),
        (
            "a getter for the key",
            "export const ai = new GoogleGenAI({ get apiKey() { return import.meta.env.VITE_GEMINI_KEY; } });\n",
        ),
        (
            "a getter for the headers",
            "export const ai = new GoogleGenAI({ httpOptions: { get headers() { return authHeaders; } } });\n",
        ),
        (
            "a method for the headers",
            "export const ai = new GoogleGenAI({ httpOptions: { headers() { return authHeaders; } } });\n",
        ),
        (
            "a setter",
            "export const ai = new GoogleGenAI({ set apiKey(v) { stash = v; } });\n",
        ),
        (
            "a proto key",
            "export const ai = new GoogleGenAI({ __proto__: authOpts });\n",
        ),
        (
            "a quoted proto key in httpOptions",
            "export const ai = new GoogleGenAI({ httpOptions: { \"__proto__\": authHttp } });\n",
        ),
    ] {
        let src = format!(
            "\"use client\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\n{body}"
        );
        let line = src
            .lines()
            .position(|l| l.contains("new GoogleGenAI"))
            .unwrap()
            + 1;
        not_assessed_at(&src, line, what);
    }
    for (what, body) in [
        (
            "plain entries and a trailing comma",
            "export const ai = new GoogleGenAI({ httpOptions: { baseUrl: \"/api/gemini\", }, });\n",
        ),
        (
            "an empty headers literal",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: {} } });\n",
        ),
        (
            "a conditional inside a value",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: { \"X-A\": ok ? a : b } } });\n",
        ),
        (
            "a nested literal value",
            "export const ai = new GoogleGenAI({ httpOptions: { headers: { \"X-A\": { n: 1 } } } });\n",
        ),
    ] {
        let src = format!(
            "\"use client\";\nimport {{ GoogleGenAI }} from \"@google/genai\";\n{body}"
        );
        let v = one(COMPONENT, &src);
        assert!(v.is_empty(), "{what}: {v:?}");
    }
}

/// The shape check itself, on bare text: each guard and the entry split decide on their own, so a
/// text no whole plain literal can be is refused even when the other guards would let it through.
#[test]
fn the_shape_check_refuses_each_malformed_text_on_its_own() {
    use super::is_plain_object;
    use crate::ai_app::patterns::code::CodeView;
    let shown = |text: &str| {
        let view = CodeView::new("web/src/a.ts", text).expect("a script");
        is_plain_object(&view, 0..view.code.len())
    };
    for text in [
        "a, b}",
        "{ a: 1",
        "{ a: 1, get b() {} }",
        "{ a: 1 }.a",
        "{ a: 1 } || x",
    ] {
        assert!(!shown(text), "{text}");
    }
    for text in ["{ a: 1, b, \"c\": 2, }", "{}"] {
        assert!(shown(text), "{text}");
    }
}

// ── #925: alias, interop and line-break forms ───────────────────────────────────────────────

/// A component whose line 2 binds the package and whose later lines are `body`.
fn with_package(binding: &str, body: &str) -> String {
    format!("\"use client\";\n{binding}\n{body}\n")
}

const NAMESPACE: &str = "import * as genai from \"@google/genai\";";

#[test]
fn a_member_alias_of_the_class_is_read() {
    for body in [
        "const G = genai.GoogleGenAI;\nconst ai = new G({ apiKey: k });",
        "let G: typeof genai.GoogleGenAI = genai.GoogleGenAI\nconst ai = new G({ apiKey: k });",
        "var G = genai.default.GoogleGenAI;\nconst ai = new G({ apiKey: k });",
    ] {
        assert_one_defect(&one(COMPONENT, &with_package(NAMESPACE, body)), 4, body);
    }
    // A call of the member is not an alias of the class.
    let src = with_package(
        NAMESPACE,
        "const G = genai.GoogleGenAI.make();\nconst ai = new G({ apiKey: k });",
    );
    assert!(one(COMPONENT, &src).is_empty());
}

#[test]
fn the_class_through_a_commonjs_default_is_read() {
    let body = "const ai = new genai.default.GoogleGenAI({ apiKey: k });";
    for binding in [NAMESPACE, "const genai = require(\"@google/genai\");"] {
        assert_one_defect(&one(COMPONENT, &with_package(binding, body)), 3, binding);
    }
    // Through a receiver bound to no import the namespace is not shown.
    not_assessed_at(
        &with_package(
            "import { GoogleGenAI } from \"@google/genai\";",
            "const ai = new acme.default.GoogleGenAI({ apiKey: k });",
        ),
        3,
        "an unbound receiver through default",
    );
}

#[test]
fn a_class_destructured_from_a_bound_module_name_is_read() {
    for body in [
        "const { GoogleGenAI: G } = genai;\nconst ai = new G({ apiKey: k });",
        "const {\n  GoogleGenAI: G,\n} = genai.default;\nconst ai = new G({ apiKey: k });",
    ] {
        let line = body.lines().count() + 2;
        assert_one_defect(&one(COMPONENT, &with_package(NAMESPACE, body)), line, body);
    }
    // From another package's module the alias is not a Gemini client.
    let src = with_package(
        NAMESPACE,
        "import * as other from \"acme-sdk\";\nconst { GoogleGenAI: G } = other;\n\
         const ai = new G({ apiKey: k });",
    );
    assert!(one(COMPONENT, &src).is_empty());
}

#[test]
fn an_exported_options_binding_is_settled_like_a_plain_one() {
    for declared in ["const", "export const", "export let"] {
        let src = with_package(
            "import { GoogleGenAI } from \"@google/genai\";",
            &format!(
                "{declared} opts = {{ httpOptions: {{ baseUrl: \"/api\" }} }};\n\
                 const ai = new GoogleGenAI(opts);"
            ),
        );
        assert!(one(COMPONENT, &src).is_empty(), "{declared}");
    }
}

/// A literal whose next line carries on the statement is not the value the binding holds.
#[test]
fn a_literal_continued_on_the_next_line_is_not_a_shown_object() {
    for next in [
        "[mode];",
        "  [mode];",
        ".current;",
        "?.current;",
        "|| fallback;",
        "?? fallback;",
        "? a : b;",
        "// pick one\n[mode];",
    ] {
        let src = with_package(
            "import { GoogleGenAI } from \"@google/genai\";",
            &format!("const opts = {{ a: {{}} }}\n{next}\nconst ai = new GoogleGenAI(opts);"),
        );
        let line = src.lines().count();
        not_assessed_at(&src, line, next);
    }
    // A new statement on the next line leaves the literal settled.
    for next in ["export const x = 1;", ";[a].forEach(run);", "run();", ""] {
        let src = with_package(
            "import { GoogleGenAI } from \"@google/genai\";",
            &format!("const opts = {{ a: 1 }}\n{next}\nconst ai = new GoogleGenAI(opts);"),
        );
        assert!(one(COMPONENT, &src).is_empty(), "{next}");
    }
}

#[test]
fn an_unbound_receiver_row_says_the_namespace_is_not_shown() {
    let said = "The namespace this client comes from is not shown in this file.";
    let body = "import { GoogleGenAI } from \"@google/genai\";\n\
                const o = new acme.GoogleGenAI({ apiKey: k });\n";
    for (path, src) in [
        (COMPONENT, format!("\"use client\";\n{body}")),
        ("src/lib/acme-gemini.ts", body.to_string()),
    ] {
        let v = one(path, &src);
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!(v[0].grade, ViolationGrade::NotAssessed);
        assert!(v[0].message.contains(said), "{}", v[0].message);
        assert!(!v[0].message.contains("options"), "{}", v[0].message);
    }
}

/// The module doc's claim: a cast on a keyless literal errs closed.
#[test]
fn a_keyless_literal_with_a_cast_is_not_assessed() {
    for cast in ["as const", "satisfies Options"] {
        let src = with_package(
            "import { GoogleGenAI } from \"@google/genai\";",
            &format!("const ai = new GoogleGenAI({{}} {cast});"),
        );
        not_assessed_at(&src, 3, cast);
    }
}
