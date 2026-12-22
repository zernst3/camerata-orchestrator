//! What a name says about the value it holds.

/// Parts of a name (lowercase, separators dropped) that say the value grants access.
const CREDENTIAL_PARTS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "credential",
    "apikey",
    "privatekey",
    "resetcode",
    "csrf",
    "authcode",
    "accesscode",
    "verificationcode",
    "shareid",
    "accessid",
];

/// Parts that say nothing about what the value opens: a session of an analytics tool, a nonce
/// that only has to be unique, the id of a stored link.
const OPEN_PARTS: &[&str] = &["session", "nonce", "linkid"];

/// Parts marking a plainly non-security use. They clear the names above that are not plain
/// about being a credential, never a token, a secret or a password.
pub(super) const OTHER_USES: &[&str] = &[
    "jitter",
    "delay",
    "backoff",
    "retry",
    "throttle",
    "debounce",
    "animation",
    "anim",
    "shuffle",
    "sample",
    "sampling",
    "color",
    "colour",
    "confetti",
    "particle",
    "mock",
    "fixture",
    "testdata",
    "placeholder",
    "avatar",
    "position",
    "offset",
    "interval",
    "timeout",
    "noise",
];

/// Last words of a name that measures or dates a credential and is not one (`tokenCount`,
/// `passwordChangedAt`, `sessionStart`).
const MEASURES: &[&str] = &[
    "age",
    "at",
    "backoff",
    "budget",
    "color",
    "colour",
    "count",
    "counts",
    "date",
    "delay",
    "duration",
    "end",
    "exp",
    "expiration",
    "expired",
    "expires",
    "expiry",
    "iat",
    "index",
    "idx",
    "interval",
    "jitter",
    "len",
    "length",
    "limit",
    "minutes",
    "ms",
    "offset",
    "rate",
    "sec",
    "seconds",
    "size",
    "start",
    "started",
    "strength",
    "time",
    "timeout",
    "timestamp",
    "ttl",
    "usage",
    "valid",
    "width",
];

/// First words of such a name (`maxTokens`, `isTokenExpired`).
const MEASURE_STARTS: &[&str] = &["has", "is", "max", "min", "num", "should", "total"];

/// Words beside `tokens` that make them credentials and not pieces of text.
const TOKEN_OWNERS: &[&str] = &[
    "access",
    "api",
    "auth",
    "invitation",
    "invite",
    "login",
    "refresh",
    "reset",
    "session",
    "share",
    "verification",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Name {
    /// The value grants access. `alone` says it does so with nothing else in the path (a share
    /// link, an access token).
    Credential { alone: bool },
    /// It may; the name does not say.
    Open(OpenKind),
    /// A count, a date or another measure of a credential.
    Measure,
    /// Nothing to do with access.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenKind {
    Session,
    Nonce,
    /// Tokens in the plural or a tokenizer: usually pieces of text or a rate limit.
    Tokens,
    Link,
}

pub(super) fn read_name(ident: &str) -> Name {
    let words = words(ident);
    let joined = words.concat();
    let has = |parts: &[&str]| parts.iter().any(|p| joined.contains(p));
    let plain = [
        "token",
        "secret",
        "password",
        "passwd",
        "credential",
        "apikey",
    ];
    let name = if opens_alone(&words) {
        Name::Credential { alone: true }
    } else if is_text_tokens(&words) {
        Name::Open(OpenKind::Tokens)
    } else if (has(CREDENTIAL_PARTS) || is_one_time_code(&words))
        && (has(&plain) || !has(OTHER_USES))
    {
        Name::Credential { alone: false }
    } else if has(OPEN_PARTS) && !has(OTHER_USES) {
        Name::Open(if joined.contains("nonce") {
            OpenKind::Nonce
        } else if joined.contains("session") {
            OpenKind::Session
        } else {
            OpenKind::Link
        })
    } else {
        return Name::Other;
    };
    let is_in =
        |word: Option<&String>, list: &[&str]| word.is_some_and(|w| list.contains(&w.as_str()));
    if words.len() > 1 && (is_in(words.last(), MEASURES) || is_in(words.first(), MEASURE_STARTS)) {
        return Name::Measure;
    }
    name
}

/// Whether the name is a function's that makes a new value (`createResetToken`).
pub(super) fn makes_a_value(ident: &str) -> bool {
    const MAKERS: &[&str] = &[
        "build", "create", "gen", "generate", "issue", "make", "mint", "new", "produce", "random",
    ];
    words(ident).iter().any(|w| MAKERS.contains(&w.as_str()))
        || MAKERS.iter().any(|m| ident.to_lowercase().starts_with(m))
}

/// Whether the name says that the value is for something else than access: a delay, a colour, the
/// id of a request in a log.
pub(super) fn is_for_another_use(ident: &str) -> bool {
    const LOG_IDS: &[&str] = &["correlation", "event", "request", "span", "trace"];
    let words = words(ident);
    let Some(last) = words.last() else {
        return false;
    };
    OTHER_USES.contains(&last.trim_end_matches('s'))
        || (last == "id" && words.iter().any(|w| LOG_IDS.contains(&w.as_str())))
}

/// `token` or `nextToken`: it may be a piece of text. `resetToken` and `password` are not.
pub(super) fn is_a_plain_token(ident: &str) -> bool {
    let words = words(ident);
    words.iter().any(|w| w == "token" || w == "tokens")
        && read_name(ident) != (Name::Credential { alone: true })
        && !words.iter().any(|w| TOKEN_OWNERS.contains(&w.as_str()))
}

/// A share link or an access value: `shareToken`, `access_key`, `sharelinkid`. By words, so
/// `sharedGridOffset` and `accessibilityId` are not one.
fn opens_alone(words: &[String]) -> bool {
    const DOORS: &[&str] = &["share", "shared", "access"];
    const KEYS: &[&str] = &["token", "link", "key", "id"];
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let run_together = words.iter().any(|w| {
        DOORS
            .iter()
            .any(|door| KEYS.iter().any(|key| w.contains(&format!("{door}{key}"))))
    });
    (has(DOORS) && (has(KEYS) || words.iter().any(|w| w == "tokens"))) || run_together
}

fn is_text_tokens(words: &[String]) -> bool {
    let is_text = |w: &String| w == "tokens" || w.contains("tokeniz");
    words.iter().any(is_text)
        && !words
            .iter()
            .any(|w| TOKEN_OWNERS.contains(&w.as_str()) || (w.contains("token") && !is_text(w)))
        && !words
            .iter()
            .any(|w| w.contains("secret") || w.contains("password") || w.contains("credential"))
}

/// `otp` as a word or at the edge of one: `hotPath` and `notPresent` only hold its letters.
fn is_one_time_code(words: &[String]) -> bool {
    words
        .iter()
        .any(|w| w.starts_with("otp") || w.ends_with("otp"))
}

/// The lowercase words of `shareToken`, `share_token`, `SHARE_TOKEN` or `newAPIKey`.
pub(super) fn words(ident: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let chars: Vec<char> = ident.chars().collect();
    let mut word = String::new();
    for (i, c) in chars.iter().enumerate() {
        let next_is_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
        let previous = i.checked_sub(1).map(|p| chars[p]);
        let starts = c.is_uppercase()
            && previous.is_some_and(|p| !p.is_uppercase() || (next_is_lower && p.is_uppercase()));
        if (starts || !c.is_alphanumeric()) && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_by_their_words() {
        for (ident, expected) in [
            ("shareToken", Name::Credential { alone: true }),
            ("sharelink", Name::Credential { alone: true }),
            ("ACCESS_KEY", Name::Credential { alone: true }),
            ("newAPIKey", Name::Credential { alone: false }),
            ("resetCode", Name::Credential { alone: false }),
            ("generateOTP", Name::Credential { alone: false }),
            ("apiTokens", Name::Credential { alone: false }),
            ("secretColorSeed", Name::Credential { alone: false }),
            ("sessionId", Name::Open(OpenKind::Session)),
            ("sampledTokens", Name::Open(OpenKind::Tokens)),
            ("tokenCount", Name::Measure),
            ("reset_password_expires", Name::Measure),
            ("isTokenExpired", Name::Measure),
            ("hotPath", Name::Other),
            ("accessibilityId", Name::Other),
            ("sharedGridOffset", Name::Other),
            ("sessionJitterMs", Name::Other),
        ] {
            assert_eq!(read_name(ident), expected, "{ident}");
        }
    }
}
