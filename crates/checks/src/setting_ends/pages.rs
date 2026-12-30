//! The settings that a README lists: rows of a table, points of a list and lines with `NAME=`. In
//! a package with an example file they only show a name that nothing uses.

use std::collections::BTreeSet;

use super::example_file::at;
use super::form::{Ends, Kind, Set, SettingName};
use super::mentions::is_page;
use crate::client_server::server::packages::Packages;
use crate::model_calls::skipped;

/// Names that a page lists. Fewer may be an example of something else.
const MIN_NAMES: usize = 3;

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let is_readme = |path: &str| {
        let file = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
        file.starts_with("readme") && !skipped(path)
    };
    let pages = files.iter().filter(|(path, _)| is_page(path));
    let lines = pages.flat_map(|(_, text)| text.lines());
    // `QUEUEHOST` is `QUEUE_HOST` without its line. Another single word may be anything.
    let read = ends.reads.iter().map(|r| r.name.as_str().replace('_', ""));
    let joined: BTreeSet<String> = read.collect();
    let is_name = |name: &SettingName| {
        let name = name.as_str();
        name.contains('_') || joined.contains(name)
    };
    let listed = |line| listed(line).filter(is_name);
    ends.on_pages.extend(lines.filter_map(listed));
    for (path, text) in files.iter().filter(|(path, _)| is_readme(path)) {
        let unit = packages.folder_of(path).to_string();
        let names = text.lines().zip(1..);
        let names = names.filter_map(|(line, i)| Some((listed(line)?, i)));
        let names: Vec<(SettingName, usize)> = names.collect();
        let kind = match names.len() < MIN_NAMES {
            true => Kind::PageLine,
            false => Kind::Page,
        };
        ends.sets.extend(names.into_iter().map(|(name, line)| Set {
            name,
            kind,
            unit: unit.clone(),
            place: at(path, line),
        }));
    }
}

/// The setting that a line of a list names at its start.
fn listed(line: &str) -> Option<SettingName> {
    let line = line.trim_start();
    let entry = line.strip_prefix(['|', '-', '*', '+']).unwrap_or(line);
    let is_entry = entry.len() < line.len();
    let entry = entry.trim_start_matches([' ', '*', '`']);
    let entry = entry.strip_prefix("export ").unwrap_or(entry);
    let is_part = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    let end = entry.find(|c| !is_part(c)).unwrap_or(entry.len());
    let (name, after) = entry.split_at(end);
    // `SHOP_TableId` is something else.
    if after.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    // One word may be a title: `| ID | ..`.
    let is_set = after.starts_with('=') && !after.starts_with("==");
    (is_entry || is_set).then(|| SettingName::read(name))?
}
