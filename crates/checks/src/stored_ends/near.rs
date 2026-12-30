//! How alike two keys are.

use std::collections::{BTreeSet, HashMap};

/// Prefixes a browser gives a meaning of its own. One end may have forgotten them.
const OF_A_BROWSER: &[&str] = &["__Host-", "__Secure-"];
/// The most signs of a key that are compared one by one.
const MAX_LENGTH: usize = 300;

/// How alike two keys are, the likest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Near {
    /// One key, in the two stores of the browser.
    OtherStore,
    /// They differ only in capitals, in the signs between the words or in a prefix of the browser.
    Spelling,
    /// The same words in another order: `cart:{}` and `{}:cart`.
    Order,
    /// One has one word more: `cart` and `cart:v2`.
    Part,
    /// One word differs: `user_theme` and `user_mode`.
    OneWord,
}

/// How often each word stands in the keys of an app. A word of many keys says little about two.
pub(super) struct Words(HashMap<String, usize>);

impl Words {
    pub(super) fn new<'a>(keys: impl Iterator<Item = &'a str>) -> Self {
        let mut found: HashMap<String, usize> = HashMap::new();
        let keys: BTreeSet<&str> = keys.collect();
        // A helper that keeps the time beside each key makes `cart:ts` and `theme:ts`. They say
        // nothing about how common a word is.
        let extended = |key: &'a str| {
            let mut splits = key.char_indices().filter(|(_, c)| !c.is_alphanumeric());
            splits.find_map(|(at, _)| keys.contains(&key[..at]).then(|| &key[at..]))
        };
        let mut endings: HashMap<&str, usize> = HashMap::new();
        for ending in keys.iter().filter_map(|key| extended(key)) {
            *endings.entry(ending).or_default() += 1;
        }
        let is_beside = |key: &&&'a str| extended(key).is_some_and(|end| endings[end] > 1);
        for key in keys.iter().filter(|key| !is_beside(key)) {
            for word in words(key).into_iter().collect::<BTreeSet<_>>() {
                *found.entry(word).or_default() += 1;
            }
        }
        Words(found)
    }

    /// How alike two keys are, or `None` when nothing but chance makes them so.
    pub(super) fn near(&self, one: &str, other: &str) -> Option<Near> {
        if one == other {
            return Some(Near::OtherStore);
        }
        if letters(one) == letters(other) {
            return Some(Near::Spelling);
        }
        let (short, long) = (words(one), words(other));
        let sorted = |words: &[String], key: &str| {
            let mut words = words.to_vec();
            words.sort();
            (words, key.matches("{}").count())
        };
        if !short.is_empty() && sorted(&short, one) == sorted(&long, other) {
            return Some(Near::Order);
        }
        let (short, long) = match short.len() <= long.len() {
            true => (short, long),
            false => (long, short),
        };
        // A word that only these two have.
        let is_rare = |word: &&String| self.0.get(*word).copied().unwrap_or_default() <= 2;
        if long.len() == short.len() + 1 {
            let mut left = long.iter();
            let is_part = short.iter().all(|word| left.any(|other| other == word));
            return (is_part && short.iter().any(|w| is_rare(&w))).then_some(Near::Part);
        }
        if long.len() != short.len() || short.len() < 2 {
            return None;
        }
        let same: Vec<&String> = (short.iter().zip(&long))
            .filter(|(one, other)| one == other)
            .map(|(one, _)| one)
            .collect();
        let is_near = same.len() + 1 == short.len() && same.iter().any(is_rare);
        is_near.then_some(Near::OneWord)
    }
}

/// Whether two names are the same words with another ending (`app.lang`, `app.language`), or one
/// has a word more at its end.
pub(super) fn are_variants(one: &str, other: &str) -> bool {
    let (short, long) = (words(one), words(other));
    let (short, long) = match short.len() <= long.len() {
        true => (short, long),
        false => (long, short),
    };
    if short.is_empty() || one.matches("{}").count() != other.matches("{}").count() {
        return false;
    }
    if long.len() == short.len() + 1 {
        return long.starts_with(&short);
    }
    let same = short.iter().zip(&long).filter(|(one, other)| one != other);
    let mut others = same.map(|(one, other)| match one.len() <= other.len() {
        true => (one, other),
        false => (other, one),
    });
    let (Some((start, whole)), None) = (others.next(), others.next()) else {
        return false;
    };
    short.len() == long.len() && start.chars().count() > 2 && whole.starts_with(start.as_str())
}

/// Whether two names that are alike may as well be two things: one has a word more (`session`,
/// `session_hint`) or is the plural of the other. A version (`cart:v2`) and a short form (`lang`,
/// `language`) are the same thing.
pub(super) fn may_be_two(one: &str, other: &str) -> bool {
    let (short, long) = (words(one), words(other));
    let (short, long) = match short.len() <= long.len() {
        true => (short, long),
        false => (long, short),
    };
    if short.len() == long.len() {
        let is_plural =
            |one: &String, other: &String| [format!("{one}s"), format!("{one}es")].contains(other);
        let mut both = short.iter().zip(&long);
        return both.any(|(one, other)| is_plural(one, other) || is_plural(other, one));
    }
    let is_version = |word: &String| {
        let number = word.strip_prefix('v').unwrap_or(word);
        !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
    };
    let mut more = long.iter().filter(|word| !short.contains(word));
    !more.any(is_version)
}

/// The words of a key in small letters: `cartItems:v2` is `cart`, `items`, `v2`.
fn words(key: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut is_new = true;
    let mut was_small = false;
    for c in without_prefix(key).chars().take(MAX_LENGTH) {
        if !c.is_alphanumeric() {
            is_new = true;
            continue;
        }
        if is_new || (c.is_uppercase() && was_small) {
            words.push(String::new());
        }
        if let Some(word) = words.last_mut() {
            word.extend(c.to_lowercase());
        }
        is_new = false;
        was_small = c.is_lowercase() || c.is_numeric();
    }
    words
}

/// A key without capitals and without the signs between its words. A gap stays one.
fn letters(key: &str) -> String {
    let key = without_prefix(key).replace("{}", "\0");
    let letters = key.chars().filter(|c| c.is_alphanumeric() || *c == '\0');
    letters.flat_map(char::to_lowercase).collect()
}

fn without_prefix(key: &str) -> &str {
    let mut prefixes = OF_A_BROWSER.iter();
    prefixes
        .find_map(|prefix| key.strip_prefix(prefix))
        .unwrap_or(key)
}

/// Whether two keys may be the same one: equal, or one says all that the other says, with a gap
/// for the rest. Anything may stand in a gap, nothing as well. Two keys that each have a gap where
/// the other has its text are two: `cart:{}` and `{}:cart`.
pub(super) fn meets(one: &str, other: &str) -> bool {
    one == other || covers(one, other) || covers(other, one)
}

fn covers(with_gap: &str, other: &str) -> bool {
    if !with_gap.contains("{}") {
        return false;
    }
    let signs = |key: &str| -> Vec<char> {
        let key = key.replace("{}", "\0");
        key.chars().take(MAX_LENGTH).collect()
    };
    let other = signs(other);
    // `reached[j]`: the signs so far can be the first `j` of the other key.
    let mut reached = vec![false; other.len() + 1];
    reached[0] = true;
    for sign in signs(with_gap) {
        let mut before = reached[0];
        reached[0] &= sign == '\0';
        for j in 0..other.len() {
            let is_reached = match sign == '\0' {
                // The gap ends here, or it takes in one sign more.
                true => reached[j + 1] || reached[j],
                false => before && sign == other[j],
            };
            before = std::mem::replace(&mut reached[j + 1], is_reached);
        }
    }
    reached[other.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_with_a_gap_meets_what_it_can_become() {
        for (key, text) in [
            ("cart:{}", "cart:1"),
            ("cart:{}", "cart:"),
            ("{}:cart", "a:cart"),
            ("a{}b{}c", "a1b2c"),
            ("a{}b{}c", "a1b1b2c"),
            ("a", "a"),
            ("draft_{}:{}", "draft_ask:{}"),
        ] {
            assert!(meets(key, text) && meets(text, key), "{key} {text}");
        }
        for (key, text) in [
            ("cart:{}", "basket:{}"),
            ("cart:{}", "cart"),
            ("cart:{}", "{}:cart"),
            ("a{}b{}c", "ac"),
            ("a", "ab"),
            ("é{}", "ü1"),
            ("{}-a", "{}-b"),
        ] {
            assert!(!meets(key, text) && !meets(text, key), "{key} {text}");
        }
    }

    #[test]
    fn two_keys_are_alike_by_the_words_that_only_they_have() {
        let all = [
            "cart-items",
            "cartItems",
            "cart_v2",
            "cart",
            "shop.a.open",
            "shop.b.open",
            "shop.c.open",
            "user_theme",
            "user_mode",
            "session",
            "__Host-session",
            "order:{}",
            "order_{}",
        ];
        let words = Words::new(all.into_iter());
        for (one, other, near) in [
            ("cart", "cart", Some(Near::OtherStore)),
            ("cart-items", "cartItems", Some(Near::Spelling)),
            ("__Host-session", "session", Some(Near::Spelling)),
            ("order:{}", "order_{}", Some(Near::Spelling)),
            ("user_theme", "user_mode", Some(Near::OneWord)),
            ("cart:{}", "{}:cart", Some(Near::Order)),
            // `shop` and `open` stand in many keys.
            ("shop.a.open", "shop.b.open", None),
            ("cart", "session", None),
            ("order", "order:{}", None),
        ] {
            assert_eq!(words.near(one, other), near, "{one} {other}");
            assert_eq!(words.near(other, one), near, "{other} {one}");
        }
        let words = Words::new(["cart", "cart:v2"].into_iter());
        assert_eq!(words.near("cart", "cart:v2"), Some(Near::Part));
    }
}
