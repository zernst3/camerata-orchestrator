//! Which database the client of a query asks. A repository may hold SQL for a second one: another
//! address in the settings, or a package for another kind of database than the files are for.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use super::is_like_a_client;
use super::origin::{self, Goes, Trace};
use crate::app_database::settings::{
    self, addresses, is_a_setting, is_an_address, is_beside_the_app, words_of, About,
};
use crate::app_database::sql_files::dialect::{shown, Dialect};
use crate::client_server::syntax::{At, FileId, Program};
use crate::model_calls::skipped;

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
    /// What the packages that a file loads say.
    by_imports: RefCell<HashMap<FileId, Trace>>,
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
        let trace = origin::trace(program, callee, |module| {
            let mut known = self.by_imports.borrow_mut();
            *known
                .entry(callee.file)
                .or_insert_with(|| origin::by_imports(module))
        });
        let is_like_one = program
            .module(callee.file)
            .is_some_and(|module| is_like_a_client(module, callee.node));
        match trace.goes {
            Goes::ToTheDatabase if !self.fits(trace.dialect) => Goes::Elsewhere,
            Goes::ToTheDatabase => {
                let about = about(program, &trace);
                let is_shown = !about.is_empty();
                let is_ours = match is_shown {
                    true => about.iter().all(|about| self.is_ours(about)),
                    false => self.all.len() < 2,
                };
                match is_ours {
                    true if is_shown || !trace.is_by_imports || is_like_one => Goes::ToTheDatabase,
                    true if self.is_only_one() => Goes::ToTheOnlyOne,
                    _ => Goes::NotShown,
                }
            }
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

/// What the address of a client is about. Empty when nothing shows its address, and more than one
/// thing when it may be one of several.
fn about(program: &Program<'_>, trace: &Trace) -> BTreeSet<About> {
    let made = trace
        .made
        .and_then(|at| Some((at, program.module(at.file)?)));
    let Some((made, module)) = made else {
        return BTreeSet::new();
    };
    let arguments = module.arguments(made.node);
    if arguments.is_empty() {
        // The package takes the usual settings: `PGHOST`, `DATABASE_URL`.
        return BTreeSet::from([About::new()]);
    }
    // `new Database("cache.db")`: a file of its own, by its name.
    let first = arguments.first().map(|first| module.tree.text(*first));
    let file = first.and_then(|first| {
        let name = first.trim_matches(['"', '\'', '`']);
        let name = name.rsplit('/').next()?.strip_suffix(".db").or_else(|| {
            let ends = [".sqlite", ".sqlite3"];
            ends.iter()
                .find_map(|end| name.rsplit('/').next()?.strip_suffix(end))
        })?;
        (first.len() > name.len() && !name.contains(['$', '{'])).then(|| words_of(name))
    });
    if let Some(about) = file {
        return BTreeSet::from([about]);
    }
    let all = arguments.into_iter();
    let names = all.flat_map(|node| addresses(program, At { node, ..made }));
    settings::abouts(&names.collect())
}
