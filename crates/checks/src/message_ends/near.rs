//! Whether two names look like one name that is written differently.

use std::collections::BTreeSet;

use super::fields::{Body, Shape};
use super::form::End;
use super::mentions::words_in;

/// Names longer than this are not compared letter by letter.
const MAX_LETTERS: usize = 100;
/// Shorter names are never one name with a mistake in it: `on` and `off`, `a` and `b`.
const MIN_LETTERS: usize = 4;
/// From here on a name may differ in two letters.
const LONG: usize = 8;

/// How far the name of a sender is from the one of a receiver when both have no other end and look
/// meant for each other: nearly one name, most words in common, or the very fields the receiver
/// reads.
pub(super) fn meant_for(one: &End, other: &End) -> Option<usize> {
    const FAR: usize = 10;
    let (a, b) = (one.name.plain()?, other.name.plain()?);
    if let Some(distance) = distance(a, b) {
        return Some(distance);
    }
    let (a, b) = (words_in(a), words_in(b));
    let most = a.len().max(b.len());
    let common = a.iter().filter(|word| b.contains(word)).count();
    if common * 2 >= most && common > 0 {
        return Some(FAR + most - common);
    }
    let fields = |end: &End| -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        match &end.body {
            Body::Given(given) => {
                if let Some(Shape::Fields(fields)) = given.values.first() {
                    found.extend(fields.all.keys().cloned());
                }
            }
            Body::Taken(taken) => {
                let reads = taken
                    .reads
                    .iter()
                    .filter_map(|read| read.path.fields.first());
                found.extend(reads.cloned());
            }
            Body::NotShown => {}
        }
        found
    };
    let (one, other) = (fields(one), fields(other));
    let is_it = one.len() > 1 && one == other;
    is_it.then_some(FAR * 2)
}

/// How many letters differ, or `None` when these are two names. Capitals and the signs between
/// words (`orderPaid`, `order_paid`) don't count.
pub(super) fn distance(one: &str, other: &str) -> Option<usize> {
    if one == other {
        return Some(0);
    }
    let (a, b) = (letters(one), letters(other));
    if a.is_empty() || b.is_empty() || a.len().max(b.len()) > MAX_LETTERS {
        return None;
    }
    if a == b {
        return Some(0);
    }
    let shorter = a.len().min(b.len());
    let allowed = match shorter {
        n if n < MIN_LETTERS => return None,
        n if n < LONG => 1,
        _ => 2,
    };
    let found = changes(&a, &b);
    (found <= allowed).then_some(found)
}

fn letters(name: &str) -> Vec<char> {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Letters added, dropped, replaced or swapped with the next one.
fn changes(a: &[char], b: &[char]) -> usize {
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let replaced = last[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut best = replaced.min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(before[j - 2] + 1);
            }
            row.push(best);
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}
