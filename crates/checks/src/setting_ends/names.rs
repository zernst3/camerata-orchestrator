//! When two names are nearly one. What a word means is not known, but for a few short forms.

use super::form::Near;

/// Words that name one thing in settings, long and short.
const SAME_WORDS: [&[&str]; 7] = [
    &["DATABASE", "DB", "PG", "POSTGRES", "POSTGRESQL"],
    &["GH", "GITHUB"],
    &["MANAGEMENT", "MGMT"],
    &["PASSWD", "PASSWORD", "PWD"],
    &["SERVICE", "SVC"],
    &["TELEGRAM", "TG"],
    &["USER", "USERNAME", "USR"],
];

/// Words that say which key of a service it is. `PUBLIC` is another key beside the secret one.
const KINDS_OF_KEY: [&str; 6] = ["ACCESS", "API", "AUTH", "PRIVATE", "SECRET", "SERVER"];
/// Words for the secret itself, at the end of a name.
const SECRETS: [&str; 3] = ["KEY", "SECRET", "TOKEN"];

pub(super) fn near(a: &str, b: &str) -> Option<Near> {
    let words = |name: &'_ str| -> Vec<String> {
        name.split('_')
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (mut a_words, mut b_words) = (words(a), words(b));
    // One word alone says too little.
    if a == b || a_words.len().max(b_words.len()) < 2 {
        return None;
    }
    if a_words.concat() == b_words.concat() || is_one_slip(a, b) {
        return Some(Near::Slip);
    }
    if a_words.len() == b_words.len() {
        let mut differ = a_words.iter().zip(&b_words).filter(|(x, y)| x != y);
        if let (Some((x, y)), None) = (differ.next(), differ.next()) {
            let is_inside = a_words.len() >= 3 && a_words[0] == b_words[0];
            let is_kind = |word: &String| KINDS_OF_KEY.contains(&word.as_str());
            let is_secret = |word: &String| SECRETS.contains(&word.as_str());
            let has_same_ends = is_inside
                && ((a_words.last() == b_words.last() && is_kind(x) && is_kind(y))
                    || (a_words.last() == Some(x) && is_secret(x) && is_secret(y)));
            return of_words(x, y).or_else(|| has_same_ends.then_some(Near::SameEnds));
        }
    }
    a_words.sort_unstable();
    b_words.sort_unstable();
    if a_words == b_words {
        return Some(Near::Spelling);
    }
    let (short, mut long) = if a_words.len() < b_words.len() {
        (a_words, b_words)
    } else {
        (b_words, a_words)
    };
    let has_more = short.len() >= 2 && (1..=2).contains(&(long.len() - short.len()));
    let holds_all = short.iter().all(|word| {
        let at = long.iter().position(|w| w == word);
        at.map(|at| long.remove(at)).is_some()
    });
    (has_more && holds_all).then_some(Near::Similar)
}

/// Letters of a word that is long enough to see a slip of the hand in it.
const LONG_WORD: usize = 6;

/// Whether `wrong` is the long word `right` with a letter inside left out, typed twice, or changed with
/// its neighbour: `GILAB`. Another letter in its place, `MODAL` for `MODEL`, may be another word, and
/// so may one that is missing at the end, `SERVE` for `SERVER`.
fn is_slip_of_the_hand(wrong: &str, right: &str) -> bool {
    let (w, r) = (wrong.as_bytes(), right.as_bytes());
    if r.len() < LONG_WORD || w.first() != r.first() || w.last() != r.last() {
        return false;
    }
    let same = w.iter().zip(r).take_while(|(a, b)| a == b).count();
    let (rest_w, rest_r) = (&w[same..], &r[same..]);
    match (w.len(), r.len()) {
        (a, b) if a + 1 == b => rest_w == &rest_r[1..],
        (a, b) if a == b + 1 => &rest_w[1..] == rest_r && w[same] == w[same - 1],
        (a, b) if a == b && rest_w.len() >= 2 => {
            rest_w[0] == rest_r[1] && rest_w[1] == rest_r[0] && rest_w[2..] == rest_r[2..]
        }
        _ => false,
    }
}

/// Whether the first word of `wrong` is the one of `right` with a slip of the hand in it, and all others
/// are the same.
pub(super) fn has_slip_in_front(wrong: &str, right: &str) -> bool {
    let (Some((a, rest)), Some((b, other))) = (wrong.split_once('_'), right.split_once('_')) else {
        return false;
    };
    rest == other && is_slip_of_the_hand(a, b)
}

/// Whether one has words more on both sides: `ACCESS_TOKEN` and `JWT_ACCESS_TOKEN_LIFETIME`, which says
/// how long a token is good.
pub(super) fn is_in_the_middle(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    long.contains(&format!("_{short}_"))
}

/// Whether the names have the same words, and only their order differs.
pub(super) fn is_other_order(a: &str, b: &str) -> bool {
    let words = |name: &str| {
        let mut words: Vec<String> = name.split('_').map(str::to_string).collect();
        words.sort_unstable();
        words
    };
    a != b && words(a) == words(b)
}

/// Whether the names differ only in one word that is a plural on one side.
pub(super) fn is_plural(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let start = short.bytes().zip(long.bytes());
    let start = start.take_while(|(x, y)| x == y).count();
    // `PROXY` and `PROXIES`.
    let (one, many) = (
        short[start..].strip_prefix('Y'),
        long[start..].strip_prefix("IES"),
    );
    if one.is_some() && one == many {
        return one.is_some_and(|rest| rest.is_empty() || rest.starts_with('_'));
    }
    let rest = long[start..].strip_prefix('S');
    rest.is_some_and(|rest| rest == &short[start..] && (rest.is_empty() || rest.starts_with('_')))
}

/// Two names that differ in one word. Short words differ by one letter and mean two things, as
/// `APP` and `API` do, and a digit counts something.
fn of_words(a: &str, b: &str) -> Option<Near> {
    crate::ends_stop::look();
    if matches!((a, b), ("URL", "URI") | ("URI", "URL")) {
        return Some(Near::Spelling);
    }
    let is_one = |words: &&[&str]| words.contains(&a) && words.contains(&b);
    if SAME_WORDS.iter().any(is_one) {
        return Some(Near::Similar);
    }
    let is_many = |many: &str, one: &str| {
        let stem = many.strip_suffix("IES");
        many.strip_suffix('S') == Some(one)
            || (stem.is_some_and(|stem| stem.len() >= 2 && one.strip_suffix('Y') == Some(stem)))
    };
    if is_many(a, b) || is_many(b, a) {
        return Some(Near::Similar);
    }
    let shorter = a.len().min(b.len());
    // A word cut short: `PASS` and `PASSWORD`.
    if shorter >= 3 && (a.starts_with(b) || b.starts_with(a)) {
        return Some(Near::Similar);
    }
    let has_digit = a.bytes().chain(b.bytes()).any(|c| c.is_ascii_digit());
    let is_slip = neighbours_swapped(a, b) || (shorter >= 5 && one_letter_apart(a, b));
    (is_slip && !has_digit).then_some(Near::Slip)
}

/// Whether one letter of the whole name is too many, missing or changed places with the next, or is
/// another one inside a longer word. Two words that differ by a letter (`APP` and `API`) and two
/// numbers are two names.
fn is_one_slip(a: &str, b: &str) -> bool {
    if a.len().min(b.len()) < 6 {
        return false;
    }
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let (short, long) = (short.as_bytes(), long.as_bytes());
    let start = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    let is_letter = |c: Option<&u8>| c.is_some_and(u8::is_ascii_uppercase);
    if short.len() + 1 == long.len() {
        // A plural is a word of its own.
        let is_plural = long[start] == b'S' && matches!(long.get(start + 1), None | Some(b'_'));
        return !is_plural && is_letter(long.get(start)) && short[start..] == long[start + 1..];
    }
    short.len() == long.len() && neighbours_swapped(a, b)
}

/// Whether one letter is wrong in a name of at least five.
pub(crate) fn is_slip(a: &str, b: &str) -> bool {
    a != b && a.len().min(b.len()) >= 5 && (neighbours_swapped(a, b) || one_letter_apart(a, b))
}

/// The same letters, but two behind the first that stand side by side changed places: `KEY` and
/// `KYE`.
fn neighbours_swapped(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    start > 0
        && matches!((&a[start..], &b[start..]), ([p, q, x @ ..], [r, s, y @ ..]) if p == s && q == r && x == y)
}

/// One letter added, left out or replaced behind the first, which is seldom the wrong one: `RIGHT`
/// and `LIGHT` are two words.
fn one_letter_apart(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let (short, long) = (short.as_bytes(), long.as_bytes());
    let start = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    if start == 0 || long.len() - short.len() > 1 {
        return false;
    }
    let (short, long) = (&short[start..], &long[start..]);
    if short.len() < long.len() {
        return short == &long[1..];
    }
    !short.is_empty() && short[1..] == long[1..]
}
