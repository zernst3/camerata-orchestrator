//! Who can use a problem, as far as its row says so for certain.
//!
//! The statement stands on page 2 and beside the three things, and it decides the order inside a
//! severity ([`super::urgency`]). So it is made only where the text leaves no doubt. A review of an
//! access problem names the caller who is refused quite naturally ("an unauthenticated caller gets
//! a 401"), so a phrase counts only when its own sentence denies nothing, refuses nothing and sets
//! no condition. A caller's name says still less by itself ("anonymous users are sent to the sign-in
//! page"): it counts only when the same clause says that the caller can do something. The words for
//! a refusal are endless, those for an ability are few. A text that says less is [`Audience::NotRecorded`], which prints nothing: a row
//! that loses the statement moves down among those of its severity, which is the safe side.
//!
//! This reading is for the package alone. The severity rules read the same texts by rules of their
//! own (`ai_audit::severity_rules`), which it does not change.

use crate::onboard::Finding;

/// Who can use a problem, as far as the inspection recorded it. The first is the widest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub(crate) enum Audience {
    /// Nobody has to sign in.
    Anyone,
    /// Any signed-in user, past the border of their own account.
    SignedIn,
    /// The row says nothing about it.
    #[default]
    NotRecorded,
    /// Who has a copy of the code: a value committed to it.
    HasTheCode,
}

/// Rules whose every problem is open to somebody who does not sign in, whatever its text says. A
/// rule that also covers a case with an account is not one of them.
const OPEN_TO_ANYONE: &[&str] = &[
    "SUPABASE-AUTH-EDGE-JWT-1",
    "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
];

/// Words that say so by themselves in the text of a row about security.
const OPEN_WORDS: &[&str] = &[
    "anyone can call",
    "anyone can reach",
    "anybody can call",
    "callable by anybody",
    "callable by anyone",
    "missing authentication",
    "no authentication",
    "no login required",
    "requires no login",
];

/// Names of a caller who does not sign in. One counts when [`ABILITY`] follows in its clause.
const ANYONE_NAMES: &[&str] = &[
    "anonymous caller",
    "anonymous callers",
    "anonymous user",
    "anonymous users",
    "anonymous visitor",
    "anonymous visitors",
    "anyone on the internet",
    "anybody on the internet",
    "unauthenticated",
];

/// The way without an account. It counts when [`ABILITY`] stands before it in its clause.
const WITHOUT_LOGIN: &[&str] = &[
    "without a login",
    "without any authentication",
    "without authentication",
    "without logging in",
    "without needing to log in",
    "without signing in",
];

/// Names of a caller with any account. One counts like [`ANYONE_NAMES`], and never beside "own":
/// what a user does with their own things is no problem of access.
const SIGNED_IN_NAMES: &[&str] = &[
    "any authenticated user",
    "any logged-in user",
    "any signed-in user",
];

/// Words that say that somebody is able to do something.
const ABILITY: &[&str] = &["can", "could", "lets", "allows"];

/// Words that begin another clause, beside the marks of [`clauses`].
const CLAUSE_WORDS: &[&str] = &[
    "although", "and", "because", "but", "or", "so", "then", "though", "whereas", "while", "yet",
];

/// Words that deny, refuse or set a condition. A sentence with one of them states nothing here.
const DENIALS: &[&str] = &[
    "not", "never", "no", "nobody", "none", "nothing", "neither", "nor", "only", "cannot", "401",
    "403", "if", "unless", "until", "whether", "must", "should",
];

/// The beginnings of such words: "rejects", "rejected".
const REFUSALS: &[&str] = &[
    "reject", "refus", "block", "deny", "denie", "denial", "disallow", "forbid", "prevent",
    "protect", "redirect", "requir", "guard",
];

/// Who a sentence is about when it speaks of the data of others and names a role that may see it.
const ROLES: &[&str] = &[
    "admin",
    "manager",
    "moderator",
    "operator",
    "owner",
    "staff",
    "superuser",
    "support",
];

impl Audience {
    pub(crate) fn of(f: &Finding) -> Self {
        let rule = crate::rule_fit::grouping_rule_id(f);
        if OPEN_TO_ANYONE.contains(&rule) || OPEN_TO_ANYONE.contains(&f.rule_id.as_str()) {
            return Self::Anyone;
        }
        // A committed secret is read by who has the code, also when its text speaks of a login.
        if crate::ai_audit::is_secret_rule(&f.rule_id) || crate::ai_audit::is_secret_rule(rule) {
            return Self::HasTheCode;
        }
        // Only a row about security says something about access: a row of a convention rule that
        // mentions an unauthenticated caller describes its context.
        if !crate::ai_audit::floor_may_apply(f) {
            return Self::NotRecorded;
        }
        Self::in_words(&f.detail)
    }

    /// What `text` says for certain. A text that speaks of both is about the narrower one.
    fn in_words(text: &str) -> Self {
        // The headline and the text after it are two statements.
        let (headline, rest) = text.split_once(" \u{2014} ").unwrap_or((text, ""));
        [headline, rest]
            .into_iter()
            .flat_map(str::lines)
            .flat_map(super::fix_fit::sentences)
            .filter_map(Self::in_a_sentence)
            .max()
            .unwrap_or_default()
    }

    fn in_a_sentence(sentence: &str) -> Option<Self> {
        let sentence = sentence.to_lowercase();
        // "without a login" and "no authentication" hold a word of denial of their own.
        let left = [OPEN_WORDS, ANYONE_NAMES, WITHOUT_LOGIN, SIGNED_IN_NAMES]
            .iter()
            .fold(sentence.clone(), |left, phrases| without(&left, phrases));
        let words = words_of(&left);
        let starts = |list: &[&str]| words.iter().any(|w| list.iter().any(|s| w.starts_with(s)));
        let denied = words
            .iter()
            .any(|w| DENIALS.contains(w) || w.ends_with("n't"))
            || starts(REFUSALS);
        if denied {
            return None;
        }
        let clauses = clauses(&sentence);
        let any = |phrases: &[&str], counts: fn(&str, &str) -> bool| {
            clauses.iter().any(|clause| {
                places(clause, phrases)
                    .into_iter()
                    .any(|at| counts(&clause[..at.start], &clause[at.end..]))
            })
        };
        if any(SIGNED_IN_NAMES, |_, _| true) {
            // A signed-in user who is not said to be able to do anything leaves it open who can.
            let able = any(SIGNED_IN_NAMES, |_, after| says_able(after));
            return Some(if able && !words.contains(&"own") {
                Self::SignedIn
            } else {
                Self::NotRecorded
            });
        }
        if crate::ai_audit::says_across_accounts(&sentence) && !starts(ROLES) {
            return Some(Self::SignedIn);
        }
        let anyone = any(OPEN_WORDS, |_, _| true)
            || any(ANYONE_NAMES, |_, after| says_able(after))
            || any(WITHOUT_LOGIN, |before, _| says_able(before));
        anyone.then_some(Self::Anyone)
    }
}

fn words_of(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect()
}

fn says_able(part: &str) -> bool {
    words_of(part).iter().any(|w| ABILITY.contains(w))
}

/// The clauses of a sentence: what one of them says of a caller is no statement on the next.
fn clauses(sentence: &str) -> Vec<String> {
    let mut clauses = vec![String::new()];
    for part in sentence.split_inclusive([',', ';', ':', '(', ')', '\u{2013}', '\u{2014}']) {
        for word in part.split_inclusive(char::is_whitespace) {
            if CLAUSE_WORDS.contains(&word.trim()) {
                clauses.push(String::new());
            } else if let Some(clause) = clauses.last_mut() {
                clause.push_str(word);
            }
        }
        clauses.push(String::new());
    }
    clauses
}

/// Where `text` holds one of `phrases`.
fn places(text: &str, phrases: &[&str]) -> Vec<std::ops::Range<usize>> {
    phrases
        .iter()
        .flat_map(|phrase| text.match_indices(phrase))
        .map(|(at, phrase)| at..at + phrase.len())
        .filter(|at| is_the_phrase(&text[at.clone()], &text[..at.start], &text[at.end..]))
        .collect()
}

fn without(text: &str, phrases: &[&str]) -> String {
    let mut left = text.to_string();
    let mut found = places(text, phrases);
    found.sort_by_key(|at| std::cmp::Reverse(at.start));
    for at in found {
        left.replace_range(at, " ");
    }
    left
}

/// Whether `phrase` stands there as whole words and nothing right after it narrows it: "callable
/// by anyone with an account", "no authentication problem".
fn is_the_phrase(phrase: &str, before: &str, after: &str) -> bool {
    let is_a_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    if is_a_word(before.chars().next_back()) || is_a_word(after.chars().next()) {
        return false;
    }
    let next = after.split_whitespace().next().unwrap_or_default();
    let next = next.trim_end_matches(|c: char| !c.is_alphanumeric());
    let narrows: &[&str] = if phrase.ends_with("anyone") || phrase.ends_with("anybody") {
        &[
            "holding", "in", "inside", "logged", "of", "signed", "who", "whose", "with",
        ]
    } else if phrase.ends_with("authentication") {
        &[
            "bypass", "error", "errors", "header", "issue", "issues", "problem", "problems",
        ]
    } else {
        &[]
    };
    !(after.starts_with(' ') && narrows.contains(&next))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentences of the review: each names a caller without a login who can do nothing.
    #[test]
    fn a_text_that_denies_it_says_nothing_of_who_can_use_the_problem() {
        for text in [
            "The admin route checks the session but not the role. An unauthenticated caller gets \
             a 401.",
            "The route rejects unauthenticated requests, but a member can change the plan of the \
             team.",
            "Only an administrator can reach the report, never an anonymous user.",
            "The file it writes is not publicly accessible.",
            "Nobody can do this without logging in, but any role can approve its own invoice.",
            "It does not work without a login.",
            "Unauthenticated callers, e.g. a crawler, are refused.",
            "An anonymous visitor can't open the page.",
            "Not any signed-in user can see it.",
            "Another user's invoices are never shown.",
            "An administrator can read another tenant's invoices.",
            "It is callable by anyone with an account.",
            "No authentication problem was found on the way.",
            "Unauthenticated access is blocked by the middleware.",
            "It matters whether an unauthenticated caller reaches it.",
            // The second review: the caller is named and is not said to be able to do anything.
            "An unauthenticated caller receives an error, while a member can change the plan.",
            "Anonymous users are sent to the sign-in page, and any role can delete the team there.",
            "Unauthenticated callers get an empty list. A viewer can edit the invoice.",
            "The page uses the public anon key and builds the query from the input.",
            "The sign-in page is publicly accessible. The admin page trusts the role in the body.",
            "The storage bucket was publicly accessible before the last migration.",
            "In development the server starts without authentication.",
            "Any authenticated user gets a 404 here.",
            "Any signed-in user can change their own name twice.",
            // The same in other forms.
            "Anyone on the internet sees the sign-in page; a viewer can edit the invoice.",
            "The export starts without signing in, so a member can lose data.",
            "Any signed-in user gets an error for another user's order.",
            "The list is callable by anyone. Any signed-in user may change it.",
        ] {
            assert_eq!(Audience::in_words(text), Audience::NotRecorded, "{text}");
        }
    }

    #[test]
    fn a_plain_statement_counts_and_the_narrower_one_wins() {
        for (text, wanted) in [
            ("Unauthenticated callers can write.", Audience::Anyone),
            ("The endpoint has no authentication.", Audience::Anyone),
            (
                "The total can be changed without a login.",
                Audience::Anyone,
            ),
            (
                "The search does not limit its size. It is callable by anyone.",
                Audience::Anyone,
            ),
            (
                "Orders are open \u{2014} An anonymous user can read every order.",
                Audience::Anyone,
            ),
            (
                "The missing check could give unauthenticated requests a way in, and an \
                 unauthenticated request can then delete the team.",
                Audience::Anyone,
            ),
            ("Any signed-in user can read it.", Audience::SignedIn),
            (
                "The page shows another user's invoices.",
                Audience::SignedIn,
            ),
            (
                "The list is publicly accessible. Any signed-in user can change it.",
                Audience::SignedIn,
            ),
            ("The total is wrong.", Audience::NotRecorded),
        ] {
            assert_eq!(Audience::in_words(text), wanted, "{text}");
        }
    }

    /// A rule that also covers a case with an account, or a key that has not leaked, goes by its
    /// text.
    #[test]
    fn a_rule_makes_the_statement_only_when_each_of_its_problems_is_open() {
        let of = |rule: &str, detail: &str| {
            Audience::of(&Finding {
                rule_id: rule.to_string(),
                detail: detail.to_string(),
                ..Finding::default()
            })
        };
        for rule in [
            "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
            "SUPABASE-RLS-ENABLED-1",
            "SUPABASE-RLS-PERMISSIVE-TRUE-1",
        ] {
            assert_eq!(of(rule, "The policy is wide."), Audience::NotRecorded);
            let open = "An anonymous user can read every row.";
            assert_eq!(of(rule, open), Audience::Anyone);
        }
        for rule in OPEN_TO_ANYONE {
            assert_eq!(of(rule, "The bucket is open."), Audience::Anyone);
        }
    }
}
