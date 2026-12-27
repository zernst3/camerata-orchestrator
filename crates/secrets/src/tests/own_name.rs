//! A named literal is left out of the findings only when its line shows whose text it is. The old
//! rule reported every match; [`LINES`] compares the two, line by line, and every row that is gone
//! has its reason there. Masking does not ask. Every value is made up and built at run time, so no
//! line here holds one.

use crate::fixtures::body;
use crate::{
    detect_client_secrets, detect_for_rule, detect_for_rule_in_file, detect_secrets,
    match_lines_for_rule, match_lines_for_rule_in_file,
};

const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";
const ALNUM: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// A host with digits: one made of words alone is a readable name, which some of these forms never
/// reported.
fn host() -> String {
    ["api-2024", "eu-west-1", "weathervendor", "io"].join(".")
}

/// The words in capitals filled in: `HOST`, `MODEL`, a made-up `SECRET`, a shorter `RUN`, a `UUID`,
/// a `TABLE`, a `PHRASE` of words and a `RANDOM_NAME` of a machine.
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
    let label = body(20, "abcdefghijkmnpqrstuvwxyz23456789", 51);
    code.replace("RANDOM_NAME", &format!("{label}.internal"))
        .replace("HOST", &host())
        .replace("MODEL", &["forecast-3-5-", "large-20241022"].concat())
        .replace(
            "PHRASE",
            &["correct", "horse", "battery", "staple"].join("-"),
        )
        .replace("TABLE", &["weather_events_", "2024_01_daily"].concat())
        .replace("UUID", &uuid)
        .replace("RUN", &body(20, ALNUM, 42))
        .replace("SECRET", &body(32, ALNUM, 41))
}

/// The old rule: every match is a row.
fn was_a_row(path: &str, code: &str) -> bool {
    let text = filled(code);
    detect_for_rule_in_file(&text, RULE, path)
        .iter()
        .any(|m| m.counts_as_finding_in(&text))
}

fn is_a_row(path: &str, code: &str) -> bool {
    !match_lines_for_rule_in_file(&filled(code), RULE, path, true).is_empty()
}

/// What became of a row of the old rule.
#[derive(Debug)]
enum Now {
    Row,
    /// It is gone, and why that is right.
    Gone(&'static str),
}
use Now::{Gone, Row};

/// Every line is a row under the old rule. The file is `src/a.ts` where no other one is named.
const LINES: &[(&str, &str, Now)] = &[
    // The lines this was made for: the credential's own value is written nowhere.
    ("", "headers: {'x-api-key': FORECAST_KEY, 'x-api-host': 'HOST'}", Gone("a variable; a host under x-api-host")),
    ("", "const k = Deno.env.get('FORECAST_KEY')\nfetch(url, {\n  headers: {'x-api-key': k, 'x-api-host': 'HOST'}\n})", Gone("a variable; a host under x-api-host")),
    ("a.js", "headers: {'x-api-key': FORECAST_KEY, 'x-api-host': 'HOST'}", Gone("a variable; a host under x-api-host")),
    ("a.go", "h := map[string]string{\"x-api-key\": apiKey, \"x-api-host\": \"HOST\"}", Gone("a variable; a host under x-api-host")),
    ("a.py", "client(api_key=API_KEY, host='HOST')", Gone("a variable; a host under host")),
    ("a.py", "h = {'Authorization': f'Bearer {token}', 'Host': 'HOST'}", Gone("filled in at run time; a host under Host")),
    ("", "headers: {'x-api-key': Deno.env.get('API_KEY'), 'x-api-host': 'HOST'}", Gone("a lookup; a host under x-api-host")),
    ("", "headers: {'x-api-key': Deno.env.get('API_KEY') ?? '', 'x-api-host': 'HOST'}", Gone("a lookup with an empty default; a host")),
    ("", "headers: {'x-api-key': process.env['KEY'], 'x-api-host': 'HOST'}", Gone("a lookup; a host under x-api-host")),
    ("a.vue", "headers: {'x-api-key': process.env.API_KEY!, 'x-api-host': 'HOST'}", Gone("a lookup; a host under x-api-host")),
    ("a.py", "headers = {'x-api-key': os.environ['API_KEY'], 'x-api-host': 'HOST'}", Gone("a lookup; a host under x-api-host")),
    ("a.php", "['password' => env('DB_PASSWORD'), 'host' => 'HOST']", Gone("a lookup; a host under host")),
    ("", "headers: {'x-api-key': key, retries: 3, 'x-api-host': 'HOST'}", Gone("a variable; a host under x-api-host")),
    ("", "headers: { Authorization: `Bearer ${token}`, Host: 'HOST' }", Gone("filled in at run time; a host under Host")),
    ("", "client({ apiKey, host: 'HOST' })", Gone("the variable apiKey; a host under host")),
    ("", "{ headers: { 'x-api-key': apiKey }, host: 'HOST' }", Gone("a variable; a host under host")),
    ("", "const apiKey = env.API_KEY; const apiHost = 'HOST';", Gone("a variable; a host under apiHost")),
    ("", "{ apiKey: KEY, authDomain: 'HOST' }", Gone("a variable; a host under authDomain")),
    ("", "{ apiKey: KEY, dbhost: 'HOST' }", Gone("a variable; a host under dbhost")),
    ("", "{ max_tokens: 1024, model: 'MODEL' }", Gone("a count; a model under model")),
    ("", "{ tokenCount: 128000, model: 'MODEL' }", Gone("a count; a model under model")),
    ("a.yaml", "{\"api_key\": \"${API_KEY}\", \"host\": \"HOST\"}", Gone("a placeholder; a host under host")),
    ("a.yaml", "{api_key: ${{ secrets.API_KEY }}, host: 'HOST'}", Gone("a placeholder; a host under host")),
    ("a.yaml", "{authorization: 'Bearer ${TOKEN}', host: 'HOST'}", Gone("a placeholder; a host under host")),
    ("notes", "{api_key: '', host: 'HOST'}", Gone("empty; a host under host")),
    ("notes", "{api_key: , host: 'HOST'}", Gone("empty; a host under host")),
    ("notes", "{api_key: null, host: 'HOST'}", Gone("null; a host under host")),
    // Code is read well around patterns, divisions and templates.
    ("", "const re = /['\"`]/g;\n{ apiKey: KEY, host: 'HOST' }", Gone("a variable; a host under host")),
    ("", "const half = (a + b) / 2;\n{ apiKey: KEY, host: 'HOST' }", Gone("a variable; a host under host")),
    ("", "const s = `a ${b ? `c` : '}'} d`;\n{ apiKey: KEY, host: 'HOST' }", Gone("a variable; a host under host")),
    ("a.tsx", "const c = { apiKey: KEY, host: 'HOST' };\nconst a = <p>it's</p>;", Gone("a variable in front of the markup; a host")),
    ("", "/* old */ // it's\n{ apiKey: KEY, host: 'HOST' }", Gone("a variable; a host under host")),
    // What stands beside it in code is no text.
    ("", "{ timeout: 30000, port: 443, user: cfg['user'], apiKey: KEY, host: 'HOST' }", Gone("a variable; a host; a count, a short number and an index beside it")),
    ("a.php", "['user' => env('DB_USER'), 'port' => 443, 'password' => env('DB_PASSWORD'), 'host' => 'HOST']", Gone("lookups; a host under host")),
    // The text is the host's, but another secret stands on the line, whatever its name is.
    ("", "{ apiKey: KEY, host: 'HOST', refresh: 'SECRET' }", Row),
    ("", "{ user: 'sa', pw: 'hunter2', apiKey: KEY, host: 'HOST' }", Row),
    ("", "const pw = 'hunter2', cfg = { password: pw, host: 'HOST' };", Row),
    ("", "connect('sa', 'hunter2', { token: tok, host: 'HOST' })", Row),
    ("", "{ ok: verify(password, 'hunter2'), host: 'HOST' }", Row),
    ("", "{ name: apiKey, value: 'hunter2', host: 'HOST' }", Row),
    ("", "{ password: process.env.PW, host: 'HOST' }, // was hunter2", Row),
    ("", "{ password: process.env.PW, /* hunter2 */ host: 'HOST' }", Row),
    ("", "{ apiKey: KEY, pin: 4815, host: 'HOST' }", Row),
    ("a.yaml", "{user: sa, pw: hunter2, api_key: '${API_KEY}', host: 'HOST'}", Row),
    ("a.yaml", "{api_key: '${API_KEY}', host: 'HOST'} # hunter2", Row),
    // A value that can go on in the next line.
    ("", "{ apiKey: KEY, host: 'HOST', password: process.env.PW\n  || 'hunter2' }", Row),
    ("", "f({ token: tok, host: 'HOST', password\n  : 'hunter2' })", Row),
    // Harmless, but it is written out: more of the price.
    ("", "{ apiKey: KEY, region: 'eu', host: 'HOST' }", Row),
    ("", "{ apiKey: KEY, port: 5432, host: 'HOST' }", Row),
    // The text is the credential's value.
    ("", "{'x-api-key': 'SECRET', 'x-api-host': 'HOST'}", Row),
    ("", "{'x-api-host': hostName, 'x-api-key': 'SECRET'}", Row),
    ("", "{'x-api-key': FORECAST_KEY, region: 'eu', 'x-other-key': 'SECRET'}", Row),
    ("", "{name: 'API_KEY', value: 'SECRET'}", Row),
    ("", "{name: API_KEY, value: 'SECRET'}", Row),
    ("", "{key: STRIPE, contents_of_it: 'SECRET'}", Row),
    ("", "const k = env.API_KEY || 'SECRET'", Row),
    ("", "const k = env.API_KEY ?? 'SECRET'", Row),
    ("", "{apiKey: env.API_KEY || 'SECRET', host: h}", Row),
    ("a.py", "key = os.environ.get(\"API_KEY\", \"SECRET\")", Row),
    ("a.py", "key = getenv(\"API_KEY\") or \"SECRET\"", Row),
    ("", "const API_KEY: string = 'SECRET'", Row),
    ("a.py", "API_KEY: Final[str] = \"SECRET\"", Row),
    ("a.rs", "let apiKey: Option<&str> = Some(\"SECRET\");", Row),
    ("", "setKey('SECRET')", Row),
    ("", "headers.set('x-api-key', 'SECRET')", Row),
    ("", "headers['x-api-key'] = 'SECRET'", Row),
    ("a.php", "'api_key' => 'SECRET',", Row),
    ("", "const s = '{\"x-api-key\": \"SECRET\"}'", Row),
    ("", "let s = \"{\\\"x-api-key\\\": \\\"SECRET\\\"}\";", Row),
    ("", "let s = \"{\\\"api_key\\\": KEY, \\\"host\\\": \\\"HOST\\\"}\";", Row),
    ("a.yaml", "  - {region: eu, api_key: \"SECRET\"}", Row),
    ("a.yaml", "  api_key: SECRET", Row),
    ("a.py", "dict(region='eu', api_key='SECRET')", Row),
    ("", "const apiKey = pick(env, {host: 'HOST'})", Row),
    ("", "{apiKeys: {main: KEY, host: 'HOST'}}", Row),
    ("", "const apiKey = live ? env.KEY : 'SECRET'", Row),
    ("", "sign(apiKey, 'SECRET')", Row),
    ("", "[apiKey, 'SECRET']", Row),
    // A name nobody can vouch for.
    ("", "{apiKey: KEY, clientSecret: 'SECRET'}", Row),
    ("", "{apiKey: KEY, signature: 'SECRET'}", Row),
    ("", "{ token: ACCESS, refresh: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, dbpass: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, oauth: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, webhookUrl: 'SECRET' }", Row),
    ("", "{ clientSecret: S, clientId: 'SECRET' }", Row),
    ("", "{ publicKey: PUB, sendgrid: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, fallback: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, v: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, partner: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, userpass: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, passcode: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, creds: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, encryption: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, sessid: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, inviteCode: 'SECRET' }", Row),
    ("", "{apiKeys: {main: KEY, partner: 'SECRET'}}", Row),
    ("", "{primaryKeyName: NAME, partner: 'SECRET'}", Row),
    // A name that is known, and a text that is not what it says.
    ("", "{ apiKey: KEY, server: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, path: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, name: 'SECRET' }", Row),
    ("", "{ apiKey: KEY, name: 'UUID' }", Row),
    ("", "{ apiKey: KEY, host: 'UUID' }", Row),
    ("", "{ apiKey: KEY, server: 'RANDOM_NAME' }", Row),
    ("", "{ apiKey: KEY, name: 'PHRASE-2024' }", Row),
    ("", "{ apiKey: KEY, host: 'PHRASE-2024' }", Row),
    ("", "{ apiKey: KEY, model: 'PHRASE-Nr2024' }", Row),
    ("", "{ apiKey: KEY, model: 'SECRET' }", Row),
    // Harmless, but nothing shows it: these false alarms are the price.
    ("", "{ apiKey: KEY, baseUrl: 'HOST' }", Row),
    ("", "{ apiKey: KEY, table: 'TABLE' }", Row),
    ("", "{ apiKey: KEY, auth_domain: 'HOST' }", Row),
    ("", "{ apiKey: String(KEY), host: 'HOST' }", Row),
    ("", "{ apiKey: KEY, host: 'HOST' } // the old password", Row),
    ("a.java", "of(\"x-api-key\", key, \"x-api-host\", \"HOST\")", Row),
    ("a.rs", "Config { api_key: key, host: \"HOST\" }", Row),
    ("a.vue", "headers: {'x-api-key': FORECAST_KEY, 'x-api-host': 'HOST'}", Row),
    ("a.yaml", "{api_key: ~, host: 'HOST'}", Row),
    ("a.sh", "export API_KEY=$API_KEY; export DB_SERVER=\"HOST\"", Row),
    // A name that is written like a key, a number, a text next to the name.
    ("", "{api_key: RUN, host: 'HOST'}", Row),
    ("", "{ tokens: 48151623, host: 'HOST' }", Row),
    ("", "connect(password=os.getenv('DB_PASSWORD', 'WINTER24'), host='HOST')", Row),
    ("", "{ passwords: ['HUNTER', 'WINTER'], host: 'HOST' }", Row),
    ("", "{ API_KEY_PROD: 4815162342, host: 'HOST' }", Row),
    ("", "{ token: 0x1F2E3D4C5B, host: 'HOST' }", Row),
    ("a.yaml", "- {user: app, password: Tr0ub4dor3, host: 'HOST'}", Row),
    ("a.yaml", "{token: basic, host: 'HOST'}", Row),
    ("a.yaml", "{password: '${PW}-hunter2', host: 'HOST'}", Row),
    ("a.yaml", "{password: ${PW:-hunter2}, host: 'HOST'}", Row),
    ("a.sh", "export API_KEY=hunter2hunter; export DB_SERVER=\"HOST\"", Row),
    ("a.rb", "password 'hunter2', token: ENV['TOKEN'], host: 'HOST'", Row),
    ("", "{ password: 'hunter2', retries: 3, apiKey: KEY, host: 'HOST' }", Row),
    ("", "{ apiKey: KEY, host: 'HOST', password: 'hunter2' }", Row),
];

#[test]
fn every_row_that_is_gone_has_its_reason() {
    let mut wrong = Vec::new();
    for (path, code, now) in LINES {
        let path = if path.is_empty() { "src/a.ts" } else { path };
        let is_right = match now {
            Row => is_a_row(path, code),
            Gone(reason) => !reason.is_empty() && !is_a_row(path, code),
        };
        if !was_a_row(path, code) || !is_right {
            wrong.push((path, code, now));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A line with a host under `NAME`. Its key comes from a variable.
const TIDES: &str =
    "fetch(address, { headers: { 'x-harbour-key': HARBOUR_KEY, 'NAME': 'VALUE' } })";

/// A host that ends in `ending`, with digits as [`host`] has them.
fn host_in(ending: &str) -> String {
    ["api-2024", "eu-west-1", "harbourtides", ending].join(".")
}

fn tides_row(name: &str, value: &str) -> bool {
    let code = TIDES.replace("NAME", name).replace("VALUE", value);
    assert!(was_a_row("src/a.ts", &code), "no row before: {code}");
    is_a_row("src/a.ts", &code)
}

#[test]
fn a_host_under_a_field_that_says_host_may_end_in_any_word() {
    let names = [
        "x-harbour-host",
        "harbourHostname",
        "domain",
        "api_endpoint",
    ];
    let endings = [
        "example",
        "agency",
        "store",
        "world",
        "travelersinsurance",
        "eu",
    ];
    for name in names {
        for ending in endings {
            assert!(!tides_row(name, &host_in(ending)), "{name}: {ending}");
        }
    }
    // `.example` is no real host, so it needs no more than the names that counted already.
    assert!(!tides_row("server", &host_in("example")));
    assert!(tides_row("server", &host_in("agency")));
}

#[test]
fn what_only_stands_where_a_host_does_stays_a_row() {
    let letters = "abcdefghijkmnpqrstuvwxyz23456789";
    let key = body(24, letters, 51);
    let host = host_in("agency");
    let values = [
        // A key, alone, with dots in it, or as a part of a host.
        format!("hk_live_{key}"),
        format!("hk.live.{key}"),
        format!("hk.live.tides.{}", body(20, ALNUM, 42)),
        host_in("Agency"),
        host_in("agency9"),
        host_in("ag9ncy"),
        format!("{key}.harbour.agency"),
        format!("{key}.harbour.example"),
        // Short parts of a key, with a word at the end.
        ["x7k2p9q4w1", "m3n8b5v6c2", "zxcvbnmq"].join("."),
        // The same in parts so short that no part alone looks like one.
        ["a1b2", "c3d4", "e5f6", "a7b8", "c9d0", "keeper"].join("."),
        ["ab-12", "cd-34", "ef-56", "gh-78", "tides", "keeper"].join("."),
        // More than a host.
        format!("{host}."),
        host.replacen('.', "..", 1),
        // No ending of a host.
        host_in(&"a".repeat(25)),
        host_in("x"),
    ];
    let row = |value: &&String| !tides_row("x-harbour-host", value);
    let quiet: Vec<&String> = values.iter().filter(row).collect();
    assert!(quiet.is_empty(), "{quiet:#?}");
}

/// The pattern reads none of these today. Were it to, none would pass for a host.
#[test]
fn a_user_a_port_a_path_or_a_scheme_makes_more_than_a_host() {
    use crate::own_name::{belongs_to_another_name, language::Language};
    let is_left_out = |value: &str| {
        let text = TIDES
            .replace("NAME", "x-harbour-host")
            .replace("VALUE", value);
        let at = text.find(value).unwrap();
        let mut language = Language::of(&text, Some("src/a.ts"));
        belongs_to_another_name(&text, at..at + value.len(), &mut language)
    };
    let host = host_in("agency");
    assert!(is_left_out(&host));
    for value in [
        format!("keeper:hunter2@{host}"),
        format!("keeper@{host}"),
        format!("https://{host}"),
        format!("{host}:8443"),
        format!("{host}/hunter2"),
        format!("{host}?k=hunter2"),
    ] {
        assert!(!is_left_out(&value), "{value}");
    }
}

#[test]
fn a_name_that_only_looks_like_a_hosts_stays_a_row() {
    for name in [
        "ghostKey",
        "ghost",
        "domain_token",
        "hostSecret",
        "host_password",
        "domains_of",
        "hosted",
        "endpointKey",
        "tokenEndpoint",
        "x-harbour-host-key",
        "note",
    ] {
        assert!(tides_row(name, &host_in("agency")), "{name}");
    }
}

#[test]
fn a_real_key_beside_such_a_host_stays_a_row() {
    for code in [
        "{ 'x-harbour-key': 'SECRET', 'x-harbour-host': 'TIDES' }",
        "{ 'x-harbour-host': 'TIDES', 'x-harbour-key': 'SECRET' }",
        "{ apiKey: KEY, pw: 'hunter2', host: 'TIDES' }",
        "{ apiKey: KEY ?? 'hunter2', host: 'TIDES' }",
        "{ apiKey: KEY, host: 'TIDES' } // hunter2",
        "{ apiKey: KEY, host: NAME || 'TIDES' }",
    ] {
        let code = code.replace("TIDES", &host_in("agency"));
        assert!(was_a_row("src/a.ts", &code), "no row before: {code}");
        assert!(is_a_row("src/a.ts", &code), "{code}");
    }
}

/// Terraform reads the names of a host in its own way, which stays as it was but for `.example`.
#[test]
fn terraform_takes_no_longer_endings() {
    use crate::own_name::is_host_of_its_name;
    let before = "auth_domain = \"";
    assert!(is_host_of_its_name(before, "tides.harbour.example"));
    assert!(is_host_of_its_name(before, "tides.harbour.eu"));
    assert!(!is_host_of_its_name(before, "tides.harbour.agency"));
    assert!(!is_host_of_its_name(
        "api_token = \"",
        "tides.harbour.example"
    ));
}

/// Values in which the credential, or a part of it, is written out in any language.
const WRITTEN_OUT: &[&str] = &[
    "'hunter2'",
    "'HUNTER'",
    "atob('HUNTER')",
    "hash('WINTER24')",
    "b64decode('HUNTER')",
    "base64.b64decode('HUNTER')",
    "myenv('HUNTER')",
    "config.env('HUNTER')",
    "secrets['HUNTER']",
    "env('PW', 'HUNTER')",
    "env('PW') || 'hunter2'",
    "process.env.PW ?? 'hunter2'",
    "process.env.PW + 'hunter2'",
    "['HUNTER']",
    "('HUNTER')",
    "48151623",
    "0x1F2E3D4C5B",
    "`hunter2`",
    "`${PW}hunter2`",
    "`${PW || 'hunter2'}`",
    "\"${PW:-hunter2}\"",
    "'{hunter}'",
    "'Bearer hunter2'",
    "Tr0ub4dor3",
    "live ? KEY : 'hunter2'",
    "/* hunter2 */ KEY",
];

/// Words that are the value itself wherever they are no variable.
const BARE_WORDS: &[&str] = &[
    "letmein",
    "HUNTER",
    "Tr0ub4dor3",
    "$ECRET",
    "$ecret1",
    "48151623",
    "none",
    "summer.winter",
    "hunter()",
    "f'{hunter}'",
];

const FIELDS: &[&str] = &[
    "{ password: VALUE, host: 'HOST' }",
    "{ apiKey: KEY, password: VALUE, host: 'HOST' }",
    "connect(password=VALUE, host='HOST')",
    "{ 'password' => VALUE, 'host' => 'HOST' }",
    "password = VALUE; host = 'HOST';",
];

const FILES: &[&str] = &[
    "a.ts",
    "a.js",
    "a.jsx",
    "a.tsx",
    "a.py",
    "a.go",
    "a.rs",
    "a.php",
    "a.rb",
    "a.java",
    "a.vue",
    "a.html",
    "a.yaml",
    "a.sh",
    ".env",
    "a.ini",
    "a.json",
    "a.md",
    "Dockerfile",
    "notes",
];

/// A host whose credential is written nowhere, and a value under a name nobody knows, without a
/// name or in a comment, in front of the host and behind it.
const BESIDE: &[&str] = &[
    "{ apiKey: KEY, pw: VALUE, host: 'HOST' }",
    "{ apiKey: KEY, host: 'HOST', pw: VALUE }",
    "connect(VALUE, { token: tok, host: 'HOST' })",
    "connect({ token: tok, host: 'HOST' }, VALUE)",
    "/* VALUE */ { apiKey: KEY, host: 'HOST' }",
    "{ apiKey: KEY, host: 'HOST' }, /* VALUE */",
    "{ apiKey: KEY, host: 'HOST' }, // was VALUE",
];

/// The same with a placeholder, so that only the bare word can keep the row.
const BESIDE_A_PLACEHOLDER: &[&str] = &[
    "{ api_key: '${API_KEY}', pw: VALUE, host: 'HOST' }",
    "{ api_key: '${API_KEY}', host: 'HOST', pw: VALUE }",
    "[VALUE, { api_key: '${API_KEY}', host: 'HOST' }]",
    "[{ api_key: '${API_KEY}', host: 'HOST' }, VALUE]",
    "{ api_key: '${API_KEY}', host: 'HOST' } // VALUE",
];

/// What stands in front of and behind a line that is no code, or that nobody can place.
const NO_CODE: &[(&str, &str, &str)] = &[
    ("a.ts", "// ", ""),
    ("a.ts", "run(); // ", ""),
    ("a.ts", "run(); /*\n", "\n*/"),
    ("a.ts", "/**\n * ", "\n */"),
    ("a.ts", "const s = `\n", "\n`;"),
    ("a.ts", "const s = `${a}\n", "\n`;"),
    ("a.ts", "const s = `it's ${a ? `b` : c}\n", "\n`;"),
    (
        "a.ts",
        "const re = a++ / 2 + '/'.length; f(/`/);\nconst s = `\n",
        "\n`;",
    ),
    ("a.ts", "if (a) /`/.test(b);\nconst s = `\n", "\n`;"),
    ("a.jsx", "const a = <p>{/* ", " */}</p>;"),
    ("a.tsx", "const a = (\n  <p>{/*\n", "\n*/}</p>);"),
    ("a.tsx", "const a = <p>", "</p>;"),
    ("a.js", "const a = <p>it is</p>;\n", ""),
    ("a.js", "<!--", "-->"),
    ("a.js", "f(<%= a %>);\n", ""),
    ("a.js", "f({\n", ""),
    ("a.js", "# notes\n", ""),
    ("a.js", "---\n", "\n---\n"),
    (
        "a.ts",
        "const a = b\n!/`/.test(c);\nconst s = `\n",
        "\n`;\nconst d = /`/;",
    ),
    ("a.js", "f(']);\n", ""),
    ("a.py", "# ", ""),
    ("a.py", "S = \"\"\"\n", "\n\"\"\""),
    ("a.py", "S = r'''it's\n", "\n'''"),
    ("a.py", "S = f\"{a[\"b\"]}\" + f\"{\"'\"}\"\n", ""),
    ("a.go", "run() /*\n", "\n*/"),
    ("a.go", "s := `\n", "\n`"),
    ("a.rs", "let s = \"\n", "\n\";"),
    ("a.rs", "let s = r##\"\n", "\n\"##;"),
    ("a.rs", "/* /* */ ", " */"),
    ("a.php", "$s = '\n", "\n';"),
    ("a.php", "<!-- ", " -->"),
    ("a.php", "<!--", "-->"),
    ("a.rb", "s = <<~yaml\n", "\nyaml"),
    ("a.rb", "=begin\n", "\n=end"),
    ("a.vue", "<!--", "-->"),
    ("a.vue", "<!-- ", " -->"),
    ("a.html", "<!--", "-->"),
    ("a.java", "String s = \"\"\"\n", "\n\"\"\";"),
    ("a.cs", "var s = @\"\n", "\n\";"),
    ("a.lua", "--[[\n", "\n]]"),
    ("a.sql", "-- ", ""),
    ("a.yaml", "", ""),
    ("a.yml", "- ", ""),
    ("a.sh", "", ""),
    (".env", "", ""),
    ("a.ini", "", ""),
    ("a.properties", "", ""),
    ("a.json", "", ""),
    ("a.md", "", ""),
    ("Dockerfile", "ENV ", ""),
    ("notes", "", ""),
];

/// Every value, in every field, in every file, against the old rule: not one row is lost.
#[test]
fn a_value_that_is_written_out_never_loses_its_row() {
    let mut lost = Vec::new();
    let (mut rows, mut all) = (0, 0);
    let mut compare = |path: &str, code: String| {
        all += 1;
        if was_a_row(path, &code) {
            rows += 1;
            if !is_a_row(path, &code) {
                lost.push((path.to_string(), code));
            }
        }
    };
    for field in FIELDS {
        for value in WRITTEN_OUT {
            for path in FILES {
                compare(path, field.replace("VALUE", value));
            }
        }
    }
    for field in BESIDE {
        // An index is a name (`secrets['HUNTER']`), so it is no value here.
        for value in WRITTEN_OUT.iter().filter(|v| !v.starts_with("secrets[")) {
            for path in FILES {
                compare(path, field.replace("VALUE", value));
            }
        }
    }
    for field in FIELDS.iter().chain(BESIDE_A_PLACEHOLDER) {
        for value in BARE_WORDS {
            for (path, before, after) in NO_CODE {
                let line = field.replace("VALUE", value);
                compare(path, format!("{before}{line}{after}"));
            }
        }
    }
    // A comment needs no language to be one.
    for (path, mark) in [("a.ts", "//"), ("a.go", "//"), ("a.py", "#")] {
        for word in BARE_WORDS {
            compare(
                path,
                format!("{{ apiKey: KEY, host: 'HOST' }} {mark} {word}"),
            );
        }
    }
    assert!(lost.is_empty(), "{} lost: {lost:#?}", lost.len());
    assert!(rows * 10 > all * 9, "only {rows} of {all} were rows before");
}

/// Without a path no place is certain.
#[test]
fn a_file_nobody_knows_has_no_variables() {
    let is_a_row = |code| !match_lines_for_rule(&filled(code), RULE, true).is_empty();
    assert!(is_a_row("{ apiKey: KEY, host: 'HOST' }"));
    assert!(!is_a_row("{ apiKey: '${API_KEY}', host: 'HOST' }"));
}

/// The code behind a comment or a text of several lines is code again.
#[test]
fn a_bare_word_behind_a_text_of_several_lines_is_a_variable() {
    let line = "{password: letmein, host: 'HOST'}";
    for (path, before, after) in [
        ("src/a.ts", "const compose = `\n", "`;\n"),
        ("src/a.ts", "run(); /*\n", "*/\n"),
        ("app/a.py", "COMPOSE = \"\"\"\n", "\"\"\"\n"),
        ("src/a.go", "/*\n", "*/\n"),
    ] {
        let inside = format!("{before}{line}\n{after}");
        assert!(is_a_row(path, &inside), "{path}: {inside}");
        let behind = format!("{before}{after}{line}\n");
        assert!(!is_a_row(path, &behind), "{path}: {behind}");
    }
}

/// The same lines are masked, for a model and for a client, and refused at the write gate as
/// before.
#[test]
fn masking_and_the_write_gate_do_not_ask_whose_value_a_text_is() {
    let gone = LINES.iter().filter(|(_, _, now)| matches!(now, Gone(_)));
    for (_, code, _) in gone.filter(|(_, code, _)| code.contains("KEY, 'x-")) {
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
