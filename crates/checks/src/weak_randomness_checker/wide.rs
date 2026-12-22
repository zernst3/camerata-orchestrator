//! The wide reading of the names around a weak call: any part of a name that sounds like access
//! counts, also inside a longer word. The rule text calls much of what it finds correct, so it
//! never accuses. It exists so that a place which [`super::verdict`] clears is held for a person
//! and does not drop out of the report.

use super::credential::OTHER_USES;
use super::verdict::{adds_secure_randomness, becomes_text, reads_a_clock, uses_ahead};
use super::{assignment_target, enclosing_call_name, enclosing_function_name};

/// Parts that sound like access whatever else the name holds.
const STRONG: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "credential",
    "apikey",
    "privatekey",
    "resetcode",
];

/// Parts that sound like access unless the name also speaks of another use.
const WEAK: &[&str] = &[
    "session",
    "nonce",
    "csrf",
    "otp",
    "authcode",
    "accesscode",
    "verificationcode",
    "shareid",
    "accessid",
    "linkid",
];

/// Why the rule text calls a place correct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Correct {
    /// The value comes from a secure source, or one is joined to it.
    SecureSource,
    /// A time that is stored, compared or put into a signed token.
    TimeInUse,
    /// A random value whose names here speak of a count, a delay or something else that opens
    /// nothing.
    OpensNothing,
}

impl Correct {
    /// `secure_call` says that the call itself draws from a secure source.
    pub(super) fn of(needle: &str, code: &str, at: usize, secure_call: bool) -> Self {
        let is_time = reads_a_clock(needle);
        let is_joined = adds_secure_randomness(code, at)
            && (!is_time || becomes_text(code, &code[..at], is_time));
        if secure_call || is_joined {
            Self::SecureSource
        } else if is_time {
            Self::TimeInUse
        } else {
            Self::OpensNothing
        }
    }

    pub(super) fn reason(self) -> &'static str {
        match self {
            Self::SecureSource => {
                "the value comes from a secure source of randomness, or holds data from one, and \
                 can't be predicted"
            }
            Self::TimeInUse => {
                "the time is only stored, compared, logged or put into a signed token here, and a \
                 time in use opens nothing"
            }
            Self::OpensNothing => {
                "a general random function is right for a value that opens nothing, and the names \
                 here speak of such a use"
            }
        }
    }
}

/// The first name around the weak call at byte `at` of line `idx` that sounds like access.
pub(super) fn sounding_name(
    lines: &[&str],
    stripped: &[String],
    idx: usize,
    at: usize,
) -> Option<String> {
    let before = &stripped[idx][..at];
    let target = assignment_target(before);
    let near = [
        target.clone(),
        enclosing_call_name(before),
        enclosing_function_name(lines, idx),
    ];
    let ahead = target
        .iter()
        .flat_map(|name| uses_ahead(stripped, idx, name))
        .flat_map(|line| {
            let before = &line.code[..line.at];
            [assignment_target(before), enclosing_call_name(before)]
        });
    near.into_iter()
        .chain(ahead)
        .flatten()
        .find(|name| sounds_like_access(name))
}

fn sounds_like_access(ident: &str) -> bool {
    let name: String = ident
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let has = |parts: &[&str]| parts.iter().any(|p| name.contains(p));
    let is_door = has(&["share", "access"]) && has(&["token", "link", "key", "id"]);
    is_door || has(STRONG) || (has(WEAK) && !has(OTHER_USES))
}
