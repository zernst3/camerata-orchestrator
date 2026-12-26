#![allow(clippy::unwrap_used)]
//! Project ids count from `proj-1` in every data folder, so a request that changes something and
//! names only its project can change another folder when another server answers on the address.
//! Every function of the window that sends such a request names the window's folder (`AppFolder`), or
//! is in the list `requests_without_a_folder.txt`: known, and still open. A new one fails here.
//!
//! What is only read is not looked at. A read whose answer is saved again later (the draft, a row
//! of the review) has to name the folder too, and nothing here can see that.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const LIST: &str = include_str!("requests_without_a_folder.txt");

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The name of the function `line` begins, if it begins one.
fn begins_function(line: &str) -> Option<&str> {
    let mut words = line.trim_start().split(' ');
    let known =
        |w: &&str| w.starts_with("pub") || ["in", "async", "const"].contains(w) || w.ends_with(')');
    let word = words.by_ref().find(|w| !known(w))?;
    (word == "fn")
        .then(|| words.next())??
        .split(['(', '<'])
        .next()
}

/// Whether `line` makes a request that changes something. A cache has a `put` too.
fn changes_something(line: &str) -> bool {
    let calls = [".post(", ".put(", ".patch(", ".delete("];
    !line.contains(".write().put(") && calls.iter().any(|call| line.contains(call))
}

/// The functions of `source` that send a request that changes something and do not name the folder.
fn without_a_folder(source: &str) -> BTreeSet<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut found = BTreeSet::new();
    let mut begun: Vec<(usize, usize)> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if line.starts_with("#[cfg(test)]") && lines.get(at + 1).is_some_and(|l| l.ends_with('{')) {
            break;
        }
        let indent = line.len() - line.trim_start().len();
        if begins_function(line).is_some() {
            begun.push((at, indent));
        }
        if !changes_something(line) {
            continue;
        }
        let around = begun.iter().rev().find(|(_, outer)| *outer < indent);
        let (start, outer) = *around.unwrap_or_else(|| panic!("no function around {line}"));
        let close = format!("{}}}", " ".repeat(outer));
        let body = lines[start..].iter().take_while(|l| **l != close);
        if !body
            .clone()
            .any(|l| l.contains("sent(") || l.contains("self.ask("))
        {
            found.insert(begins_function(lines[start]).unwrap().to_string());
        }
    }
    found
}

#[test]
fn every_request_that_changes_something_names_the_folder_or_is_listed() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut found = BTreeSet::new();
    for file in files {
        let name = file
            .strip_prefix(&src)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        if name.contains("tests") {
            continue;
        }
        let source = std::fs::read_to_string(&file).unwrap();
        found.extend(
            without_a_folder(&source)
                .iter()
                .map(|f| format!("{name} {f}")),
        );
    }
    let listed = LIST
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    let listed: BTreeSet<String> = listed.map(str::to_string).collect();
    let new: Vec<_> = found.difference(&listed).collect();
    assert!(
        new.is_empty(),
        "these send a change without the window's data folder; send it with `server_line::sent`: \
         {new:#?}"
    );
    let gone: Vec<_> = listed.difference(&found).collect();
    assert!(
        gone.is_empty(),
        "these name it now, or are gone; take them off the list: {gone:#?}"
    );
}

#[test]
fn a_request_is_found_with_the_function_around_it() {
    let source = "\
pub(super) async fn named(folder: &AppFolder) {
    let request = client.post(url);
    sent(folder, request).await
}
pub(in crate::cockpit) async fn unnamed<T>(id: &str) {
    client
        .post(url)
        .send()
}
impl Cache {
    fn keep(&self) {
        cache.write().put(1);
    }
    async fn drop_it(&self) {
        client.delete(url).send()
    }
}
#[cfg(test)]
mod tests {
    fn a_test() {
        client.post(url)
    }
}
";
    let found: Vec<_> = without_a_folder(source).into_iter().collect();
    assert_eq!(found, ["drop_it", "unnamed"]);
}
