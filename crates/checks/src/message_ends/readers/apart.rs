//! What the files of a repository are before a reader sees them.
//!
//! `.vue`, `.svelte` and `.astro` hold code in the middle of other text. It is read as a file of
//! its own, on the same lines. What is left of the file is the code of its markup
//! (`@click="send('paid')"`), which is not followed and may still hide an end.
//!
//! A library that somebody copied into the repository is no code of the app. A file that a build
//! wrote says what the code it was built from says: see [`Gap::is_built`].
//!
//! [`Gap::is_built`]: crate::message_ends::form::Gap::is_built

use std::borrow::Cow;
use std::collections::HashSet;

use super::{alias::Aliases, newer::readable, Source};
use crate::message_ends::fields::Body;
use crate::message_ends::form::Lists;
use crate::model_calls::skipped;

/// What the file with the code is called after its component.
const SCRIPT: &str = ".camerata-script.ts";
const SCRIPT_WITH_TAGS: &str = ".camerata-script.tsx";

type Files = Vec<(String, String)>;

/// What a file that a build wrote is called, so that no reader takes it for written code.
pub(in crate::message_ends) const BUILT: &str = ".camerata-built";
/// A file without line breaks to speak of is written by a program.
const LETTERS_PER_LINE: usize = 400;
/// Smaller files with the number of a version are the app's own.
const LIBRARY_SIZE: usize = 10_000;

/// Whether a file loads a tool for tests when it is loaded itself. Such a file holds a test, or
/// what tests need, also when nothing in its path says so: a server that only plays one takes
/// every message, and every wrong name would fit it.
fn is_for_tests(path: &str, text: &str) -> bool {
    path.ends_with(".py") && text.contains("pytest") && {
        let mut lines = text.lines();
        // The quotes of the text that a line stands in: an example in it loads nothing.
        let mut inside: Option<&str> = None;
        lines.any(|line| {
            let loads = inside.is_none() && loads_pytest(line);
            let mut rest = line;
            loop {
                let next = match inside {
                    Some(quotes) => rest.find(quotes).map(|at| (at, None)),
                    None => {
                        let starts = ["\"\"\"", "'''"].into_iter();
                        let starts = starts.filter_map(|q| Some((rest.find(q)?, Some(q))));
                        starts.min_by_key(|(at, _)| *at)
                    }
                };
                let Some((at, now)) = next else { break };
                inside = now;
                rest = &rest[at + 3..];
            }
            loads
        })
    }
}

fn loads_pytest(line: &str) -> bool {
    let rest = line.strip_prefix("import pytest");
    let is_it = rest.is_some_and(|rest| !rest.starts_with(is_of_a_name));
    is_it || line.starts_with("from pytest import ")
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// The files as the readers get them. The built ones stand last.
pub(super) fn apart<'a>(source: &Source<'a>) -> Cow<'a, [(String, String)]> {
    let written = source.files.iter().map(|(path, _)| path.as_str());
    let written: HashSet<&str> = written
        .filter(|path| !is_in_a_build(path) && is_code_file(path))
        .map(stem)
        .collect();
    let of = |path: &str, text: &str| -> Part {
        let is_copy = is_in_a_build(path) && written.contains(stem(path));
        if path.ends_with(".min.js") {
            return Part::Plain;
        }
        if is_for_tests(path, text) {
            return Part::NotOfTheApp;
        }
        if is_copy && (is_script(path) || path.ends_with(".html")) {
            return Part::Built;
        }
        if !is_script(path) {
            let kind = kind(path).filter(|kind| {
                !skipped(path) && (*kind != Kind::Page || is_plain_page(path, text))
            });
            return kind.map_or(Part::Plain, Part::Component);
        }
        if is_library(path, text) {
            Part::NotOfTheApp
        } else if is_built(text) {
            Part::Built
        } else {
            Part::Plain
        }
    };
    let aliases = Aliases::of(source);
    let newer = |path: &str, text: &str| {
        let real = aliases.put_right(path, text);
        readable(path, real.as_deref().unwrap_or(text)).or(real)
    };
    let parts: Vec<Part> = source.files.iter().map(|(p, t)| of(p, t)).collect();
    let all = source.files.iter().zip(&parts);
    let is_as_it_is =
        |(path, text): &(String, String)| skipped(path) || newer(path, text).is_none();
    if all
        .clone()
        .all(|(file, part)| *part == Part::Plain && is_as_it_is(file))
    {
        return Cow::Borrowed(source.files);
    }
    let mut found = Files::with_capacity(source.files.len() * 2);
    let mut built = Files::new();
    for ((path, text), part) in source.files.iter().zip(parts) {
        match part {
            Part::Plain => {
                let newer = newer(path, text).filter(|_| !skipped(path));
                found.push((path.clone(), newer.unwrap_or_else(|| text.clone())));
            }
            Part::NotOfTheApp => found.push((path.clone(), String::new())),
            Part::Built => {
                found.push((path.clone(), String::new()));
                built.push((format!("{path}{BUILT}"), text.clone()));
            }
            Part::Component(kind) => {
                let parts = Parts::of(kind, text);
                let end = if parts.has_tags {
                    SCRIPT_WITH_TAGS
                } else {
                    SCRIPT
                };
                found.push((path.clone(), only(text, &parts.markup)));
                let (path, code) = (format!("{path}{end}"), only(text, &parts.code));
                let newer = newer(&path, &code);
                found.push((path, newer.unwrap_or(code)));
            }
        }
    }
    found.append(&mut built);
    Cow::Owned(found)
}

/// Every place in a part of a file is a place in the file.
pub(super) fn together(lists: &mut Lists) {
    for gap in &mut lists.gaps {
        gap.is_built |= gap.place.file.ends_with(BUILT);
    }
    let ends = lists.ends.iter_mut().flat_map(|end| {
        let reads = match &mut end.body {
            Body::Taken(taken) => taken.reads.as_mut_slice(),
            _ => &mut [],
        };
        let reads = reads.iter_mut().map(|read| &mut read.place);
        std::iter::once(&mut end.place).chain(reads)
    });
    let texts = [&mut lists.gaps, &mut lists.told, &mut lists.beside];
    let texts = texts.into_iter().flatten().map(|gap| &mut gap.place);
    for place in ends.chain(texts) {
        let cut = [SCRIPT, SCRIPT_WITH_TAGS, BUILT]
            .iter()
            .find_map(|end| place.file.strip_suffix(end))
            .map(str::len);
        if let Some(len) = cut {
            place.file.truncate(len);
        }
    }
}

/// Whether a file that was not given is one that a build wrote: nobody writes a script of that
/// size, or with such lines.
pub(super) fn is_not_written_by_hand(path: &str, why: &str) -> bool {
    is_script(path) && (why.contains("too large") || why.contains("too long"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Plain,
    /// Somebody else's code, or code for tests.
    NotOfTheApp,
    Built,
    Component(Kind),
}

fn is_script(path: &str) -> bool {
    [".js", ".mjs", ".cjs"]
        .iter()
        .any(|end| path.ends_with(end))
}

/// Whether the scripts of a page are read: it has some, and no server puts text into them.
fn is_plain_page(path: &str, text: &str) -> bool {
    let is_whole = !["<%", "{%", "{{", "<?php"].iter().any(|s| text.contains(s));
    text.contains("<script") && is_whole && !is_in_a_build(path) && !is_built(text)
}

fn is_code_file(path: &str) -> bool {
    is_script(path)
        || kind(path).is_some()
        || [".ts", ".tsx", ".jsx"].iter().any(|e| path.ends_with(e))
}

/// `client` of `src/client.ts`.
fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split_once('.').map_or(name, |(name, _)| name)
}

/// A folder that builds write to.
fn is_in_a_build(path: &str) -> bool {
    let mut folders = path.split('/').rev().skip(1);
    folders.any(|folder| matches!(folder, "dist" | "build"))
}

/// Whether what is left of the file under this path is the code of its markup.
pub(in crate::message_ends) fn is_markup(path: &str) -> bool {
    kind(path).is_some_and(|kind| kind != Kind::Page)
}

/// Whether the file is the code of a component of the page.
pub(super) fn is_component_code(path: &str) -> bool {
    [SCRIPT, SCRIPT_WITH_TAGS]
        .iter()
        .any(|end| path.ends_with(end))
}

fn is_library(path: &str, text: &str) -> bool {
    const FOLDERS: &[&str] = &["vendors", "vendored", "third_party", "third-party"];
    const ENDS: &[&str] = &[".umd", ".esm-browser", ".esm-bundler", ".global", ".prod"];
    let mut folders = path.split('/').rev().skip(1);
    if folders.any(|folder| FOLDERS.contains(&folder)) {
        return true;
    }
    let name = path.rsplit_once('.').map_or(path, |(name, _)| name);
    let text = text.trim_start();
    ENDS.iter().any(|end| name.ends_with(end))
        || text.len() > LIBRARY_SIZE && text.starts_with('/') && has_version(first(text, 400))
}

fn is_built(text: &str) -> bool {
    text.len() > LETTERS_PER_LINE * 10
        && text.len() / text.lines().count().max(1) > LETTERS_PER_LINE
}

/// The first letters, up to `len` bytes.
fn first(text: &str, len: usize) -> &str {
    let mut end = len.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Whether the text holds something like `3.7.1`.
fn has_version(text: &str) -> bool {
    let words = text.split(|c: char| !c.is_ascii_digit() && c != '.');
    words.into_iter().any(|word| {
        let parts: Vec<&str> = word.trim_matches('.').split('.').collect();
        parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() < 4)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Vue,
    Svelte,
    Astro,
    Page,
}

fn kind(path: &str) -> Option<Kind> {
    match path.rsplit_once('.')?.1 {
        "vue" => Some(Kind::Vue),
        "svelte" => Some(Kind::Svelte),
        "astro" => Some(Kind::Astro),
        "html" | "htm" => Some(Kind::Page),
        _ => None,
    }
}

type Span = (usize, usize);

#[derive(Debug, Default)]
struct Parts {
    code: Vec<Span>,
    /// The code in the markup.
    markup: Vec<Span>,
    has_tags: bool,
}

impl Parts {
    fn of(kind: Kind, text: &str) -> Self {
        let mut found = Parts::default();
        let mut at = 0;
        if kind == Kind::Astro {
            let start = text.len() - text.trim_start().len();
            let inside = text[start..].strip_prefix("---").map(|_| start + 3);
            if let Some((from, len)) =
                inside.and_then(|from| Some((from, text[from..].find("---")?)))
            {
                found.code.push((from, from + len));
                at = from + len + 3;
            }
        }
        let mut markup = at;
        while let Some((tag, after)) = next_tag(text, at, "script") {
            found.markup.extend(in_markup(kind, text, markup, tag));
            let head = &text[tag..after];
            let end = text[after..]
                .find("</script")
                .map_or(text.len(), |n| after + n);
            if is_code(head) {
                found.has_tags |= head.contains("sx\"") || head.contains("sx'");
                found.code.push((after, end));
            }
            at = end;
            markup = end;
        }
        found
            .markup
            .extend(in_markup(kind, text, markup, text.len()));
        // `on:click={() => socket.emit("paid")}` is code like any other.
        let calls = |(from, to): &Span| {
            let code = &text[*from..*to];
            let is_block = ["{#", "{:", "{@", "{/"]
                .iter()
                .any(|sign| code.starts_with(sign));
            !is_block
                && [".emit(", ".on(", ".once(", ".send("]
                    .iter()
                    .any(|c| code.contains(c))
        };
        let (code, markup) = found.markup.iter().partition(|span| calls(span));
        found.markup = markup;
        found.code.extend::<Vec<Span>>(code);
        found.code.sort_unstable();
        found
    }
}

/// Where the next tag of this name begins and where its head ends.
fn next_tag(text: &str, from: usize, name: &str) -> Option<Span> {
    let mut at = from;
    loop {
        let start = at + text[at..].find('<')?;
        at = start + 1;
        let after = text[at..].strip_prefix(name);
        if !after.is_some_and(|rest| rest.starts_with([' ', '\n', '\t', '\r', '>'])) {
            continue;
        }
        let mut quote = None;
        for (n, c) in text[start..].char_indices() {
            match quote {
                Some(open) if c == open => quote = None,
                Some(_) => {}
                None if c == '"' || c == '\'' => quote = Some(c),
                None if c == '>' => return Some((start, start + n + 1)),
                None => {}
            }
        }
        return None;
    }
}

/// `<script type="application/json">` holds data.
fn is_code(head: &str) -> bool {
    match head.split_once("type=") {
        Some((_, kind)) => {
            let kind = kind.trim_start_matches(['"', '\'']);
            kind.contains("javascript") || kind.starts_with("module")
        }
        None => true,
    }
}

/// The code between `from` and `to` of the markup: what stands in braces, and in Vue the values
/// of `@click`, `:value` and `v-if`.
fn in_markup(kind: Kind, text: &str, from: usize, to: usize) -> Vec<Span> {
    let mut found = Vec::new();
    let bytes = text.as_bytes();
    let mut at = from;
    while at < to {
        match bytes[at] {
            b'{' if kind != Kind::Page => {
                let mut depth = 0_usize;
                let start = at;
                while at < to {
                    match bytes[at] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        _ => {}
                    }
                    at += 1;
                    if depth == 0 {
                        break;
                    }
                }
                found.push((start, at));
            }
            b'=' if matches!(kind, Kind::Vue | Kind::Page)
                && matches!(bytes.get(at + 1), Some(b'"' | b'\'')) =>
            {
                let quote = bytes[at + 1];
                let start = at + 2;
                let len = bytes[start.min(to)..to].iter().position(|b| *b == quote);
                let end = len.map_or(to, |len| start + len);
                let is_name_end = |c: char| c.is_whitespace() || c == '<';
                let name = text[from..at]
                    .rfind(is_name_end)
                    .map_or(from, |n| from + n + 1);
                let name = &text[name..at];
                // A page may also hold the markup of Vue or Alpine.
                if name.starts_with(['@', ':', '#'])
                    || ["v-", "x-", "on"].iter().any(|s| name.starts_with(s))
                {
                    found.push((start, end));
                }
                at = end + 1;
            }
            _ => at += 1,
        }
    }
    found
}

/// The text with nothing but these parts, on the same lines.
fn only(text: &str, parts: &[Span]) -> String {
    let mut found = String::with_capacity(text.len());
    let mut at = 0;
    let blank = |text: &str| -> String {
        let all = text.chars();
        all.map(|c| if c == '\n' { '\n' } else { ' ' }).collect()
    };
    for (from, to) in parts {
        found += &blank(&text[at..*from]);
        // One statement each, also when two stand on one line.
        found += ";";
        found += &text[*from..*to];
        found += ";";
        at = *to;
    }
    found += &blank(&text[at..]);
    found
}
