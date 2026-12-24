//! Names that stand as a word in files no reader knows. A README, a compose file or a workflow
//! that names a setting tells the next person about it, so such a name is never called missing;
//! and a name that any code writes may be read there, so it is never taken for a mistake.

use std::collections::BTreeSet;

use super::code::is_tool_settings;
use super::example_file::is_example;
use super::form::{Ends, SettingName};
use crate::client_server::syntax::is_ecma;
use crate::extract::paths::is_test_path;
use crate::extract::resolver::directory_of;

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let wanted: BTreeSet<&str> = ends
        .reads
        .iter()
        .map(|r| r.name.as_str())
        .chain(ends.sets.iter().map(|s| s.name.as_str()))
        .collect();
    let mut mentioned = BTreeSet::new();
    let mut used = BTreeSet::new();
    for (path, text) in files {
        if directory_of(path).split('/').any(|f| f == "node_modules") {
            continue;
        }
        let is_prose = [".md", ".mdx", ".txt"].iter().any(|e| path.ends_with(e));
        let example = is_example(path);
        // Code that reads a name says nothing about where it is set, but the settings of a
        // bundler can set one.
        let tells = !is_test_path(path) && (!is_ecma(path) || is_tool_settings(path));
        // A committed `.env` names a setting and reads none.
        let is_env = example
            || path
                .rsplit('/')
                .next()
                .is_some_and(|f| f.starts_with(".env"));
        let may_use = !is_prose && !is_env;
        if !tells && !may_use {
            continue;
        }
        let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        for word in words.filter(|w| wanted.contains(w)) {
            if tells {
                mentioned.insert(word);
            }
            if may_use {
                used.insert(word);
            }
        }
    }
    let kept = |names: BTreeSet<&str>| names.into_iter().filter_map(SettingName::read).collect();
    ends.mentioned = kept(mentioned);
    ends.used = kept(used);
}
