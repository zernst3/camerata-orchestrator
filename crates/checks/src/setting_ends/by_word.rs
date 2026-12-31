//! Settings that code reads in a form, or a language, that no reader knows. A name in an example file
//! that nothing uses, and one almost like it that the code writes and no file with settings has:
//! that is enough to say which name the code asks for.

use std::collections::BTreeSet;

use super::example_file::at;
use super::form::{Ends, Kind, Near, Need, Read, Set, SettingName};
use super::names::{is_in_the_middle, is_plural, near};
use super::prose::Prose;
use crate::client_server::server::packages::Packages;
use crate::ends_files::may_hold_code;
use crate::extract::resolver::directory_of;

/// Words in a program that are longer than this hold no name of a setting.
const MAX_LETTERS: usize = 80;

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let is_example = |s: &&Set| {
        !matches!(
            s.kind,
            Kind::Code | Kind::ExampleComment | Kind::StartedToo | Kind::Workflow
        )
    };
    let in_example = |s: &&Set| is_example(s) || s.kind == Kind::ExampleComment;
    let named = ends.sets.iter().filter(in_example);
    let named: BTreeSet<&str> = named.map(|s| s.name.as_str()).collect();
    let read: BTreeSet<&str> = ends.reads.iter().map(|r| r.name.as_str()).collect();
    let unused: BTreeSet<&str> = ends
        .sets
        .iter()
        .filter(is_example)
        .filter(|s| !ends.used.contains(&s.name) && !read.contains(s.name.as_str()))
        .map(|s| s.name.as_str())
        .collect();
    let examples = ends.sets.iter();
    let examples = examples.filter(|s| matches!(s.kind, Kind::Example | Kind::EnvFile));
    let in_examples: BTreeSet<&str> = examples.map(|s| s.name.as_str()).collect();
    if unused.is_empty() && in_examples.is_empty() {
        return;
    }
    let set_by_code = ends.sets.iter().filter(|s| s.kind == Kind::Code);
    let set_by_code: BTreeSet<&str> = set_by_code.map(|s| s.name.as_str()).collect();
    // One place has a wrong letter, and another has the name right.
    let is_slip_of_an_example = |word: &str| {
        if set_by_code.contains(word) {
            return false;
        }
        let is_long = |n: &&&str| n.len().abs_diff(word.len()) <= 1;
        let mut long = in_examples.iter().filter(is_long);
        long.any(|n| near(word, n) == Some(Near::Slip))
    };
    // The code may put something in front of the word or behind it: `ACME` and `API_KEY` make
    // `ACME_API_KEY`.
    let is_part = |word: &str| {
        let mut all = unused.iter();
        word.ends_with('_')
            || word.starts_with('_')
            || all.any(|n| {
                n.strip_prefix(word).is_some_and(|n| n.starts_with('_'))
                    || n.strip_suffix(word).is_some_and(|n| n.ends_with('_'))
            })
    };
    let mut looked_at: BTreeSet<&str> = BTreeSet::new();
    let mut found: Vec<Read> = Vec::new();
    let mut like_a_word = BTreeSet::new();
    for (path, text) in files.iter().filter(|(path, _)| is_of_the_app(path)) {
        crate::ends_stop::look_now();
        let mut prose = None;
        for (line, i) in text.lines().zip(1..) {
            let start = line.trim_start();
            if ["//", "#", "*", "/*", "--"]
                .iter()
                .any(|s| start.starts_with(s))
            {
                continue;
            }
            for word in names(line) {
                let is_named = || {
                    // Another example has the name right, and one has it with a wrong letter.
                    let is_slip = |name: &&str| near(word, name) == Some(Near::Slip);
                    named.contains(word) && !unused.iter().any(is_slip)
                };
                if is_named() || read.contains(word) || looked_at.contains(word) || is_part(word) {
                    continue;
                }
                if is_given_to_another(line, word) {
                    continue;
                }
                looked_at.insert(word);
                let is_like = |name: &&str| {
                    // A page and a file that starts the app name settings of others too.
                    let most = match in_examples.contains(*name) {
                        true => Near::Similar,
                        false => Near::Spelling,
                    };
                    !is_in_the_middle(word, name) && near(word, name).is_some_and(|n| n <= most)
                };
                if !unused.iter().any(is_like) && !is_slip_of_an_example(word) {
                    let like = unused
                        .iter()
                        .filter(|n| near(word, n) == Some(Near::Similar));
                    like_a_word.extend(like.filter_map(|name| SettingName::read(name)));
                    continue;
                }
                let Some(name) = SettingName::read(word) else {
                    continue;
                };
                let is_python = path.ends_with(".py");
                let prose = prose.get_or_insert_with(|| Prose::of(text, is_python));
                // A text for people may tell of anything. That a letter is wrong is still seen by it.
                let mut close = unused.iter().filter(|name| !is_plural(word, name));
                let is_slip = close.any(|name| near(word, name) == Some(Near::Slip));
                if !is_slip && prose.is_never_run(word.as_ptr() as usize - text.as_ptr() as usize) {
                    looked_at.remove(word);
                    continue;
                }
                found.push(Read {
                    name,
                    need: Need::CanDoWithout,
                    unit: packages.folder_of(path).to_string(),
                    place: at(path, i),
                });
            }
        }
    }
    ends.reads.extend(found);
    ends.like_a_word = like_a_word;
}

/// Whether the code gives the setting to a program that it starts: `{"name": "PROXY_URL", "value": a}`.
fn is_given_to_another(line: &str, word: &str) -> bool {
    let (before, after) = line.split_at(word.as_ptr() as usize - line.as_ptr() as usize);
    let quotes = ['"', '\'', '`', ' '];
    let before = before.trim_end_matches(quotes).strip_suffix(':');
    let is_name = before.is_some_and(|b| b.trim_end_matches(quotes).ends_with("name"));
    let after = after[word.len()..].trim_start_matches(quotes);
    let next = after
        .strip_prefix(',')
        .map(|a| a.trim_start_matches(quotes));
    is_name && next.is_some_and(|next| next.starts_with("value"))
}

/// Whether the file is code that runs with the app, and no example or tool beside it.
fn is_of_the_app(path: &str) -> bool {
    // A file that sets up a host gives settings and reads none.
    let sets_up = [".bicep", ".tf", ".hcl", ".tfvars", ".nix"];
    may_hold_code(path)
        && !super::mentions::is_page(path)
        && !sets_up.iter().any(|end| path.ends_with(end))
        && !super::compare::is_folder_beside(directory_of(path))
}

/// The words of a line in capitals with a `_` in them that it writes as the name of a setting: in
/// quotes, or behind `env.`.
fn names(line: &str) -> impl Iterator<Item = &str> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut from = 0;
    std::iter::from_fn(move || loop {
        let start = from + line[from..].find(is_part)?;
        let end = line[start..].find(|c| !is_part(c));
        let end = end.map_or(line.len(), |i| start + i);
        from = end;
        let (word, before, after) = (&line[start..end], &line[..start], &line[end..]);
        let is_name = (5..=MAX_LETTERS).contains(&word.len())
            && word[1..].contains('_')
            && !word.bytes().any(|b| b.is_ascii_lowercase());
        let is_quoted = before.ends_with(['"', '\'', '`']) && after.starts_with(['"', '\'', '`']);
        if is_name && (is_quoted || before.ends_with("env.")) {
            return Some(word);
        }
    })
}
