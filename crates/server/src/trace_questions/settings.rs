//! What the code says about a setting such as `process.env.HOOK_SECRET`: whether it has a word of its
//! own when nobody sets it, whether the code asks that it is there, and where a name gets its value.

use std::sync::OnceLock;

use regex::Regex;

use super::conditions::{conditions, leaves};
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
    }

    /// Whether the code leaves when a setting isn't there, or takes only one that is.
    pub(super) fn is_asked_for(&self, name: &str) -> bool {
        let own = regex::escape(name);
        let typed =
            format!(r#"\b{own}\b["']?\s*:\s*(?:str\b|SecretStr|(?:z|v|t|yup|Joi)\.)[^\n]*"#);
        let Ok(typed) = Regex::new(&typed) else {
            return false;
        };
        let mut files = self.files().filter(|(_, text)| text.contains(name));
        files.any(|(path, text)| {
            let source = Source::of(path, text);
            let mut all = typed.find_iter(&source.code);
            if all.any(|hit| !hit.as_str().contains("ptional") && !hit.as_str().contains("None")) {
                return true;
            }
            // `const key = process.env.HOOK_KEY; if (!key) throw ...`
            let mut names = vec![name.to_string()];
            let alias = format!(r"(\w+)\s*(?::[^=\n]*)?=\s*[\w.]*\b{own}\b\s*(?:;|\n|$)");
            if let Ok(alias) = Regex::new(&alias) {
                names.extend(alias.captures_iter(&source.bare).map(|hit| hit[1].to_string()));
            }
            conditions(&source).iter().any(|one| {
                let asked = &source.code[one.range.clone()];
                let asks = |name: &String| {
                    let own = regex::escape(name);
                    let look = format!(
                        r#"(?:!|\bnot\s+)\s*(?:[\w.]+\.)?{own}\b|\b{own}\b["'\]]*\s*(?:===?|is)\s*(?:undefined|null|None|""|'')"#
                    );
                    Regex::new(&look).is_ok_and(|look| look.is_match(asked))
                };
                !one.is_turned
                    && !asked.contains("&&")
                    && !asked.contains(" and ")
                    && names.iter().any(asks)
                    && leaves(&source, &one.then).is_some()
            })
        })
    }
}
