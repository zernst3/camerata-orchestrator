//! When two names are nearly one. No list of names or of words: what a word means is not known.

/// How near two different names are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Near {
    /// Two spellings of one name: the same words in another order or parted another way, `URL` and
    /// `URI`, or a slip in one longer word.
    Spelling,
    /// One has a word or two more, or a plural. It may be a setting of its own, as `AWS_REGION` is
    /// beside `AWS_S3_REGION`.
    Similar,
}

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
    if a_words.concat() == b_words.concat() {
        return Some(Near::Spelling);
    }
    if a_words.len() == b_words.len() {
        let mut differ = a_words.iter().zip(&b_words).filter(|(x, y)| x != y);
        if let (Some((x, y)), None) = (differ.next(), differ.next()) {
            return of_words(x, y);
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

/// Two names that differ in one word. Short words differ by one letter and mean two things, as
/// `APP` and `API` do, and a digit counts something.
fn of_words(a: &str, b: &str) -> Option<Near> {
    if matches!((a, b), ("URL", "URI") | ("URI", "URL")) {
        return Some(Near::Spelling);
    }
    if a.strip_suffix('S') == Some(b) || b.strip_suffix('S') == Some(a) {
        return Some(Near::Similar);
    }
    let shorter = a.len().min(b.len());
    let has_digit = a.bytes().chain(b.bytes()).any(|c| c.is_ascii_digit());
    let is_slip = neighbours_swapped(a, b) || (shorter >= 5 && one_letter_apart(a, b));
    (is_slip && !has_digit).then_some(Near::Spelling)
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
