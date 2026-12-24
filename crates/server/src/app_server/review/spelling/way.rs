//! The way a call takes through the code of its app: the function it goes through and the files
//! that these files import.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use std::sync::LazyLock;

use regex::Regex;

use super::signs::is_comment;
use crate::app_server::review::RepoCode;

#[allow(clippy::expect_used)]
fn constant(pattern: &str) -> Regex {
    // The patterns are constants, held by the tests.
    Regex::new(pattern).expect("a pattern of this file")
}

static QUOTED: LazyLock<Regex> = LazyLock::new(|| constant(r#"'[^']*'|"[^"]*""#));

static SCRIPT_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    constant(r#"(?:\bfrom|\bimport|\brequire\s*\(|\bimport\s*\()\s*['"]([^'"]+)['"]"#)
});
static PYTHON_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    constant(r"^\s*(?:from\s+([.\w]+)\s+import\s+([\w\s,()]+)|import\s+([.\w]+))")
});

/// How many definitions deep a call is followed.
const DEPTH: usize = 4;
/// More places than this are no way any more.
const MOST_PLACES: usize = 120;

/// Lines of a file, by its path in the room.
pub(super) type Lines = (String, RangeInclusive<usize>);

/// The lines a request goes through from `start`: its own, the definitions of what they name, what
/// those name, and the lines that set one of them up (`http.interceptors`, `app.use`).
pub(super) fn way(side: &RepoCode, start: &Lines) -> Vec<Lines> {
    let mut found = vec![start.clone()];
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut from = 0;
    for _ in 0..DEPTH {
        let until = found.len();
        for at in from..until {
            let (path, lines) = found[at].clone();
            let text = file(side, &path).unwrap_or_default();
            let near = files_from(side, &path, 2);
            for word in words_in(text, &lines) {
                if !seen.insert((path.clone(), word.clone())) {
                    continue;
                }
                for next in definitions(side, &path, text, &near, &word) {
                    if found.len() == MOST_PLACES {
                        return found;
                    }
                    if !found.contains(&next) {
                        found.push(next);
                    }
                }
            }
        }
        from = until;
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
    let escaped = regex::escape(word);
    let end = r"(?:[^\w$]|$)";
    let mut any = vec![
        format!(r"\b(?:function\*?|const|let|var|def|class|func|fn)\s+{escaped}{end}"),
        format!(r"^\s*(?:this\.|self\.)?{escaped}\s*=[^=>]"),
    ];
    // One letter is a parameter more often than a method.
    if word.len() > 2 && !matches!(word, "if" | "for" | "while" | "switch" | "catch") {
        any.push(format!(
            r"^\s*(?:(?:public|private|async|static)\s+)*{escaped}\s*(?:<[^(]*>)?\([^;]*\{{\s*$"
        ));
        any.push(format!(
            r"^\s*{escaped}\s*:\s*(?:async\b|function\b|\(|\w+\s*=>)"
        ));
    }
    let Ok(defines) = Regex::new(&any.join("|")) else {
        return Vec::new();
    };
    let sets_up = Regex::new(&format!(
        r"(?:^|[^\w$.]){escaped}\.(?:interceptors|defaults|use|add_middleware)\b"
    ));
    let mut found = Vec::new();
    for (own, code) in &side.files {
        let own = side.in_room(own);
        let lines: Vec<&str> = code.lines().collect();
        let is_near = near.contains(&own);
        let mut push = |at: usize| found.push((own.clone(), at + 1..=end_of_block(&lines, at)));
        for (at, line) in lines.iter().enumerate() {
            let is_one = is_near && defines.is_match(line);
            if is_one
                || sets_up
                    .as_ref()
                    .is_ok_and(|s| code.contains(word) && s.is_match(line))
            {
                push(at);
            }
        }
    }
    // `import api from './client'` gives a name of its own to what the file hands out.
    for own in given_by(side, path, text, word) {
        let lines: Vec<&str> = file(side, &own).unwrap_or_default().lines().collect();
        for (at, line) in lines.iter().enumerate() {
            let line = line.trim_start();
            if line.starts_with("export default") || line.starts_with("module.exports") {
                found.push((own.clone(), at + 1..=end_of_block(&lines, at)));
            }
        }
    }
    found
}

/// The last line of what begins in line `at`, counted from 1: it reaches as far as the lines stand
/// further in, or only close it.
fn end_of_block(lines: &[&str], at: usize) -> usize {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let own = indent(lines[at]);
    let mut end = at;
    for (n, line) in lines.iter().enumerate().skip(at + 1) {
        let code = line.trim_start();
        if code.is_empty() {
            continue;
        }
        let only_closes = indent(line) == own && code.starts_with(['}', ')', ']', '>']);
        if indent(line) <= own && !only_closes {
            break;
        }
        end = n;
    }
    end + 1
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
            found.contains(&("1-web/src/client.ts".to_string(), 1..=1)),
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
            found.contains(&("1-web/app/base.py".to_string(), 1..=2)),
            "{found:?}"
        );
    }
}
