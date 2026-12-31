//! Two words for the same thing: the code asks for `SHOP_MAIL_ENDPOINT`, and the example has
//! `SHOP_MAIL_URL`, which nothing uses. Each is the only one left over that is like the other.

use std::collections::BTreeSet;

use super::form::{Ends, Kind, SettingName};
use super::lone_reads::is_code_of_the_app;
use super::odd_starts::names_in;

/// Words for the same thing, a row for each. `SHOP_MAIL_KEY` and `SHOP_MAIL_URL` are two settings of
/// one service, and so are `SHOP_MAIL_KEY` and `SHOP_MAIL_TOKEN`. With words that no row has nobody can
/// tell: `SHOP_IMAGE_MB` and `SHOP_IMAGE_BYTES` may both be meant.
const SAME: [&[&str]; 11] = [
    &["ADDR", "ADDRESS", "ENDPOINT", "URI", "URL"],
    &["ADDR", "ADDRESS", "HOST", "HOSTNAME", "SERVER"],
    &["DATABASE", "DB", "NAME"],
    &["DIR", "DIRECTORY", "FOLDER", "PATH"],
    &["FILE", "FILENAME", "PATH"],
    &["EMAIL", "MAIL"],
    &["ENABLE", "ENABLED"],
    &["ENV", "ENVIRONMENT"],
    &["LLM", "MODEL"],
    &["LOGIN", "USER", "USERNAME"],
    &["PASS", "PASSWD", "PASSWORD", "PWD"],
];

/// Whether both words name the same thing.
fn is_the_same(one: &str, other: &str) -> bool {
    let mut rows = SAME.iter();
    one == other || rows.any(|row| row.contains(&one) && row.contains(&other))
}

/// Whether all words but one are the same, in names that begin alike.
fn is_but_one(one: &str, other: &str) -> bool {
    crate::ends_stop::look();
    let (a, b) = (one.split('_'), other.split('_'));
    let count = a.clone().count();
    let is_as_long = count >= 2 && count == b.clone().count();
    let mut differ = a.clone().zip(b.clone()).filter(|(a, b)| a != b);
    let is_one = matches!((differ.next(), differ.next()), (Some(_), None));
    is_as_long && is_one && a.clone().next() == b.clone().next()
}

/// Whether the words that differ name the same thing.
fn holds_the_same(one: &str, other: &str) -> bool {
    let mut both = one.split('_').zip(other.split('_'));
    both.all(|(a, b)| is_the_same(a, b))
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let read: BTreeSet<&SettingName> = ends.reads.iter().map(|r| &r.name).collect();
    let set: BTreeSet<&SettingName> = ends.sets.iter().map(|s| &s.name).collect();
    let is_unused = |name: &SettingName| {
        !read.contains(name)
            && !ends.used.contains(name)
            && !ends.used_beside.contains(name)
            && !ends.used_by_tests.contains(name)
            && !ends.put_together.contains(name)
    };
    let examples = ends.sets.iter();
    let examples = examples.filter(|s| matches!(s.kind, Kind::Example | Kind::EnvFile));
    let left: BTreeSet<&SettingName> = examples.map(|s| &s.name).collect();
    let left = left.into_iter().filter(|name| is_unused(name));
    let left: BTreeSet<&SettingName> = left.collect();
    let unset = read.iter().filter(|name| !set.contains(*name));
    let unset: Vec<&SettingName> = unset.copied().collect();
    let mut open: Vec<(&SettingName, &SettingName)> = Vec::new();
    for right in left.iter().copied() {
        let is_like = |a: &SettingName, b: &SettingName| is_but_one(a.as_str(), b.as_str());
        let mut own = unset.iter().filter(|name| is_like(name, right));
        let (Some(name), None) = (own.next(), own.next()) else {
            continue;
        };
        if left.iter().filter(|other| is_like(name, other)).count() == 1
            && holds_the_same(name.as_str(), right.as_str())
        {
            open.push((*name, right));
        }
    }
    // Who writes about the name, or sets it in a test, means it.
    for (path, text) in files {
        if open.is_empty() {
            return;
        }
        crate::ends_stop::look_now();
        let here: BTreeSet<&str> = names_in(text).map(|(name, _)| name).collect();
        let asks = |name: &SettingName| {
            let mut all = ends.reads.iter();
            all.any(|r| r.name == *name && r.place.file == *path)
        };
        open.retain(
            |(name, _)| match (here.contains(name.as_str()), asks(name)) {
                (true, is_asking) => is_asking || is_code_of_the_app(path),
                (false, is_asking) => !is_asking,
            },
        );
    }
    let pairs = open.into_iter().map(|(a, b)| (a.clone(), b.clone()));
    ends.but_one_word = pairs.collect();
}
