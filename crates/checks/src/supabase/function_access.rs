//! Who can call a database function: the reachability half of the three function rules
//! (`SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1`, `SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1` and
//! `SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1`).
//!
//! PostgreSQL grants `EXECUTE` to `PUBLIC` on every new function, so a function is callable by
//! every role until a migration takes that right away. A Supabase project may also grant it to
//! `anon` and `authenticated` by name on every new function in the schema `public`, which a
//! revoke from `PUBLIC` leaves alone. Whether it does depends on when the project was created and
//! on its Data API settings, and no migration shows it. So a function is closed only when each of
//! the three roles has lost the right. [`FunctionAccess`] follows them one by one through the
//! statements that change it, in file order and the last one wins:
//!
//! - `CREATE FUNCTION` starts a function with the default rights in force at that point.
//!   `CREATE OR REPLACE` of a function that exists keeps the rights it has.
//! - `GRANT` and `REVOKE` (`EXECUTE` or `ALL`) on a named function or on
//!   `ALL FUNCTIONS IN SCHEMA`, which reaches only the functions that exist by then.
//! - `ALTER DEFAULT PRIVILEGES`, for functions created after it. A revoke `IN SCHEMA` does not
//!   touch the global right of `PUBLIC`, so it never makes a function unreachable by itself.
//! - `DROP FUNCTION` and `ALTER FUNCTION ... SET SCHEMA` or `RENAME TO`.
//!
//! A `GRANT` or `REVOKE` that names a function no earlier file created is held until the function
//! appears: file names do not always sort in the order the files were applied.
//!
//! # One database at a time
//!
//! A repository can hold more than one Supabase project, and each has its own database: a revoke
//! in one says nothing about the other. The folder that holds the `supabase` folder is the border
//! ([`databases`]), and each project follows its own settings file.
//!
//! # When a function counts as reachable from outside
//!
//! - A trigger function is never reachable: PostgreSQL refuses to call it directly.
//! - A function in a schema that the Data API does not expose is not reachable. Only the list in
//!   the Supabase settings file shows that. Without one nobody can tell, so a default alone counts in
//!   the schema `public` and nowhere else, while a named grant keeps counting everywhere
//!   ([`Reach::GrantedSchemaUnknown`]).
//! - A broad role ([`BROAD_ROLES`]) that holds the right makes it reachable
//!   ([`Reach::Granted`] when a statement gave it, [`Reach::ByDefault`] when nothing took the
//!   default of PostgreSQL away, [`Reach::PlatformDefault`] when only the grants a Supabase
//!   project may have made itself are left).
//! - A default alone counts only where a Data API is in evidence (a `supabase` folder, or SQL
//!   that names `anon`, `service_role` or `auth.uid()`). A plain PostgreSQL project has no
//!   endpoint that hands a function to an anonymous visitor, so there a named grant is needed.
//!   It does not count for a `PROCEDURE` either, which is started with `CALL`.
//!
//! # What this deliberately does not do
//!
//! - `FOR ROLE` of `ALTER DEFAULT PRIVILEGES` is not matched against the role that runs the
//!   migrations, which no file names: the revoke is taken to apply.
//! - A loop in a `DO` block that takes the right away from functions it finds at run time is not
//!   run: [`FunctionFacts::reach_unsure`] says so. Plain statements in a block count. Overloads are told apart by the number of
//!   their input parameters, not by the types.

use std::collections::{BTreeMap, BTreeSet};

use super::config::read_settings_in;
use super::do_block::{is_conditional, quoted_texts, runs_text, DoBlock};
use super::harmless_types::is_harmless;
use super::replay_files::{describes_the_database, run_order, undo_starts_at};
use super::splitter::{split_statements, SqlStatement};
use super::sql_parse::{
    contains_kw_seq, first_dollar_quote_start, match_kw_seq, parse_ident, parse_qualified_name,
    skip_ws,
};
use super::sql_quotes::{closing_paren, code_chars, quoted_end};
use crate::arch_checker::{matches_any_glob, ArchViolation, RepoView};

/// The files the three function rules read: every `.sql` file, and the Supabase configuration
/// that names the exposed schemas.
pub(super) const FUNCTION_RULE_GLOBS: &[&str] = &[
    "**/*.sql",
    CONFIG_GLOBS[0],
    CONFIG_GLOBS[1],
    CONFIG_GLOBS[2],
];

const SQL_GLOBS: &[&str] = &["**/*.sql"];
const CONFIG_GLOBS: &[&str] = &[
    "**/supabase/config.toml",
    "**/supabase/config.jsonc",
    "**/supabase/config.json",
];
const SUPABASE_FOLDER: &str = "supabase";

/// Roles that stand for an anonymous or any signed-in API caller. `anon` and `authenticated` are
/// Supabase's own, `public` is PostgreSQL's name for every role.
const BROAD_ROLES: &[&str] = &["anon", "public", "authenticated"];

/// The broad roles a Supabase project may grant `EXECUTE` to by name on new functions, and the
/// one schema in which it does.
const PLATFORM_ROLES: &[&str] = &["anon", "authenticated"];
const PLATFORM_SCHEMA: &str = "public";

/// Whether, and why, an API caller can call a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    /// No broad role holds the right, or the function cannot be called from outside at all.
    No,
    /// Nothing took away the right PostgreSQL gives every role on a new function.
    ByDefault,
    /// The right was taken from `PUBLIC`, but not from `anon` or `authenticated`, to which the
    /// project may have granted it by name when the function was created.
    PlatformDefault,
    /// A `GRANT` (or a default privilege) names a broad role, but no file shows whether the API
    /// exposes the schema.
    GrantedSchemaUnknown,
    /// A `GRANT` (or a default privilege) names a broad role.
    Granted,
}

impl Reach {
    /// A statement gave the right to a broad role by name.
    pub(super) fn is_granted_by_name(self) -> bool {
        matches!(self, Self::Granted | Self::GrantedSchemaUnknown)
    }

    /// Who can call the function and why, for a finding's text. Empty for [`Reach::No`].
    pub(super) fn sentence(self) -> &'static str {
        match self {
            Self::No => "",
            Self::Granted => {
                "Anonymous visitors or any signed-in user can call it through the project's API, \
                 because this SQL grants EXECUTE to a broad role (anon/public/authenticated)."
            }
            Self::GrantedSchemaUnknown => {
                "Anonymous visitors or any signed-in user can call it if the project's API exposes \
                 its schema, because this SQL grants EXECUTE to a broad role \
                 (anon/public/authenticated). The files do not show which schemas the API exposes, \
                 so check that in the project's API settings."
            }
            Self::ByDefault => {
                "Anonymous visitors can call it through the project's API: every role (anon \
                 included) may call a new function until that right is revoked from public. No \
                 plain REVOKE in this SQL takes it away, and a default revoke limited to one \
                 schema does not either."
            }
            Self::PlatformDefault => {
                "It may still be open to anonymous visitors or any signed-in user: this SQL \
                 revokes the right to call it from public, but not from both anon and \
                 authenticated. Some Supabase projects also grant EXECUTE to those two roles by \
                 name on every new function in the public schema, depending on when the project \
                 was created and on its Data API settings. The migrations do not show which kind \
                 this project is, so check it there."
            }
        }
    }
}

/// Whether a function has a `search_path` of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Path {
    Fixed,
    /// A block sets one for functions it picks at run time.
    Unsure,
    Open,
}

/// What the replay knows about one function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FunctionFacts {
    pub(super) reach: Reach,
    /// A block takes rights away from functions it picks at run time, so `reach` may be too wide.
    pub(super) reach_unsure: bool,
    /// The files show an API on top of the database.
    pub(super) data_api: bool,
    /// Declared or altered to `SECURITY DEFINER`, and not back.
    pub(super) definer: bool,
    /// The statement that made a `SECURITY DEFINER` function run as its caller.
    pub(super) invoker_by: Option<Place>,
    /// Why nobody outside can call it, when that is not a plain `REVOKE` or the list of schemas in
    /// `config.toml`. `reach` is [`Reach::No`] then.
    pub(super) closed_by: Option<String>,
    /// Why this version of the function is not the one in production: see [`side_versions`].
    pub(super) side: Option<String>,
    pub(super) path: Path,
    /// The statement after the definition that fixed the path.
    pub(super) path_by: Option<Place>,
    /// Its present name, after any `SET SCHEMA` or `RENAME TO`.
    pub(super) name: Name,
    /// Where its present definition stands.
    pub(super) file: String,
    pub(super) line: usize,
    /// Declared `RETURNS boolean`: it answers yes or no and hands back no rows.
    pub(super) returns_boolean: bool,
    /// Declared `RETURNS void`.
    pub(super) returns_nothing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Function,
    Procedure,
    Trigger,
}

type Name = (String, String);

/// A statement, for a finding's text: `file:line`.
pub(super) type Place = String;

/// A path and its content.
type File = (String, String);

#[derive(Debug)]
struct Function {
    /// The statement that holds its present definition, and the file it stands in.
    file: String,
    definition: SqlStatement,
    /// Its present name, after any `SET SCHEMA` or `RENAME TO`.
    name: Name,
    arity: usize,
    kind: Kind,
    returns_boolean: bool,
    returns_nothing: bool,
    definer: bool,
    invoker_by: Option<Place>,
    path: Path,
    path_by: Option<Place>,
    /// A plain statement in a `DO` block took the last right away.
    closed_by: Option<Place>,
    rights_unsure: bool,
    dropped: bool,
    /// Broad roles a statement gave the right to.
    granted: BTreeSet<String>,
    /// `PUBLIC` still holds the right PostgreSQL gave it at creation.
    default_right: bool,
    /// The roles that may hold it by name because the project granted it at creation.
    platform: BTreeSet<String>,
}

/// `GRANT` (`true`) or `REVOKE` (`false`) of the right to call, for some broad roles.
#[derive(Debug, Clone)]
struct RightsChange {
    grant: bool,
    roles: BTreeSet<String>,
}

#[derive(Debug)]
struct Defaults {
    public: bool,
    /// The roles a Supabase project may grant the right to on a new function in `public`.
    platform: BTreeSet<String>,
    everywhere: BTreeSet<String>,
    by_schema: BTreeMap<String, BTreeSet<String>>,
    /// The block that changed them last.
    in_block: Option<Place>,
}

/// The replayed rights of every function in the SQL of one database.
#[derive(Debug)]
struct FunctionAccess {
    functions: Vec<Function>,
    defaults: Defaults,
    /// Changes that name a function not created yet.
    held: BTreeMap<Name, Vec<(Option<usize>, RightsChange)>>,
    exposed: Exposed,
    data_api: bool,
}

/// The schemas the API exposes, `None` when no configuration names them.
#[derive(Debug, Clone, Default)]
struct Exposed {
    schemas: Option<BTreeSet<String>>,
    /// What the lists of `config.toml` alone say, without the switch that turns the API off and
    /// without settings in JSON.
    listed: Option<BTreeSet<String>>,
}

/// Every function in the SQL of `repo` as its last definition leaves it, read by `parse`, one
/// database after the other and in the order of its name. A dropped function is left out, and so
/// is one `parse` can't read.
pub(super) fn functions_of<T>(
    repo: &RepoView<'_>,
    parse: impl Fn(&SqlStatement, &str) -> Option<T>,
    undo: UndoFiles,
) -> Vec<(T, FunctionFacts)> {
    let mut all: Vec<&File> = repo
        .files
        .iter()
        .filter(|(path, _)| matches_any_glob(SQL_GLOBS, path))
        .collect();
    let runs = all.iter().filter(|(path, _)| describes_the_database(path));
    let mut files: Vec<&File> = runs.copied().collect();
    files.sort_by(|a, b| run_order(&a.0, &b.0));
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let data_api = has_data_api(repo.files);
    let replayed = |files: &[&File], cut: &dyn Fn(&File) -> Option<usize>| {
        let mut found = Vec::new();
        for (project, files) in databases(files) {
            let exposed = exposed_schemas(repo, project.as_deref());
            let access = FunctionAccess::replay(&files, exposed, data_api, cut);
            found.extend(access.functions(&parse));
        }
        found
    };
    let mut found = replayed(&files, &|(path, content)| undo_starts_at(path, content));
    let side = all
        .iter()
        .any(|(path, content)| undo_starts_at(path, content).is_some())
        || all.iter().map(|f| &f.0).ne(files.iter().map(|f| &f.0));
    if side {
        let versions = replayed(&all, &|(path, content)| undo.starts_at(path, content));
        found.extend(versions.into_iter().map(|(parsed, mut facts)| {
            facts.side = Some(side_reason(repo.files, &facts.file, facts.line));
            (parsed, facts)
        }));
    }
    found
}

/// Whether the versions of a function that only an undo file holds are read for
/// [`FunctionFacts::side`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UndoFiles {
    Read,
    /// The two usual marks of an undo file or half take it out.
    Skip,
}

impl UndoFiles {
    fn starts_at(self, path: &str, content: &str) -> Option<usize> {
        let other_ending = [".rollback.sql", ".undo.sql"]
            .iter()
            .any(|end| path.to_ascii_lowercase().ends_with(end));
        let skips = self == Self::Skip && !other_ending;
        undo_starts_at(path, content).filter(|_| skips)
    }
}

/// Why a statement at `line` of `file` says nothing about production, or, when it runs there, why
/// what it leaves behind is not the last word. The rules call such a place correct, and a reviewer
/// sees it all the same.
pub(super) fn side_reason(files: &[File], file: &str, line: usize) -> String {
    let content = files.iter().find(|(path, _)| path == file);
    let undone = content
        .and_then(|(path, content)| undo_starts_at(path, content))
        .is_some_and(|start| line >= start);
    if undone || !describes_the_database(file) {
        "production does not run this statement: it undoes a migration, fills or tests a database or \
         is meant for a local one"
            .to_string()
    } else {
        "only a file that production does not run, or another order of the numbered migrations, \
         leaves it like this"
            .to_string()
    }
}

/// `found` without the findings about a side version of a function that has one of its own.
pub(super) fn without_repeats(found: Vec<(bool, ArchViolation)>) -> Vec<ArchViolation> {
    let key = |v: &ArchViolation| (v.object.clone(), project_folder(&v.file));
    let own = found.iter().filter(|(side, _)| !side);
    let own: BTreeSet<_> = own.map(|(_, v)| key(v)).collect();
    let keeps = |(side, v): &(bool, ArchViolation)| !side || !own.contains(&key(v));
    found.into_iter().filter(keeps).map(|(_, v)| v).collect()
}

/// The SQL files of each database, with the folder of the project it belongs to.
///
/// A project is a folder that holds a `supabase` folder with SQL in it, and a file belongs to the
/// deepest project it stands in. With one project (or none) every file counts for it, wherever it
/// stands. With more, the files outside all of them are read together as one more database.
fn databases<'a>(files: &[&'a File]) -> Vec<(Option<String>, Vec<&'a File>)> {
    let projects: BTreeSet<String> = files.iter().filter_map(|f| project_folder(&f.0)).collect();
    let mut found: BTreeMap<Option<String>, Vec<&File>> = BTreeMap::new();
    for &file in files {
        let project = projects.iter().filter(|p| file.0.starts_with(*p));
        let deepest = project.max_by_key(|p| p.len()).cloned();
        found.entry(deepest).or_default().push(file);
    }
    if found.keys().flatten().count() < 2 {
        return vec![(None, files.to_vec())];
    }
    found.into_iter().collect()
}

/// The folder that holds the last `supabase` folder of `path`, with its `/` (empty at the root of
/// the repository).
fn project_folder(path: &str) -> Option<String> {
    let mut folders: Vec<&str> = path.split('/').collect();
    folders.pop();
    let at = folders.iter().rposition(|f| *f == SUPABASE_FOLDER)?;
    Some(folders[..at].iter().map(|f| format!("{f}/")).collect())
}

impl FunctionAccess {
    fn replay(
        files: &[&File],
        exposed: Exposed,
        data_api: bool,
        undo_from: &dyn Fn(&File) -> Option<usize>,
    ) -> Self {
        let mut access = Self {
            functions: Vec::new(),
            defaults: Defaults {
                public: true,
                platform: PLATFORM_ROLES.iter().map(ToString::to_string).collect(),
                everywhere: BTreeSet::new(),
                by_schema: BTreeMap::new(),
                in_block: None,
            },
            held: BTreeMap::new(),
            exposed,
            data_api,
        };
        for file in files {
            let undo_from = undo_from(file);
            let (path, content) = file;
            for stmt in split_statements(content) {
                if undo_from.is_none_or(|line| stmt.line < line) {
                    access.apply(&stmt, path);
                }
            }
        }
        access
    }

    fn functions<T>(
        &self,
        parse: impl Fn(&SqlStatement, &str) -> Option<T>,
    ) -> Vec<(T, FunctionFacts)> {
        let mut living: Vec<&Function> = self.functions.iter().filter(|f| !f.dropped).collect();
        living.sort_by(|a, b| a.name.cmp(&b.name));
        living
            .into_iter()
            .filter_map(|f| {
                let reach = self.reach_of(f, self.exposed.schemas.as_ref());
                let by_settings = self.reach_of(f, self.exposed.listed.as_ref()) != Reach::No;
                let closed_by = if reach != Reach::No {
                    None
                } else if by_settings {
                    Some("the Supabase settings say that the API does not serve it".to_string())
                } else {
                    let by = f.closed_by.as_ref();
                    by.map(|place| format!("the block at {place} takes the right to call it away"))
                };
                let facts = FunctionFacts {
                    reach,
                    invoker_by: f.invoker_by.clone(),
                    closed_by,
                    side: None,
                    path_by: f.path_by.clone(),
                    reach_unsure: f.rights_unsure,
                    data_api: self.data_api,
                    definer: f.definer,
                    path: f.path,
                    name: f.name.clone(),
                    file: f.file.clone(),
                    line: f.definition.line,
                    returns_boolean: f.returns_boolean,
                    returns_nothing: f.returns_nothing,
                };
                parse(&f.definition, &f.file).map(|parsed| (parsed, facts))
            })
            .collect()
    }

    fn reach_of(&self, f: &Function, exposed: Option<&BTreeSet<String>>) -> Reach {
        let schema = &f.name.0;
        let exposed = exposed.map(|names| names.contains(schema));
        let unknown = exposed.is_none() && schema != PLATFORM_SCHEMA;
        if f.kind == Kind::Trigger || exposed == Some(false) {
            Reach::No
        } else if !f.granted.is_empty() {
            if unknown {
                Reach::GrantedSchemaUnknown
            } else {
                Reach::Granted
            }
        } else if unknown || !self.data_api || f.kind != Kind::Function {
            Reach::No
        } else if f.default_right {
            Reach::ByDefault
        } else if !f.platform.is_empty() {
            Reach::PlatformDefault
        } else {
            Reach::No
        }
    }

    fn apply(&mut self, definition: &SqlStatement, file: &str) {
        let raw: Vec<char> = definition.text.chars().collect();
        let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
        let stmt = Stmt {
            raw: &raw,
            upper: &upper,
        };
        let start = skip_ws(&upper, 0);
        if let Some(i) = stmt.words(start, &["CREATE"]) {
            self.create(&stmt, i, definition, file);
        } else if let Some(i) = stmt.words(start, &["DROP"]) {
            self.drop_functions(&stmt, i);
        } else if let Some(i) = stmt.words(start, &["ALTER", "DEFAULT", "PRIVILEGES"]) {
            self.alter_defaults(&stmt, i);
        } else if let Some(i) = stmt.words(start, &["ALTER"]) {
            self.alter_function(&stmt, i, &format!("{file}:{}", definition.line));
        } else if stmt.words(start, &["DO"]).is_some() {
            self.run_block(definition, file);
        } else {
            self.change_rights(&stmt, start);
        }
    }

    /// The statements of a `DO` block that change a function, and the loops that may change it.
    fn run_block(&mut self, definition: &SqlStatement, file: &str) {
        const STARTS: &[&[&str]] = &[
            &["ALTER", "FUNCTION"],
            &["DROP", "FUNCTION"],
            &["GRANT"],
            &["REVOKE"],
            &["ALTER", "DEFAULT", "PRIVILEGES"],
        ];
        // A condition on what exists decides nothing here: without the function or the role there
        // is nothing to change.
        const ASKS: &[&str] = &["pg_proc", "pg_roles", "information_schema", "to_regproc"];
        let Some(block) = DoBlock::read(&definition.text) else {
            return;
        };
        let sure = !is_conditional(&block.code, &block.text, ASKS);
        for piece in &block.pieces {
            if let Some(text) = DoBlock::statement_in(&piece.text, STARTS) {
                // Under any other condition only a grant is taken to have run.
                if sure || text.to_ascii_lowercase().starts_with("grant") {
                    let line = definition.line + piece.line - 1;
                    let end_line = line;
                    let statement = SqlStatement {
                        text,
                        line,
                        end_line,
                    };
                    let open = |access: &Self, f: &Function| {
                        access.reach_of(f, access.exposed.listed.as_ref()) != Reach::No
                    };
                    let before: Vec<bool> = self.functions.iter().map(|f| open(self, f)).collect();
                    self.apply(&statement, file);
                    let closed: Vec<usize> = (0..self.functions.len())
                        .filter(|&i| {
                            before.get(i) == Some(&true) && !open(self, &self.functions[i])
                        })
                        .collect();
                    if statement
                        .text
                        .to_ascii_lowercase()
                        .starts_with("alter default")
                    {
                        self.defaults.in_block = Some(format!("{file}:{line}"));
                    }
                    for i in closed {
                        self.functions[i].closed_by = Some(format!("{file}:{line}"));
                    }
                }
                continue;
            }
            if !runs_text(&piece.text) {
                continue;
            }
            let texts = quoted_texts(&piece.text).join(" ").to_lowercase();
            let sets_path = texts.contains("alter ") && texts.contains("search_path");
            let revokes = texts.contains("revoke ")
                && ["function", "routine"]
                    .iter()
                    .any(|kind| texts.contains(kind));
            for f in self.functions.iter_mut().filter(|f| !f.dropped) {
                if !block.may_pick_from(&f.name.0) {
                    continue;
                }
                if sets_path && f.path == Path::Open {
                    f.path = Path::Unsure;
                }
                f.rights_unsure |= revokes;
            }
        }
    }

    fn create(&mut self, stmt: &Stmt<'_>, i: usize, definition: &SqlStatement, file: &str) {
        let i = stmt.words(i, &["OR", "REPLACE"]).unwrap_or(i);
        let (mut kind, i) = if let Some(i) = stmt.words(i, &["FUNCTION"]) {
            (Kind::Function, i)
        } else if let Some(i) = stmt.words(i, &["PROCEDURE"]) {
            (Kind::Procedure, i)
        } else {
            return;
        };
        let Some((name, arity, after)) = stmt.routine(i) else {
            return;
        };
        let body = first_dollar_quote_start(stmt.raw, after).unwrap_or(stmt.raw.len());
        let returned = stmt.returned_type(after, body);
        if matches!(returned.as_deref(), Some("trigger" | "event_trigger")) {
            kind = Kind::Trigger;
        }
        let returns_boolean = matches!(returned.as_deref(), Some("boolean" | "bool"));
        let returns_nothing = returned.as_deref() == Some("void");
        let options = Options::read(&stmt.raw[after..]);
        let definer = options.definer == Some(true);
        let path = options.path.unwrap_or(Path::Open);
        let arity = arity.unwrap_or(0);

        if let Some(known) = self
            .functions
            .iter_mut()
            .find(|f| !f.dropped && f.name == name && f.arity == arity)
        {
            // The same function again: it keeps the rights it has.
            known.file = file.to_string();
            known.definition = definition.clone();
            known.kind = kind;
            known.returns_boolean = returns_boolean;
            known.returns_nothing = returns_nothing;
            known.definer = definer;
            known.invoker_by = None;
            known.path = path;
            known.path_by = None;
        } else {
            let mut granted = self.defaults.everywhere.clone();
            granted.extend(
                self.defaults
                    .by_schema
                    .get(&name.0)
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
            let platform = if name.0 == PLATFORM_SCHEMA {
                self.defaults.platform.clone()
            } else {
                BTreeSet::new()
            };
            self.functions.push(Function {
                file: file.to_string(),
                definition: definition.clone(),
                name: name.clone(),
                arity,
                kind,
                returns_boolean,
                returns_nothing,
                definer,
                invoker_by: None,
                path,
                path_by: None,
                closed_by: self.defaults.in_block.clone(),
                rights_unsure: false,
                dropped: false,
                granted,
                default_right: self.defaults.public,
                platform,
            });
        }
        for (arity, change) in self.held.remove(&name).unwrap_or_default() {
            self.change_named(&name, arity, &change);
        }
    }

    fn drop_functions(&mut self, stmt: &Stmt<'_>, i: usize) {
        let Some(i) = stmt.routine_word(i) else {
            return;
        };
        let i = stmt.words(i, &["IF", "EXISTS"]).unwrap_or(i);
        for (name, arity) in stmt.routines(i).0 {
            for f in self.exactly(&name, arity) {
                f.dropped = true;
            }
        }
    }

    /// The living functions of that name, and with that number of input parameters when the
    /// statement lists them. An `IF EXISTS` for an overload that is gone means no other one.
    fn exactly(
        &mut self,
        name: &Name,
        arity: Option<usize>,
    ) -> impl Iterator<Item = &mut Function> {
        let name = name.clone();
        self.functions.iter_mut().filter(move |f| {
            !f.dropped && f.name == name && arity.is_none_or(|count| count == f.arity)
        })
    }

    fn alter_function(&mut self, stmt: &Stmt<'_>, i: usize, place: &str) {
        let Some((name, arity, after)) = stmt.routine_word(i).and_then(|i| stmt.routine(i)) else {
            return;
        };
        let renamed = if let Some(i) = stmt.words(after, &["SET", "SCHEMA"]) {
            parse_ident(stmt.raw, i).map(|(schema, _)| (schema, name.1.clone()))
        } else if let Some(i) = stmt.words(after, &["RENAME", "TO"]) {
            parse_ident(stmt.raw, i).map(|(new, _)| (name.0.clone(), new))
        } else {
            None
        };
        if let Some(renamed) = renamed {
            for f in self.named(&name, arity) {
                f.name = renamed.clone();
            }
            return;
        }
        let options = Options::read(&stmt.raw[after..]);
        for f in self.exactly(&name, arity) {
            match options.definer {
                Some(false) if f.definer => f.invoker_by = Some(place.to_string()),
                Some(true) => f.invoker_by = None,
                _ => {}
            }
            f.definer = options.definer.unwrap_or(f.definer);
            if let Some(path) = options.path {
                let fixes = path == Path::Fixed;
                let first = f.path_by.take().filter(|_| fixes && f.path == Path::Fixed);
                f.path_by =
                    first.or_else(|| (fixes && f.path != Path::Fixed).then(|| place.to_string()));
                f.path = path;
            }
        }
    }

    /// `ALTER DEFAULT PRIVILEGES [FOR ROLE ...] [IN SCHEMA ...] GRANT|REVOKE ... ON FUNCTIONS`.
    fn alter_defaults(&mut self, stmt: &Stmt<'_>, mut i: usize) {
        let for_role = stmt
            .words(i, &["FOR", "ROLE"])
            .or_else(|| stmt.words(i, &["FOR", "USER"]));
        if let Some(after) = for_role {
            i = stmt.names(after).1;
        }
        let mut schemas = Vec::new();
        if let Some(after) = stmt.words(i, &["IN", "SCHEMA"]) {
            (schemas, i) = stmt.names(after);
        }
        let Some((grant, i)) = stmt.right_to_call(i) else {
            return;
        };
        let Some(i) = stmt
            .words(i, &["FUNCTIONS"])
            .or_else(|| stmt.words(i, &["ROUTINES"]))
        else {
            return;
        };
        let Some(change) = stmt.broad_roles(i, grant) else {
            return;
        };
        if schemas.is_empty() {
            if change.roles.contains("public") {
                self.defaults.public = grant;
            }
            let named = change.roles.iter().filter(|r| *r != "public").cloned();
            if grant {
                self.defaults.everywhere.extend(named);
            } else {
                self.defaults
                    .everywhere
                    .retain(|r| !change.roles.contains(r));
            }
        } else {
            for schema in schemas {
                if !grant && schema == PLATFORM_SCHEMA {
                    self.defaults.platform.retain(|r| !change.roles.contains(r));
                }
                let roles = self.defaults.by_schema.entry(schema).or_default();
                if grant {
                    roles.extend(change.roles.iter().cloned());
                } else {
                    roles.retain(|r| !change.roles.contains(r));
                }
            }
        }
    }

    /// `GRANT` and `REVOKE` of the right to call, on named functions or on a whole schema.
    fn change_rights(&mut self, stmt: &Stmt<'_>, start: usize) {
        let Some((grant, i)) = stmt.right_to_call(start) else {
            return;
        };
        let whole_schema = ["FUNCTIONS", "PROCEDURES", "ROUTINES"]
            .iter()
            .find_map(|word| stmt.words(i, &["ALL", word, "IN", "SCHEMA"]));
        if let Some(i) = whole_schema {
            let (schemas, i) = stmt.names(i);
            if let Some(change) = stmt.broad_roles(i, grant) {
                for f in &mut self.functions {
                    if schemas.contains(&f.name.0) {
                        f.change(&change);
                    }
                }
            }
            return;
        }
        let Some(i) = stmt.routine_word(i) else {
            return;
        };
        let (targets, i) = stmt.routines(i);
        let Some(change) = stmt.broad_roles(i, grant) else {
            return;
        };
        for (name, arity) in targets {
            if !self.change_named(&name, arity, &change) {
                self.held
                    .entry(name)
                    .or_default()
                    .push((arity, change.clone()));
            }
        }
    }

    /// Apply `change` to the function(s) `name` means. `false` when there is none yet.
    fn change_named(&mut self, name: &Name, arity: Option<usize>, change: &RightsChange) -> bool {
        let targets = self.named(name, arity);
        let any = !targets.is_empty();
        for f in targets {
            f.change(change);
        }
        any
    }

    /// The living functions `name` means: the overload with `arity` input parameters, or every
    /// overload when no list was written or none matches it.
    fn named(&mut self, name: &Name, arity: Option<usize>) -> Vec<&mut Function> {
        let exact = self
            .functions
            .iter()
            .any(|f| !f.dropped && f.name == *name && Some(f.arity) == arity);
        self.functions
            .iter_mut()
            .filter(|f| !f.dropped && f.name == *name && (!exact || Some(f.arity) == arity))
            .collect()
    }
}

impl Function {
    fn change(&mut self, change: &RightsChange) {
        if change.grant {
            self.granted.extend(change.roles.iter().cloned());
        } else {
            self.granted.retain(|r| !change.roles.contains(r));
            self.platform.retain(|r| !change.roles.contains(r));
            if change.roles.contains("public") {
                self.default_right = false;
            }
        }
    }
}

/// The options in `CREATE FUNCTION` and `ALTER FUNCTION` that the rules ask about, `None` for one
/// that isn't written.
#[derive(Debug, Default)]
struct Options {
    definer: Option<bool>,
    path: Option<Path>,
}

impl Options {
    /// Reads what follows the parameters. The body and every other quoted text say nothing, but a
    /// quoted name does: a dump writes `SET "search_path" TO 'public'`.
    fn read(after_parameters: &[char]) -> Self {
        let mut code: Vec<char> = Vec::with_capacity(after_parameters.len());
        let mut i = 0;
        while i < after_parameters.len() {
            let c = after_parameters[i];
            match quoted_end(after_parameters, i) {
                Some(end) if c == '"' => {
                    let name = &after_parameters[i + 1..end.saturating_sub(1).max(i + 1)];
                    code.push(' ');
                    code.extend(name.iter().map(char::to_ascii_uppercase));
                    code.push(' ');
                    i = end;
                }
                Some(end) => {
                    code.push(' ');
                    i = end;
                }
                None => {
                    code.push(c.to_ascii_uppercase());
                    i += 1;
                }
            }
        }
        let mut found = Self::default();
        for i in 0..code.len() {
            let words = |words: &[&str]| match_kw_seq(&code, i, words);
            if words(&["SECURITY", "DEFINER"]).is_some() {
                found.definer = Some(true);
            } else if words(&["SECURITY", "INVOKER"]).is_some() {
                found.definer = Some(false);
            } else if let Some(end) = words(&["SET", "SEARCH_PATH"]) {
                let end = skip_ws(&code, end);
                let end =
                    match_kw_seq(&code, end, &["TO"]).unwrap_or(if code.get(end) == Some(&'=') {
                        end + 1
                    } else {
                        end
                    });
                let default = match_kw_seq(&code, skip_ws(&code, end), &["DEFAULT"]).is_some();
                found.path = Some(if default { Path::Open } else { Path::Fixed });
            } else if words(&["RESET", "SEARCH_PATH"]).is_some()
                || words(&["RESET", "ALL"]).is_some()
            {
                found.path = Some(Path::Open);
            }
        }
        found
    }
}

/// One statement, as written and upper-cased for keywords.
pub(super) struct Stmt<'a> {
    pub(super) raw: &'a [char],
    pub(super) upper: &'a [char],
}

impl Stmt<'_> {
    /// The index of the next token after `words`, when they stand at `i`.
    pub(super) fn words(&self, i: usize, words: &[&str]) -> Option<usize> {
        match_kw_seq(self.upper, skip_ws(self.upper, i), words).map(|j| skip_ws(self.upper, j))
    }

    fn routine_word(&self, i: usize) -> Option<usize> {
        ["FUNCTION", "PROCEDURE", "ROUTINE"]
            .iter()
            .find_map(|word| self.words(i, &[word]))
    }

    /// `GRANT|REVOKE {EXECUTE | ALL [PRIVILEGES]} ON`: whether it grants, and what follows.
    /// `REVOKE GRANT OPTION FOR` leaves the right itself alone and is not matched.
    fn right_to_call(&self, i: usize) -> Option<(bool, usize)> {
        let (grant, i) = match self.words(i, &["GRANT"]) {
            Some(i) => (true, i),
            None => (false, self.words(i, &["REVOKE"])?),
        };
        let i = self
            .words(i, &["EXECUTE"])
            .or_else(|| self.words(i, &["ALL", "PRIVILEGES"]))
            .or_else(|| self.words(i, &["ALL"]))?;
        Some((grant, self.words(i, &["ON"])?))
    }

    /// `TO|FROM role, ...`: the broad roles among them, or `None` when there is none.
    fn broad_roles(&self, i: usize, grant: bool) -> Option<RightsChange> {
        let i = self.words(i, &[if grant { "TO" } else { "FROM" }])?;
        let roles: BTreeSet<String> = self
            .names(i)
            .0
            .into_iter()
            .filter(|role| BROAD_ROLES.contains(&role.as_str()))
            .collect();
        (!roles.is_empty()).then_some(RightsChange { grant, roles })
    }

    /// A comma-separated list of plain names.
    pub(super) fn names(&self, mut i: usize) -> (Vec<String>, usize) {
        let mut names = Vec::new();
        while let Some((name, after)) = parse_ident(self.raw, i) {
            names.push(name);
            i = skip_ws(self.raw, after);
            if self.raw.get(i) != Some(&',') {
                break;
            }
            i += 1;
        }
        (names, i)
    }

    /// `[schema.]name[(parameters)]`: the name, how many input parameters are listed (`None`
    /// without a list) and the index after it.
    fn routine(&self, i: usize) -> Option<(Name, Option<usize>, usize)> {
        let (name, after) = parse_qualified_name(self.raw, i)?;
        let open = skip_ws(self.raw, after);
        match closing_paren(self.raw, open) {
            Some(close) => {
                let inner: String = self.raw[open + 1..close].iter().collect();
                let arity = input_parameters(&inner).len();
                Some((name, Some(arity), skip_ws(self.raw, close + 1)))
            }
            None => Some((name, None, open)),
        }
    }

    fn routines(&self, mut i: usize) -> (Vec<(Name, Option<usize>)>, usize) {
        let mut found = Vec::new();
        while let Some((name, arity, after)) = self.routine(i) {
            found.push((name, arity));
            i = after;
            if self.raw.get(i) != Some(&',') {
                break;
            }
            i += 1;
        }
        (found, i)
    }

    /// The one-word type after `RETURNS` between the parameters and the body, in lower case.
    fn returned_type(&self, from: usize, to: usize) -> Option<String> {
        let header = self.upper.get(from..to)?;
        if !contains_kw_seq(header, &["RETURNS"]) {
            return None;
        }
        let at = (from..to).find_map(|i| match_kw_seq(self.upper, i, &["RETURNS"]))?;
        let (name, after) = parse_qualified_name(self.raw, at)?;
        // `boolean[]` is a list of answers, not one.
        (self.raw.get(skip_ws(self.raw, after)) != Some(&'[')).then_some(name.1)
    }
}

/// One input parameter of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Parameter {
    /// Its lower-cased name, `None` for one written as a type alone.
    pub(super) name: Option<String>,
    /// Its type can't carry SQL. See [`super::harmless_types`].
    pub(super) harmless: bool,
}

/// The parts of a list between its commas. A comma in a quoted text or in brackets parts nothing.
pub(super) fn split_at_commas(list: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in code_chars(list) {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&list[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&list[start..]);
    parts
}

/// The input parameters of a function's parameter list, in order. `OUT` parameters carry nothing
/// from the caller and are left out.
pub(super) fn input_parameters(list: &str) -> Vec<Parameter> {
    split_at_commas(list)
        .iter()
        .filter(|part| !part.trim().is_empty())
        .filter_map(|part| input_parameter(part))
        .collect()
}

/// `None` for an `OUT` parameter.
fn input_parameter(part: &str) -> Option<Parameter> {
    let raw: Vec<char> = part.chars().collect();
    let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
    let mut i = skip_ws(&upper, 0);
    if match_kw_seq(&upper, i, &["OUT"]).is_some() {
        return None;
    }
    for mode in ["IN", "INOUT", "VARIADIC"] {
        if let Some(after) = match_kw_seq(&upper, i, &[mode]) {
            i = skip_ws(&upper, after);
            break;
        }
    }
    let type_alone = |harmless| {
        Some(Parameter {
            name: None,
            harmless,
        })
    };
    let rest = |from: usize| raw[from..].iter().collect::<String>();
    if is_harmless(&rest(i)) {
        return type_alone(true);
    }
    let Some((name, after)) = parse_ident(&raw, i) else {
        return type_alone(false);
    };
    // A name is followed by its type. A type alone is followed by nothing, a default, a length,
    // an array mark or the rest of a dotted name.
    let next = skip_ws(&raw, after);
    let typed = raw
        .get(next)
        .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '"'))
        && match_kw_seq(&upper, next, &["DEFAULT"]).is_none();
    if !typed {
        return type_alone(false);
    }
    Some(Parameter {
        name: Some(name.to_lowercase()),
        harmless: is_harmless(&rest(next)),
    })
}

/// The schemas that the settings of `project` name, or that all of them together name when no
/// project is given. `None` when none does, and none at all when the API is switched off.
fn exposed_schemas(repo: &RepoView<'_>, project: Option<&str>) -> Exposed {
    let folders: BTreeSet<String> = match project {
        Some(folder) => [format!("{folder}{SUPABASE_FOLDER}/")].into(),
        None => repo
            .files
            .iter()
            .filter(|(path, _)| matches_any_glob(CONFIG_GLOBS, path))
            .filter_map(|(path, _)| path.rfind('/').map(|at| path[..=at].to_string()))
            .collect(),
    };
    let mut found = Exposed::default();
    for folder in &folders {
        let settings = read_settings_in(repo.files, folder);
        let in_toml = settings.file.as_ref().is_some_and(|f| f.ends_with(".toml"));
        let listed = in_toml && settings.lists_schemas;
        if listed {
            let names = settings.exposed_schemas.iter().cloned();
            found.listed.get_or_insert_default().extend(names);
        }
        if let Some(names) = settings.named_schemas() {
            found.schemas.get_or_insert_default().extend(names);
        }
    }
    found
}

/// Whether the files show an API on top of the database: a `supabase` folder with SQL, SQL that names
/// what only such a database has, or a service that runs PostgREST or Hasura.
pub(super) fn has_data_api(files: &[File]) -> bool {
    files.iter().any(|(path, content)| {
        if path.ends_with(".yml") || path.ends_with(".yaml") {
            let mut lines = content.lines().map(str::trim);
            return lines.any(|line| {
                let image = line.strip_prefix("image:").unwrap_or_default();
                image.contains("postgrest/postgrest") || image.contains("hasura/graphql-engine")
            });
        }
        path.ends_with(".sql")
            && (path.split('/').any(|segment| segment == SUPABASE_FOLDER)
                // The whole text first: only a file that has the words is worth splitting, which
                // leaves its comments out.
                || (names_the_data_api(content)
                    && split_statements(content)
                        .iter()
                        .any(|stmt| names_the_data_api(&stmt.text))))
    })
}

/// Whether a statement uses what only a Supabase or PostgREST database has.
fn names_the_data_api(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("auth.uid(")
        || lower
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|word| matches!(word, "anon" | "service_role"))
}
