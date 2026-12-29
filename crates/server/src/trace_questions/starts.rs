//! Which files run before a file does: the ones that it brings in when it is loaded, and the ones that
//! those bring in. Only what they ask for at their top holds for its code. The start of another app of
//! the same repository, or a script, says nothing about it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use camerata_checks::extract::resolver;
use regex::Regex;

use super::made::regex;
use super::source::Source;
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
    static TYPES: OnceLock<Option<Regex>> = OnceLock::new();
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
    let is_a_type = regex(
        &TYPES,
        r"^(?:import|export)\s+type\b|^import\s*\(|^export\s+(?:const|let|var|function|class|default|async)\b",
    );
    if is_a_type.is_none_or(|look| look.is_match(text)) {
        return false;
    }
    if text.starts_with("export") {
        return true;
    }
    let Some(look) = regex(&NAMES, r"^import\s+([^;]*?)\s*\bfrom\b") else {
        return false;
    };
    let Some(names) = look.captures(text) else {
        // `import './env'`
        return text["import".len()..].trim_start().starts_with(['\'', '"']);
    };
    let rest = [&source.bare[..at], &text[names[0].len()..]];
    let mut names = names[1].split([',', '{', '}']).map(str::trim);
    names.any(|name| {
        let name = name
            .rsplit(' ')
            .next()
            .filter(|_| !name.starts_with("type "));
        name.is_some_and(|name| !name.is_empty() && rest.iter().any(|text| is_used(text, name)))
    })
}

/// Whether `name` stands in `text` as a value and not only as a type.
fn is_used(text: &str, name: &str) -> bool {
    let look = format!(r"(^|[^\w.$]){}(?:[^\w$]|$)", regex::escape(name));
    let Ok(look) = Regex::new(&look) else {
        return false;
    };
    let mut all = look.captures_iter(text).filter_map(|hit| hit.get(1));
    all.any(|hit| {
        let before = text[..hit.end()].trim_end();
        let is_a_type = [
            ":",
            "<",
            "|",
            "&",
            " as",
            " extends",
            " implements",
            " typeof",
        ];
        !is_a_type.iter().any(|sign| before.ends_with(sign))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(path: &str, text: &str) -> bool {
        let source = Source::of(path, text);
        let line = text.lines().position(|line| line.contains("env"));
        runs_at_once(&source, source.line_range(line.unwrap_or(0) + 1).start)
    }

    #[test]
    fn an_import_runs_when_the_file_is_loaded_or_it_does_not() {
        for text in [
            "import './env';",
            "import { env } from './env';\nuse(env);",
            "import env from './env'\nenv.a",
            "import * as env from './env';\nenv.a;",
            "import { a as env } from './env';\nenv();",
            "export * from './env';",
            "export { a } from './env';",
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
            "export type { A } from './env';",
            "const a = () => import('./env');",
            "import('./env').catch(() => {});",
            "if (a) require('./env');",
            "if (a) {\n  require('./env');\n}",
            "function a() {\n  require('./env');\n}",
        ] {
            assert!(!runs("a.ts", text), "{text}");
        }
        assert!(runs("a.py", "from .env import settings\n"));
        assert!(!runs(
            "a.py",
            "if TYPE_CHECKING:\n    from .env import settings\n"
        ));
        assert!(!runs("a.py", "def a():\n    from .env import settings\n"));
    }
}
