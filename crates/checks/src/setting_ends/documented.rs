//! What the sentences of a page say about a name that the example has and no code reads. "Put the key
//! in `SHOP_API_KEY`" is on the side of the example: the app doesn't get what it asks for. "The
//! client library reads `SHOP_API_KEY`" explains the name.

use std::collections::BTreeSet;

use super::form::{Ends, MayRead, SettingName};
use super::may_read::is_told;

/// Words of a sentence that names somebody else who takes the setting.
const OF_ANOTHER: [&str; 24] = [
    "automatic",
    "by itself",
    "client",
    "consumed by",
    "container",
    "docker",
    "framework",
    "honor",
    "honour",
    "image",
    "inherit",
    "library",
    "package",
    "picks",
    "picked",
    "plugin",
    "read by",
    "reads",
    "recogni",
    "respect",
    "sdk",
    "takes",
    "used by",
    "uses",
];

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let by_page = ends.may_read.iter().filter(|(_, r)| r.by == MayRead::Page);
    let mut open: Vec<&SettingName> = by_page.map(|(name, _)| name).collect();
    if open.is_empty() {
        return;
    }
    let mut words: BTreeSet<&str> = BTreeSet::new();
    for (_, text) in files.iter().filter(|(path, _)| path.ends_with(".md")) {
        crate::ends_stop::look_now();
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let all = text.split(|c| !is_part(c));
        words.extend(all.filter(|word| word.contains(|c: char| c.is_ascii_uppercase())));
        open.retain(|name| {
            let name = name.as_str();
            !text.contains(name)
                || !text
                    .lines()
                    .any(|line| is_told(line, name) && is_of_another(line))
        });
    }
    let documented = open.into_iter().cloned().collect();
    let reads = ends.reads.iter().map(|r| &r.name);
    let in_text = reads.filter(|name| words.contains(name.as_str()));
    let in_text = in_text.cloned().collect();
    ends.documented = documented;
    ends.in_text = in_text;
}

fn is_of_another(line: &str) -> bool {
    let small = line.to_ascii_lowercase();
    OF_ANOTHER.iter().any(|word| small.contains(word))
}
