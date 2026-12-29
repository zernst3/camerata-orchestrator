//! What the code says about a setting such as `process.env.HOOK_SECRET`: whether it has a word of its
//! own when nobody sets it, whether the code asks that it is there, and where a name gets its value.

use std::sync::OnceLock;

use regex::Regex;

use super::conditions::{conditions, is_caught, leaves, Condition};
use super::judge::Judge;
use super::made::{given, regex, Given};
use super::source::{words, Source};
use super::suppliers::runs;

pub(super) const SETTINGS: &[&str] = &[
    "process.env",
    "import.meta.env",
    "Deno.env",
    "Bun.env",
    "os.environ",
];

/// The names of the settings that `code` reads by a call or between brackets, without a second value.
pub(super) fn read_by_name(code: &str) -> Vec<(String, bool)> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r#"(getenv|Getenv|environ\.get|env\.get|env::var|ENV\.fetch|environ|process\.env|meta\.env|ENV|\$_ENV)\s*[\[(]\s*["'`](\w+)["'`]\s*[\])]"#;
    let hits = regex(&FIND, look).into_iter();
    hits.flat_map(|find| find.captures_iter(code))
        .map(|hit| {
            // These throw when nothing is there.
            let brackets = hit[0].contains('[');
            let throws = &hit[1] == "ENV.fetch" || &hit[1] == "environ" && brackets;
            (hit[2].to_string(), throws)
        })
        .collect()
}

impl Judge<'_> {
    fn files(&self) -> impl Iterator<Item = &(String, String)> {
        let all = self.code.iter().flat_map(|code| code.files.iter());
        all.filter(|(path, _)| runs(path))
    }

    /// Whether `look` holds for every place that gives `name` its value at the top of a file. `None`
    /// when there is none.
    pub(super) fn is_given_as(
        &self,
        name: &str,
        look: &dyn Fn(&Source, &Given) -> bool,
    ) -> Option<bool> {
        let mut found = None;
        for (path, text) in self.files().filter(|(_, text)| text.contains(name)) {
            let source = Source::of(path, text);
            let all = given(&source, name, &(0..source.bare.len()));
            let is_at_the_top = |one: &&Given| source.around(one.at).is_empty();
            if !all.iter().any(|one| is_at_the_top(&one)) {
                continue;
            }
            for one in &all {
                // `(x) => { HOOK = x; }`, and not one that is made there.
                let left = source.statement(one.at).start.min(one.at)..one.right.start;
                let mut left = words(&source.bare[left]);
                let is_new = left.any(|word| matches!(word, "const" | "let" | "var"));
                let is_right = if is_at_the_top(&one) {
                    look(&source, one)
                } else {
                    is_new
                };
                found = Some(found.unwrap_or(true) && is_right);
            }
        }
        found
    }

    /// Whether some code gives a setting its value or says what it has to be.
    pub(super) fn is_shown(&self, name: &str) -> bool {
        let look = format!(r#"\b{}\b["']?\s*(?::|=[^=>])"#, regex::escape(name));
        let Ok(look) = Regex::new(&look) else {
            return false;
        };
        let mut files = self.files();
        files.any(|(path, text)| text.contains(name) && look.is_match(&Source::of(path, text).bare))
    }

    /// Whether the code gives a setting a word of its own when nobody sets it, or fills it.
    pub(super) fn has_a_default(&self, name: &str) -> bool {
        let own = regex::escape(name);
        let looks = format!(
            r#"\b{own}\b["']?(?::\s*[\w\[\]| ]+)?\s*[:=]\s*(?:["'`]|[^=\s][^\n]*(?:\|\||\?\?|\.default\(|\.catch\(|\sor\s|default\s*=))"#
        );
        let Ok(looks) = Regex::new(&looks) else {
            return true;
        };
        let mut files = self.files();
        files
            .any(|(path, text)| text.contains(name) && looks.is_match(&Source::of(path, text).code))
            || self.suppliers.is_filled(&format!("process.env.{name}"))
            || self
                .code
                .iter()
                .flat_map(|code| code.files.iter())
                .any(|(path, text)| {
                    text.contains(name) && is_of_the_deployment(path) && gives_a_word(text, name)
                })
    }

    /// Whether a file that runs before the code of `reads` fails when a setting isn't there: its top asks
    /// for it, or a schema of the settings does.
    pub(super) fn is_asked_at_the_start(&self, name: &str, reads: &Source) -> bool {
        let own = regex::escape(name);
        let typed =
            format!(r#"\b{own}\b["']?\s*:\s*(?:str\b|SecretStr|(?:z|v|t|yup|Joi)\.)[^\n]*"#);
        let alias = format!(r"(\w+)\s*(?::[^=\n]*)?=\s*[\w.]*\b{own}\b\s*(?:;|\n|$)");
        let (Ok(typed), Ok(alias)) = (Regex::new(&typed), Regex::new(&alias)) else {
            return false;
        };
        let asks = |path: &str, text: &str| {
            let source = Source::of(path, text);
            const READS: &[&str] = &["BaseSettings", "createEnv(", "cleanEnv("];
            let reads_all = READS.iter().any(|word| source.code.contains(word))
                || source.code.contains("arse(process.env");
            let mut all = typed.find_iter(&source.code);
            let may_lack = ["ptional", "None", "nullish", "nullable"];
            let is_typed = all.any(|hit| !may_lack.iter().any(|word| hit.as_str().contains(word)));
            if reads_all && is_typed {
                return true;
            }
            // `const key = process.env.HOOK_KEY; if (!key) throw ...`
            let mut names = vec![name.to_string()];
            let hits = alias
                .captures_iter(&source.bare)
                .filter_map(|hit| hit.get(1));
            let hits = hits.filter(|hit| source.around(hit.start()).is_empty());
            names.extend(hits.map(|hit| hit.as_str().to_string()));
            conditions(&source).iter().any(|one| {
                source.around(one.range.start).is_empty()
                    && source.block(one.range.start).is_none()
                    && !(source.by_indent && source.indent(one.range.start) > 0)
                    && leaves(&source, &one.then) == Some(true)
                    && names.iter().any(|name| asks_for(&source, one, name))
            })
        };
        let all = self.suppliers.starts.before(self.code, reads);
        let is_asked = |files: &Vec<&(String, String)>| {
            let mut files = files.iter().filter(|(_, text)| text.contains(name));
            files.any(|(path, text)| asks(path, text))
        };
        !all.is_empty() && all.iter().all(is_asked)
    }
}

/// Whether a condition holds when nothing stands behind `name`.
fn asks_for(source: &Source, one: &Condition, name: &str) -> bool {
    let asked = &source.code[one.range.clone()];
    let own = regex::escape(name);
    let look = format!(
        r#"(?:!|\bnot\s+)\s*(?:[\w.]+(?:\.|\[["']))?{own}(?:[^.\w\[(]|$)|\b{own}\b["'\]]*\s*(?:===?|is)\s*(?:undefined|null|None|""|'')"#
    );
    !one.is_turned
        && !asked.contains("&&")
        && !asked.contains(" and ")
        && Regex::new(&look).is_ok_and(|look| look.is_match(asked))
}

/// Whether the function around `at` has left before when nothing stands behind `name`.
pub(super) fn is_asked_before(source: &Source, name: &str, at: usize) -> bool {
    let all = conditions(source);
    let is_on_the_way = |one: &Condition| {
        let start = one.range.start;
        let around = source.around(start);
        let Some(function) = around.first().map(|f| f.range.clone()) else {
            return false;
        };
        // No branch, callback or `try` ends between the two.
        let block = source.block(start);
        let mut others = all.iter().filter(|other| other.then.contains(&start));
        start < at
            && function.contains(&at)
            && block.is_none_or(|block| block.open < at && at < block.close)
            && others.all(|other| other.then.contains(&at))
            && !(source.by_indent && is_caught(source, start, function.start))
    };
    all.iter().any(|one| {
        asks_for(source, one, name) && leaves(source, &one.then).is_some() && is_on_the_way(one)
    })
}

/// Files that give the app its settings where it runs, without examples and the ones of tests.
fn is_of_the_deployment(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    const NONE: &[&str] = &[
        "example", "sample", "template", "test", "spec", "fixture", "mock", ".github", "lock",
    ];
    const ENDS: &[&str] = &[
        ".yml",
        ".yaml",
        ".json",
        ".toml",
        ".tf",
        ".tfvars",
        ".ini",
        ".properties",
        ".conf",
        ".sh",
        ".bash",
        ".env",
    ];
    !NONE.iter().any(|none| path.contains(none))
        && (ENDS.iter().any(|end| name.ends_with(end))
            || name.starts_with(".env")
            || ["dockerfile", "makefile", "procfile"]
                .iter()
                .any(|own| name.contains(own)))
}

/// Whether a file of the deployment gives a setting a word that everybody can read.
fn gives_a_word(text: &str, name: &str) -> bool {
    let own = regex::escape(name);
    let text: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect();
    let text = text.join("\n");
    // `${HOOK_SECRET:-dev}`
    let missing = format!(r"\$\{{{own}:?[-=]");
    let looks = [
        // `HOOK_SECRET=dev`, `- HOOK_SECRET=dev`, `ENV A=1 HOOK_SECRET=dev`
        (
            format!(r#"(?m)(?:^|[\s"'])["']?{own}["']?[ \t]*=[ \t]*(.*)$"#),
            true,
        ),
        // `HOOK_SECRET: dev`, `"HOOK_SECRET": "dev"`
        (
            format!(r#"(?m)(?:^|[\s"'{{,-]){own}["']?[ \t]*:(?:[ \t]+(.*))?$"#),
            false,
        ),
        (format!(r#""{own}"\s*:\s*("[^"]*")"#), false),
        (
            format!(r"(?m)^\s*(?:ENV|ARG)\s+{own}[ \t]+([^=\s].*)$"),
            false,
        ),
        // `- name: HOOK_SECRET` and `value: dev` in the next line.
        (
            format!(
                r#"(?m)\b(?:name|key)["']?\s*:\s*["']?{own}["']?\s*,?\s*\n\s*["']?value["']?\s*:[ \t]*(.*)$"#
            ),
            false,
        ),
    ];
    Regex::new(&missing).is_ok_and(|look| look.is_match(&text))
        || looks.iter().any(|(look, is_nothing_a_word)| {
            let Ok(look) = Regex::new(look) else {
                return true;
            };
            let mut all = look.captures_iter(&text);
            all.any(|hit| {
                let value = hit.get(1).map_or("", |value| value.as_str());
                is_a_word(value, *is_nothing_a_word)
            })
        })
}

/// Whether a value in such a file is written out, and not taken from somewhere else.
fn is_a_word(value: &str, is_nothing_a_word: bool) -> bool {
    let value = value.split(" #").next().unwrap_or(value);
    let value = value.trim().trim_end_matches([',', '}', ' ']);
    if value.is_empty() {
        return is_nothing_a_word;
    }
    let inner = value.trim_matches(['"', '\'']);
    if inner.is_empty() {
        return true;
    }
    const ELSEWHERE: &[&str] = &[
        "$", "{", "[", "<", "!", "|", ">", "~", "null", "var.", "local.", "data.", "module.",
        "arn:", "op://", "vault", "ref+",
    ];
    let has_another = inner.contains(":-") || inner.contains(":=");
    has_another && inner.starts_with("${") || !ELSEWHERE.iter().any(|own| inner.starts_with(own))
}

#[cfg(test)]
mod tests {
    use super::gives_a_word;

    #[test]
    fn a_word_in_a_file_is_known_and_a_name_is_none() {
        for text in [
            "HOOK: dev",
            "  - HOOK=dev",
            "HOOK=",
            "HOOK: ''",
            "HOOK: ${OTHER:-dev}",
            ": ${HOOK:=dev}",
            "docker run -e HOOK=dev shop",
            "ENV A=1 HOOK=dev",
            "{ \"HOOK\": \"dev\" }",
            "- name: HOOK\n  value: dev",
        ] {
            assert!(gives_a_word(text, "HOOK"), "{text}");
        }
        for text in [
            "HOOK: ${HOOK}",
            "HOOK: ${HOOK:?not set}",
            "- HOOK",
            "HOOK:",
            "HOOK: ${{ secrets.HOOK }}",
            "HOOK=$(read_it)",
            "HOOK = var.hook",
            "# HOOK=dev",
            "OLD_HOOK=dev",
            "HOOK_ID=dev",
            "{ \"env\": [\"HOOK\"] }",
            "- name: HOOK\n  valueFrom:\n    name: x",
        ] {
            assert!(!gives_a_word(text, "HOOK"), "{text}");
        }
    }
}
