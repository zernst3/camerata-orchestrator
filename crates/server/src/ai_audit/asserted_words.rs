//! What a finding's words claim about a taken over account and about a secret in a redirect.
//!
//! The severity steps read a finding's text for phrases. A phrase alone claims nothing when the
//! sentence denies it ("PKCE prevents the recipient from taking over any account") or when it only says
//! where phishing can end. In doubt the phrase counts, so that the severity is too high and not too low.

use super::severity_rules::{
    names_an_effect_worse_than_a_redirect, phrase_stands_at, CREDENTIAL_DATA_PHRASES,
    FULL_COMPROMISE_PHRASES,
};

/// The secrets that a redirect can hand over. A space stands for a hyphen too. They count inside other
/// words (`id_token`): one word too many leaves the severity too high and not too low.
const SECRETS: &[&str] = &[
    "token",
    "jwt",
    "cookie",
    "secret",
    "ticket",
    "credential",
    "session id",
    "`code`",
    "code parameter",
    "sign in code",
    "signin code",
    "login code",
    "log in code",
    "authorization code",
    "authorisation code",
    "auth code",
    "one time code",
    "verification code",
    "passcode",
    "magic link",
    "sign in link",
    "login link",
    "reset link",
    "invitation link",
];

/// The short ones count only where a word starts, because they stand inside others too ("footpath").
const SHORT_SECRETS: &[&str] = &["otp", "saml", "nonce"];

/// Whether `text` names a secret that goes along with a redirect.
pub(super) fn names_a_secret(text: &str) -> bool {
    let spaced = text.replace('-', " ");
    let starts_a_word = |w: &str| {
        spaced
            .match_indices(w)
            .any(|(i, _)| !spaced[..i].ends_with(char::is_alphabetic))
    };
    // A password is named beside many redirects ("after the password page"), so it has to go along.
    let goes_along = ["goes along", "go along", "goes out", "go out"];
    SECRETS.iter().any(|w| spaced.contains(w))
        || SHORT_SECRETS.iter().any(|w| starts_a_word(w))
        || sets_a_code(text)
        || (CREDENTIAL_DATA_PHRASES.iter().any(|w| text.contains(w))
            && goes_along.iter().any(|w| text.contains(w)))
}

/// Whether `text` holds `code=` as a parameter. The status of the answer is none
/// (`status_code=302`, `redirect(to, code=302)`).
fn sets_a_code(text: &str) -> bool {
    text.match_indices("code=").any(|(i, found)| {
        let value = &text[i + found.len()..];
        let digits = value.chars().take_while(char::is_ascii_digit).count();
        let is_a_status = value.starts_with('3') && digits == 3;
        !is_a_status && !text[..i].ends_with("status_")
    })
}

/// The ways to say that somebody takes over one account. Those for every account are in
/// [`FULL_COMPROMISE_PHRASES`].
const TAKEN_OVER_ACCOUNT: &[&str] = &[
    "takes over the account",
    "take over the account",
    "taking over the account",
    "taken over the account",
    "takes over an account",
    "take over an account",
    "taking over an account",
    "takes over another user's account",
    "take over another user's account",
    "taking over another user's account",
];

/// Whether `text` claims that the fault itself takes over an account.
pub(super) fn takes_over_an_account(text: &str) -> bool {
    TAKEN_OVER_ACCOUNT
        .iter()
        .chain(FULL_COMPROMISE_PHRASES)
        .any(|p| claims(text, p))
}

/// Whether `text` holds `phrase` as a word at a place that neither denies it nor only says where
/// phishing can end.
pub(super) fn claims(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase)
        .filter(|(i, _)| phrase_stands_at(text, *i, phrase))
        .any(|(i, _)| {
            let (before, after) = sentence_around(text, i, i + phrase.len());
            !is_denied(before, after) && !is_where_phishing_ends(text, before, after)
        })
}

/// The parts of the sentence of `text` in front of `start` and behind `end`.
fn sentence_around(text: &str, start: usize, end: usize) -> (&str, &str) {
    const ENDS: [&str; 5] = [". ", "; ", "! ", "? ", "\n"];
    let from = ENDS
        .iter()
        .filter_map(|e| text[..start].rfind(e).map(|i| i + e.len()))
        .max()
        .unwrap_or(0);
    let to = ENDS
        .iter()
        .filter_map(|e| text[end..].find(e))
        .min()
        .map_or(text.len(), |i| end + i);
    (&text[from..start], &text[end..to])
}

/// Whether `word` turns what follows into its opposite.
pub(super) fn denies(word: &str) -> bool {
    ["not", "never", "without", "cannot", "no"].contains(&word) || word.ends_with("n't")
}

/// Whether the sentence says that it doesn't happen: "without taking over any account", "prevents the
/// recipient from taking over any account".
fn is_denied(before: &str, after: &str) -> bool {
    // "Unless the code leaks", "but members can": part of it does happen.
    const YET: [&str; 12] = [
        "unless", "except", "until", "if", "when", "but", "while", "though", "although", "yet",
        "however", "missing",
    ];
    // "There is no account takeover protection" says that something is gone.
    const GUARDS: [&str; 6] = [
        "protection",
        "prevention",
        "detection",
        "check",
        "checks",
        "alert",
    ];
    if words(after).any(|w| YET.contains(&w))
        || words(after).next().is_some_and(|w| GUARDS.contains(&w))
    {
        return false;
    }
    is_denied_right_before(before) || is_prevented(before)
}

/// The words of `text` without the marks around them.
pub(super) fn words(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\''))
}

/// Walks back from the phrase over words that carry a "not" to it. Any other word and any mark ends the
/// walk: "not only", "doesn't stop anyone from", "without a check, ".
fn is_denied_right_before(before: &str) -> bool {
    const CARRIES: [&str; 26] = [
        "a", "an", "the", "to", "any", "ever", "even", "actually", "full", "complete", "able",
        "being", "in", "lead", "leads", "end", "ends", "result", "allow", "allows", "allowing",
        "let", "letting", "anyone", "anybody", "attacker",
    ];
    for word in before.split_whitespace().rev() {
        if denies(word) {
            return true;
        }
        if !CARRIES.contains(&word) {
            return false;
        }
    }
    false
}

/// Whether something prevents it for certain. "Nothing prevents", "should prevent" and "the check that
/// prevents ... is gone" say the opposite, and a check in the browser prevents nothing.
fn is_prevented(before: &str) -> bool {
    const PREVENTS: [&str; 6] = [
        "prevents",
        "prevented",
        "stops",
        "stopped",
        "blocks",
        "blocked",
    ];
    const UNSURE: [&str; 27] = [
        "nothing",
        "nobody",
        "none",
        "neither",
        "nor",
        "only",
        "if",
        "when",
        "unless",
        "once",
        "until",
        "should",
        "would",
        "could",
        "might",
        "may",
        "must",
        "hardly",
        "barely",
        "that",
        "which",
        "client",
        "client-side",
        "browser",
        "missing",
        "lacks",
        "instead",
    ];
    let list: Vec<&str> = words(before).collect();
    let Some(verb) = list.iter().rposition(|w| PREVENTS.contains(w)) else {
        return false;
    };
    let between = &list[verb + 1..];
    let reaches_the_phrase = between.last().is_none_or(|w| *w == "from")
        || between
            .iter()
            .all(|w| ["a", "an", "the", "any", "full", "complete"].contains(w));
    let after_the_verb = before.rfind(list[verb]).map_or("", |i| &before[i..]);
    reaches_the_phrase
        && between.len() <= 8
        && !after_the_verb.contains([',', ':', '('])
        && !list.iter().any(|w| UNSURE.contains(w) || denies(w))
}

/// Whether the sentence only says where phishing can end: "can be used for phishing to take over an
/// account", "take over an account by phishing". Only a redirect leaves it at that. Not so when the finding
/// also hands over a secret or names a worse effect of its own, because then nobody has to be tricked out
/// of a password.
fn is_where_phishing_ends(text: &str, before: &str, after: &str) -> bool {
    const TRICKS: [&str; 4] = ["phish", "fake sign-in", "fake login", "social engineering"];
    let own_part = [", and ", ", or ", ", while ", ", but "]
        .iter()
        .filter_map(|c| before.rfind(c).map(|i| i + c.len()))
        .max()
        .map_or(before, |i| &before[i..]);
    let is_named = |part: &str| {
        TRICKS.iter().any(|t| {
            part.match_indices(t).any(|(i, _)| {
                // "Without any phishing", "phishing isn't needed".
                !words(&part[..i]).rev().take(2).any(denies)
                    && !words(&part[i..]).take(4).any(denies)
            })
        })
    };
    let by = ["by ", "through ", "via ", "with "];
    let after = after.trim_start();
    let next: String = after
        .split_whitespace()
        .take(5)
        .collect::<Vec<_>>()
        .join(" ");
    text.contains("redirect")
        && (is_named(own_part) || (by.iter().any(|b| after.starts_with(b)) && is_named(&next)))
        && !names_a_secret(text)
        && !names_an_effect_worse_than_a_redirect(text)
}
