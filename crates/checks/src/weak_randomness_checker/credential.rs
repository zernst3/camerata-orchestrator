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
    "session",
    "nonce",
    "linkid",
];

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

/// What a name that speaks of access says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Access {
    /// The value grants access with nothing else in the path (a share link, an access token).
    pub(super) alone: bool,
    /// The name is one of a count, a date or another measure of a credential.
    pub(super) measures: bool,
}

/// `None` for a name that has nothing to do with access.
pub(super) fn read_name(ident: &str) -> Option<Access> {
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
    let alone = opens_alone(&words);
    let is_credential =
        (has(CREDENTIAL_PARTS) || is_one_time_code(&words)) && (has(&plain) || !has(OTHER_USES));
    let is_in =
        |word: Option<&String>, list: &[&str]| word.is_some_and(|w| list.contains(&w.as_str()));
    let measures =
        words.len() > 1 && (is_in(words.last(), MEASURES) || is_in(words.first(), MEASURE_STARTS));
    (alone || is_credential).then_some(Access { alone, measures })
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
        let access = |alone, measures| Some(Access { alone, measures });
        for (ident, expected) in [
            ("shareToken", access(true, false)),
            ("sharelink", access(true, false)),
            ("ACCESS_KEY", access(true, false)),
            ("newAPIKey", access(false, false)),
            ("resetCode", access(false, false)),
            ("generateOTP", access(false, false)),
            ("apiTokens", access(false, false)),
            ("secretColorSeed", access(false, false)),
            ("sessionId", access(false, false)),
            ("sampledTokens", access(false, false)),
            ("tokenCount", access(false, true)),
            ("reset_password_expires", access(false, true)),
            ("isTokenExpired", access(false, true)),
            ("hotPath", None),
            ("accessibilityId", None),
            ("sharedGridOffset", None),
            ("sessionJitterMs", None),
        ] {
            assert_eq!(read_name(ident), expected, "{ident}");
        }
    }
}
