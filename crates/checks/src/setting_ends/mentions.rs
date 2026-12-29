//! Names that stand as a word in files no reader knows. A start script, a compose file or a
//! workflow that names a setting may set it, and any code that writes a name may read it.
//! What JavaScript and TypeScript set, their own reader finds. Other languages also write a name
//! in small letters: `redis_uri`, `redis.uri` and `redis-uri` all read `REDIS_URI`.

use std::collections::BTreeSet;

use super::example_file::is_example;
use super::form::{Ends, SettingName};
use crate::client_server::server::packages::Packages;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// Names that are put together while the code runs show only a part: `"MAIL_" + key`,
/// `f"{service}_API_KEY"`.
#[derive(Default)]
struct Parts<'t> {
    starts: BTreeSet<&'t str>,
    ends: BTreeSet<&'t str>,
    /// Code writes a name in capitals and asks for that setting: `os.environ[key.upper()]`.
    any: bool,
}

impl<'t> Parts<'t> {
    fn read(&mut self, text: &'t str) {
        let capitals = [".toUpperCase(", ".upper()", ".upcase", "ToUpper("];
        self.any |= text.lines().any(|line| {
            capitals.iter().any(|sign| line.contains(sign))
                && ["env[", "environ", "getenv", "ENV[", "env.get("]
                    .iter()
                    .any(|e| line.contains(e))
        });
        // Spring puts the parts of a name together out of a class.
        self.any |= text.contains("@ConfigurationProperties") || text.contains("@ConfigMapping");
        let is_part = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
        let mut from = 0;
        while let Some(start) = text[from..].find(is_part).map(|i| from + i) {
            let end = text[start..].find(|c| !is_part(c));
            let end = end.map_or(text.len(), |i| start + i);
            let word = &text[start..end];
            let (before, after) = (
                text[..start].chars().next_back(),
                text[end..].chars().next(),
            );
            let is_text = |c: Option<char>, more: &[char]| {
                c.is_some_and(|c| matches!(c, '"' | '\'' | '`') || more.contains(&c))
            };
            if word.len() >= 4 {
                if word.ends_with('_') && is_text(after, &['{', '$', '%', '*']) {
                    self.starts.insert(word);
                }
                if word.starts_with('_') && is_text(before, &['}']) {
                    self.ends.insert(word);
                }
            }
            from = end;
        }
    }

    fn may_be(&self, name: &str) -> bool {
        self.starts.iter().any(|part| name.starts_with(part))
            || self.ends.iter().any(|part| name.ends_with(part))
    }
}

/// Whether the file at `path` is a compose or a deploy file, which names what an app needs.
fn deploys(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.split('.').next().unwrap_or(file);
    matches!(stem, "docker-compose" | "compose" | "Dockerfile")
        || matches!(
            file,
            "fly.toml"
                | "render.yaml"
                | "netlify.toml"
                | "wrangler.toml"
                | "wrangler.json"
                | "wrangler.jsonc"
                | "app.yaml"
                | "serverless.yml"
        )
}

/// Whether the file at `path` is of a kind that can set a setting: data that a tool reads, a
/// script of the shell, or `.env` itself.
fn may_set(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
    deploys(path)
        || file.starts_with(".env")
        || matches!(file, "Procfile" | "Makefile")
        || matches!(
            ending,
            "env" | "hcl" | "json" | "jsonc" | "sh" | "tf" | "toml" | "yaml" | "yml"
        )
}

/// Whether the file at `path` is of a language, or of its settings, that reads a setting under a
/// name in small letters.
fn writes_small(path: &str) -> bool {
    let ending = path.rsplit_once('.').map_or("", |(_, ending)| ending);
    matches!(
        ending,
        "cs" | "ex"
            | "exs"
            | "go"
            | "java"
            | "kt"
            | "php"
            | "properties"
            | "py"
            | "rb"
            | "rs"
            | "scala"
            | "swift"
            | "toml"
            | "yaml"
            | "yml"
    )
}

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let described = files.iter().filter(|(path, _)| deploys(path));
    ends.described
        .extend(described.map(|(path, _)| packages.folder_of(path).to_string()));
    let wanted: BTreeSet<&str> = ends
        .reads
        .iter()
        .map(|r| r.name.as_str())
        .chain(ends.sets.iter().map(|s| s.name.as_str()))
        .collect();
    let mut elsewhere = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut parts = Parts::default();
    for (path, text) in files {
        crate::ends_stop::look_now();
        // A page tells a person about a setting, and does nothing with it.
        let is_page = [".md", ".mdx", ".txt"].iter().any(|e| path.ends_with(e));
        let is_installed = directory_of(path).split('/').any(|f| f == "node_modules");
        if is_page || is_installed || is_example(path) {
            continue;
        }
        // A committed `.env` sets names and reads none, and a file of types only declares them.
        let is_env = path
            .rsplit('/')
            .next()
            .is_some_and(|f| f.starts_with(".env"));
        let (sets, uses) = (may_set(path), !is_env && !path.ends_with(".d.ts"));
        let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        if uses && !skipped(path) {
            parts.read(text);
        }
        if uses && writes_small(path) {
            let is_sign = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
            for whole in text.split(|c| !is_sign(c)) {
                // `redis.uri`, and `config.redis_uri`.
                for word in std::iter::once(whole).chain(whole.split('.')) {
                    let word = word.to_ascii_uppercase().replace(['.', '-'], "_");
                    used.extend(wanted.get(word.as_str()).copied());
                }
            }
        }
        for word in words.filter(|w| wanted.contains(w)) {
            if sets {
                elsewhere.insert(word);
            }
            if uses {
                used.insert(word);
            }
        }
    }
    let kept = |names: BTreeSet<&str>| names.into_iter().filter_map(SettingName::read).collect();
    let put_together = wanted.iter().filter(|name| parts.may_be(name)).copied();
    ends.put_together = kept(put_together.collect());
    ends.any_name |= parts.any;
    ends.elsewhere = kept(elsewhere);
    ends.used = kept(used);
}
