//! The code inside a page or a component: `.vue`, `.svelte`, `.astro` and `.html`. What is no code
//! becomes blanks, so every line keeps its number.

use std::ops::Range;

use crate::client_server::syntax::is_ecma;
use crate::client_server::Place;
use crate::model_calls::skipped;
use crate::stored_ends::form::StoredEnds;

/// Added to the name of a page while its code is read.
const AS_CODE: &str = ".page.ts";
/// Words of the browser's stores.
const OF_STORES: &[&str] = &["Storage", "cookie", "Cookie"];

/// The code of every page, under a name that is read as TypeScript.
pub(super) fn of_pages(files: &[(String, String)]) -> Vec<(String, String)> {
    let pages = files.iter().filter(|(path, _)| !skipped(path));
    pages
        .filter_map(|(path, source)| Some((format!("{path}{AS_CODE}"), code_of(path, source)?)))
        .collect()
}

/// Whether the reader of the code needs a file. The settings of a workspace say where the packages
/// of the repository are.
pub(super) fn is_for_code(path: &str) -> bool {
    is_ecma(path)
        || [".json", ".jsonc", ".yaml", ".yml"]
            .iter()
            .any(|end| path.ends_with(end))
}

/// Give the places in pages their own names again.
pub(super) fn name_pages(ends: &mut StoredEnds) {
    let own = |place: &mut Place| {
        if let Some(name) = place.file.strip_suffix(AS_CODE) {
            place.file = name.to_string();
        }
    };
    for one in &mut ends.uses {
        own(&mut one.place);
        one.named.iter_mut().for_each(own);
        if let Some((file, _)) = &mut one.within {
            if let Some(name) = file.strip_suffix(AS_CODE) {
                *file = name.to_string();
            }
        }
        for field in one.inside.fields.values_mut() {
            own(&mut field.place);
        }
    }
    ends.mentions.values_mut().for_each(own);
    for one in &mut ends.not_counted {
        own(&mut one.place);
    }
}

/// The code of a page, with blanks for the rest. `None` for a file that is no page, or one
/// without code.
fn code_of(path: &str, source: &str) -> Option<String> {
    let parts = parts(path, source)?;
    let mut code = blanks(source);
    let end_before = |code: &mut Vec<u8>, at: usize| {
        if code.get(at).is_some_and(|byte| *byte == b' ') {
            code[at] = b';';
        }
    };
    for part in &parts {
        code[part.code.clone()].copy_from_slice(&source.as_bytes()[part.code.clone()]);
        let around = (part.code.start.checked_sub(1), part.code.end);
        // An expression stands by itself: `on:click={save}` becomes `;(save);`.
        if let (Form::Expression, (Some(before), after)) = (part.form, around) {
            code[before] = b'(';
            code[after] = b')';
            if let Some(at) = before.checked_sub(1) {
                end_before(&mut code, at);
            }
            end_before(&mut code, after + 1);
        }
        if let (Form::Statement, (Some(before), after)) = (part.form, around) {
            code[before] = b';';
            code[after] = b';';
        }
    }
    String::from_utf8(code).ok()
}

/// What of a page is no code, with blanks for the code. `None` for another file.
pub(in crate::stored_ends) fn beside_code(path: &str, source: &str) -> Option<String> {
    let parts = parts(path, source)?;
    let mut rest = source.as_bytes().to_vec();
    let blanks = blanks(source);
    for Part { code, .. } in parts {
        rest[code.clone()].copy_from_slice(&blanks[code]);
    }
    String::from_utf8(rest).ok()
}

/// As many blanks as the text has bytes, on the same lines.
fn blanks(source: &str) -> Vec<u8> {
    let bytes = source.bytes();
    bytes
        .map(|byte| if byte == b'\n' { byte } else { b' ' })
        .collect()
}

/// A part of a page that is code.
struct Part {
    code: Range<usize>,
    form: Form,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Script,
    /// `{save(text)}`, `:value="text"`.
    Expression,
    /// `@click="save(text); close()"`.
    Statement,
}

/// Where the code of a page stands.
fn parts(path: &str, source: &str) -> Option<Vec<Part>> {
    let ending = path.rsplit('.').next()?.to_ascii_lowercase();
    // Most pages of a server have no store. Their code is often made by the server as well.
    let is_page = matches!(ending.as_str(), "html" | "htm")
        && OF_STORES.iter().any(|word| source.contains(word));
    if !is_page && !matches!(ending.as_str(), "vue" | "svelte" | "astro") {
        return None;
    }
    let script = |code| Part {
        code,
        form: Form::Script,
    };
    let mut parts = Vec::new();
    // Where neither a script nor a style stands.
    let mut between: Vec<Range<usize>> = Vec::new();
    let mut from = 0;
    if ending == "astro" {
        let start = source.len() - source.trim_start().len();
        if let Some(inner) = source[start..].strip_prefix("---") {
            let end = inner.find("\n---")?;
            parts.push(script(start + 3..start + 3 + end));
            from = start + 3 + end;
        }
    }
    let next = |from: usize| {
        let script = find(source, "<script", from).map(|at| (at, "</script"));
        let style = find(source, "<style", from).map(|at| (at, "</style"));
        script.into_iter().chain(style).min()
    };
    while let Some((at, end_tag)) = next(from) {
        let Some(open) = source[at..].find('>') else {
            break;
        };
        let tag = &source[at..at + open];
        let start = at + open + 1;
        let end = match tag.ends_with('/') {
            true => start,
            false => find(source, end_tag, start).unwrap_or(source.len()),
        };
        let is_code = !tag.contains("json") && !tag.contains("text/template");
        if is_code && end_tag == "</script" && start < end {
            parts.push(script(start..end));
        }
        between.push(from..at);
        from = end;
    }
    between.push(from..source.len());
    for range in between {
        match ending.as_str() {
            "svelte" => in_braces(source, range, &mut parts),
            "vue" => in_attributes(source, range, &mut parts),
            _ => {}
        }
    }
    (!parts.is_empty()).then_some(parts)
}

/// Whether an expression of a page may use a store, or call something that does.
fn does_something(code: &str) -> bool {
    code.contains('(') || OF_STORES.iter().any(|word| code.contains(word))
}

/// `on:click={() => save(text)}` and `{shown(text)}`. A block such as `{#if ..}` asks, and what it
/// asks is no use of a key that the page has nowhere else.
fn in_braces(source: &str, range: Range<usize>, parts: &mut Vec<Part>) {
    let mut from = range.start;
    while let Some(at) = source[from..range.end].find('{').map(|at| from + at) {
        let Some(end) = end_of_braces(source, at, range.end) else {
            return;
        };
        from = end + 1;
        let code = &source[at + 1..end];
        let is_block = code.trim_start().starts_with(['#', ':', '/', '@']);
        if !is_block && !code.trim_start().starts_with("...") && does_something(code) {
            parts.push(Part {
                code: at + 1..end,
                form: Form::Expression,
            });
        }
    }
}

/// The `}` that belongs to the `{` at `start`. A brace in a text is none.
fn end_of_braces(source: &str, start: usize, end: usize) -> Option<usize> {
    let mut depth = 0;
    let mut quote = None;
    let mut is_escaped = false;
    for (at, sign) in source[start..end].char_indices() {
        if std::mem::take(&mut is_escaped) {
            continue;
        }
        match (quote, sign) {
            (Some(_), '\\') => is_escaped = true,
            // A template has braces of its own, each with its end.
            (Some(open), _) if open == sign => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(sign),
            (None, '{') => depth += 1,
            (None, '}') => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + at);
                }
            }
            _ => {}
        }
    }
    None
}

/// `@click="save(text)"`, `:value="shown(text)"` and `{{ shown(text) }}`.
fn in_attributes(source: &str, range: Range<usize>, parts: &mut Vec<Part>) {
    let text = &source[range.clone()];
    for (at, _) in text.match_indices("=\"") {
        let before = &text[..at];
        let name = before
            .rfind(char::is_whitespace)
            .map_or(before, |at| &before[at + 1..]);
        let form = match name {
            name if name.starts_with('@') || name.starts_with("v-on:") => Form::Statement,
            name if name.starts_with([':', '#']) || name.starts_with("v-") => Form::Expression,
            _ => continue,
        };
        let start = at + 2;
        let Some(end) = text[start..].find('"').map(|end| start + end) else {
            return;
        };
        let code = &text[start..end];
        // `&quot;` stands for a sign of the code.
        if does_something(code) && !code.contains("&quot;") && !code.contains("&amp;") {
            parts.push(Part {
                code: range.start + start..range.start + end,
                form,
            });
        }
    }
    for (at, _) in text.match_indices("{{") {
        let start = at + 2;
        let Some(end) = text[start..].find("}}").map(|end| start + end) else {
            return;
        };
        if does_something(&text[start..end]) {
            parts.push(Part {
                code: range.start + start..range.start + end,
                form: Form::Expression,
            });
        }
    }
}

/// The first place from `from` on where a tag starts, in small or capital letters.
fn find(source: &str, tag: &str, from: usize) -> Option<usize> {
    let rest = source.get(from..)?;
    let mut starts = rest.match_indices('<').map(|(at, _)| at);
    let is_tag = |at: &usize| {
        let there = rest.as_bytes().get(*at..*at + tag.len());
        there.is_some_and(|there| there.eq_ignore_ascii_case(tag.as_bytes()))
    };
    starts.find(is_tag).map(|at| from + at)
}
