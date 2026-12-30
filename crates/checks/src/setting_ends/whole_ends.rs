//! Names that code reads by their start or end alone. `name.endswith("_FILE")` over all settings, or
//! `env | grep _FILE=` in a script, takes `MAIL_KEY_FILE` for the setting `MAIL_KEY`.

use std::collections::{BTreeMap, BTreeSet};

use super::file_names::{Opens, Readers, OF_FILE};
use super::form::{Ends, Kind, SettingName};
use super::mentions::is_page;
use crate::model_calls::skipped;

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let read: BTreeSet<&str> = ends.reads.iter().map(|r| r.name.as_str()).collect();
    // A name that is a setting with something in front of it or behind it, and that part.
    let mut open: Vec<(&SettingName, String)> = Vec::new();
    for set in ends.sets.iter().filter(|s| s.kind != Kind::Code) {
        let name = set.name.as_str();
        if read.contains(name) {
            continue;
        }
        crate::ends_stop::look();
        for (at, _) in name.match_indices('_') {
            if read.contains(&name[..at]) {
                open.push((&set.name, name[at..].to_string()));
            }
            if read.contains(&name[at + 1..]) {
                open.push((&set.name, name[..=at].to_string()));
            }
        }
    }
    if open.is_empty() {
        return;
    }
    let (mut whole, mut unsure) = (BTreeMap::new(), BTreeSet::new());
    if open.iter().any(|(_, part)| part == OF_FILE) {
        let readers = Readers::read(files, &ends.stores);
        for (name, _) in open.iter().filter(|(_, part)| part == OF_FILE) {
            let setting = name.as_str().trim_end_matches(OF_FILE);
            let Some(setting) = SettingName::read(setting) else {
                continue;
            };
            match readers.opens(setting.as_str()) {
                Opens::Surely => {
                    whole.insert((*name).clone(), setting);
                }
                Opens::Maybe => {
                    unsure.insert((*name).clone());
                }
                Opens::No => {}
            }
        }
    }
    for (_, text) in files.iter().filter(|(p, _)| !is_page(p) && !skipped(p)) {
        crate::ends_stop::look_now();
        let is_nested = text.contains("env_nested_delimiter")
            && ["=\"_\"", "='_'"].iter().any(|sign| {
                let mut after = text.split("env_nested_delimiter").skip(1);
                after.any(|rest| rest.replace(' ', "").starts_with(sign))
            });
        for (name, part) in &open {
            let is_end = part.starts_with('_') && part != OF_FILE && stands_alone(text, part);
            if is_end || (part.starts_with('_') && is_nested) {
                unsure.insert((*name).clone());
            } else if part.ends_with('_') && is_a_start(text, part) {
                unsure.insert((*name).clone());
            }
        }
    }
    ends.also.extend(whole);
    // A person may well have such a name, and nothing here says so.
    for name in unsure {
        if ends.put_together.insert(name.clone()) {
            ends.from_outside.insert(name);
        }
    }
}

/// Whether code asks which names start with `part`. A start stands alone in other places too, such as
/// `env_prefix="SHOP_"`.
fn is_a_start(text: &str, part: &str) -> bool {
    let asks = ["startswith(", "startsWith(", "HasPrefix(", "start_with?("];
    text.lines().any(|line| {
        line.contains(part) && asks.iter().any(|ask| line.contains(ask)) && stands_alone(line, part)
    })
}

/// Whether `part` stands somewhere as a word of its own.
fn stands_alone(text: &str, part: &str) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(part).any(|(at, _)| {
        !text[..at].ends_with(is_part) && !text[at + part.len()..].starts_with(is_part)
    })
}
