//! Who calls a function, and where it is defined.

use std::collections::BTreeSet;

use regex::Regex;

use super::super::source::Source;
use super::{has_word, import_lines, runs, types, words_at, NoSearch, Place, Repo, Suppliers};
use crate::name_links;

/// A place that says what a name does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// The path in the agent's room.
    pub path: String,
    /// Its lines, from the one with the name.
    pub from: usize,
    pub to: usize,
    /// The other name, when the place only gives something else this name.
    pub stands_for: Option<String>,
}

impl Suppliers<'_> {
    /// Every place that defines the function `name`, or hands something out under this name.
    pub fn definitions(&self, name: &str) -> Vec<Definition> {
        let escaped = regex::escape(name);
        let defines = Regex::new(&format!(
            r"\b(?:function\*?|def|fn|func|class|const|let|var|val|macro_rules!)\s+(?:\([^)]*\)\s*)?(?:\w+\.)?{escaped}\b|\bexports\.{escaped}\s*="
        ));
        let renames = Regex::new(&format!(r"([\w$]+)\s+as\s+{escaped}\b"));
        let (Ok(defines), Ok(renames)) = (defines, renames) else {
            return Vec::new();
        };
        let mut found: Vec<Definition> = Vec::new();
        for repo in &self.repos {
            let files = repo.code.files.iter();
            for (path, text) in files.filter(|(path, text)| runs(path) && has_word(text, name)) {
                let source = Source::of(path, text);
                let mut add = |at: usize, end: usize, stands_for: Option<String>| {
                    let new = Definition {
                        path: repo.code.in_room(path),
                        from: source.line(at),
                        to: source.line(end),
                        stands_for,
                    };
                    let same = |d: &Definition| d.path == new.path && d.from == new.from;
                    match found.iter_mut().find(|d| same(d)) {
                        Some(known) => known.to = known.to.max(new.to),
                        None => found.push(new),
                    }
                };
                for hit in defines.find_iter(&source.bare) {
                    // The body of a function starts behind its name.
                    let own = source.functions.iter().filter(|f| {
                        f.name.as_deref() == Some(name) && f.range.start >= hit.start()
                    });
                    let body = own.min_by_key(|f| f.range.start).map(|f| f.range.end);
                    let end = body.unwrap_or_else(|| source.statement(hit.end() - 1).end);
                    add(hit.end() - 1, end, None);
                }
                for f in source.functions.iter() {
                    if f.name.as_deref() != Some(name) {
                        continue;
                    }
                    let before = &source.bare[..f.range.start];
                    let at = before.rfind(name).unwrap_or(f.range.start);
                    add(at, f.range.end, None);
                }
                for hit in renames.captures_iter(&source.bare) {
                    let at = hit.get(0).map_or(0, |hit| hit.end() - 1);
                    // `import * as log` and `import { a as log }` name what this file uses.
                    let first = source.bare[source.statement(at)].trim_start();
                    if !first.starts_with("import") && !first.starts_with("from") {
                        add(at, at, Some(hit[1].to_string()));
                    }
                }
            }
        }
        found
    }
}

impl Repo<'_> {
    /// Whether the line has the head of a method in a class, with its parameters on lines of their
    /// own.
    fn is_a_method(&self, path: &str, line: usize, name: &str) -> bool {
        const BEFORE: &[&str] = &[
            "public",
            "private",
            "protected",
            "static",
            "async",
            "override",
            "abstract",
            "get",
            "set",
        ];
        let Some(text) = self.code.text_of(path) else {
            return false;
        };
        let source = Source::of(path, text);
        let range = source.line_range(line);
        let own = &source.bare[range.clone()];
        let Some(at) = words_at(own, name).next() else {
            return false;
        };
        let is_head = own[..at].split_whitespace().all(|w| BEFORE.contains(&w));
        let at = range.start + at;
        let is_function = source.functions.iter().any(|f| {
            f.name.as_deref() == Some(name)
                && f.range.start >= at + name.len()
                && source.bare[at + name.len()..f.range.start]
                    .trim()
                    .is_empty()
        });
        let of_class = source.block(at).is_some_and(|block| {
            let head = source.bare[..block.open].rsplit(['{', '}', ';']).next();
            head.is_some_and(|head| has_word(head, "class"))
        });
        is_head && is_function && of_class
    }

    /// Who calls the function `name`, or hands it on.
    pub(super) fn calls(&self, name: &str, found: &mut BTreeSet<Place>) -> Result<(), NoSearch> {
        let escaped = regex::escape(name);
        let defines = Regex::new(&format!(
            r"\b(?:function\*?|def|fn|func|class|interface|type)\s+(?:\w+\.)?{escaped}\b|\b(?:const|let|var)\s+{escaped}\s*[:=]|^\s*(?:(?:export|default|public|private|protected|static|async|override)\s+)*{escaped}\s*(?:<[^>]*>)?\([^)]*\)\s*(?::\s*[^{{]+)?\{{|^\s*{escaped}\s*[:=]\s*(?:async\s*)?(?:\(|function)"
        ));
        let calls = Regex::new(&format!(r"\b{escaped}\s*(?:<[^>()]*>)?\??\.?\("));
        let (Ok(defines), Ok(calls)) = (defines, calls) else {
            return Err(NoSearch("the name can't be searched for".to_string()));
        };
        self.lines_with(
            name,
            &BTreeSet::new(),
            &BTreeSet::new(),
            |path, line, written| {
                if !defines.is_match(written) && !self.is_a_method(path, line, name) {
                    found.insert(Place {
                        path: self.code.in_room(path),
                        line,
                        supplies: calls.is_match(written),
                    });
                }
            },
        )?;
        self.under_other_names(name, found);
        Ok(())
    }

    /// The uses of a function that a file brings in, hands out or keeps under another name.
    fn under_other_names(&self, name: &str, found: &mut BTreeSet<Place>) {
        let escaped = regex::escape(name);
        let renames = [
            // `import { a as b }`, `export { a as b }`, `from x import a as b`
            format!(r"\b{escaped}\s+as\s+([A-Za-z_$][\w$]*)"),
            // `const { a: b } = require(...)`, `const b = a;`
            format!(r"\b{escaped}\s*:\s*([A-Za-z_$][\w$]*)[^}}=;]*\}}\s*=[^=]"),
            format!(
                r"([A-Za-z_$][\w$]*)\s*(?::\s*[\w.<>]+\s*)?=\s*(?:[\w$]+\.)*{escaped}\s*(?:;|,|\n|$)"
            ),
        ];
        let renames: Vec<Regex> = renames.iter().filter_map(|r| Regex::new(r).ok()).collect();
        let default = Regex::new(&format!(
            r"\bexport\s+default\s+(?:async\s+)?(?:function\s+)?{escaped}\b"
        ))
        .ok();
        let brings =
            Regex::new(r#"\bimport\s+([A-Za-z_$][\w$]*)[^'"\n]*?from\s+["']([^"'\n]+)["']"#).ok();
        let files = || self.code.files.iter().filter(|(path, _)| runs(path));
        let mut everywhere = BTreeSet::new();
        let mut by_default = BTreeSet::new();
        for (path, text) in files() {
            if !has_word(text, name) {
                continue;
            }
            if default.as_ref().is_some_and(|d| d.is_match(text)) {
                by_default.insert(stem(path));
            }
            for hit in renames.iter().flat_map(|find| find.captures_iter(text)) {
                let start = hit.get(0).map_or(0, |hit| hit.start());
                let line = text[..start].rsplit('\n').next().unwrap_or_default();
                let statement = text[..start].rsplit(';').next().unwrap_or_default();
                let is_handed_out =
                    line.contains("export") || statement.trim_start().starts_with("export");
                if is_handed_out {
                    everywhere.insert(hit[1].to_string());
                } else {
                    self.uses_of(path, text, &hit[1], found);
                }
            }
        }
        for (path, text) in files() {
            for other in &everywhere {
                self.uses_of(path, text, other, found);
            }
            for hit in brings.iter().flat_map(|find| find.captures_iter(text)) {
                if &hit[1] != name && by_default.contains(stem(&hit[2])) {
                    self.uses_of(path, text, &hit[1], found);
                }
            }
        }
    }

    /// Every use of `word` in one file, without its imports and comments.
    fn uses_of(&self, path: &str, text: &str, word: &str, found: &mut BTreeSet<Place>) {
        let lines = name_links::Lines::of(text);
        let imports = import_lines(text, &lines);
        let types = types::of(path, text);
        for at in words_at(text, word).filter(|at| !types::hold(&types, *at)) {
            let line = lines.line(at);
            if !imports.contains(&line) && !name_links::is_comment(lines.text(text, line)) {
                found.insert(Place {
                    path: self.code.in_room(path),
                    line,
                    supplies: false,
                });
            }
        }
    }
}

/// `paths` for `src/lib/paths.ts`, `./paths` and `src/paths/index.ts`.
fn stem(path: &str) -> &str {
    let mut parts = path.rsplit('/').filter(|part| !part.is_empty());
    let own = |part: &'_ str| part.split('.').next().unwrap_or_default().len();
    let file = parts.next().unwrap_or_default();
    match &file[..own(file)] {
        "index" | "" => parts.next().unwrap_or_default(),
        name => name,
    }
}
