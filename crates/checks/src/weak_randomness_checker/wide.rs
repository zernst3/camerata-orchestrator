//! The wide reading of the names around a weak call: any part of a name that sounds like access
//! counts, also inside a longer word. Much of what it finds opens nothing, so it never accuses. It exists so that a place which [`super::verdict`] clears is held for a person
//! and does not drop out of the report.

use super::credential::OTHER_USES;
use super::verdict::uses_ahead;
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
