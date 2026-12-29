//! What a finding's words claim about a taken over account and about a secret in a redirect.
//!
//! The severity steps read a finding's text for phrases. A phrase alone claims nothing when the
//! sentence denies it ("the name is shown without taking over any account") or when it only says
//! where phishing can end. In doubt the phrase counts, so that the severity is too high and not too low.

use super::severity_rules::{
    names_an_effect_worse_than_a_redirect, phrase_stands_at, CREDENTIAL_DATA_PHRASES,
    END_OF_DETAIL, FULL_COMPROMISE_PHRASES,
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
            !is_denied(before, &text[i + phrase.len()..])
                && !is_where_phishing_ends(text, before, after)
        })
}

/// The parts of the sentence of `text` in front of `start` and behind `end`.
fn sentence_around(text: &str, start: usize, end: usize) -> (&str, &str) {
    const ENDS: [&str; 6] = [". ", "; ", "! ", "? ", "\n", END_OF_DETAIL];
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

/// Whether the finding ends with the words that it doesn't happen: "without taking over any account", "there
/// is no account takeover". `rest` is all that follows the phrase, up to the code and to a note of the
/// calibration. When more follows, the phrase counts: "The form cannot take over any account. The API can."
///
/// "PKCE prevents account takeover" is no denial. A finding is often written just so: what a protection is
/// for, and then or before that it is missing.
fn is_denied(before: &str, rest: &str) -> bool {
    // "No account takeover protection" says that something is gone.
    const ENDS_WITH: [&str; 3] = ["here", "possible", "risk"];
    // "The route should not let anyone take over any account" says nothing about what it does.
    const UNSURE: [&str; 12] = [
        "should", "must", "would", "could", "might", "may", "supposed", "meant", "if", "that",
        "which", "or",
    ];
    let end = [END_OF_DETAIL, "[calibrated", "[needs review"]
        .iter()
        .filter_map(|m| rest.find(m))
        .min()
        .unwrap_or(rest.len());
    words(&rest[..end])
        .filter(|w| !w.is_empty())
        .enumerate()
        .all(|(i, w)| i == 0 && ENDS_WITH.contains(&w))
        && !words(before).any(|w| UNSURE.contains(&w))
        && is_denied_right_before(before)
}

/// The words of `text` without the marks around them.
pub(super) fn words(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\''))
}

/// Walks back from the phrase over words that carry a "not" to it. Any other word and any mark ends the
/// walk: "not only", "doesn't stop anyone from", "without a check, ".
fn is_denied_right_before(before: &str) -> bool {
    const CARRIES: [&str; 24] = [
        "a", "an", "the", "to", "any", "ever", "even", "actually", "full", "complete", "able",
        "being", "in", "lead", "leads", "result", "allow", "allows", "allowing", "let", "letting",
        "anyone", "anybody", "attacker",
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

/// Whether the sentence only says where phishing can end: "a fake sign-in page behind it can take over an
/// account". There the visitor gives the password away, and the redirect hands over nothing. The word
/// phishing alone isn't enough, because a phishing mail often only carries the link. Nor is a fake page when
/// the finding also names a secret, a session, a single click or a worse effect of its own.
fn is_where_phishing_ends(text: &str, before: &str, after: &str) -> bool {
    const TRICKS: [&str; 10] = [
        "fake sign-in",
        "fake signin",
        "fake login",
        "fake log-in",
        "fake page",
        "fake copy",
        "false sign-in",
        "false login",
        "lookalike",
        "look-alike",
    ];
    const NO_TRICK_NEEDED: [&str; 16] = [
        "session",
        "signature",
        "assertion",
        "fragment",
        "hash",
        "key",
        "code",
        "reset",
        "click",
        "user id",
        "signed in",
        "logged in",
        "already",
        "no password",
        "without a password",
        "without the password",
    ];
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
        && !NO_TRICK_NEEDED.iter().any(|w| text.contains(w))
        && !names_a_secret(text)
        && !names_an_effect_worse_than_a_redirect(text)
}
