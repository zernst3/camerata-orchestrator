//! Where a call's request goes (#839): only the top-level `url` and `baseURL` keys of a call's
//! options object are its destination. A key of the same name nested in the request body, a
//! header or a helper call's argument is data the request carries. Made-up repos only
//! (`acme-*`); every key is a fake.

use super::*;
use crate::arch_checker::ViolationGrade;

fn one(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    BrowserProviderChecker.check(&RepoView {
        spec: "acme/acme-chat",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

const PATH: &str = "web/src/components/ChatPanel.tsx";

/// The issue's own example: the browser calls the app's own route, and the provider URL rides
/// in the body under the key `url`.
#[test]
fn a_url_key_nested_in_the_body_is_not_the_destination() {
    let src = "\"use client\";\n\
export const ask = (Authorization: string) =>\n\
  fetch(\"/api/proxy\", { headers: { Authorization }, body: JSON.stringify({ url: \"https://api.openai.com/v1/chat\" }) });\n";
    let v = one(PATH, src);
    assert!(v.is_empty(), "{v:?}");
}

#[test]
fn a_nested_url_or_base_url_key_in_an_axios_config_is_not_the_destination() {
    for config in [
        "{ url: \"/api/chat\", data: { url: \"https://api.openai.com/v1/chat\" }, headers: { Authorization: \"acme-demo-key\" } }",
        "{ url: \"/api/chat\", data: { upstream: { baseURL: \"https://api.groq.com/openai/v1\" } }, headers: { Authorization: \"acme-demo-key\" } }",
        "{ baseURL: \"/api\", params: [{ \"url\": \"https://api.mistral.ai/v1\" }], headers: { Authorization: \"acme-demo-key\" } }",
    ] {
        let inline = format!("\"use client\";\nexport const ask = () => axios({config});\n");
        let v = one(PATH, &inline);
        assert!(v.is_empty(), "inline {config}: {v:?}");
        let bound =
            format!("\"use client\";\nconst request = {config};\nexport const ask = () => axios(request);\n");
        let v = one(PATH, &bound);
        assert!(v.is_empty(), "bound {config}: {v:?}");
    }
}

/// A binding named inside the body is the body's data, never the call's options, even when
/// its own top-level key is `url`.
#[test]
fn a_bound_payload_with_a_url_key_sent_as_the_body_is_not_the_destination() {
    let src = "\"use client\";\n\
const payload = { url: \"https://api.openai.com/v1/chat/completions\" };\n\
export const ask = (k: string) =>\n\
  fetch(\"/api/proxy\", { method: \"POST\", headers: { Authorization: \"acme-demo-key\" }, body: JSON.stringify(payload) });\n";
    let v = one(PATH, src);
    assert!(v.is_empty(), "{v:?}");
}

/// The twin: the same keys at the top level of the options object, inline, bound or spread
/// into it, are where the request goes.
#[test]
fn a_top_level_url_or_base_url_key_is_still_the_destination() {
    let cases = [
        // Inline options, the key on a later line than the call.
        (
            "export const ask = () => axios({\n  url: \"https://api.openai.com/v1/chat/completions\",\n  headers: { Authorization: \"acme-demo-key\" },\n});\n",
            3,
        ),
        // Options passed by name.
        (
            "const request = { baseURL: \"https://api.groq.com/openai/v1\", headers: { Authorization: \"acme-demo-key\" } };\nexport const ask = () => axios(request);\n",
            2,
        ),
        // The second argument of an axios method.
        (
            "export const ask = () => axios.post(\"/v1/chat\", body, { baseURL: \"https://api.mistral.ai\", headers: { Authorization: \"acme-demo-key\" } });\n",
            2,
        ),
        // A quoted key.
        (
            "export const ask = () => axios({ \"url\": \"https://api.openai.com/v1/responses\", headers: { Authorization: \"acme-demo-key\" } });\n",
            2,
        ),
        // A typed options object.
        (
            "export const ask = () => axios({ url: \"https://api.openai.com/v1/responses\", headers: { Authorization: \"acme-demo-key\" } } as AxiosRequestConfig);\n",
            2,
        ),
        // Defaults spread into the options object.
        (
            "const acmeDefaults = { baseURL: \"https://api.groq.com/openai/v1\" };\nexport const api = axios.create({ ...acmeDefaults, headers: { Authorization: \"acme-demo-key\" } });\n",
            2,
        ),
        // The value bound one step away.
        (
            "const ACME_BASE = \"https://api.groq.com/openai/v1\";\nexport const api = axios.create({ baseURL: ACME_BASE, headers: { Authorization: \"acme-demo-key\" } });\n",
            2,
        ),
    ];
    for (body, line) in cases {
        let src = format!("\"use client\";\n{body}");
        let v = one(PATH, &src);
        assert_eq!(v.len(), 1, "{body}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::Defect, "{body}");
        assert_eq!(v[0].line, line, "{body}");
    }
}

/// A spread names defaults one step away and no further: a spread inside the defaults is not
/// followed, and a spread nested in the body is the body's data.
#[test]
fn a_spread_nested_in_the_body_is_not_the_destination() {
    let src = "\"use client\";\n\
const upstream = { url: \"https://api.openai.com/v1/chat/completions\" };\n\
export const ask = () => axios({ url: \"/api/chat\", data: { ...upstream }, headers: { Authorization: \"acme-demo-key\" } });\n";
    let v = one(PATH, src);
    assert!(v.is_empty(), "{v:?}");
}

#[test]
fn the_top_level_options_objects_of_a_call_are_its_object_arguments_and_bindings() {
    let src = "const opts = { headers };\n\
const other = 1;\n\
fetch(u, { a: 1 }, opts, other, f({ b: 2 }));\n";
    let view = CodeView::new("a.ts", src).expect("readable");
    let args = call_arguments(&view);
    assert_eq!(args.len(), 1);
    let got: Vec<&str> = options_objects(&view, args[0].clone())
        .into_iter()
        .map(|r| &src[r])
        .collect();
    assert_eq!(got, ["{ a: 1 }", "{ headers }"]);
}

#[test]
fn a_key_is_top_level_only_directly_inside_its_object() {
    let src = "x({ url: 1, b: { url: 2 }, c: [url], d: g(url), \"url\": 3 });\n";
    let view = CodeView::new("a.ts", src).expect("readable");
    let open = src.find('{').expect("object");
    let close = src.rfind('}').expect("object");
    let got: Vec<&str> = top_level_values(&view, open..close + 1, &["url"])
        .into_iter()
        .map(|r| src[r].trim())
        .collect();
    assert_eq!(got, ["1", "3"]);
}

/// A bound options object may open on the line after its `=`, indented: the object is found
/// past every space and line end before its brace.
#[test]
fn bound_options_that_open_on_the_next_line_are_read() {
    let src = "\"use client\";\n\
const request =\n    \
{ url: \"https://api.openai.com/v1/chat/completions\", headers: { Authorization: \"acme-demo-key\" } };\n\
export const ask = () => axios(request);\n";
    let v = one(PATH, src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].line, 3);
}

/// A spread name is a whole identifier, `_` and `$` included.
#[test]
fn a_spread_name_with_an_underscore_or_a_dollar_is_followed() {
    for name in ["acme_defaults", "$acmeDefaults"] {
        let src = format!(
            "\"use client\";\n\
const {name} = {{ baseURL: \"https://api.groq.com/openai/v1\" }};\n\
export const api = axios.create({{ ...{name}, headers: {{ Authorization: \"acme-demo-key\" }} }});\n"
        );
        let v = one(PATH, &src);
        assert_eq!(v.len(), 1, "{name}: {v:?}");
        assert_eq!(v[0].line, 2, "{name}");
    }
}

/// A bound options object passed with a type assertion (`as`, `satisfies` or the non-null `!`)
/// is the same binding: its top-level `url` is the destination.
#[test]
fn a_bound_options_object_passed_with_a_cast_is_still_read() {
    for arg in [
        "request as AxiosRequestConfig",
        "request satisfies AxiosRequestConfig",
        "request!",
    ] {
        let src = format!(
            "\"use client\";\n\
const request = {{ url: \"https://api.openai.com/v1/chat/completions\", headers: {{ Authorization: \"acme-demo-key\" }} }};\n\
export const ask = () => axios({arg});\n"
        );
        let v = one(PATH, &src);
        assert_eq!(v.len(), 1, "{arg}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::Defect, "{arg}");
        assert_eq!(v[0].line, 2, "{arg}");
    }
}

/// The binding a cast argument names is the leading identifier, and only when what follows it is
/// the cast: a property, a call or a sum is not the binding.
#[test]
fn only_a_bare_or_cast_identifier_names_a_binding() {
    for (arg, want) in [
        ("request", Some("request")),
        ("  request  ", Some("request")),
        ("request as AxiosRequestConfig", Some("request")),
        ("request satisfies AxiosRequestConfig", Some("request")),
        ("request!", Some("request")),
        ("request! as AxiosRequestConfig", Some("request")),
        ("$acme_request as const", Some("$acme_request")),
        ("request.inner", None),
        ("request()", None),
        ("request + other", None),
        ("requestas", Some("requestas")),
        ("request assert", None),
        ("request!.inner", None),
        ("1request", None),
        ("", None),
    ] {
        assert_eq!(bound_name(arg), want, "{arg:?}");
    }
}

// ── Bound options through parentheses, casts, fallbacks, choices and merges (#1001) ─────────

/// A bound options object whose top-level `url` names a model host, on line 2.
const BOUND_REQUEST: &str = "const request = { url: \"https://api.openai.com/v1/chat/completions\", headers: { Authorization: \"acme-demo-key\" } };\n";

/// One Defect at `line` for each argument shape.
#[track_caller]
fn defect_for_each(path: &str, before: &str, args: &[&str], line: usize) {
    for arg in args {
        let src = format!("\"use client\";\n{before}export const ask = () => axios({arg});\n");
        let v = one(path, &src);
        assert_eq!(v.len(), 1, "{arg}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::Defect, "{arg}");
        assert_eq!(v[0].line, line, "{arg}");
    }
}

/// One Not assessed row at the call's line, saying what the file does not show.
#[track_caller]
fn not_assessed_at_call(path: &str, src: &str) {
    let v = one(path, src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::NotAssessed, "{v:?}");
    let call_line = src
        .lines()
        .position(|l| l.contains("axios"))
        .expect("a call")
        + 1;
    assert_eq!(v[0].line, call_line, "{v:?}");
    assert!(
        v[0].message.contains("this file does not show"),
        "{}",
        v[0].message
    );
}

#[test]
fn a_bound_options_object_in_parentheses_is_read() {
    defect_for_each(
        PATH,
        BOUND_REQUEST,
        &[
            "(request)",
            "((request))",
            "(request as AxiosRequestConfig)",
            "(request)!",
        ],
        2,
    );
}

/// An angle-bracket cast is TypeScript outside JSX, so the file is a `.ts` file.
#[test]
fn a_bound_options_object_behind_an_angle_bracket_cast_is_read() {
    defect_for_each(
        "web/src/lib/chat.ts",
        BOUND_REQUEST,
        &[
            "<AxiosRequestConfig>request",
            "<AxiosRequestConfig>(request)",
        ],
        2,
    );
}

/// Either side of a fallback may be the options: each side the file shows is read, and a side
/// it does not show leaves the call Not assessed when no shown side names a model host.
#[test]
fn a_bound_options_object_in_a_fallback_is_read() {
    defect_for_each(
        PATH,
        BOUND_REQUEST,
        &["request ?? {}", "request || {}", "override ?? request"],
        2,
    );
    not_assessed_at_call(
        PATH,
        "\"use client\";\n\
export const MODEL_HOST = \"https://api.openai.com/v1\";\n\
const fallback = { baseURL: \"/api\", headers: { Authorization: \"acme-demo-key\" } };\n\
export const ask = (override: AxiosRequestConfig) => axios(override ?? fallback);\n",
    );
}

/// Either branch of a ternary may be the options.
#[test]
fn a_bound_options_object_in_a_ternary_is_read() {
    let local =
        "const local = { url: \"/api/chat\", headers: { Authorization: \"acme-demo-key\" } };\n";
    defect_for_each(
        PATH,
        &format!("{BOUND_REQUEST}{local}"),
        &[
            "flag ? request : local",
            "flag ? local : request",
            "flag ? (request) : {}",
        ],
        2,
    );
    not_assessed_at_call(
        PATH,
        &format!(
            "\"use client\";\n\
export const MODEL_HOST = \"https://api.openai.com/v1\";\n{local}\
export const ask = (flag: boolean) => axios(flag ? local : buildRequest());\n"
        ),
    );
}

/// `Object.assign` merges every source into the options: each source the file shows is read.
#[test]
fn a_bound_options_object_merged_with_object_assign_is_read() {
    let base = "const base = { baseURL: \"https://api.groq.com/openai/v1\", headers: { Authorization: \"acme-demo-key\" } };\n";
    for call in [
        "axios(Object.assign({}, base, { timeout: 5 }))",
        "axios.create(Object.assign({}, base))",
        "axios(Object.assign({ timeout: 5 }, base) as AxiosRequestConfig)",
    ] {
        let src = format!("\"use client\";\n{base}export const api = () => {call};\n");
        let v = one(PATH, &src);
        assert_eq!(v.len(), 1, "{call}: {v:?}");
        assert_eq!(v[0].grade, ViolationGrade::Defect, "{call}");
        assert_eq!(v[0].line, 2, "{call}");
    }
    not_assessed_at_call(
        PATH,
        "\"use client\";\n\
export const MODEL_HOST = \"https://api.openai.com/v1\";\n\
export const api = () => axios(Object.assign({}, loadDefaults(), { headers: { Authorization: \"acme-demo-key\" } }));\n",
    );
}

/// The twins: a shape the file does not show, with no auth header, says nothing; and in server
/// code it says nothing either.
#[test]
fn an_unshown_option_shape_without_an_auth_header_or_in_server_code_has_no_row() {
    let no_auth = "\"use client\";\n\
export const MODEL_HOST = \"https://api.openai.com/v1\";\n\
export const ask = (o: AxiosRequestConfig) => axios(o ?? { url: \"/api/chat\" });\n";
    assert!(one(PATH, no_auth).is_empty());
    let server = "import \"server-only\";\n\
export const MODEL_HOST = \"https://api.openai.com/v1\";\n\
export const ask = (o: AxiosRequestConfig) => axios(o ?? { headers: { Authorization: \"acme-demo-key\" } });\n";
    assert!(one("web/src/server/chat.ts", server).is_empty());
}

/// Only the argument where a call takes its options can leave them unshown: a request body
/// (`axios.post`'s second argument) or a URL (`fetch`'s first) built from a value the file does
/// not show says nothing about where the request goes.
#[test]
fn an_unshown_body_or_url_is_not_unshown_options() {
    for call in [
        "axios.post(\"/api/chat\", data ?? {}, { headers: { Authorization: \"acme-demo-key\" } })",
        "axios.put(\"/api/chat\", flag ? a : b, { headers: { Authorization: \"acme-demo-key\" } })",
        "fetch(base ?? \"/api/chat\", { headers: { Authorization: \"acme-demo-key\" } })",
    ] {
        let src = format!(
            "\"use client\";\n\
export const MODEL_HOST = \"https://api.openai.com/v1\";\n\
export const ask = (data: unknown, flag: boolean, a: unknown, b: unknown, base: string) => {call};\n"
        );
        let v = one(PATH, &src);
        assert!(v.is_empty(), "{call}: {v:?}");
    }
    // The options argument of the same methods still can.
    let src = "\"use client\";\n\
export const MODEL_HOST = \"https://api.openai.com/v1\";\n\
const local = { headers: { Authorization: \"acme-demo-key\" } };\n\
export const ask = (o: AxiosRequestConfig) => axios.post(\"/v1/chat\", {}, o ?? local);\n";
    not_assessed_at_call(PATH, src);
}

/// `fetch(input, init)` takes its destination from `input` only: an `init` the file does not
/// show in full can hide an auth header, never where the request goes, so it is never a Not
/// assessed row (round 1 review of PR 1020).
#[test]
fn a_fetch_init_the_file_does_not_show_in_full_is_not_a_row() {
    for call in [
        "fetch(\"/api/chat\", init ?? { headers: { Authorization: \"acme-demo-key\" } })",
        "fetch(url, Object.assign({}, init, { headers: { Authorization: \"acme-demo-key\" } }))",
        "fetch(\"/api/chat\", flag ? init : { headers: { Authorization: \"acme-demo-key\" } })",
    ] {
        let src = format!(
            "\"use client\";\n\
export const MODEL_HOST = \"https://api.openai.com/v1\";\n\
export const save = (url: string, flag: boolean, init?: RequestInit) => {call};\n"
        );
        let v = one(PATH, &src);
        assert!(v.is_empty(), "{call}: {v:?}");
    }
}

/// The twin: a model host in `fetch`'s own first argument is still the destination, whatever
/// shape `init` takes.
#[test]
fn a_fetch_to_a_model_host_with_an_unshown_init_is_still_a_defect() {
    let src = "\"use client\";\n\
export const ask = (init?: RequestInit) =>\n  \
fetch(\"https://api.openai.com/v1/chat/completions\", init ?? { headers: { Authorization: \"acme-demo-key\" } });\n";
    let v = one(PATH, src);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].grade, ViolationGrade::Defect);
    assert_eq!(v[0].line, 3);
}
