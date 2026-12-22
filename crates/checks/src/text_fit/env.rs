//! `.env` files against the text of SEC-NO-SECRET-FILE-1: each setting is judged by its value.

use super::secret_names::{is_public_by_design, is_reference, looks_issued};
use super::{words, Fit};

/// The settings of an `.env` file, and whether every line was understood. A value in quotes may
/// go over several lines.
fn env_settings(source: &str) -> (Vec<(String, String)>, bool) {
    let mut settings = Vec::new();
    let mut whole = true;
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let entry = line.strip_prefix("export ").unwrap_or(line).split_once('=');
        let Some((name, value)) = entry.filter(|(name, _)| {
            name.trim()
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
        }) else {
            whole = false;
            continue;
        };
        let value = value.trim();
        let value = match value.chars().next().filter(|c| matches!(c, '"' | '\'')) {
            Some(quote) => {
                let mut text = value[1..].to_string();
                while !text.contains(quote) {
                    let Some(next) = lines.next() else { break };
                    text.push('\n');
                    text.push_str(next);
                }
                match text.rfind(quote) {
                    Some(end) => text[..end].to_string(),
                    None => text,
                }
            }
            None => value.split(" #").next().unwrap_or("").trim().to_string(),
        };
        settings.push((name.trim().to_string(), value));
    }
    (settings, whole)
}

pub(super) fn env_file(source: &str) -> Fit {
    let (settings, whole) = env_settings(source);
    let judged = Fit::heaviest(settings.iter().map(|(n, v)| env_entry(n, v)));
    match judged {
        // The row carries no content (a file too large or not text), or some that is no setting.
        _ if source.trim().is_empty() => {
            Fit::Unclear("only the name of the file is known, not what it holds")
        }
        Some(fit) if whole => fit,
        None if whole => Fit::Correct("the file sets no value"),
        judged => judged
            .unwrap_or(Fit::Correct(""))
            .or_worse(Fit::Unclear("some lines of the file are no settings")),
    }
}

/// Marks that show a working secret wherever they stand in a value.
const SECRET_MARKS: &[&str] = &[
    "PRIVATE KEY",
    "private_key",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "glpat-",
    "sk_live_",
    "rk_live_",
    "sk-ant-",
    "sb_secret_",
    "whsec_",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "hooks.slack.com/services/",
    "discord.com/api/webhooks/",
    "webhook.office.com/",
    "hooks.zapier.com/",
];

/// Marks with which a secret begins.
const SECRET_STARTS: &[&str] = &[
    "sk_", "sk-", "rk_", "xox", "SG.", "re_", "npm_", "hf_", "gsk_", "shpat_", "pypi-",
];

const VALUE_PUBLIC: &str = "the value is made to be public";

/// One setting. The value decides; the name only says what a value without a mark is.
fn env_entry(name: &str, value: &str) -> Fit {
    let upper = name.to_ascii_uppercase();
    if value.is_empty()
        || value.starts_with("encrypted:")
        || value.starts_with("ENC[")
        || is_reference(value)
        || is_placeholder(value)
    {
        return Fit::Correct("the value is empty, encrypted, a reference or a placeholder");
    }
    if SECRET_MARKS.iter().any(|m| value.contains(m))
        || SECRET_STARTS.iter().any(|m| value.starts_with(m))
    {
        return Fit::Fault;
    }
    if is_public_by_design(value) {
        return Fit::Correct(VALUE_PUBLIC);
    }
    if value.contains("://") {
        return Fit::heaviest(value.split(',').map(address)).unwrap_or(Fit::Fault);
    }
    // `Server=...;Password=...`
    let has_login = value
        .split(';')
        .filter_map(|p| p.split_once('='))
        .any(|(k, v)| {
            let key = k.to_ascii_lowercase();
            ["password", "pwd", "secret", "accountkey", "accesskey"]
                .iter()
                .any(|w| key.contains(w))
                && !v.is_empty()
                && !is_reference(v)
                && !is_placeholder(v)
        });
    if has_login {
        return Fit::Fault;
    }
    if value.starts_with("eyJ") {
        return if has_public_role(value) {
            Fit::Correct(VALUE_PUBLIC)
        } else {
            Fit::Fault
        };
    }
    let plain = is_plain_setting(value);
    if !names_a_secret(&upper) {
        return if plain {
            Fit::Correct("the setting is a plain word, name or number")
        } else {
            Fit::Unclear("a value under a name that says nothing about it")
        };
    }
    if matches!(
        value.to_ascii_lowercase().as_str(),
        "true" | "false" | "on" | "off" | "yes" | "no"
    ) {
        return Fit::Correct("the value is a switch");
    }
    let says_secret = ["SECRET", "PASS", "PRIVATE", "GEMINI", "GENAI", "OPENAI"]
        .iter()
        .any(|w| upper.contains(w));
    // What a build puts into the page is public, on purpose or not.
    const FOR_BROWSER: &[&str] = &[
        "NEXT_PUBLIC_",
        "VITE_",
        "REACT_APP_",
        "EXPO_PUBLIC_",
        "PUBLIC_",
        "NUXT_PUBLIC_",
        "GATSBY_",
    ];
    const PUBLIC_NAMES: &[&str] = &["PUBLISHABLE_KEY", "ANON_KEY", "SITE_KEY", "PUBLIC_KEY"];
    if !says_secret
        && (FOR_BROWSER.iter().any(|p| upper.starts_with(p))
            || PUBLIC_NAMES.iter().any(|w| upper.ends_with(w)))
    {
        return Fit::Unclear("the name says that the value is public; the value does not show it");
    }
    if is_for_development(value) {
        return Fit::Unclear("a value for development; whether it opens anything is not shown");
    }
    Fit::Fault
}

/// An address by itself: a login in it, before the host or in its query, is a secret.
fn address(value: &str) -> Fit {
    const WITH_LOGIN: Fit = Fit::Fault;
    let Some((scheme, rest)) = value.trim().split_once("://") else {
        return Fit::Unclear("a value beside an address");
    };
    let (front, query) = rest.split_once('?').unwrap_or((rest, ""));
    for (name, given) in query.split('&').filter_map(|p| p.split_once('=')) {
        let name = name.to_ascii_lowercase();
        let secret = ["pass", "pwd", "token", "key", "secret", "sig"]
            .iter()
            .any(|w| name.contains(w));
        if secret && !given.is_empty() && !is_reference(given) && !is_placeholder(given) {
            return WITH_LOGIN;
        }
    }
    // A database's password may hold a slash; behind the host of a web address `@` is a path.
    let web = scheme.starts_with("http") || scheme.starts_with("ws");
    let authority = if web {
        front.split('/').next().unwrap_or("")
    } else {
        front
    };
    let Some((login, host)) = authority.rsplit_once('@') else {
        let path = front.split_once('/').map_or("", |(_, p)| p);
        return if looks_issued(path) || looks_issued(query) {
            Fit::Unclear("a long code in an address; what it opens is not shown")
        } else {
            Fit::Correct("the address holds no login")
        };
    };
    let Some((_, password)) = login.split_once(':') else {
        return if looks_issued(login) {
            WITH_LOGIN
        } else {
            Fit::Correct("the address holds a name and no password")
        };
    };
    let machine = host.split(['/', ':']).next().unwrap_or(host);
    if password.is_empty()
        || is_reference(password)
        || is_placeholder(password)
        || matches!(machine, "localhost" | "127.0.0.1" | "host.docker.internal")
    {
        Fit::Correct("the login is for the own machine or a placeholder")
    } else if !machine.contains('.') {
        Fit::Unclear("a login of another container; whether it runs only on the developer's machine is not shown")
    } else {
        WITH_LOGIN
    }
}

/// Whether a signed token says itself that it is Supabase's public one (`"role":"anon"`).
fn has_public_role(token: &str) -> bool {
    let payload = token.split('.').nth(1).unwrap_or("");
    let mut bits: u32 = 0;
    let mut held = 0;
    let mut text = Vec::new();
    for c in payload.bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => break,
        };
        bits = (bits << 6 | u32::from(six)) & 0xffff;
        held += 6;
        if held >= 8 {
            held -= 8;
            text.push((bits >> held & 0xff) as u8);
        }
    }
    serde_json::from_slice::<serde_json::Value>(&text).is_ok_and(|v| v["role"] == "anon")
}

/// A switch, a number, a host or a few words: nothing with the look of a key or a password.
fn is_plain_setting(value: &str) -> bool {
    value.chars().all(|c| {
        c.is_alphanumeric() || c.is_whitespace() || matches!(c, '.' | '-' | '_' | '/' | ',' | '*')
    }) && !looks_issued(value)
        && words(value).iter().all(|w| {
            let digits = w.chars().filter(char::is_ascii_digit).count();
            digits == 0 || digits == w.len() || w.len() < 8
        })
}

/// `changeme`, `postgres`, `dev`: what people write until the real value comes.
fn is_for_development(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "postgres" | "root" | "password" | "test" | "dev" | "local"
    ) || (!lower.contains(|c: char| c.is_ascii_digit())
        && ["changeme", "change-me", "change_me"]
            .iter()
            .any(|w| lower.starts_with(w)))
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
        "_PROVIDER",
        "_MODE",
        "_METHOD",
        "_HOST",
        "_PORT",
        "_DOMAIN",
        "_REGION",
        "_AUDIENCE",
        "_ISSUER",
    ];
    ([
        "SECRET",
        "PASS",
        "TOKEN",
        "KEY",
        "CREDENTIAL",
        "DSN",
        "PWD",
        "AUTH",
        "SALT",
        "PRIVATE",
        "SIGNATURE",
        "WEBHOOK",
        "SERVICE_ACCOUNT",
        "ENCRYPT",
        "PEPPER",
    ]
    .iter()
    .any(|w| upper.contains(w))
        || upper.split('_').any(|w| {
            matches!(
                w,
                "PW" | "PIN" | "OTP" | "SEED" | "MNEMONIC" | "PHRASE" | "CREDS"
            )
        }))
        && !SETTINGS.iter().any(|s| upper.ends_with(s))
}

/// A blank to fill in: the whole value says so, and no part of it could be the real one.
pub(super) fn is_placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let wordy = lower
        .chars()
        .all(|c| c.is_ascii_alphabetic() || matches!(c, '-' | '_' | ' '));
    let framed = |open: char, close: char| {
        lower
            .strip_prefix(open)
            .and_then(|v| v.strip_suffix(close))
            .is_some_and(|inside| !inside.contains(['$', '{']) && !looks_issued(inside))
    };
    framed('<', '>')
        || framed('[', ']')
        || lower
            .strip_suffix("...")
            .is_some_and(|start| start.len() <= 12)
        || (lower.len() >= 3 && lower.chars().all(|c| matches!(c, 'x' | '*' | '-' | '.')))
        || (wordy
            && [
                "your-",
                "your_",
                "your ",
                "replace-me",
                "replace_me",
                "replace_with",
                "insert-",
            ]
            .iter()
            .any(|w| lower.starts_with(w) || lower.contains(&format!("-{w}"))))
        || matches!(
            lower.as_str(),
            "your" | "example" | "placeholder" | "dummy" | "todo" | "none" | "null"
        )
}
