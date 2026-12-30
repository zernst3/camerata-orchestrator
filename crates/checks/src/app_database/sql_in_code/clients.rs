//! Which database the client of a query asks. A repository may hold SQL for a second one: another
//! address in the settings, or a package for another kind of database than the files are for.

use std::collections::BTreeSet;

use super::is_like_a_client;
use super::origin::{self, Goes, Trace};
use crate::app_database::sql_files::dialect::{shown, Dialect};
use crate::client_server::syntax::{At, Program, Value};
use crate::extract::paths::is_test_path;
use crate::model_calls::skipped;

/// Words in the name of an address that say nothing of what is stored there.
const PLAIN_WORDS: &[&str] = &[
    "ACCELERATE",
    "ADMIN",
    "ADMINISTRATOR",
    "APP",
    "CI",
    "CONFIG",
    "CONN",
    "CONNECTION",
    "CONNECTIONS",
    "CONNECTIONSTRING",
    "DATABASE",
    "DATABASES",
    "DATABASEURL",
    "DB",
    "DBS",
    "DBURL",
    "DEFAULT",
    "DEV",
    "DEVELOPMENT",
    "DIRECT",
    "DRIZZLE",
    "DSN",
    "E2E",
    "ENV",
    "HOST",
    "HOSTNAME",
    "INTEGRATION",
    "LOCAL",
    "MAIN",
    "MARIADB",
    "MASTER",
    "MAX",
    "MIGRATE",
    "MIGRATION",
    "MIGRATIONS",
    "MY",
    "MYSQL",
    "NAME",
    "NEON",
    "NEXT",
    "NO",
    "NODE",
    "NON",
    "NUXT",
    "OWNER",
    "PASS",
    "PASSWORD",
    "PATH",
    "PG",
    "PGDATABASE",
    "PGHOST",
    "PGPASSWORD",
    "PGPORT",
    "PGUSER",
    "POOL",
    "POOLED",
    "POOLER",
    "POOLING",
    "PORT",
    "POSTGRES",
    "POSTGRESQL",
    "PREVIEW",
    "PRIMARY",
    "PRISMA",
    "PRIVATE",
    "PROCESS",
    "PROD",
    "PRODUCTION",
    "PUBLIC",
    "READ",
    "READER",
    "READONLY",
    "REPLICA",
    "ROLE",
    "SECRET",
    "SERVER",
    "SERVICE",
    "SETTINGS",
    "SHADOW",
    "SIZE",
    "SQL",
    "SQLITE",
    "SSL",
    "STAGING",
    "STRING",
    "SUPABASE",
    "TEST",
    "TESTS",
    "TIMEOUT",
    "TRANSACTION",
    "UNPOOLED",
    "URI",
    "URL",
    "USER",
    "USERNAME",
    "VERCEL",
    "VITE",
    "WRITE",
    "WRITER",
];

/// What the name of an address says of the database beyond those words: `CRM` of
/// `CRM_DATABASE_URL`, and nothing of `DATABASE_URL`.
type About = BTreeSet<String>;

/// How deep one address may stand in what a client is made with.
const DEEPEST: usize = 5;

#[derive(Default)]
pub(super) struct Clients {
    /// The kinds of database that the files of the schema are for.
    kinds: BTreeSet<Dialect>,
    /// What the tool that runs the migrations calls its address.
    of_the_tool: BTreeSet<About>,
    /// What the clients of the app call theirs.
    all: BTreeSet<About>,
    has_a_client: bool,
    /// Whether some file loads a package for another kind of store.
    has_another_store: bool,
}

impl Clients {
    pub(super) fn of(program: &Program<'_>, files: &[(String, String)]) -> Self {
        let mut found = Clients::default();
        for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
            found.kinds.extend(kinds(path, text));
            if runs_migrations(path) {
                found.of_the_tool.extend(named_in(text));
            }
        }
        for (file, module) in program.files() {
            let imports = module.imports();
            let mut packages = imports.iter().map(|(name, _)| origin::of_package(name));
            found.has_another_store |= packages.any(|goes| goes == Goes::Elsewhere);
            for call in &module.calls {
                let Some(trace) = origin::made(program, At { file, node: *call }) else {
                    continue;
                };
                if trace.goes == Goes::ToTheDatabase && found.fits(trace.dialect) {
                    found.has_a_client = true;
                    // A test or a script makes a database for itself, under a name of its own.
                    if !is_beside_the_app(program.path(file)) {
                        found.all.extend(about(program, &trace));
                    }
                }
            }
        }
        found
    }

    /// Whether the files may be for this kind of database. Without a sign of any they may.
    fn fits(&self, dialect: Option<Dialect>) -> bool {
        self.kinds.is_empty() || dialect.is_none_or(|dialect| self.kinds.contains(&dialect))
    }

    /// Where the call or the tagged text with this callee goes.
    pub(super) fn goes(&self, program: &Program<'_>, callee: At) -> Goes {
        let trace = origin::trace(program, callee);
        let is_like_one = program
            .module(callee.file)
            .is_some_and(|module| is_like_a_client(module, callee.node));
        match trace.goes {
            Goes::ToTheDatabase if !self.fits(trace.dialect) => Goes::Elsewhere,
            Goes::ToTheDatabase => match about(program, &trace) {
                Some(about) if !self.is_ours(&about) => Goes::NotShown,
                Some(_) => Goes::ToTheDatabase,
                None if trace.is_by_imports && !is_like_one => match self.is_only_one() {
                    true => Goes::ToTheOnlyOne,
                    false => Goes::NotShown,
                },
                None if self.all.len() < 2 => Goes::ToTheDatabase,
                None => Goes::NotShown,
            },
            Goes::NotShown if self.is_only_one() && self.fits(trace.dialect) => Goes::ToTheOnlyOne,
            other => other,
        }
    }

    /// Whether a client that nothing shows can only be the one of the database.
    fn is_only_one(&self) -> bool {
        self.has_a_client && !self.has_another_store && self.all.len() < 2
    }

    fn is_ours(&self, about: &About) -> bool {
        if self.all.len() < 2 && self.of_the_tool.is_empty() {
            return true;
        }
        match self.of_the_tool.is_empty() {
            true => about.is_empty(),
            false => about.is_empty() || self.of_the_tool.contains(about),
        }
    }
}

/// The kinds of database that a file of a schema shows.
fn kinds(path: &str, text: &str) -> BTreeSet<Dialect> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let has = |all: &[(&str, Dialect)]| {
        let found = all.iter().filter(|(sign, _)| text.contains(sign));
        found.map(|(_, dialect)| *dialect).collect()
    };
    if name.ends_with(".sql") {
        return shown(text);
    }
    if name.ends_with(".prisma") {
        return has(&[
            ("\"postgresql\"", Dialect::Postgres),
            ("\"postgres\"", Dialect::Postgres),
            ("\"cockroachdb\"", Dialect::Postgres),
            ("\"mysql\"", Dialect::MySql),
            ("\"sqlite\"", Dialect::Sqlite),
        ]);
    }
    if text.contains("drizzle-orm") {
        return has(&[
            ("pgTable", Dialect::Postgres),
            ("pgSchema", Dialect::Postgres),
            ("mysqlTable", Dialect::MySql),
            ("sqliteTable", Dialect::Sqlite),
        ]);
    }
    BTreeSet::new()
}

fn is_beside_the_app(path: &str) -> bool {
    let is_beside = |part: &str| matches!(part, "scripts" | "testing" | "testcontainers");
    is_test_path(path) || path.contains(".integration.") || path.split('/').any(is_beside)
}

/// Whether the file tells the tool that runs the migrations where the database is.
fn runs_migrations(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.ends_with(".prisma")
        || (name.contains(".config.")
            && (name.starts_with("drizzle") || name.starts_with("prisma")))
        || name.starts_with("knexfile.")
        || name.starts_with("ormconfig.")
}

/// What the addresses in a text of settings are about.
fn named_in(text: &str) -> BTreeSet<About> {
    let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    let addresses = words.filter(|word| is_a_setting(word) && is_an_address(word));
    addresses.map(words_of).collect()
}

/// Whether the file takes the address of a database from the environment.
pub(super) fn holds_addresses(text: &str) -> bool {
    text.contains("env")
        && [
            "DATABASE_URL",
            "DB_URL",
            "POSTGRES_URL",
            "MYSQL_URL",
            "PG_URL",
        ]
        .iter()
        .any(|name| text.contains(name))
}

/// `CRM_DATABASE_URL`
fn is_a_setting(word: &str) -> bool {
    word.len() > 3
        && word.starts_with(|c: char| c.is_ascii_uppercase())
        && word
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn is_an_address(word: &str) -> bool {
    const ENDS: &[&str] = &["URL", "URI", "DSN", "HOST", "DATABASE", "STRING", "DB"];
    ENDS.iter().any(|end| word.ends_with(end))
}

/// The words of `CRM_DATABASE_URL` and of `crmDatabaseUrl` that say something.
fn words_of(name: &str) -> About {
    let mut spaced = String::with_capacity(name.len() + 8);
    let mut was_small = false;
    for c in name.chars() {
        if was_small && c.is_ascii_uppercase() {
            spaced.push('_');
        }
        was_small = c.is_ascii_lowercase();
        spaced.push(c.to_ascii_uppercase());
    }
    let words = spaced.split('_').filter(|word| {
        !word.is_empty() && !PLAIN_WORDS.contains(word) && !word.chars().all(|c| c.is_ascii_digit())
    });
    words.map(str::to_string).collect()
}

/// What the address of a client is about. `None` when nothing shows its address.
fn about(program: &Program<'_>, trace: &Trace) -> Option<About> {
    let made = trace.made?;
    let module = program.module(made.file)?;
    let arguments = module.arguments(made.node);
    if arguments.is_empty() {
        // The package takes the usual settings: `PGHOST`, `DATABASE_URL`.
        return Some(About::new());
    }
    let mut names = BTreeSet::new();
    for node in arguments {
        addresses(program, At { node, ..made }, DEEPEST, &mut names);
    }
    let mut abouts: BTreeSet<About> = names.iter().map(|name| words_of(name)).collect();
    // `process.env.DATABASE_URL ?? process.env.CRM_DATABASE_URL`: the first one alone would do.
    match abouts.contains(&About::new()) {
        true => Some(About::new()),
        false => abouts.pop_first(),
    }
}

/// The settings that a value is made from.
fn addresses(program: &Program<'_>, at: At, deep: usize, found: &mut BTreeSet<String>) {
    let Some(module) = program.module(at.file) else {
        return;
    };
    let tree = &module.tree;
    let mut left = vec![at.node];
    while let Some(node) = left.pop() {
        let here = At { node, ..at };
        let name = match tree.kind(node) {
            "member_expression" => {
                let last = tree.child(node, "property").map(|p| tree.text(p));
                last.unwrap_or_default()
            }
            "string" => tree.text(node).trim_matches(['"', '\'']),
            "identifier" | "shorthand_property_identifier" => tree.text(node),
            _ => {
                left.extend(tree.children(node));
                continue;
            }
        };
        if is_a_setting(name) && is_an_address(name) {
            found.insert(name.to_string());
            continue;
        }
        match program.value(here) {
            // `settings.crm`, with `{ crm: process.env.CRM_DATABASE_URL }`
            Value::Global(path) => {
                let last = path.last().copied().unwrap_or_default();
                if is_a_setting(last) && is_an_address(last) {
                    found.insert(last.to_string());
                }
            }
            Value::Code(value) if value != here && deep > 0 => {
                addresses(program, value, deep - 1, found);
            }
            // `getUrl().crm`
            _ if tree.is(node, "member_expression") => {
                left.extend(tree.child(node, "object"));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_an_address_says_what_is_stored_there() {
        let about = |name: &str| words_of(name).into_iter().collect::<Vec<_>>().join(" ");
        for plain in [
            "DATABASE_URL",
            "POSTGRES_URL_NON_POOLING",
            "TEST_DB_URL",
            "databaseUrl",
        ] {
            assert_eq!(about(plain), "", "{plain}");
        }
        assert_eq!(about("CRM_DATABASE_URL"), "CRM");
        assert_eq!(about("crmDatabaseUrl"), "CRM");
        assert_eq!(about("ANALYTICS_PG_URL_2"), "ANALYTICS");
    }
}
