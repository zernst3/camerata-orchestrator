//! A named literal is a finding only when the text can be the credential's own value. Masking does
//! not ask. Every value is made up and built at run time, so no line here holds one.

use crate::fixtures::body;
use crate::{detect_client_secrets, detect_for_rule, detect_secrets, match_lines_for_rule};

const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";
const ALNUM: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// A host with digits: one made of words alone is a readable name, which some of these forms never
/// reported.
fn host() -> String {
    ["api-2024", "eu-west-1", "weathervendor", "io"].join(".")
}

/// `HOST`, `SECRET` and `RUN` (a shorter one) in `code` filled in.
fn filled(code: &str) -> String {
    code.replace("HOST", &host())
        .replace("RUN", &body(20, ALNUM, 42))
        .replace("SECRET", &body(32, ALNUM, 41))
}

fn is_reported(code: &str) -> bool {
    !match_lines_for_rule(&filled(code), RULE, true).is_empty()
}

/// The text is another name's whole value and the credential's own value is something else.
const OTHER_NAMES_VALUE: &[&str] = &[
    "headers: {'x-api-key': FORECAST_KEY, 'x-api-host': 'HOST'}",
    "headers: {'x-api-key': WEATHER_FORECAST_SERVICE_KEY, 'x-api-host': 'HOST'}",
    "headers: {'x-api-key': Deno.env.get('API_KEY'), 'x-api-host': 'HOST'}",
    "headers: {'x-api-key': process.env['KEY'], 'x-api-host': 'HOST'}",
    "headers: {'x-api-key': key, retries: 3, 'x-api-host': 'HOST'}",
    "headers: { Authorization: `Bearer ${token}`, Host: 'HOST' }",
    "headers = {'x-api-key': os.environ['API_KEY'], 'x-api-host': 'HOST'}",
    "client({ apiKey, host: 'HOST' })",
    "client(api_key=API_KEY, host='HOST')",
    "{ headers: { 'x-api-key': apiKey }, host: 'HOST' }",
    "const apiKey = env.API_KEY; const apiHost = 'HOST';",
    "{\"api_key\": \"${API_KEY}\", \"host\": \"HOST\"}",
    "{ max_tokens: 1024, model: 'HOST' }",
];

/// The text is the credential's value, or the line does not prove that it is not.
const STAYS: &[&str] = &[
    "{'x-api-key': 'SECRET', 'x-api-host': 'HOST'}",
    "{'x-api-host': hostName, 'x-api-key': 'SECRET'}",
    "{'x-api-key': FORECAST_KEY, region: 'eu', 'x-other-key': 'SECRET'}",
    "{name: 'API_KEY', value: 'SECRET'}",
    "{name: API_KEY, value: 'SECRET'}",
    "{key: 'API_KEY', value: 'SECRET'}",
    "{key: STRIPE, contents_of_it: 'SECRET'}",
    "const k = env.API_KEY || 'SECRET'",
    "const k = env.API_KEY ?? 'SECRET'",
    "{apiKey: env.API_KEY || 'SECRET', host: h}",
    "key = os.environ.get(\"API_KEY\", \"SECRET\")",
    "key = getenv(\"API_KEY\") or \"SECRET\"",
    "const API_KEY: string = 'SECRET'",
    "API_KEY: Final[str] = \"SECRET\"",
    "let apiKey: Option<&str> = Some(\"SECRET\");",
    "setKey('SECRET')",
    "headers.set('x-api-key', 'SECRET')",
    "headers['x-api-key'] = 'SECRET'",
    "'api_key' => 'SECRET',",
    "const s = '{\"x-api-key\": \"SECRET\"}'",
    "let s = \"{\\\"x-api-key\\\": \\\"SECRET\\\"}\";",
    "let s = \"{\\\"api_key\\\": KEY, \\\"host\\\": \\\"SECRET\\\"}\";",
    "  api_key: \"SECRET\"",
    "  - {region: eu, api_key: \"SECRET\"}",
    "  api_key: SECRET",
    "{\"region\": \"eu\", \"api_key\": \"SECRET\"}",
    "dict(region='eu', api_key='SECRET')",
    // The name that closes in front of the text is another one than the text belongs to.
    "{apiKey: KEY, clientSecret: 'SECRET'}",
    "{apiKey: KEY, signature: 'SECRET'}",
    "{apiKey: KEY, fallback: 'SECRET'}",
    "{apiKey: KEY, v: 'SECRET'}",
    "{apiKeys: {main: KEY, partner: 'SECRET'}}",
    "{primaryKeyName: NAME, partner: 'SECRET'}",
    // The credential's own value is a text of its own, or an unquoted one.
    "{'x-api-key': 'k-short-1', 'x-api-host': 'HOST'}",
    "{api_key: RUN, host: 'HOST'}",
    // Inside the credential's value, or with nothing that names the text.
    "const apiKey = pick(env, {host: 'SECRET'})",
    "const apiKey = live ? env.KEY : 'SECRET'",
    "sign(apiKey, 'SECRET')",
    "[apiKey, 'SECRET']",
];

#[test]
fn a_text_that_is_another_names_value_is_no_finding() {
    let reported: Vec<_> = OTHER_NAMES_VALUE
        .iter()
        .filter(|code| is_reported(code))
        .collect();
    assert!(reported.is_empty(), "{reported:#?}");
}

#[test]
fn a_text_that_can_be_the_credential_stays_a_finding() {
    let lost: Vec<_> = STAYS.iter().filter(|code| !is_reported(code)).collect();
    assert!(lost.is_empty(), "{lost:#?}");
}

/// The same lines are masked, for a model and for a client, and refused at the write gate as
/// before.
#[test]
fn masking_and_the_write_gate_do_not_ask_whose_value_a_text_is() {
    for code in OTHER_NAMES_VALUE.iter().filter(|c| c.contains("KEY, 'x-")) {
        let text = filled(code);
        assert_eq!(detect_secrets(&text).len(), 1, "{code}");
        assert_eq!(detect_client_secrets(&text).len(), 1, "{code}");
        assert_eq!(detect_for_rule(&text, RULE).len(), 1, "{code}");
        assert!(!crate::redact_str(&text).contains(&host()), "{code}");
        assert!(
            !crate::redact_str_for_client(&text).contains(&host()),
            "{code}"
        );
    }
}

/// A literal that is left out hides no other shape inside it.
#[test]
fn a_vendor_key_inside_another_names_value_is_still_found() {
    let id = ["AK", "IA", &body(16, "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567", 5)].concat();
    let text = format!("{{'x-api-key': KEY, 'x-api-host': 'a.{id}.example-host'}}");
    assert_eq!(match_lines_for_rule(&text, RULE, true), vec![1]);
}

#[test]
fn the_names_are_the_ones_the_pattern_reads() {
    use crate::shapes::{S13_NAME, S13_NAMED_LITERAL};
    assert!(S13_NAMED_LITERAL.starts_with(S13_NAME));
}
