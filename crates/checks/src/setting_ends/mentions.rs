//! Names that stand as a word in files no reader knows. A start script, a compose file or a
//! workflow that names a setting may set it, and any code that writes a name may read it.

use std::collections::BTreeSet;

use super::example_file::is_example;
use super::form::{Ends, SettingName};
use crate::client_server::syntax::is_ecma;
use crate::extract::resolver::directory_of;

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let wanted: BTreeSet<&str> = ends
        .reads
        .iter()
        .map(|r| r.name.as_str())
        .chain(ends.sets.iter().map(|s| s.name.as_str()))
        .collect();
    let mut elsewhere = BTreeSet::new();
    let mut used = BTreeSet::new();
    for (path, text) in files {
        // A page tells a person about a setting, and does nothing with it.
        let is_page = [".md", ".mdx", ".txt"].iter().any(|e| path.ends_with(e));
        let is_installed = directory_of(path).split('/').any(|f| f == "node_modules");
        if is_page || is_installed || is_example(path) {
            continue;
        }
        // A committed `.env` sets names and reads none.
        let is_env = path
            .rsplit('/')
            .next()
            .is_some_and(|f| f.starts_with(".env"));
        let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        for word in words.filter(|w| wanted.contains(w)) {
            // What JavaScript and TypeScript set, their own reader finds.
            if !is_ecma(path) {
                elsewhere.insert(word);
            }
            if !is_env {
                used.insert(word);
            }
        }
    }
    let kept = |names: BTreeSet<&str>| names.into_iter().filter_map(SettingName::read).collect();
    ends.elsewhere = kept(elsewhere);
    ends.used = kept(used);
}
