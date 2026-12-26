//! A named literal is a finding only when the text can be the credential's own value. Masking does
//! not ask. Every value is made up and built at run time, so no line here holds one.

use crate::fixtures::body;
use crate::{
    detect_client_secrets, detect_for_rule, detect_secrets, match_lines_for_rule,
    match_lines_for_rule_in_file,
};

const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";
const ALNUM: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// A host with digits: one made of words alone is a readable name, which some of these forms never
/// reported.
fn host() -> String {
    ["api-2024", "eu-west-1", "weathervendor", "io"].join(".")
}

/// `HOST`, `SECRET`, `RUN` (a shorter one) and `UUID` in `code` filled in.
fn filled(code: &str) -> String {
    let hex = body(32, "0123456789abcdef", 43);
    let uuid = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ]
    .join("-");
    code.replace("HOST", &host())
        .replace("UUID", &uuid)
        .replace("RUN", &body(20, ALNUM, 42))
        .replace("SECRET", &body(32, ALNUM, 41))
}

fn is_reported_in(path: &str, code: &str) -> bool {
    !match_lines_for_rule_in_file(&filled(code), RULE, path, true).is_empty()
}

fn is_reported(code: &str) -> bool {
    is_reported_in("src/forecast.ts", code)
}

/// The text is another name's whole value and the credential's own value is something else, in a
/// language with variables.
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
    "{ apiKey: KEY, authDomain: 'HOST' }",
    "{ apiKey: KEY, dbhost: 'HOST' }",
    "{ apiKey: KEY, baseUrl: 'HOST' }",
    "{ tokenCount: 128000, model: 'HOST' }",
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
    // A name that can be secret itself, or that nobody knows.
    "{ token: ACCESS, refresh: 'SECRET' }",
    "{ apiKey: KEY, dbpass: 'SECRET' }",
    "{ apiKey: KEY, userpass: 'SECRET' }",
    "{ apiKey: KEY, passcode: 'SECRET' }",
    "{ apiKey: KEY, oauth: 'SECRET' }",
    "{ apiKey: KEY, creds: 'SECRET' }",
    "{ apiKey: KEY, encryption: 'SECRET' }",
    "{ apiKey: KEY, sessid: 'SECRET' }",
    "{ apiKey: KEY, webhookUrl: 'SECRET' }",
    "{ apiKey: KEY, inviteCode: 'SECRET' }",
    "{ clientSecret: S, clientId: 'SECRET' }",
    "{ publicKey: PUB, sendgrid: 'SECRET' }",
    "{ apiKey: KEY, partner: 'SECRET' }",
    // A password written as a number, a text in a comment, a default in a placeholder.
    "{ password: 48151623, host: 'HOST' }",
    "// {password: Tr0ub4dor3, host: 'HOST'}",
    "connect(); // password: Tr0ub4dor3, host: 'HOST'",
    "{ apiKey: `${env.KEY || \"hunter2\"}`, host: 'HOST' }",
    // A default or an item of a list, written in capitals.
    "connect(password=os.getenv('DB_PASSWORD', 'WINTER24'), host='HOST')",
    "{ password: env('DB_PASSWORD', 'POSTGRES'), host: 'HOST' }",
    "{ passwords: ['HUNTER', 'WINTER'], host: 'HOST' }",
    "{ passwords: ['HUNTER'], host: 'HOST' }",
    "{ password: ('HUNTER'), host: 'HOST' }",
    // A number can be the credential.
    "{ apiKey: 4815162342, host: 'HOST' }",
    "{ apiKey: env.KEY || 4815162342, host: 'HOST' }",
    "{ API_KEY_PROD: 4815162342, host: 'HOST' }",
    // A key under a name that sounds harmless.
    "{ apiKey: KEY, server: 'SECRET' }",
    "{ apiKey: KEY, path: 'SECRET' }",
    "{ apiKey: KEY, name: 'SECRET' }",
    "{ apiKey: KEY, name: 'UUID' }",
    "{ apiKey: KEY, host: 'UUID' }",
];

/// Files where a bare word is the value itself, and a file nobody knows.
const WITHOUT_VARIABLES: &[&str] = &[
    "deploy/values.yaml",
    "deploy/values.yml",
    "scripts/start.sh",
    ".env",
    ".env.production",
    "config/app.ini",
    "config/app.properties",
    "config/app.json",
    "README.md",
    "Dockerfile",
    "notes",
];

/// The credential's own value is written out without quotes.
const BARE_VALUES: &[&str] = &[
    "- {user: app, password: Tr0ub4dor3, host: 'HOST'}",
    "export API_KEY=hunter2hunter; export DB_SERVER=\"HOST\"",
    "{password: letmein, host: 'HOST'}",
    "{password: 48151623, host: 'HOST'}",
    "{password: ${PW:-hunter2}, host: 'HOST'}",
    "{password: '${PW}-hunter2', host: 'HOST'}",
    "{password: \"hunter2\", host: 'HOST'}",
    "{token: basic, host: 'HOST'}",
    "{password: $ecret1, host: 'HOST'}",
];

/// Nothing is written out for the credential.
const NO_VALUES: &[&str] = &[
    "{\"api_key\": \"${API_KEY}\", \"host\": \"HOST\"}",
    "{api_key: ${API_KEY}, host: 'HOST'}",
    "{api_key: '', host: 'HOST'}",
    "{api_key: , host: 'HOST'}",
    "{api_key: null, host: 'HOST'}",
    "{api_key: ~, host: 'HOST'}",
    "{api_key: ${{ secrets.API_KEY }}, host: 'HOST'}",
    "{authorization: 'Bearer ${TOKEN}', host: 'HOST'}",
    "export API_KEY=$API_KEY; export DB_SERVER=\"HOST\"",
    "export API_KEY=; export DB_SERVER=\"HOST\"",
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

#[test]
fn a_bare_word_is_the_value_itself_where_a_file_has_no_variables() {
    let mut wrong = Vec::new();
    for path in WITHOUT_VARIABLES {
        let lost = BARE_VALUES.iter().filter(|c| !is_reported_in(path, c));
        let kept = NO_VALUES.iter().filter(|c| is_reported_in(path, c));
        wrong.extend(lost.chain(kept).map(|code| (path, code)));
    }
    let unknown = |code: &str| !match_lines_for_rule(&filled(code), RULE, true).is_empty();
    wrong.extend(
        BARE_VALUES
            .iter()
            .filter(|c| !unknown(c))
            .chain(NO_VALUES.iter().filter(|c| unknown(c)))
            .map(|code| (&"no path", code)),
    );
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A compose file in a template literal or a start script in a heredoc is no code of its file.
#[test]
fn a_bare_word_in_a_text_of_several_lines_is_the_value_itself() {
    // Terraform clears a text of words and dots, so the host here is one without dots.
    let host = ["api-2024", "eu-west-1", "weathervendor"].join("-");
    let line = format!("  {{password: Tr0ub4dor3, host: '{host}'}}\n");
    for (path, before, after) in [
        ("src/a.ts", "const compose = `\n", "`;\n"),
        ("app/a.py", "COMPOSE = \"\"\"\n", "\"\"\"\n"),
        ("infra/a.tf", "user_data = <<-EOT\n", "EOT\n"),
        ("app/a.rb", "text = <<~YML\n", "YML\n"),
        ("src/a.rs", "let s = r#\"\n", "\"#;\n"),
        ("src/a.go", "/*\n", "*/\n"),
        ("src/a.vue", "<div /> <!--\n", "-->\n"),
        ("src/a.vue", "<!-- not in use\n", "-->\n"),
    ] {
        let inside = format!("{before}{line}{after}");
        assert!(is_reported_in(path, &inside), "{path}: {inside}");
        let behind = format!("{before}{after}{line}");
        assert!(!is_reported_in(path, &behind), "{path}: {behind}");
    }
}

#[test]
fn a_bare_word_in_a_comment_of_a_page_is_the_value_itself() {
    let code = "<!-- {password: Tr0ub4dor3, host: 'HOST'} -->";
    assert!(is_reported_in("src/a.vue", code));
}

/// Only digits between the letters of a long run look random.
#[test]
fn a_text_with_a_number_in_it_does_not_look_like_a_key() {
    for (name, parts) in [
        ("name", ["WeatherForecast", "Report2024"]),
        ("table", ["weather_events_", "2024_01_daily"]),
        ("model", ["forecast-3-5-", "large-20241022"]),
        ("server", ["a1b2c3d4e5f6a7b8c9", ".cloud.example"]),
    ] {
        let code = format!("{{ apiKey: KEY, {name}: '{}' }}", parts.concat());
        assert!(!is_reported(&code), "{code}");
    }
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
    let lines = match_lines_for_rule_in_file(&text, RULE, "src/a.ts", true);
    assert_eq!(lines, vec![1]);
}

#[test]
fn the_names_are_the_ones_the_pattern_reads() {
    use crate::shapes::{S13_NAME, S13_NAMED_LITERAL};
    assert!(S13_NAMED_LITERAL.starts_with(S13_NAME));
}
