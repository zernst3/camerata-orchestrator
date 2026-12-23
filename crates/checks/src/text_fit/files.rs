//! Rows of the gateway's text search about a value or a whole file (a PEM header, a vendor's
//! token, a file named like a secret, a secret in an address) against the rule texts. They read
//! the text itself, because most of these files have no grammar here.

use super::env::{env_file, is_placeholder};
use super::{FileText, Fit};

// ── SEC-NO-PRIVATE-KEY-1 ─────────────────────────────────────────────────────

/// Letters of a base64 text needed to call it key text. The shortest private key in use (an
/// Ed25519 key in PKCS#8 form) has 64.
const KEY_TEXT_LETTERS: usize = 40;

fn is_base64_letter(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')
}

/// The runs of base64 letters in `text`, line ends written as `\n` and quotes between them
/// left out.
fn base64_runs(text: &str) -> Vec<String> {
    text.replace("\\n", "\n")
        .replace("\\r", "\n")
        .split(|c: char| !is_base64_letter(c))
        .filter(|r| !r.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether a run could be key text and not a word, a path or a name.
fn looks_like_key_text(run: &str) -> bool {
    let has = |f: fn(&char) -> bool| run.chars().any(|c| f(&c));
    run.len() >= 16
        && has(char::is_ascii_uppercase)
        && has(char::is_ascii_lowercase)
        && has(char::is_ascii_digit)
}

/// The header alone is no key. A row needs key text somewhere in the file, in one piece or cut
/// into the lines of a string.
pub(super) fn private_key(file: &FileText) -> Fit {
    let letters: usize = base64_runs(file.source)
        .iter()
        .filter(|r| looks_like_key_text(r))
        .map(String::len)
        .sum();
    if letters >= KEY_TEXT_LETTERS || file.source.split("KEY-----").any(is_key_body) {
        Fit::Fault
    } else {
        Fit::Correct("only the header of a key stands here, without key text")
    }
}

/// Whether `part`, which begins behind a header, is key text up to the footer: lines of any
/// length, but no code that would put them together.
fn is_key_body(part: &str) -> bool {
    let Some((body, _)) = part.split_once("-----END") else {
        return false;
    };
    let body: String = body
        .replace("\\n", "")
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\''))
        .collect();
    body.chars().all(|c| is_base64_letter(c) || c == ',') && body.len() >= KEY_TEXT_LETTERS
}

// ── SEC-NO-VENDOR-TOKEN-1 ────────────────────────────────────────────────────

pub(super) fn vendor_token(file: &FileText, line: usize) -> Fit {
    let text = file.line_text(line);
    // Another vendor's token on the line keeps the row whatever this one is.
    const SECRET_MARKS: &[&str] = &[
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "ghr_",
        "github_pat_",
        "xox",
        "sk_live_",
        "rk_live_",
        "sk-ant-",
        "sb_secret_",
        "postgres",
    ];
    if SECRET_MARKS.iter().any(|m| text.contains(m)) {
        return Fit::Fault;
    }
    let access_key = text.contains("AKIA") || text.contains("ASIA");
    let google = text.contains("AIza");
    if access_key && google {
        return Fit::Fault;
    }
    if access_key {
        return aws_key_id(file, text);
    }
    if google {
        return google_key(file, text);
    }
    Fit::Fault
}

fn google_key(file: &FileText, line: &str) -> Fit {
    // The Gemini API must never see its key in a browser or a repository; the others are signs of
    // code that runs on a server.
    const SERVER_MARKS: &[&str] = &[
        "generativelanguage",
        "GoogleGenerativeAI",
        "genai",
        "GEMINI",
        "@google-cloud/",
        "google.cloud",
        "'googleapis'",
        "\"googleapis\"",
        "createServer(",
        "'express'",
        "\"express\"",
        "fastapi",
        "flask",
        "django",
    ];
    if SERVER_MARKS.iter().any(|w| file.source.contains(w)) {
        return Fit::Fault;
    }
    let before = line.split("AIza").next().unwrap_or("");
    let address = before.rsplit(['"', '\'', '`', ' ']).next().unwrap_or("");
    // Another service of Google in the file may get the same key.
    let count = |mark: &str| file.source.matches(mark).count();
    let only_maps = count("googleapis.com")
        == count("maps.googleapis.com/maps/api/js?") + count("fonts.googleapis.com");
    if only_maps && (is_map_for_the_page(address) || is_firebase_web_config(file.source, line)) {
        return Fit::Correct(
            "the key belongs to a web configuration or a map, which every visitor sees",
        );
    }
    // `new TranslateClient({ key })`, an address of another service.
    if address.contains("googleapis.com") || before.contains("Client(") {
        return Fit::Fault;
    }
    Fit::Unclear("whether the Google key is made for the browser is not shown")
}

/// The map script and the embedded map run in the page and carry their key there.
fn is_map_for_the_page(address: &str) -> bool {
    let place = address.strip_prefix("https:").unwrap_or(address);
    place.starts_with("//maps.googleapis.com/maps/api/js?")
        || place.starts_with("//www.google.com/maps/embed/v1/")
}

/// `apiKey` in one object with two of the other fields of a Firebase web configuration.
fn is_firebase_web_config(source: &str, line: &str) -> bool {
    let Some(at) = source
        .find(line)
        .and_then(|start| line.find("AIza").map(|column| start + column))
    else {
        return false;
    };
    let from = source[..at].rfind('{').map_or(0, |i| i + 1);
    let to = source[at..].find('}').map_or(source.len(), |i| at + i);
    let object = &source[from..to];
    let own_field = source[from..at]
        .rsplit([',', '\n', '{'])
        .next()
        .unwrap_or("");
    own_field.contains("apiKey")
        && ["authDomain", "projectId", "messagingSenderId", "appId"]
            .iter()
            .filter(|f| object.contains(*f))
            .count()
            >= 2
}

/// An access key id signs in only together with its secret of 40 letters.
fn aws_key_id(file: &FileText, line: &str) -> Fit {
    // AWS's own documentation uses this pair everywhere.
    if line.contains("AKIAIOSFODNN7EXAMPLE") && line.matches("AKIA").count() == 1 {
        return Fit::Correct("it is the example key of the AWS documentation");
    }
    let secret_near = joined_texts(file.source)
        .split(|c: char| !is_base64_letter(c))
        .flat_map(|run| run.split('='))
        .any(|run| run.len() == 40 && looks_like_key_text(run));
    if secret_near {
        Fit::Fault
    } else {
        Fit::Low("an access key id alone can't sign in")
    }
}

/// The source with `'abc' + 'def'` written as `'abcdef'`.
fn joined_texts(source: &str) -> String {
    let mut parts = source.split('+');
    let mut joined = parts.next().unwrap_or("").to_string();
    for part in parts {
        let (left, right) = (joined.trim_end(), part.trim_start());
        if left.ends_with(['"', '\'']) && right.starts_with(['"', '\'']) {
            joined.truncate(left.len() - 1);
            joined.push_str(&right[1..]);
        } else {
            joined.push('+');
            joined.push_str(part);
        }
    }
    joined
}

// ── SEC-NO-SECRET-FILE-1 ─────────────────────────────────────────────────────

pub(super) fn secret_file(file: &FileText) -> Fit {
    let name = file
        .path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file.path)
        .to_ascii_lowercase();
    if name == ".env" || name.starts_with(".env.") {
        return env_file(file.source);
    }
    // Android's debug store has a published password.
    if name == "debug.keystore" {
        return Fit::Correct("the debug store has a published password");
    }
    if file.source.contains("PRIVATE KEY-----") {
        // Reported once, under SEC-NO-PRIVATE-KEY-1.
        return Fit::Correct("the private key in the file has a row of its own");
    }
    let blocks: Vec<&str> = file
        .source
        .split("-----BEGIN ")
        .skip(1)
        .map(|b| b.split("-----").next().unwrap_or(""))
        .collect();
    if blocks.iter().any(|b| b.contains("PRIVATE")) {
        return Fit::Fault;
    }
    const PUBLIC_BLOCKS: &[&str] = &[
        "CERTIFICATE",
        "TRUSTED CERTIFICATE",
        "CERTIFICATE REQUEST",
        "PUBLIC KEY",
        "RSA PUBLIC KEY",
        "PGP PUBLIC KEY BLOCK",
        "X509 CRL",
        "DH PARAMETERS",
        "EC PARAMETERS",
    ];
    if !blocks.is_empty() && blocks.iter().all(|b| PUBLIC_BLOCKS.contains(b)) {
        return Fit::Correct("the file holds certificates or public keys only");
    }
    Fit::Unclear("only the name of the file is known, not what it holds")
}

// ── ARCH-NO-SECRETS-IN-URL-1 ─────────────────────────────────────────────────

/// The parameters of an address that carry a secret, as the search reads them.
const SECRET_PARAMS: &[&str] = &[
    "key",
    "token",
    "secret",
    "password",
    "passwd",
    "pwd",
    "signature",
    "sig",
    "apikey",
];

pub(super) fn secret_in_url(file: &FileText, line: usize) -> Fit {
    let text = file.line_text(line);
    let lower = text.to_ascii_lowercase();
    let mut fits = Vec::new();
    for (at, _) in lower.match_indices(['?', '&']) {
        let part = &lower[at + 1..];
        let part = part.split(['?', '&']).next().unwrap_or(part);
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        let name = name.trim_start_matches("amp;");
        let plain = name.replace(['_', '-'], "");
        if !SECRET_PARAMS.iter().any(|p| plain.ends_with(p)) {
            continue;
        }
        // The page that this parameter belongs to.
        let page = lower[..=at].rfind('?').map_or("", |q| {
            lower[..=q]
                .rsplit(|c: char| c.is_whitespace() || "\"'`(".contains(c))
                .next()
                .unwrap_or("")
        });
        fits.push(url_param(page, &plain, value));
    }
    Fit::heaviest(fits).unwrap_or(Fit::Fault)
}

fn url_param(page: &str, name: &str, value: &str) -> Fit {
    let value = match value.strip_prefix('<').and_then(|v| v.split_once('>')) {
        Some((inside, _)) => &value[..inside.len() + 2],
        None => value
            .split(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ')' | ',' | ';' | '#')
            })
            .next()
            .unwrap_or(""),
    };
    let variable = value.starts_with(['$', '{', '%', '[']) || value.is_empty();
    // A key in the page's own map and Mapbox's publishable key are made for the browser.
    let is_mapbox = value.starts_with("pk.eyj")
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if is_mapbox {
        return Fit::Correct("the key is made for the browser");
    }
    if name == "key" && is_map_for_the_page(page) {
        // `${process.env.OPENAI_API_KEY}` would be another service's.
        let given = value.trim_matches(['$', '{', '}']);
        let given = given.rsplit('.').next().unwrap_or(given);
        return if !variable
            || matches!(given, "key" | "k" | "apikey" | "api_key" | "")
            || given.contains("map")
            || given.contains("google")
        {
            Fit::Correct("the key is made for the browser")
        } else {
            Fit::Unclear("a map in the page; which key it gets is not shown")
        };
    }
    if is_placeholder(value) {
        return Fit::Correct("the value is an example");
    }
    if variable
        && [
            "publishable_key",
            "publishablekey",
            "anon_key",
            "anonkey",
            "public_key",
            "publickey",
        ]
        .iter()
        .any(|w| value.trim_end_matches(['}', '%']).ends_with(w))
    {
        return Fit::Unclear("the name says that the key is public; its value is not shown");
    }
    // A session's token would open more than the subscription.
    let own_token = matches!(
        value.trim_matches(['$', '{', '}']),
        "token" | "t" | "unsubscribetoken" | "unsubscribe_token"
    );
    if name == "token"
        && variable
        && own_token
        && page
            .trim_end_matches('?')
            .rsplit('/')
            .next()
            .is_some_and(|last| last == "unsubscribe")
    {
        return Fit::Unclear(
            "a link to end a subscription; what else its token allows is not shown",
        );
    }
    if variable && (name.ends_with("signature") || name.ends_with("sig")) && value.contains("sig") {
        return Fit::Unclear("a signed link; how long it lives is not shown");
    }
    if variable && name.ends_with("token") && (page.contains("wss://") || page.contains("ws://")) {
        return Fit::Unclear(
            "a browser can't set a header on a WebSocket; how long the token lives is not shown",
        );
    }
    Fit::Fault
}

// ── SEC-NO-DISABLED-TLS-1 ────────────────────────────────────────────────────

/// `NODE_TLS_REJECT_UNAUTHORIZED=0` outside source code: a settings file or a script entry that
/// only development loads.
pub(super) fn tls_setting(file: &FileText, line: usize) -> Option<Fit> {
    let name = file.path.rsplit('/').next().unwrap_or(file.path);
    if matches!(
        name,
        ".env.development" | ".env.test" | ".env.development.local" | ".env.test.local"
    ) {
        return Some(Fit::Correct("the setting is for development or tests only"));
    }
    if name == "package.json" {
        let entry = file.line_text(line).trim_start();
        let script = entry
            .strip_prefix('"')
            .and_then(|e| e.split_once('"'))
            .map_or("", |(script, _)| script);
        let first = script.split(':').next().unwrap_or("");
        return Some(if matches!(first, "dev" | "develop" | "test") {
            Fit::Correct("the script is for development or tests only")
        } else {
            Fit::Fault
        });
    }
    if name == ".env.local" {
        return Some(Fit::Unclear(
            "a file for the developer's machine by its name; what loads it is not shown",
        ));
    }
    // The scripts at the root of the repository. A folder of that name inside the app is code
    // like any other.
    (file.path.starts_with("scripts/") || file.path.starts_with("tools/")).then_some(Fit::Unclear(
        "a script; whether it runs only on the developer's machine is not shown",
    ))
}
