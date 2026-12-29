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
            r"\b(?:function\*?|def|fn|func|fun|class|const|let|var|val|macro_rules!)\s+(?:\([^)]*\)\s*)?(?:\w+\.)?{escaped}\b|\bexports\.{escaped}\s*="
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

impl Suppliers<'_> {
    /// Whether a file gives a name that is written like a constant or a setting another value later,
    /// or one of its fields.
    pub fn is_moved(&self, name: &str) -> bool {
        use super::super::origin::{is_a_setting, is_loud};
        if !is_loud(name) && !is_a_setting(name) {
            return false;
        }
        let own = regex::escape(name);
        // `STATE.path = x`, `STATE['a'].b ||= x`
        let field = format!(
            r"\b{own}\s*(?:\??\.\s*[\w$]+|\[[^\]\n]*\])+\s*(?:\|\||\?\?|&&|\+)?=(?:[^=>~]|$)"
        );
        let filled = format!(
            r"\b{own}\s*(?:\.\s*[\w$]+)*\.\s*(?:push|unshift|splice|set|add|append|extend|update|insert|fill)\s*\(|\b(?:assign|merge|extend|defaults|defineProperty|setattr|set)\s*\(\s*{own}\b"
        );
        let again = format!(r"\b(?:let|var)\s+{own}\b");
        let global = format!(r"\bglobal\s[^\n]*\b{own}\b");
        let looks = [field, filled, again, global].map(|look| Regex::new(&look));
        let [Ok(field), Ok(filled), Ok(again), Ok(global)] = looks else {
            return true;
        };
        let mut files = self.repos.iter().flat_map(|repo| repo.code.files.iter());
        files.any(|(path, text)| {
            const SCRIPTS: &[&str] = &["ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts", "vue"];
            let end = path.rsplit('.').next().unwrap_or_default();
            if !runs(path) || super::super::proof::is_data(path) || !has_word(text, name) {
                return false;
            }
            let bare = &Source::of(path, text).bare;
            [&field, &filled].iter().any(|look| look.is_match(bare))
                || SCRIPTS.contains(&end) && again.is_match(bare)
                || end == "py" && global.is_match(bare)
        })
    }

    /// Whether the code gives a setting such as `process.env.FILE_PATH` a value by itself.
    pub fn is_filled(&self, value: &str) -> bool {
        const ALL: &[&str] = &["process.env", "import.meta.env", "os.environ"];
        let Some(env) = ALL.iter().find(|env| value.starts_with(*env)) else {
            return false;
        };
        let name = regex::escape(value[env.len()..].trim_start_matches('.'));
        let env = regex::escape(env);
        let look = format!(
            r#"\b{env}\s*(?:\.\s*{name}\b|\[\s*["'`]{name}["'`]\s*\]|\[\s*[^"'`\]\s][^\]]*\])?\s*(?:\|\||\?\?|\+)?=(?:[^=]|$)|\b(?:assign|merge|extend)\s*\(\s*{env}\b|\b{env}\.(?:update|setdefault)\s*\(|\bputenv\s*\("#
        );
        let Ok(look) = Regex::new(&look) else {
            return true;
        };
        let mut files = self.repos.iter().flat_map(|repo| repo.code.files.iter());
        files.any(|(path, text)| {
            let own = text.contains("env") && runs(path) && !super::super::proof::is_data(path);
            own && look.is_match(&Source::of(path, text).code)
        })
    }

    /// Whether the function `name` stands behind 'use server', at the top of its file or of its
    /// body: the browser calls it like an address.
    pub fn is_an_action(&self, name: &str) -> bool {
        let is_said = |code: &str| {
            let code = code.trim_start().trim_start_matches('{').trim_start();
            code.starts_with("'use server'") || code.starts_with("\"use server\"")
        };
        self.repos.iter().any(|repo| {
            let files = repo.code.files.iter();
            let mut files = files.filter(|(path, text)| runs(path) && text.contains("use server"));
            files.any(|(path, text)| {
                let source = Source::of(path, text);
                let own = source.functions.iter();
                let mut own = own.filter(|f| f.name.as_deref() == Some(name));
                own.any(|f| {
                    let from = source.bare[f.head.end..].find('{');
                    let body = from.map_or("", |from| &source.code[f.head.end + from..]);
                    is_said(&source.code) || is_said(body)
                })
            })
        })
    }
}

/// Languages that write the type of what comes back before the name of a function.
fn has_types_first(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let ends = [
        ".java", ".cs", ".kt", ".kts", ".scala", ".dart", ".cpp", ".cc", ".c", ".h",
    ];
    ends.iter().any(|end| path.ends_with(end))
}

/// Whether what follows and stands before a name makes it the head of a function in a language that
/// names the type first: `public void removeFile(String path) {`, also without a body.
fn is_a_typed_head(before: &str, after: &str) -> bool {
    const RUNS: &[&str] = &[
        "return", "new", "await", "throw", "else", "yield", "in", "case", "do", "assert", "is",
        "as",
    ];
    let before = before
        .rsplit([';', '{', '}'])
        .next()
        .unwrap_or(before)
        .trim();
    // `@Override public void`, `Map<String, File>`, `fun`
    let is_type = |c: char| c.is_alphanumeric() || "_@<>[],.? ()\"".contains(c);
    let mut words = super::super::source::words(before);
    let is_typed = !before.is_empty()
        && !before.ends_with(['.', '(', ','])
        && before.chars().all(is_type)
        && !words.any(|word| RUNS.contains(&word));
    let Some(end) = after.find(')').filter(|_| after.starts_with('(')) else {
        return false;
    };
    let params = super::super::source::parts(&after[1..end]);
    let are_typed = params.iter().all(|part| {
        let part = part.trim();
        part.is_empty() || part.contains(':') || part.split_whitespace().count() > 1
    });
    is_typed && are_typed
}

/// Whether the name at `at` stands for the function itself and is no call: `{ wipe: removeFile }`,
/// `register(removeFile)`.
fn is_handed_on(source: &Source, at: usize, name: &str) -> bool {
    let before = source.bare[..at].trim_end();
    let after = source.bare[at + name.len()..].trim_start();
    let statement = source.bare[source.statement(at)].trim_start();
    // `export { removeFile }` gives it to files that use it by its name, and `{ wipe: removeFile }`
    // does not.
    let is_out = !before.ends_with(':')
        && [
            "module.exports",
            "exports",
            "export {",
            "export default",
            "import",
        ]
        .iter()
        .any(|word| statement.starts_with(word))
        || statement.contains("require(");
    let is_value = before.ends_with(['(', ',', ':', '[', '{', '?', '|', '&'])
        || before.ends_with("=>")
        || before.ends_with("return");
    let ends = after.is_empty() || after.starts_with([')', ',', ';', ']', '}', ':', '|', '?']);
    // Its text in quotes is no value.
    is_value && ends && !is_out && source.bare[at..].starts_with(name)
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
        let head = range.start + at;
        if has_types_first(path) && is_a_typed_head(&own[..at], &source.bare[head + name.len()..]) {
            return true;
        }
        // `abstract removeFile(path: string): void;`
        if is_head && has_word(&own[..at], "abstract") {
            return true;
        }
        let at = head;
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
            r"\b(?:function\*?|def|fn|func|fun|class|interface|type)\s+(?:\w+\.)?{escaped}\b|\b(?:const|let|var)\s+{escaped}\s*[:=]|^\s*(?:(?:export|default|public|private|protected|static|async|override)\s+)*{escaped}\s*(?:<[^>]*>)?\([^)]*\)\s*(?::\s*[^{{]+)?\{{|^\s*{escaped}\s*[:=]\s*(?:async\s*)?(?:\(|function)"
        ));
        let calls = Regex::new(&format!(r"\b{escaped}\s*(?:<[^>()]*>)?\??\.?\("));
        let (Ok(defines), Ok(calls)) = (defines, calls) else {
            return Err(NoSearch("the name can't be searched for".to_string()));
        };
        let mut last: Option<(String, Source)> = None;
        self.lines_with(
            name,
            &BTreeSet::new(),
            &BTreeSet::new(),
            |path, line, written| {
                if defines.is_match(written) || self.is_a_method(path, line, name) {
                    return;
                }
                if last.as_ref().is_none_or(|(known, _)| known != path) {
                    let text = self.code.text_of(path).unwrap_or_default();
                    last = Some((path.to_string(), Source::of(path, text)));
                }
                let Some((_, source)) = &last else {
                    return;
                };
                let range = source.line_range(line);
                for at in words_at(&source.code[range.clone()], name) {
                    let at = range.start + at;
                    let mut place = Place::at(self.code.in_room(path), line);
                    let is_call = calls
                        .find(&source.code[at..])
                        .is_some_and(|hit| hit.start() == 0);
                    place.supplies = is_call;
                    place.hands_on = !is_call && is_handed_on(source, at, name);
                    place.put(found);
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
        // `import * as paths from './paths'` and `paths[kind](...)` may call it too.
        let whole = Regex::new(
            r#"\bimport\s+\*\s+as\s+([A-Za-z_$][\w$]*)\s+from\s+["']([^"'\n]+)["']|\b([A-Za-z_$][\w$]*)\s*=\s*(?:await\s+)?(?:require|import)\(\s*["']([^"'\n]+)["']"#,
        )
        .ok();
        let files = || self.code.files.iter().filter(|(path, _)| runs(path));
        let homes: BTreeSet<&str> = files()
            .filter(|(path, text)| {
                let source = Source::of(path, text);
                has_word(text, name)
                    && source
                        .functions
                        .iter()
                        .any(|f| f.name.as_deref() == Some(name))
            })
            .map(|(path, _)| stem(path))
            .collect();
        for (path, text) in files() {
            for hit in whole.iter().flat_map(|find| find.captures_iter(text)) {
                let (Some(own), Some(from)) =
                    (hit.get(1).or(hit.get(3)), hit.get(2).or(hit.get(4)))
                else {
                    continue;
                };
                if homes.contains(stem(from.as_str())) {
                    self.picked_by_a_name(path, text, own.as_str(), found);
                }
            }
        }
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

    /// Where a file picks something out of `object` by a name that the code does not show.
    fn picked_by_a_name(&self, path: &str, text: &str, object: &str, found: &mut BTreeSet<Place>) {
        let source = Source::of(path, text);
        for at in words_at(&source.bare, object) {
            let after = source.code[at + object.len()..].trim_start();
            let after = after.strip_prefix("?.").unwrap_or(after);
            let inside = after.strip_prefix('[').map(str::trim_start);
            if inside.is_some_and(|inside| !inside.starts_with(['"', '\''])) {
                let mut place = Place::at(self.code.in_room(path), source.line(at));
                place.hands_on = true;
                place.supplies = false;
                place.put(found);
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
                let new = Place::at(self.code.in_room(path), line);
                if !found.iter().any(|p| p.path == new.path && p.line == line) {
                    found.insert(new);
                }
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
