//! `drizzle.config.ts`: which files describe which database, and which tables it leaves alone.
//!
//! Only what stands there as plain text counts. The folder of the migrations is not needed: the
//! comparison takes the one that makes the tables.

use camerata_api_types::app_database::Name;

use super::super::{nearest, Files};
use crate::model_calls::skipped;

const SEVERAL: &str =
    "more than one Drizzle config stands in this folder, and nothing shows which \
                       database the file is about";

struct Config<'f> {
    /// Its folder.
    folder: &'f str,
    path: &'f str,
    /// The start of each path it takes its tables from, without wildcards.
    schema: Vec<String>,
    out: Option<String>,
    schemas: Vec<String>,
    tables: Vec<String>,
}

pub(super) struct Configs<'f> {
    all: Vec<Config<'f>>,
    packages: Vec<&'f str>,
    pub(super) is_snake: bool,
}

impl<'f> Configs<'f> {
    pub(super) fn read(files: &'f Files) -> Self {
        let mut all = Vec::new();
        let mut packages = Vec::new();
        let mut is_snake = false;
        for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
            let name = path.rsplit('/').next().unwrap_or(path);
            let folder = &path[..path.len() - name.len()];
            if name == "package.json" {
                packages.push(folder);
            }
            if name.starts_with("drizzle") && name.contains(".config.") || name == "drizzle.config"
            {
                all.push(Config {
                    folder,
                    path,
                    schema: texts(text, "schema"),
                    out: texts(text, "out").into_iter().next(),
                    schemas: texts(text, "schemaFilter"),
                    tables: texts(text, "tablesFilter"),
                });
            }
            is_snake |= text.contains("casing") && texts(text, "casing") == ["snake_case"];
        }
        Configs {
            all,
            packages,
            is_snake,
        }
    }

    /// The folder that a file with tables belongs to, and why its database is not shown.
    pub(super) fn folder_of(&self, path: &str) -> (String, Option<&'static str>) {
        let own = self.of(path);
        let mut outs: Vec<&Option<String>> = own.iter().map(|c| &c.out).collect();
        outs.sort();
        outs.dedup();
        match (own.first(), outs.len()) {
            (Some(first), 1) if self.beside(first) => (first.path.to_string(), None),
            (Some(first), 1) => (first.folder.to_string(), None),
            (Some(first), _) => (first.folder.to_string(), Some(SEVERAL)),
            (None, _) => {
                let package = nearest(path, |f| self.packages.contains(&f));
                (package.unwrap_or_default().to_string(), None)
            }
        }
    }

    /// Whether a config takes the file.
    pub(super) fn names(&self, path: &str) -> bool {
        !self.of(path).is_empty()
    }

    /// Whether another config in the folder has another database.
    fn beside(&self, one: &Config<'_>) -> bool {
        let mut same = self.all.iter().filter(|c| c.folder == one.folder);
        same.any(|c| c.out != one.out)
    }

    /// The configs that take the file, those that name the longest start of its path.
    fn of(&self, path: &str) -> Vec<&Config<'f>> {
        let fits = |c: &Config<'_>| -> Option<usize> {
            let inside = path.strip_prefix(c.folder)?;
            let of = |start: &String| {
                let start = start.trim_start_matches("./");
                // The file that hands on the others stands for its folder.
                let folder = nearest(start, |_| true).unwrap_or_default();
                let is_it = inside.starts_with(start) && !start.is_empty();
                if is_it {
                    Some(start.len() + 1)
                } else {
                    inside.starts_with(folder).then_some(folder.len())
                }
            };
            c.schema.iter().filter_map(of).max()
        };
        let fitting: Vec<(usize, &Config<'f>)> = self
            .all
            .iter()
            .filter_map(|c| Some((c.folder.len() * 1000 + fits(c)?, c)))
            .collect();
        let best = fitting.iter().map(|(n, _)| *n).max();
        let best = fitting.into_iter().filter(|(n, _)| Some(*n) == best);
        best.map(|(_, c)| c).collect()
    }

    /// Whether the tool that writes the migrations minds the table at all.
    pub(super) fn manages(&self, path: &str, table: &Name) -> bool {
        self.of(path).first().is_none_or(|config| {
            let in_schema = config.schemas.is_empty() || config.schemas.contains(&table.schema);
            let full = format!("{}.{}", table.schema, table.name);
            let is_it = |p: &&String| {
                let p = p.trim_start_matches('!');
                matches(p, &table.name) || matches(p, &full)
            };
            let mut taken = config.tables.iter().filter(|p| !p.starts_with('!'));
            let mut left = config.tables.iter().filter(|p| p.starts_with('!'));
            let is_taken =
                config.tables.iter().all(|p| p.starts_with('!')) || taken.any(|p| is_it(&p));
            in_schema && is_taken && !left.any(|p| is_it(&p))
        })
    }
}

/// Whether the name is `pattern`, in which a `*` stands for anything.
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, rest)) => name.strip_prefix(start).is_some_and(|name| {
            let ends = (0..=name.len()).filter(|at| name.is_char_boundary(*at));
            rest.is_empty() || ends.into_iter().any(|at| matches(rest, &name[at..]))
        }),
    }
}

/// The texts behind a key: `schema: "./src/schema.ts"`, `schemaFilter: ["shop", "auth"]`.
fn texts(text: &str, key: &str) -> Vec<String> {
    let is_key = |at: usize| {
        let before = text[..at].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
    };
    let mut found = text.match_indices(key).filter(|(at, _)| is_key(*at));
    let value = found.find_map(|(at, _)| {
        let rest = text[at + key.len()..].trim_start_matches(['"', '\'']);
        rest.trim_start().strip_prefix(':').map(str::trim_start)
    });
    let Some(value) = value else {
        return Vec::new();
    };
    let end = match value.starts_with('[') {
        true => value.find(']'),
        false => value.find([',', '\n', '}']),
    };
    let value = &value[..end.unwrap_or(value.len())];
    let mut out = Vec::new();
    let mut rest = value;
    while let Some(at) = rest.find(['"', '\'', '`']) {
        let sign = &rest[at..=at];
        let Some((inside, after)) = rest[at + 1..].split_once(sign) else {
            break;
        };
        out.push(inside.split('*').next().unwrap_or_default().to_string());
        if key.ends_with("Filter") {
            out.pop();
            out.push(inside.to_string());
        }
        rest = after;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(of: &[(&str, &str)]) -> Vec<(String, String)> {
        let all = of.iter().map(|(p, t)| (p.to_string(), t.to_string()));
        all.collect()
    }

    #[test]
    fn a_file_belongs_to_the_config_that_names_it() {
        let files = files(&[
            (
                "a/drizzle.config.ts",
                "export default { schema: './src/schema/index.ts', out: './drizzle' }",
            ),
            (
                "b/drizzle.config.ts",
                "defineConfig({ schema: ['./one/*.ts'], out: 'm1' })",
            ),
            (
                "b/drizzle-two.config.ts",
                "defineConfig({ schema: './two', out: 'm2' })",
            ),
            ("c/package.json", "{}"),
        ]);
        let configs = Configs::read(&files);
        let of = |path| configs.folder_of(path).0;
        assert_eq!(of("a/src/schema/users/user.ts"), "a/");
        assert_eq!(of("b/one/x.ts"), "b/drizzle.config.ts");
        assert_eq!(of("b/two/x.ts"), "b/drizzle-two.config.ts");
        assert_eq!(of("c/src/x.ts"), "c/");
    }

    #[test]
    fn two_databases_for_one_file_are_said() {
        let files = files(&[
            (
                "drizzle.config.ts",
                "({ schema: './schema.ts', out: 'm1' })",
            ),
            (
                "drizzle.other.config.ts",
                "({ schema: './schema.ts', out: 'm2' })",
            ),
        ]);
        assert!(Configs::read(&files).folder_of("schema.ts").1.is_some());
    }

    #[test]
    fn a_filter_leaves_tables_alone() {
        let files = files(&[(
            "drizzle.config.ts",
            "({ schema: './schema.ts', schemaFilter: ['public'], tablesFilter: ['shop_*', '!shop_old'] })",
        )]);
        let configs = Configs::read(&files);
        let is = |name: Name| configs.manages("schema.ts", &name);
        assert!(is(Name::public("shop_orders")));
        assert!(!is(Name::public("orders")) && !is(Name::public("shop_old")));
        assert!(!is(Name::new("auth", "shop_users")));
    }
}
