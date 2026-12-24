//! The way a request takes through code: from some lines to the definitions of what they name, and
//! from there on, across the files that import each other.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::RangeInclusive;
use std::sync::LazyLock;

use regex::Regex;

use super::signs::{holds_no_running_code, is_comment};
use crate::app_server::review::RepoCode;

#[allow(clippy::expect_used)]
fn constant(pattern: &str) -> Regex {
    // The patterns are constants, held by the tests.
    Regex::new(pattern).expect("a pattern of this file")
}

static QUOTED: LazyLock<Regex> = LazyLock::new(|| constant(r#"'[^']*'|"[^"]*""#));
/// A class named in a setting: `'app.middleware.Shape'`.
static NAMED_IN_TEXT: LazyLock<Regex> =
    LazyLock::new(|| constant(r#"['"]([A-Za-z_][\w.]*)\.([A-Za-z_]\w*)['"]"#));

static SCRIPT_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    constant(r#"(?:\bfrom|\bimport|\brequire\s*\(|\bimport\s*\()\s*['"]([^'"]+)['"]"#)
});
/// `import './setup'`: the file is run and gives no name.
static RUN_ONLY: LazyLock<Regex> =
    LazyLock::new(|| constant(r#"^\s*(?:import|require\s*\()\s*['"]([^'"]+)['"]"#));
static PYTHON_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    constant(r"^\s*(?:from\s+([.\w]+)\s+import\s+([\w\s,()]+)|import\s+([.\w]+))")
});

/// `const x`, `class X`, `func (s *S) X`.
static DECLARED: LazyLock<Regex> = LazyLock::new(|| {
    constant(
        r"\b(?:function\*?|const|let|var|val|def|class|func|fn|fun|interface|struct|record|object|enum)\s+(?:\([^)]*\)\s*)?([A-Za-z_$][\w$]*)",
    )
});
static TAKEN_APART: LazyLock<Regex> =
    LazyLock::new(|| constant(r"\b(?:const|let|var)\s*\{([^}]*)\}"));
static ASSIGNED: LazyLock<Regex> =
    LazyLock::new(|| constant(r"^\s*(?:this\.|self\.|(?:module\.)?exports\.)?([\w$]+)\s*=[^=>]"));
/// A method, with the braces or the modifiers that tell it from a call.
static METHOD: LazyLock<Regex> = LazyLock::new(|| {
    constant(
        r"^\s*(?:(?:public|private|async|static)\s+)*([\w$]+)\s*(?:<[^(]*>)?\([^;]*\{\s*$|^\s*(?:(?:public|private|protected|internal|static|override|async|final|virtual|suspend)\s+)+[\w<>\[\],.? ]*?\b([\w$]+)\s*\(|^\s*([\w$]+)\s*:\s*(?:async\b|function\b|\(|\w+\s*=>)",
    )
});
/// What sets a client or a server up from outside of its definition.
static SET_UP: LazyLock<Regex> = LazyLock::new(|| {
    constant(
        r"(?:^|[^\w$.])([\w$]+)\.(?:interceptors|defaults|use|register|include_router|add_middleware|middleware|useGlobal\w*)\b",
    )
});

/// How many places a way may have. Behind more of them nobody can say what the request meets.
pub(super) const MOST_PLACES: usize = 120;

/// Lines of a file, by its path in the room.
pub(super) type Lines = (String, RangeInclusive<usize>);

/// A place in the code: the number of the file and of the line, both from 0.
type At = (usize, usize);

/// Where everything in the code of a repository is defined, read once.
#[derive(Default)]
pub struct Index {
    defined: HashMap<String, Vec<(At, Reach)>>,
    set_up: HashMap<String, Vec<At>>,
    /// What a file hands out as a whole.
    handed_out: BTreeMap<usize, Vec<usize>>,
}

/// Who can see a definition.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Only its own file.
    Inside,
    Everybody,
}

impl Index {
    pub fn of(files: &[(String, String)]) -> Self {
        let mut index = Index::default();
        for (n, (path, text)) in files.iter().enumerate() {
            if holds_no_running_code(path) {
                continue;
            }
            for (at, line) in text.lines().enumerate() {
                if !is_comment(line) {
                    index.read(line, (n, at));
                }
            }
        }
        index
    }

    fn read(&mut self, line: &str, at: At) {
        let own = match line.starts_with(char::is_whitespace) {
            true => Reach::Inside,
            false => Reach::Everybody,
        };
        let mut found: Vec<(&str, Reach)> = Vec::new();
        for one in DECLARED.captures_iter(line).filter_map(|c| c.get(1)) {
            found.push((one.as_str(), own));
        }
        for all in TAKEN_APART.captures_iter(line).filter_map(|c| c.get(1)) {
            let names = all.as_str().split(|c: char| !is_of_a_word(c));
            found.extend(names.filter(|w| !w.is_empty()).map(|w| (w, own)));
        }
        if let Some(one) = ASSIGNED.captures(line).and_then(|c| c.get(1)) {
            found.push((one.as_str(), own));
        }
        if let Some(c) = METHOD.captures(line) {
            let name = c
                .get(1)
                .or(c.get(2))
                .or(c.get(3))
                .map_or("", |m| m.as_str());
            // One letter is a parameter more often than a method.
            let is_word = matches!(name, "if" | "for" | "while" | "switch" | "catch" | "return");
            if name.len() > 2 && !is_word {
                found.push((name, Reach::Everybody));
            }
        }
        for (name, reach) in found {
            let there = self.defined.entry(name.to_string()).or_default();
            match there.last_mut() {
                Some(last) if last.0 == at && reach == Reach::Everybody => last.1 = reach,
                Some(last) if last.0 == at => {}
                _ => there.push((at, reach)),
            }
        }
        for one in SET_UP.captures_iter(line).filter_map(|c| c.get(1)) {
            let there = self.set_up.entry(one.as_str().to_string()).or_default();
            if there.last() != Some(&at) {
                there.push(at);
            }
        }
        let start = line.trim_start();
        if start.starts_with("export default") || start.starts_with("module.exports") {
            self.handed_out.entry(at.0).or_default().push(at.1);
        }
    }
}

/// The places a request goes through.
#[derive(Debug, Default)]
pub(super) struct Way {
    pub places: Vec<Lines>,
    /// There are more than [`MOST_PLACES`].
    pub is_cut: bool,
}

impl Way {
    fn add(&mut self, new: impl IntoIterator<Item = Lines>) {
        for one in new {
            if self.places.contains(&one) {
                continue;
            }
            if self.places.len() == MOST_PLACES {
                self.is_cut = true;
                return;
            }
            self.places.push(one);
        }
    }
}

/// The way from `start`: its lines, the definitions of what they name, what those name, and the
/// lines that set one of them up (`http.interceptors`, `app.use`).
pub(super) fn way(side: &RepoCode, start: &Lines) -> Way {
    let mut found = Way::default();
    found.add([start.clone()]);
    found.add(headers(side, start));
    follow(side, found)
}

/// The lines these stand under, with the marks in front of them: the class of a method, which may
/// stand on another one or be put into something.
fn headers(side: &RepoCode, (path, lines): &Lines) -> Vec<Lines> {
    let mut files = side.files.iter();
    let Some(n) = files.position(|(own, _)| side.in_room(own) == *path) else {
        return Vec::new();
    };
    let text: Vec<&str> = side.files[n].1.lines().collect();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let Some(first) = lines.start().checked_sub(1).filter(|at| *at < text.len()) else {
        return Vec::new();
    };
    let mut own = indent(text[first]);
    let mut found = Vec::new();
    for at in (0..first).rev() {
        if own == 0 {
            break;
        }
        if !text[at].trim().is_empty() && indent(text[at]) < own {
            own = indent(text[at]);
            let (path, whole) = block(side, (n, at));
            found.push((path, *whole.start()..=at + 1));
        }
    }
    found
}

/// The way from a file that starts the server: all of it and everything it mounts, also what it
/// names only in a text or runs without a name.
pub(super) fn way_of_start(side: &RepoCode, path: &str) -> Way {
    let text = file(side, path).unwrap_or_default();
    let mut found = Way::default();
    found.add([(path.to_string(), 1..=text.lines().count().max(1))]);
    for one in imported(side, path, text) {
        found.add(handed_out(side, &one));
    }
    for line in text.lines() {
        if RUN_ONLY.is_match(line) && !line.contains(" from ") {
            for own in imported(side, path, line) {
                let lines = file(side, &own).map_or(1, |t| t.lines().count().max(1));
                found.add([(own, 1..=lines)]);
            }
        }
        for named in NAMED_IN_TEXT.captures_iter(line) {
            let module = format!("/{}.", named[1].replace('.', "/"));
            let there = side.index().defined.get(&named[2]).into_iter().flatten();
            let there =
                there.filter(|((n, _), _)| format!("/{}", side.files[*n].0).contains(&module));
            found.add(there.map(|(at, _)| block(side, *at)));
        }
    }
    follow(side, found)
}

fn follow(side: &RepoCode, mut found: Way) -> Way {
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut near: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut at = 0;
    while at < found.places.len() && !found.is_cut {
        let (path, lines) = found.places[at].clone();
        at += 1;
        let text = file(side, &path).unwrap_or_default();
        let near = near
            .entry(path.clone())
            .or_insert_with(|| seen_from(side, &path));
        for word in words_in(text, &lines) {
            if seen.insert((path.clone(), word.clone())) {
                found.add(definitions(side, &path, text, near, &word));
            }
        }
    }
    found
}

/// The words of code lines, without what stands in quotes.
fn words_in(text: &str, lines: &RangeInclusive<usize>) -> BTreeSet<String> {
    let own = text
        .lines()
        .skip(lines.start().saturating_sub(1))
        .take(lines.end().saturating_sub(*lines.start()) + 1)
        .filter(|line| !is_comment(line));
    let mut words = BTreeSet::new();
    for line in own {
        let plain = QUOTED.replace_all(line, " ");
        let all = plain.split(|c: char| !is_of_a_word(c));
        words.extend(all.filter(|w| !w.is_empty()).map(str::to_string));
    }
    words
}

fn is_of_a_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Where `word`, used in the file `path`, is defined and set up.
fn definitions(
    side: &RepoCode,
    path: &str,
    text: &str,
    near: &BTreeSet<String>,
    word: &str,
) -> Vec<Lines> {
    let index = side.index();
    let mut found = Vec::new();
    for (at, reach) in index.defined.get(word).into_iter().flatten() {
        let own = side.in_room(&side.files[at.0].0);
        if own == path || (*reach == Reach::Everybody && near.contains(&own)) {
            found.push(block(side, *at));
        }
    }
    let set_up = index.set_up.get(word).into_iter().flatten();
    found.extend(set_up.map(|at| block(side, *at)));
    // `import api from './client'` gives a name of its own to what the file hands out.
    for own in given_by(side, path, text, word) {
        found.extend(handed_out(side, &own));
    }
    found
}

/// What a file hands out as a whole.
fn handed_out(side: &RepoCode, path: &str) -> Vec<Lines> {
    let mut files = side.files.iter();
    let n = files.position(|(own, _)| side.in_room(own) == path);
    let lines = n.and_then(|n| Some((n, side.index().handed_out.get(&n)?)));
    lines.map_or_else(Vec::new, |(n, lines)| {
        lines.iter().map(|at| block(side, (n, *at))).collect()
    })
}

/// The lines of what is defined at a place: as far as they stand further in, or only close it, and
/// the marks in front (`@Module({ .. })`, `[JsonObject]`).
fn block(side: &RepoCode, (n, at): At) -> Lines {
    let (path, text) = &side.files[n];
    let lines: Vec<&str> = text.lines().collect();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let own = indent(lines[at]);
    let closes = |line: &str| {
        indent(line) == own && line.trim_start().starts_with(['}', ')', ']', '>', '{'])
    };
    let mut end = at;
    for (n, line) in lines.iter().enumerate().skip(at + 1) {
        if line.trim().is_empty() {
            continue;
        }
        if indent(line) <= own && !closes(line) {
            break;
        }
        end = n;
    }
    let mut from = at;
    for n in (0..at).rev() {
        let line = lines[n];
        let is_mark = indent(line) == own && line.trim_start().starts_with(['@', '[', '#']);
        if is_mark {
            from = n;
        } else if line.trim().is_empty() || (indent(line) <= own && !closes(line)) {
            break;
        }
    }
    (side.in_room(path), from + 1..=end + 1)
}

/// The files that `path` takes `word` from as a whole (`import word from`, `word = require`).
fn given_by(side: &RepoCode, path: &str, text: &str, word: &str) -> Vec<String> {
    let names_it = |line: &&str| line.split(|c: char| !is_of_a_word(c)).any(|w| w == word);
    let lines: Vec<&str> = text
        .lines()
        .filter(names_it)
        .filter(|l| is_import(l))
        .collect();
    imported(side, path, &lines.join("\n"))
}

/// The files whose definitions a file can use: what it imports, and in a language whose imports
/// are not read every file of the same kind.
fn seen_from(side: &RepoCode, path: &str) -> BTreeSet<String> {
    let kind = |path: &str| {
        path.rsplit_once('.')
            .map_or(String::new(), |(_, k)| k.to_string())
    };
    let own = kind(path);
    if reads_imports(path) {
        return files_from(side, path, 2);
    }
    let files = side.files.iter().map(|(p, _)| p);
    files
        .filter(|p| kind(p) == own)
        .map(|p| side.in_room(p))
        .collect()
}

/// Whether the imports of such a file are followed.
pub(super) fn reads_imports(path: &str) -> bool {
    let kind = path.rsplit_once('.').map_or("", |(_, kind)| kind);
    [
        "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "vue", "svelte", "py",
    ]
    .contains(&kind)
}

/// A file and what it imports, `depth` imports on.
pub(super) fn files_from(side: &RepoCode, path: &str, depth: usize) -> BTreeSet<String> {
    let mut found = BTreeSet::from([path.to_string()]);
    let mut open = vec![path.to_string()];
    for _ in 0..depth {
        let mut next = Vec::new();
        for path in open.drain(..) {
            let text = file(side, &path).unwrap_or_default();
            let more = imported(side, &path, text).into_iter();
            next.extend(more.filter(|p| found.insert(p.clone())));
        }
        open = next;
    }
    found
}

/// The text of a file by its path in the room.
pub(super) fn file<'a>(side: &'a RepoCode, path: &str) -> Option<&'a str> {
    let mut files = side.files.iter();
    let found = files.find(|(own, _)| side.in_room(own) == path);
    found.map(|(_, text)| text.as_str())
}

pub(super) fn is_import(line: &str) -> bool {
    let start = line.trim_start();
    (start.starts_with("import ") || start.starts_with("import{"))
        || PYTHON_IMPORT.is_match(line)
        || start.starts_with("} from ")
        || (start.starts_with("export ") && start.contains(" from "))
        || (SCRIPT_IMPORT.is_match(line) && line.contains("require"))
}

/// The files of the repository that a file imports, by their paths in the room.
fn imported(side: &RepoCode, path: &str, text: &str) -> Vec<String> {
    let mut wanted: Vec<String> = Vec::new();
    let inside = path.strip_prefix(&side.folder).unwrap_or(path);
    let folder: Vec<&str> = inside.trim_start_matches('/').split('/').collect();
    let folder = &folder[..folder.len() - 1];
    let mut want = |up: Option<usize>, rest: &str| {
        let Some(up) = up else {
            return wanted.push(format!("/{rest}"));
        };
        let kept = &folder[..folder.len().saturating_sub(up)];
        let whole: Vec<&str> = kept
            .iter()
            .copied()
            .chain([rest])
            .filter(|p| !p.is_empty())
            .collect();
        wanted.push(format!("={}", whole.join("/")));
    };
    for found in SCRIPT_IMPORT.captures_iter(text) {
        let from = &found[1];
        if from.starts_with('.') {
            let up = from.split('/').filter(|p| *p == "..").count();
            let rest: Vec<&str> = from
                .split('/')
                .filter(|p| !matches!(*p, "." | ".."))
                .collect();
            want(Some(up), &rest.join("/"));
        } else if from.contains('/') {
            // `@/lib/http`, `src/http`: the end of a path in the repository.
            let rest = from.split_once('/').map_or(from, |(_, rest)| rest);
            want(None, rest);
        }
    }
    for found in text.lines().filter_map(|line| PYTHON_IMPORT.captures(line)) {
        let from = found.get(1).or(found.get(3)).map_or("", |m| m.as_str());
        let dots = from.chars().take_while(|c| *c == '.').count();
        let module = from[dots..].replace('.', "/");
        let up = dots.checked_sub(1);
        want(up, &module);
        let names = found.get(2).map_or("", |m| m.as_str());
        for name in names
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|n| !n.is_empty())
        {
            let inner = [module.as_str(), name]
                .iter()
                .filter(|p| !p.is_empty())
                .copied()
                .collect::<Vec<_>>();
            want(up, &inner.join("/"));
        }
    }
    let files = side.files.iter().map(|(path, _)| path);
    let is_wanted = |path: &&String| {
        let name = path.rsplit('/').next().unwrap_or(path);
        let ending = name.find('.').map_or(0, |at| name.len() - at);
        let bare = &path[..path.len() - ending];
        let bare = bare
            .strip_suffix("/index")
            .or(bare.strip_suffix("/__init__"))
            .unwrap_or(bare);
        wanted.iter().any(|w| match w.strip_prefix('=') {
            Some(whole) => whole == bare || strip_ending(whole) == bare,
            None => format!("/{bare}").ends_with(strip_ending(w)) && w.len() > 1,
        })
    };
    files.filter(is_wanted).map(|p| side.in_room(p)).collect()
}

/// `./shape.js` names the file `shape.ts` as well.
fn strip_ending(path: &str) -> &str {
    let endings = [".js", ".ts", ".jsx", ".tsx", ".mjs"];
    endings
        .iter()
        .find_map(|e| path.strip_suffix(e))
        .unwrap_or(path)
}

/// Whether a line stands in the file and does something: it is no import and no comment.
pub(super) fn does_something(side: &RepoCode, path: &str, line: usize) -> bool {
    let text = file(side, path);
    let line = text.and_then(|text| text.lines().nth(line.checked_sub(1)?));
    line.is_some_and(|line| {
        line.chars().any(char::is_alphanumeric) && !is_import(line) && !is_comment(line)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(files: &[(&str, &str)]) -> RepoCode {
        RepoCode {
            repo: "web".to_string(),
            files: files
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            folder: "1-web".to_string(),
            index: Default::default(),
        }
    }

    #[test]
    fn a_file_is_followed_to_what_it_imports() {
        let web = side(&[
            (
                "src/pages/a.ts",
                "import { http } from '../lib/http';\nimport x from 'react';\n",
            ),
            (
                "src/lib/http.ts",
                "import { shape } from '@/lib/shape.js';\nconst k = require('./keys');\n",
            ),
            ("src/lib/shape.ts", "import '../far';"),
            ("src/lib/keys/index.ts", ""),
            ("src/far.ts", ""),
        ]);
        let found = files_from(&web, "1-web/src/pages/a.ts", 2);
        let paths = [
            "src/lib/http.ts",
            "src/lib/keys/index.ts",
            "src/lib/shape.ts",
            "src/pages/a.ts",
        ];
        assert_eq!(found, paths.map(|p| format!("1-web/{p}")).into());
        let api = side(&[
            (
                "app/main.py",
                "from app.core import shape\nfrom .keys import up\n",
            ),
            ("app/core/shape.py", ""),
            ("app/keys.py", ""),
        ]);
        let found = files_from(&api, "1-web/app/main.py", 1);
        assert_eq!(found.len(), 3, "{found:?}");
    }

    #[test]
    fn a_call_is_followed_to_the_definitions_it_uses_and_no_further() {
        let page = "import { http } from './http';
const title = 'a';
export const a = () => http.get<Order>(`/orders/${id}`);
";
        let http = "import axios from 'axios';
import { shape } from './shape';
export const http = axios.create({
  transformers: [shape],
});
export const other = 1;
";
        let web = side(&[
            ("src/a.ts", page),
            ("src/http.ts", http),
            (
                "src/shape.ts",
                "const f = (k) => up(k);\nexport function shape(o) {\n  return f(o);\n}\n",
            ),
            (
                "src/setup.ts",
                "import { http } from './http';\nhttp.interceptors.response.use(x);\n",
            ),
            (
                "src/b.ts",
                "import { http } from './http';\nexport const b = () => http.get('/b');\n",
            ),
        ]);
        let found = way(&web, &("1-web/src/a.ts".to_string(), 3..=3));
        let on = |path: &str, line: usize| {
            let path = format!("1-web/{path}");
            found
                .places
                .iter()
                .any(|(p, lines)| *p == path && lines.contains(&line))
        };
        for (path, line) in [
            ("src/a.ts", 3),
            ("src/http.ts", 3),
            ("src/http.ts", 4),
            ("src/shape.ts", 1),
            ("src/shape.ts", 3),
            ("src/setup.ts", 2),
        ] {
            assert!(on(path, line), "{path} {line}: {found:?}");
        }
        for (path, line) in [
            ("src/a.ts", 1),
            ("src/a.ts", 2),
            ("src/http.ts", 6),
            ("src/b.ts", 2),
        ] {
            assert!(!on(path, line), "{path} {line}: {found:?}");
        }
        assert!(!does_something(&web, "1-web/src/http.ts", 1));
        assert!(does_something(&web, "1-web/src/http.ts", 3));
        assert!(!does_something(&web, "1-web/src/http.ts", 99));
    }

    #[test]
    fn a_default_import_has_the_name_the_page_gives_it() {
        let web = side(&[
            (
                "src/a.ts",
                "import api from './client';\napi.orders.get('/orders');\n",
            ),
            ("src/client.ts", "export default axios.create({});\n"),
        ]);
        let found = way(&web, &("1-web/src/a.ts".to_string(), 2..=2));
        assert!(
            found
                .places
                .contains(&("1-web/src/client.ts".to_string(), 1..=1)),
            "{found:?}"
        );
    }

    #[test]
    fn a_class_leads_to_the_class_it_stands_on() {
        let api = side(&[
            ("app/base.py", "class Base(BaseModel):\n    x = shape_it(y)\n"),
            ("app/main.py", "from .base import Base\n\nclass Order(Base):\n    id: int\n\n@app.get('/o', response_model=Order)\ndef o():\n    return 1\n"),
        ]);
        let found = way(&api, &("1-web/app/main.py".to_string(), 6..=8));
        assert!(
            found
                .places
                .contains(&("1-web/app/base.py".to_string(), 1..=2)),
            "{found:?}"
        );
    }
}
