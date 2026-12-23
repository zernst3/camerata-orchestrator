//! `.env` files against the text of SEC-NO-SECRET-FILE-1: each setting is judged by its value.

use super::secret_names::{is_public_by_design, is_public_page, is_reference, looks_issued};
use super::{words, Fit};

/// The settings of an `.env` file, and whether every line was understood. A value in quotes may
/// go over several lines.
fn env_settings(source: &str) -> (Vec<(String, String)>, bool) {
    // What a comment says of a secret may be the secret: `# old password: hunter2`.
    let told = source.lines().any(|line| {
        let said = line.split_once('#').map_or("", |(_, said)| said);
        let is_code = |w: &String| {
            w.len() >= 6
                && w.contains(|c: char| c.is_ascii_digit())
                && w.contains(char::is_alphabetic)
        };
        names_a_secret(&said.to_ascii_uppercase()) && words(said).iter().any(is_code)
    });
    let mut settings = Vec::new();
    let mut whole = !told;
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        // A setting that is written off with `#` is still in the file.
        let line = match line.strip_prefix('#') {
            Some(said) => match said.trim().split_once('=') {
                Some((name, _)) if is_setting_name(name) => said.trim(),
                _ => continue,
            },
            None => line,
        };
        if line.is_empty() {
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

/// `DB_PASSWORD`, `NEXT_PUBLIC_URL`.
fn is_setting_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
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
        judged => judged.unwrap_or(Fit::Correct("")).or_worse(Fit::Unclear(
            "some lines of the file are no settings, or a comment speaks of a secret",
        )),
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

/// One setting. It is harmless only in a shape that is known whole: an empty, public, encrypted
/// or referenced value, a blank to fill in, a switch, an address that is only a host, or a plain
/// value under a name whose last word says what it is.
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
    if holds_a_login(value) {
        return Fit::Fault;
    }
    if value.contains("://") {
        return Fit::heaviest(value.split(',').map(address)).unwrap_or(Fit::Fault);
    }
    if value.starts_with("eyJ") {
        return if has_public_role(value) {
            Fit::Correct(VALUE_PUBLIC)
        } else {
            Fit::Fault
        };
    }
    if matches!(
        value.to_ascii_lowercase().as_str(),
        "true" | "false" | "on" | "off" | "yes" | "no"
    ) {
        return Fit::Correct("the value is a switch");
    }
    if value.strip_prefix('$').is_some_and(|name| {
        name.contains('_') && name.chars().all(|c| c.is_ascii_uppercase() || c == '_')
    }) {
        return Fit::Unclear("a variable by its look; whether anything fills it is not shown");
    }
    let is_number = value.chars().all(|c| c.is_ascii_digit());
    let says_what = upper
        .rsplit('_')
        .next()
        .is_some_and(|last| SAYS_WHAT.contains(&last));
    match (names_a_secret(&upper), says_what) {
        (true, true) if is_number => Fit::Correct("the setting is a limit or a number"),
        (true, true) if is_plain_setting(value) => {
            Fit::Unclear("a plain value under a name that also speaks of a secret")
        }
        (true, _) => secret_by_name(&upper, value),
        (false, true) if is_plain_setting(value) => {
            Fit::Correct("the setting is a plain word, name or number")
        }
        (false, _) if is_phrase(value) => Fit::Fault,
        (false, _) => Fit::Unclear("a value under a name that says nothing about it"),
    }
}

/// Last words of a name that say what the value is.
const SAYS_WHAT: &[&str] = &[
    "AGE", "BUCKET", "COUNT", "DEBUG", "DOMAIN", "ENABLED", "ENV", "EXPIRY", "HOST", "HOSTNAME",
    "LANG", "LENGTH", "LEVEL", "LIMIT", "LOCALE", "MODE", "NAME", "PORT", "PROJECT", "PROVIDER",
    "REGION", "ROUNDS", "SIZE", "TIMEOUT", "TTL", "TZ", "VERSION",
];

/// Words that were chosen (`keyboard-cat`, `hunter2`) and not one plain word (`dark`), a number or
/// a long code: the way a password looks that nobody named one.
fn is_phrase(value: &str) -> bool {
    let has_digit = value.contains(|c: char| c.is_ascii_digit());
    let has_letter = value.contains(char::is_alphabetic);
    is_plain_setting(value) && has_letter && (words(value).len() > 1 || has_digit)
}

/// A value under a name that speaks of a secret.
fn secret_by_name(upper: &str, value: &str) -> Fit {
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
    if !says_secret && upper.ends_with("_ID") {
        return Fit::Unclear("an id by its name; what the value opens is not shown");
    }
    if is_for_development(value) {
        return Fit::Unclear("a value for development; whether it opens anything is not shown");
    }
    Fit::Fault
}

/// `...;Password=...`, `?pass=...`, `user=app password=...`: a filled field with the name of a
/// secret anywhere in the value.
fn holds_a_login(value: &str) -> bool {
    value
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '?' | ',' | '{'))
        .filter_map(|part| part.split_once('='))
        .any(|(name, given)| {
            let name = name.to_ascii_lowercase();
            ["pass", "pwd", "secret", "key", "token", "sig"]
                .iter()
                .any(|w| name.contains(w))
                && !given.is_empty()
                && !is_reference(given)
                && !is_placeholder(given)
        })
}

/// An address by itself. Only one that is no more than a host is harmless.
fn address(value: &str) -> Fit {
    let value = value.trim();
    let Some((scheme, rest)) = value.split_once("://") else {
        return Fit::Unclear("a value beside an address");
    };
    let front = rest.split('?').next().unwrap_or("");
    // A database's password may hold a slash; behind the host of a web address `@` is a path.
    let web = scheme.starts_with("http") || scheme.starts_with("ws");
    let authority = if web {
        front.split('/').next().unwrap_or("")
    } else {
        front
    };
    let Some((login, host)) = authority.rsplit_once('@') else {
        return if is_public_page(value) {
            Fit::Correct("the address is only a host")
        } else {
            Fit::Unclear("an address with more than a host; what it opens is not shown")
        };
    };
    let Some((user, password)) = login.split_once(':') else {
        return if looks_issued(login) {
            Fit::Fault
        } else {
            Fit::Unclear("a name in an address; whether it is a key is not shown")
        };
    };
    let machine = host.split(['/', ':']).next().unwrap_or(host);
    let own = matches!(machine, "localhost" | "127.0.0.1" | "host.docker.internal");
    if password.is_empty() || is_reference(password) || is_placeholder(password) {
        Fit::Correct("the login is a placeholder")
    } else if looks_issued(password) || (!own && machine.contains('.')) {
        Fit::Fault
    } else if own && (password == user || is_for_development(password)) {
        Fit::Correct("the login is the usual one of a database on the own machine")
    } else if own {
        Fit::Unclear(
            "a login for the own machine by its address; where a tunnel leads is not shown",
        )
    } else {
        Fit::Unclear("a login of another container; whether it runs only on the developer's machine is not shown")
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
        "postgres" | "root" | "password" | "test" | "dev" | "local" | "example" | "dummy"
    ) || (!lower.contains(|c: char| c.is_ascii_digit())
        && ["changeme", "change-me", "change_me"]
            .iter()
            .any(|w| lower.starts_with(w)))
}

fn names_a_secret(upper: &str) -> bool {
    [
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
        })
}

/// A blank to fill in: `your-api-key-here`, `<token>`, `sk_live_...`, `****`. Every word of it is
/// one that names what belongs there; `your-company-rocks` could be the real one.
pub(super) fn is_placeholder(value: &str) -> bool {
    const BLANK_WORDS: &[&str] = &[
        "your", "my", "the", "a", "insert", "enter", "replace", "with", "me", "here", "api",
        "access", "app", "auth", "client", "service", "role", "jwt", "db", "database", "project",
        "key", "token", "secret", "password", "id", "url", "name", "user", "username", "value",
    ];
    let lower = value.to_ascii_lowercase();
    let is_blank = |text: &str| {
        text.chars()
            .all(|c| c.is_ascii_alphabetic() || matches!(c, '-' | '_' | ' '))
            && !words(text).is_empty()
            && text
                .split(['-', '_', ' '])
                .all(|w| BLANK_WORDS.contains(&w))
    };
    let framed = [('<', '>'), ('[', ']')].iter().any(|(open, close)| {
        lower
            .strip_prefix(*open)
            .and_then(|v| v.strip_suffix(*close))
            .is_some_and(is_blank)
    });
    let starts = ["your", "insert", "enter", "replace"]
        .iter()
        .any(|w| lower.starts_with(w))
        && lower.contains(['-', '_', ' ']);
    framed
        || (starts && is_blank(&lower))
        || lower.strip_suffix("...").is_some_and(|start| {
            start.is_empty() || start.len() <= 12 && start.ends_with(['_', '-'])
        })
        || (lower.len() >= 3 && lower.chars().all(|c| matches!(c, 'x' | '*' | '-' | '.')))
        || matches!(lower.as_str(), "placeholder" | "todo" | "none" | "null")
}
