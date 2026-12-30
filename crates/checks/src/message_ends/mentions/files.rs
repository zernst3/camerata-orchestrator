//! Files that aren't read: what in them runs, and what only tells about it.

use super::{Kind, MaySend, Other};

/// A file that isn't read, without the parts of it that are.
pub(in crate::message_ends) fn of_file<'t>(
    repo: &'t str,
    path: &'t str,
    text: &'t str,
    read: Vec<(usize, usize)>,
) -> Vec<Other<'t>> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_prose = [".md", ".txt", ".rst", ".adoc"]
        .iter()
        .any(|end| path.ends_with(end))
        || !name.contains('.') && name.to_uppercase().starts_with("CHANGE")
        || only_tells(path);
    let other = |line: u32, text: &'t str, read: Vec<(usize, usize)>| Other {
        kind: if is_prose { Kind::Prose } else { Kind::File },
        repo,
        path,
        line,
        text,
        read,
        may_send: MaySend::Yes,
        is_followed: false,
    };
    if name == "package.json" {
        let scripts = scripts(text).into_iter();
        return scripts
            .map(|(at, s)| other(line_at(text, at), s, Vec::new()))
            .collect();
    }
    vec![other(1, text, read)]
}

/// A page of the manual (`app.1`) or an example of a file (`config.json.sample`). Nothing runs it.
pub(in crate::message_ends) fn only_tells(path: &str) -> bool {
    const EXAMPLES: &[&str] = &["example", "sample", "dist", "template", "tmpl"];
    const PAGES: &[&str] = &["man", "org", "tex", "texi", "pod", "rdoc", "textile"];
    let name = path.rsplit('/').next().unwrap_or(path);
    let Some((_, end)) = name.rsplit_once('.') else {
        return false;
    };
    // `.1` and `.3x`
    let mut signs = end.chars();
    let is_section = signs.next().is_some_and(|c| ('1'..='9').contains(&c));
    let is_page = is_section && end.len() <= 2 && signs.all(|c| c.is_ascii_lowercase());
    is_page || EXAMPLES.contains(&end) || PAGES.contains(&end)
}

fn line_at(text: &str, at: usize) -> u32 {
    let before = text.get(..at).unwrap_or_default();
    u32::try_from(before.matches('\n').count() + 1).unwrap_or(u32::MAX)
}

/// The commands under `scripts` in a `package.json`, with their places. Everything else in it
/// describes the package: a queue may well be named like the project.
fn scripts(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let (mut depth, mut at, mut is_scripts) = (0_usize, 0, false);
    while let Some(next) = text[at..].find(['{', '}', '[', ']', '"']).map(|n| at + n) {
        at = next + 1;
        match text.as_bytes()[next] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {
                let mut is_escaped = false;
                let end = text[at..].find(|c: char| {
                    let is_end = c == '"' && !is_escaped;
                    is_escaped = c == '\\' && !is_escaped;
                    is_end
                });
                let end = end.map_or(text.len(), |end| at + end);
                let (start, value) = (at, &text[at..end]);
                at = (end + 1).min(text.len());
                let is_key = text[at..].trim_start().starts_with(':');
                if is_key && depth == 1 {
                    is_scripts = value == "scripts";
                } else if !is_key && depth == 2 && is_scripts {
                    found.push((start, value));
                }
            }
        }
    }
    found
}

/// Whether a comment is a setting for a tool that reads the code: `/* eslint-env worker */`. It
/// speaks of no message.
pub(super) fn is_for_a_tool(comment: &str) -> bool {
    // `/* global page */` names what the page has. In a sentence it may be anything.
    const IN_BLOCKS: &[&str] = &["global ", "globals ", "exported ", "jslint ", "jshint "];
    const ANYWHERE: &[&str] = &[
        "@ts-",
        "biome-ignore",
        "c8 ignore",
        "eslint",
        "flake8:",
        "istanbul ",
        "isort:",
        "jscs:",
        "jshint ",
        "jslint ",
        "mypy:",
        "noqa",
        "nosec",
        "oxlint",
        "prettier-",
        "pylint:",
        "pyright:",
        "ruff:",
        "stylelint",
        "tslint:",
        "type: ignore",
        "v8 ignore",
    ];
    let is_block = comment.starts_with("/*");
    let text = comment.trim_start_matches(['/', '*', '#', '-', '<', '!']);
    let text = text.trim_start();
    let begins = |all: &[&str]| all.iter().any(|sign| text.starts_with(sign));
    begins(ANYWHERE) || is_block && begins(IN_BLOCKS)
}

/// Whether the place stands in a comment that begins on its line or before it. Only the signs
/// that begin a whole line count, so that no code is taken for a comment.
pub(super) fn is_in_comment(text: &str, at: usize) -> bool {
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let line = text[start..].trim_start();
    if ["# ", "//", "-- "]
        .iter()
        .any(|sign| line.starts_with(sign))
    {
        return true;
    }
    [("/*", "*/", "*"), ("<!--", "-->", "")]
        .iter()
        .any(|(open, close, each)| {
            let is_marked = line.starts_with(open) || (!each.is_empty() && line.starts_with(each));
            let is_open = || {
                let last = text[..at].rfind(open);
                last.is_some_and(|last| !text[last..at].contains(close))
            };
            is_marked && is_open() && text[at..].contains(close)
        })
}
