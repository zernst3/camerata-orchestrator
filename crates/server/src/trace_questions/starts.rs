//! Which files run before a file does: the ones that it brings in when it is loaded, and the ones that
//! those bring in. Only what they ask for at their top holds for its code. The start of another app of
//! the same repository, or a script, says nothing about it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use camerata_checks::extract::resolver;
use regex::Regex;

use super::made::{given, regex};
use super::source::{words, Source};
use crate::two_ends::RepoCode;

type Links = BTreeMap<String, BTreeSet<String>>;

/// The links of each repository, found when somebody asks for them first.
#[derive(Default)]
pub(super) struct Starts(OnceLock<Vec<Links>>);

impl Starts {
    /// The files that run before the code of `source`, itself included, with their texts. One list for
    /// each repository that has this file.
    pub fn before<'c>(
        &self,
        code: &'c [RepoCode],
        source: &Source,
    ) -> Vec<Vec<&'c (String, String)>> {
        let all = self.0.get_or_init(|| code.iter().map(links).collect());
        let has_it = |repo: &&RepoCode| {
            let text = repo.text_of(&source.path);
            text.is_some_and(|text| Source::of(&source.path, text).code == source.code)
        };
        code.iter()
            .zip(all)
            .filter(|(repo, _)| has_it(repo))
            .map(|(repo, links)| {
                let mut found = BTreeSet::from([source.path.as_str()]);
                let mut next = vec![source.path.as_str()];
                while let Some(path) = next.pop() {
                    let new = links.get(path).into_iter().flatten();
                    next.extend(new.map(String::as_str).filter(|path| found.insert(path)));
                }
                let is_one = |file: &&(String, String)| found.contains(file.0.as_str());
                repo.files.iter().filter(is_one).collect()
            })
            .collect()
    }
}

fn links(repo: &RepoCode) -> Links {
    let mut edges = resolver::build_import_graph(&repo.files);
    edges.extend(resolver::module_name_edges(&repo.files));
    edges.extend(resolver::workspace_name_edges(&repo.files).edges);
    edges.sort_by(|a, b| a.from_file.cmp(&b.from_file));
    let mut found = Links::new();
    for of_a_file in edges.chunk_by(|a, b| a.from_file == b.from_file) {
        let path = &of_a_file[0].from_file;
        let Some(text) = repo.text_of(path) else {
            continue;
        };
        let source = Source::of(path, text);
        let runs = of_a_file.iter().filter(|edge| {
            // The line of an import may be the first or the last one of several.
            let line = source.line_range(edge.line);
            runs_at_once(&source, line.start)
        });
        let runs: BTreeSet<String> = runs.map(|edge| edge.to_file.clone()).collect();
        found.insert(path.clone(), runs);
    }
    found
}

/// Whether the import in the line at `start` loads its file whenever this one is loaded. One of a type
/// is gone when the app runs, and so is one of names that nobody uses.
fn runs_at_once(source: &Source, start: usize) -> bool {
    static NO_FILE: OnceLock<Option<Regex>> = OnceLock::new();
    static NAMES: OnceLock<Option<Regex>> = OnceLock::new();
    let line = &source.bare[source.line_range(source.line(start))];
    let at = start + line.len() - line.trim_start().len();
    if !source.around(at).is_empty() || source.block(at).is_some_and(|block| block.open < at) {
        return false;
    }
    if !source.is_script {
        return !source.by_indent || source.indent(at) == 0;
    }
    let text = &source.bare[at..];
    // `const load = () => import('./env')`, and `require('./env')` behind an `if` without a block.
    if !text.starts_with("import") && !text.starts_with("export") {
        let line = text.lines().next().unwrap_or(text);
        let has_more = ["=>", "if ", "if(", "&&", "||", "?", "function", "import("];
        return line.contains("require(") && !has_more.iter().any(|word| line.contains(word));
    }
    let no_file = r"^(?:import|export)\s+type\b|^import\s*\(|^export\s+(?:const|let|var|function|class|default|async)\b";
    if regex(&NO_FILE, no_file).is_none_or(|look| look.is_match(text)) {
        return false;
    }
    // JavaScript has no types, so nothing is dropped there.
    let is_plain = [".js", ".jsx", ".mjs", ".cjs"];
    if is_plain.iter().any(|end| source.path.ends_with(end)) {
        return true;
    }
    let Some(look) = regex(&NAMES, r"^import\s+([^;]*?)\s*\bfrom\b") else {
        return false;
    };
    let Some(names) = look.captures(text) else {
        // `import './env'`. What `export { Env } from './env'` hands on may be a type.
        let rest = text.strip_prefix("import").unwrap_or_default();
        return rest.trim_start().starts_with(['\'', '"']);
    };
    let own = at..at + names[0].len();
    let mut names = names[1].split([',', '{', '}']).map(str::trim);
    names.any(|name| {
        let name = name
            .rsplit(' ')
            .next()
            .filter(|_| !name.starts_with("type "));
        name.is_some_and(|name| !name.is_empty() && is_used(source, name, &own))
    })
}

/// Whether `name` is used as a value outside of its import `own`: `env.a` or `env()`, where code runs and
/// where nothing else has the name. Every other place may be one of a type, which the compiler drops
/// together with the import.
fn is_used(source: &Source, name: &str, own: &std::ops::Range<usize>) -> bool {
    let text = &source.bare;
    let escaped = regex::escape(name);
    let again = format!(
        r"\b(?:(?:const|let|var)\s[^=;\n]*|(?:function|class|enum|namespace)[\s*]+|catch\s*\([^)]*)\b{escaped}\b"
    );
    let look = format!(r"(?:^|[^\w.$])({escaped})\s*[.(]");
    let (Ok(again), Ok(look)) = (Regex::new(&again), Regex::new(&look)) else {
        return false;
    };
    let mut others = given(source, name, &(0..text.len())).into_iter();
    if again.is_match(&text[..own.start])
        || again.is_match(&text[own.end..])
        || others.any(|one| !own.contains(&one.at))
    {
        return false;
    }
    let mut all = look.captures_iter(text).filter_map(|hit| hit.get(1));
    all.any(|hit| {
        let is_a_parameter = source.around(hit.start()).iter().any(|function| {
            let mut all = function.params.iter();
            all.any(|param| words(param).any(|word| word == name))
        });
        !own.contains(&hit.start())
            && !is_a_parameter
            && !is_a_definition(source, hit.end())
            && is_where_a_value_stands(source, hit.start())
    })
}

/// `env() { ... }` in a class and `env(): string` in an interface.
fn is_a_definition(source: &Source, end: usize) -> bool {
    let text = &source.bare;
    let open = end + text[end..].len() - text[end..].trim_start().len();
    let pair = source.pairs.iter().find(|pair| pair.open == open);
    let is_a_call = text[open..].starts_with('(');
    is_a_call
        && pair.is_none_or(|pair| {
            text[pair.close + 1..]
                .trim_start()
                .starts_with(['{', ':', '='])
        })
}

/// Whether code that runs can only go on with a value at `at`.
fn is_where_a_value_stands(source: &Source, at: usize) -> bool {
    static HEAD: OnceLock<Option<Regex>> = OnceLock::new();
    static GIVES: OnceLock<Option<Regex>> = OnceLock::new();
    static SHORT: OnceLock<Option<Regex>> = OnceLock::new();
    let line = source.line_range(source.line(at));
    let line = &source.bare[line.start..at];
    let head = r"^\s*(?:export\s+)?(?:type|interface|declare|abstract)\s";
    if regex(&HEAD, head).is_none_or(|look| look.is_match(line)) {
        return false;
    }
    let before = source.bare[..at].trim_end();
    let last = before.chars().next_back();
    let is_a_name = |sign: char| sign.is_alphanumeric() || matches!(sign, '_' | '$' | ')' | ']');
    if line.trim().is_empty() {
        // The first of its line, behind a line that is over.
        let is_over = |sign| matches!(sign, ';' | '{' | '}' | '\'' | '"' | '`') || is_a_name(sign);
        let word = words(before).last();
        let goes_on = [
            "extends",
            "implements",
            "keyof",
            "typeof",
            "as",
            "is",
            "satisfies",
        ];
        return last.is_none_or(is_over) && !word.is_some_and(|word| goes_on.contains(&word));
    }
    let gives = r"^\s*(?:(?:export\s+)?(?:const|let|var)\s+(?:\w+|\{[\w\s,]*\})|[\w.]+)\s*=$";
    if last == Some('=') {
        return regex(&GIVES, gives).is_some_and(|look| look.is_match(line.trim_end()));
    }
    // `const name = () => env.a`, and no `let a: () => Env.A`.
    let short =
        r"^\s*(?:export\s+)?(?:const|let|var)\s+\w+\s*=\s*(?:async\s*)?(?:\([^()]*\)|\w+)\s*=>$";
    if before.ends_with("=>") {
        return regex(&SHORT, short).is_some_and(|look| look.is_match(line.trim_end()));
    }
    if let Some(inner) = before.strip_suffix('(') {
        // `log(env.a)` and `if (env.a)`, and no `(Env.A)[]`.
        let word = words(inner).last().unwrap_or_default();
        let is_a_type = [
            "as",
            "is",
            "extends",
            "keyof",
            "typeof",
            "satisfies",
            "readonly",
        ];
        return inner.ends_with(|sign: char| sign == ' ' && word == "if" || is_a_name(sign))
            && !is_a_type.contains(&word);
    }
    let ends = |word: &&str| before.ends_with(*word);
    ["return", "await", "!", "&&", ";", "${"].iter().any(ends)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(path: &str, text: &str) -> bool {
        let source = Source::of(path, text);
        let line = text.lines().position(|line| {
            ["import", "export", "require("]
                .iter()
                .any(|word| line.contains(word))
        });
        runs_at_once(&source, source.line_range(line.unwrap_or(0) + 1).start)
    }

    #[test]
    fn an_import_runs_when_the_file_is_loaded_or_it_does_not() {
        for text in [
            "import './env';",
            "import { env } from './env';\nuse(env.a);",
            "import {\n  a,\n  env,\n} from './env';\nconst b = env.a;",
            "import env from './env'\nenv.a",
            "import { env } from './env';\nexport function a() {\n  if (env.a) return env.b;\n}",
            "import * as env from './env';\nenv.a;",
            "import { a as env } from './env';\nenv();",
            "require('./env');",
            "const env = require('./env');",
        ] {
            assert!(runs("a.ts", text), "{text}");
        }
        for text in [
            "import type { A } from './env';",
            "import { type A } from './env';\nuse(A);",
            "import { env } from './env';\nlet a: env;",
            "import { env } from './env';",
            "import { env } from './env';\nuse(env);",
            "import { Env } from './env';\nconst a = b as Env.A;",
            "import { Env } from './env';\nlet a: Map<string, Env.A>;",
            "import { env } from './env';\nfunction f() {\n  const {\n    env,\n  } = other;\n  use(env.a);\n}",
            "export * from './env';",
            "export { a } from './env';",
            "export type { A } from './env';",
            "const a = () => import('./env');",
            "import('./env').catch(() => {});",
            "if (a) require('./env');",
            "if (a) {\n  require('./env');\n}",
            "function a() {\n  require('./env');\n}",
        ] {
            assert!(!runs("a.ts", text), "{text}");
        }
        assert!(runs("a.js", "import { env } from './env';"));
        assert!(runs("a.mjs", "export { env } from './env';"));
        assert!(runs("a.py", "from .env import settings\n"));
        assert!(!runs(
            "a.py",
            "if TYPE_CHECKING:\n    from .env import settings\n"
        ));
        assert!(!runs("a.py", "def a():\n    from .env import settings\n"));
    }
}
