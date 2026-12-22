//! Rows of the gateway's text search about a value or a whole file (a PEM header, a vendor's
//! token, a file named like a secret, a secret in an address) against the rule texts. They read
//! the text itself, because most of these files have no grammar here.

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
    if letters >= KEY_TEXT_LETTERS {
        Fit::Fault
    } else {
        Fit::Correct("only the header of a key stands here, without key text")
    }
}

// ── SEC-NO-VENDOR-TOKEN-1 ────────────────────────────────────────────────────

pub(super) fn vendor_token(file: &FileText, line: usize) -> Fit {
    let text = file.line_text(line);
    let near: String = file
        .source
        .lines()
        .skip(line.saturating_sub(9))
        .take(17)
        .collect::<Vec<_>>()
        .join("\n");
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
        // The Gemini API must never see its key in a browser or a repository.
        if [
            "generativelanguage",
            "GoogleGenerativeAI",
            "@google/genai",
            "genai",
            "GEMINI",
        ]
        .iter()
        .any(|w| file.source.contains(w))
        {
            return Fit::Fault;
        }
        let firebase = ["authDomain", "projectId", "messagingSenderId", "appId"]
            .iter()
            .filter(|f| near.contains(*f))
            .count()
            >= 2;
        let map = near.contains("maps.googleapis.com/maps/api/js") || near.contains("maps/embed");
        return if firebase || map {
            Fit::Correct(
                "the key belongs to a web configuration or a map, which every visitor sees",
            )
        } else {
            Fit::Unclear("whether the Google key is made for the browser is not shown")
        };
    }
    Fit::Fault
}

/// An access key id signs in only together with its secret of 40 letters.
fn aws_key_id(file: &FileText, line: &str) -> Fit {
    // AWS's own documentation uses this pair everywhere.
    if line.contains("AKIAIOSFODNN7EXAMPLE") && line.matches("AKIA").count() == 1 {
        return Fit::Correct("it is the example key of the AWS documentation");
    }
    let secret_near = file
        .source
        .split(|c: char| !is_base64_letter(c))
        .flat_map(|run| run.split('='))
        .any(|run| run.len() == 40 && looks_like_key_text(run));
    if secret_near {
        Fit::Fault
    } else {
        Fit::Low("an access key id alone can't sign in")
    }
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
    if file.source.contains("-----BEGIN ") {
        return Fit::Correct("the file holds certificates and no key");
    }
    Fit::Unclear("only the name of the file is known, not what it holds")
}

fn env_file(source: &str) -> Fit {
    let entries: Vec<(&str, &str)> = source
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.strip_prefix("export ").unwrap_or(l).split_once('='))
        .map(|(name, value)| (name.trim(), value.trim().trim_matches(['"', '\''])))
        .collect();
    if entries.is_empty() {
        return if source.trim().is_empty() {
            // The row carries no content (a file too large or not text).
            Fit::Unclear("only the name of the file is known, not what it holds")
        } else {
            Fit::Correct("the file sets no value")
        };
    }
    Fit::heaviest(entries.iter().map(|(n, v)| env_entry(n, v)))
        .unwrap_or(Fit::Correct("the file sets no value"))
}

fn env_entry(name: &str, value: &str) -> Fit {
    let upper = name.to_ascii_uppercase();
    if value.is_empty()
        || value.starts_with('$')
        || value.starts_with("encrypted:")
        || value.starts_with("ENC[")
        || is_placeholder(value)
    {
        return Fit::Correct("the value is empty, encrypted, a reference or a placeholder");
    }
    if let Some((_, rest)) = value.split_once("://") {
        let Some((login, host)) = rest.split('/').next().unwrap_or("").rsplit_once('@') else {
            return if names_a_secret(&upper) && !upper.ends_with("URL") && !upper.ends_with("URI") {
                Fit::Fault
            } else if rest.contains("token=") || rest.contains("key=") || rest.contains("secret=") {
                Fit::Fault
            } else {
                Fit::Correct("the address holds no login")
            };
        };
        let password = login.split_once(':').map_or("", |(_, p)| p);
        let machine = host.split(':').next().unwrap_or(host);
        let own = matches!(machine, "localhost" | "127.0.0.1" | "host.docker.internal");
        let container = !machine.contains('.') && !is_placeholder(password) && !password.is_empty();
        return if container && !own {
            Fit::Unclear("a login of another container; whether it runs only on the developer's machine is not shown")
        } else if password.is_empty() || own || is_placeholder(password) {
            Fit::Correct("the login is for the own machine or a placeholder")
        } else {
            Fit::Fault
        };
    }
    if value.starts_with("eyJ") {
        return if upper.contains("ANON") || upper.contains("PUBLISHABLE") {
            Fit::Correct("the key is made for the browser")
        } else {
            Fit::Fault
        };
    }
    const VENDOR_MARKS: &[&str] = &[
        "sk_",
        "sk-",
        "rk_",
        "ghp_",
        "gho_",
        "github_pat_",
        "xox",
        "sb_secret_",
        "whsec_",
        "AKIA",
        "SG.",
        "re_",
        "npm_",
        "glpat-",
    ];
    if VENDOR_MARKS.iter().any(|m| value.starts_with(m)) {
        return Fit::Fault;
    }
    if !names_a_secret(&upper) {
        if value.len() >= 20 && super::secret_names::looks_issued(value) {
            return Fit::Unclear(
                "a value that looks issued under a name that says nothing about it",
            );
        }
        return Fit::Correct("the name says nothing of a secret");
    }
    // What a build puts into the page is public, unless its name says secret.
    const FOR_BROWSER: &[&str] = &[
        "NEXT_PUBLIC_",
        "VITE_",
        "REACT_APP_",
        "EXPO_PUBLIC_",
        "PUBLIC_",
        "NUXT_PUBLIC_",
        "GATSBY_",
    ];
    let for_browser = FOR_BROWSER.iter().any(|p| upper.starts_with(p));
    let public_name = [
        "PUBLISHABLE",
        "ANON_KEY",
        "SITE_KEY",
        "PUBLIC_KEY",
        "CLIENT_ID",
    ]
    .iter()
    .any(|w| upper.ends_with(w) || upper.contains("PUBLISHABLE"));
    let says_secret =
        upper.contains("SECRET") || upper.contains("PASSWORD") || upper.contains("PRIVATE");
    if (for_browser || public_name) && !says_secret {
        return Fit::Correct("the value is public by its name");
    }
    if matches!(
        value,
        "postgres" | "root" | "password" | "test" | "dev" | "local"
    ) {
        return Fit::Unclear("a login that may be only for a database on the developer's machine");
    }
    Fit::Fault
}

fn names_a_secret(upper: &str) -> bool {
    // `PASSWORD_MIN_LENGTH`, `TOKEN_TTL` and `API_KEY_HEADER` are settings.
    const SETTINGS: &[&str] = &[
        "_LENGTH",
        "_TTL",
        "_HEADER",
        "_NAME",
        "_EXPIRY",
        "_EXPIRES",
        "_EXPIRES_IN",
        "_ENABLED",
        "_LIMIT",
        "_COUNT",
        "_TYPE",
        "_ALGORITHM",
        "_AGE",
        "_ROUNDS",
        "_ID",
    ];
    [
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "PASS",
        "TOKEN",
        "KEY",
        "CREDENTIAL",
        "DSN",
        "PWD",
    ]
    .iter()
    .any(|w| upper.contains(w))
        && !SETTINGS.iter().any(|s| upper.ends_with(s))
}

fn is_placeholder(value: &str) -> bool {
    // `your-key-q8Zt4LmX91v...` is a key with a leftover in front.
    if super::secret_names::looks_issued(value) {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    lower.starts_with('<')
        || lower.starts_with("your")
        || lower.contains("your-")
        || lower.contains("your_")
        || lower.contains("changeme")
        || lower.contains("change-me")
        || lower.contains("replace-me")
        || lower.contains("replace_me")
        || lower.ends_with("...")
        || (lower.len() >= 3 && lower.chars().all(|c| matches!(c, 'x' | '*' | '-')))
        || matches!(
            lower.as_str(),
            "example" | "placeholder" | "dummy" | "todo" | "none" | "null"
        )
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
    for part in lower.split(['?', '&']).skip(1) {
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        let name = name.trim_start_matches("amp;");
        let plain = name.replace(['_', '-'], "");
        if !SECRET_PARAMS.iter().any(|p| plain.ends_with(p)) {
            continue;
        }
        fits.push(url_param(&lower, &plain, value));
    }
    Fit::heaviest(fits).unwrap_or(Fit::Fault)
}

fn url_param(line: &str, name: &str, value: &str) -> Fit {
    let value = value
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ')' | ',' | ';' | '#'))
        .next()
        .unwrap_or("");
    let variable = value.starts_with(['$', '{', '<', '%', '[']) || value.is_empty();
    // A map key and a publishable key are made for the browser.
    if (name == "key" && line.contains("maps.googleapis.com/maps/")) || value.starts_with("pk.") {
        return Fit::Correct("the key is made for the browser");
    }
    if (variable
        && [
            "publishable",
            "anon_key",
            "anonkey",
            "public_key",
            "publickey",
        ]
        .iter()
        .any(|w| value.contains(w)))
        || is_placeholder(value)
        || value.starts_with("...")
        || (value.len() >= 3 && value.chars().all(|c| matches!(c, 'x' | '*' | '.')))
    {
        return Fit::Correct("the value is an example");
    }
    if line.contains("unsubscribe") && name == "token" && variable {
        return Fit::Correct("the link lets a person end a subscription");
    }
    if variable && (name.ends_with("signature") || name.ends_with("sig")) {
        return Fit::Unclear("a signed link; how long it lives is not shown");
    }
    if variable && (line.contains("wss://") || line.contains("ws://") || line.contains("websocket"))
    {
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
        ".env.development"
            | ".env.local"
            | ".env.test"
            | ".env.development.local"
            | ".env.test.local"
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
    let local_script = file
        .path
        .split('/')
        .rev()
        .skip(1)
        .any(|s| matches!(s, "scripts" | "tools"));
    local_script.then_some(Fit::Unclear(
        "a script; whether it runs only on the developer's machine is not shown",
    ))
}
