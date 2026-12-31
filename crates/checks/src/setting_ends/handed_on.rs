//! What a file that starts something says about two names at once: `AUTH_PORT: ${SHOP_AUTH_PORT}` gives
//! one setting the value of another. Both are meant, so neither is a wrong name for the other. And
//! what the head of a script tells to set: `SHOP_USER=... node tools/add.js`.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Ends, Need, SettingName};
use super::mentions::is_remark;
use super::prose::Prose;

const STARTS: [&str; 5] = [".yml", ".yaml", ".sh", ".toml", ".env"];

fn is_part(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The name at the end of `text`.
fn last_name(text: &str) -> Option<SettingName> {
    SettingName::read(&text[text.trim_end_matches(is_part).len()..])
}

/// The name that gets a value and the one it takes the value of.
fn pair(line: &str) -> Option<(SettingName, SettingName)> {
    let at = line.find('$')?;
    let key = line[..at].trim_end_matches(['"', '\'', ' ']);
    let key = key.strip_suffix([':', '='])?;
    let gets = last_name(key.trim_end_matches(['"', '\'', ' ']))?;
    let from = line[at + 1..].trim_start_matches('{');
    let end = from.find(|c| !is_part(c)).unwrap_or(from.len());
    let from = SettingName::read(&from[..end])?;
    (gets != from).then_some((gets, from))
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let is_start = |path: &str| {
        let file = path.rsplit('/').next().unwrap_or(path);
        STARTS.iter().any(|end| file.ends_with(end)) || file.starts_with(".env")
    };
    for (_, text) in files.iter().filter(|(path, _)| is_start(path)) {
        crate::ends_stop::look_now();
        let lines = text.lines().filter(|line| !is_remark(line));
        ends.handed_on.extend(lines.filter_map(pair));
    }
    let mut asking: BTreeMap<&str, BTreeSet<&SettingName>> = BTreeMap::new();
    for read in ends.reads.iter().filter(|r| r.need == Need::ToStart) {
        let names = asking.entry(read.place.file.as_str()).or_default();
        names.insert(&read.name);
    }
    let mut told = BTreeSet::new();
    for (path, text) in files {
        let Some(names) = asking.get(path.as_str()) else {
            continue;
        };
        crate::ends_stop::look_now();
        let mut prose = None;
        for name in names {
            let mut places = text.match_indices(name.as_str());
            let is_told = places.any(|(at, word)| {
                let sets = text[at + word.len()..].starts_with('=');
                sets && !text[..at].ends_with(is_part) && {
                    let is_python = path.ends_with(".py");
                    let prose = prose.get_or_insert_with(|| Prose::of(text, is_python));
                    prose.is_never_run(at)
                }
            });
            if is_told {
                told.insert((*name).clone());
            }
        }
    }
    ends.told_in_code = told;
}
