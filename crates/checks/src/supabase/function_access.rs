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
//! A `GRANT` that names a function no earlier file created is held until the function appears: file
//! names do not always sort in the order the files were applied. A `REVOKE` is held only for a
//! `CREATE OR REPLACE`, which finds the function there already.
//!
//! A statement that takes something away (a `DROP`, a `REVOKE`, a fixed path, `SECURITY INVOKER`)
//! counts only when it surely ran against the same database and names exactly this overload
//! ([`super::parameter_types`]). It does not under a condition ([`super::do_block`]) or in a file
//! that no tool runs ([`super::replay_files`]). A `GRANT` counts wherever it stands, also through a
//! role that people outside are members of ([`super::role_members`]).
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
//! - A broad role (`anon`, `authenticated`, `public`) that holds the right makes it reachable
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
//! - A loop in a `DO` block that takes the right away from functions it finds at run time, or fixes
//!   their path, is not run and counts for nothing.

use std::collections::{BTreeMap, BTreeSet};

use super::config::read_settings_in;
use super::do_block::DoBlock;
use super::harmless_types::is_harmless;
use super::parameter_types::input_types;
use super::replay_files::{
    by_series, describes_the_database, run_order, series, stays, undo_starts_at,
};
use super::role_members::{other_ways, Roles};
use super::splitter::{split_statements, SqlStatement};
use super::sql_parse::{
    contains_kw_seq, first_dollar_quote_start, match_kw_seq, parse_ident, parse_qualified_name,
    skip_ws,
};
use super::sql_quotes::{closing_paren, code_chars, quoted_end};
use crate::arch_checker::{matches_any_glob, ArchViolation, RepoView, ViolationGrade};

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
    Open,
}

/// What the replay knows about one function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FunctionFacts {
    pub(super) reach: Reach,
    /// A file that no tool is known to run takes the right to call it away, so that `reach` may be
    /// too wide.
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

#[derive(Debug, Clone)]
struct Function {
    /// The statement that holds its present definition, and the file it stands in.
    file: String,
    definition: SqlStatement,
    /// Its present name, after any `SET SCHEMA` or `RENAME TO`.
    name: Name,
    /// The types of its input parameters.
    types: Vec<String>,
    kind: Kind,
    returns_boolean: bool,
    returns_nothing: bool,
    definer: bool,
    invoker_by: Option<Place>,
    path: Path,
    path_by: Option<Place>,
    /// A plain statement in a `DO` block took the last right away.
    closed_by: Option<Place>,
    /// The same with everything that files take away which no tool is known to run.
    if_all_ran: Option<Box<Function>>,
    dropped: bool,
    /// Roles a statement gave the right to.
    granted: BTreeSet<String>,
    /// `PUBLIC` still holds the right PostgreSQL gave it at creation.
    default_right: bool,
    /// The roles that may hold it by name because the project granted it at creation.
    platform: BTreeSet<String>,
}

/// `GRANT` (`true`) or `REVOKE` (`false`) of the right to call, for some roles.
#[derive(Debug, Clone)]
struct RightsChange {
    grant: bool,
    roles: BTreeSet<String>,
}

#[derive(Debug, Clone)]
struct Defaults {
    public: bool,
    /// The roles a Supabase project may grant the right to on a new function in `public`.
    platform: BTreeSet<String>,
    everywhere: BTreeSet<String>,
    by_schema: BTreeMap<String, BTreeSet<String>>,
    /// The block that changed them last.
    in_block: Option<Place>,
}

/// The types that a statement lists for a function, `None` without a list.
type Types = Option<Vec<String>>;

/// A change of the rights on a function that no file has created yet.
#[derive(Debug, Clone)]
struct Held {
    types: Types,
    change: RightsChange,
    /// It stands in a file that no tool is known to run.
    loose: bool,
}

/// Where the statement that is applied right now stands.
#[derive(Debug, Default)]
struct Now {
    file: String,
    /// The file belongs to a series of migrations.
    in_series: bool,
    /// The statement stays: no condition decides whether it runs and nothing undoes it.
    stays: bool,
}

impl Now {
    /// Whether the statement surely ran against the database that has `f`, after its definition.
    fn closes(&self, f: &Function) -> bool {
        self.stays && (self.in_series || f.file == self.file)
    }

    fn surely_runs(&self) -> bool {
        self.stays && self.in_series
    }
}

/// The replayed rights of every function in the SQL of one database.
#[derive(Debug)]
struct FunctionAccess {
    functions: Vec<Function>,
    defaults: Defaults,
    /// Changes that name a function not created yet.
    held: BTreeMap<Name, Vec<Held>>,
    roles: Roles,
    /// The files leave open who has the rights of a role.
    other_ways: bool,
    now: Now,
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
            for files in by_series(&files) {
                let access = FunctionAccess::replay(&files, exposed.clone(), data_api, cut);
                found.extend(access.functions(&parse));
            }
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

/// `found` without the findings about a side version of a function that has one of its own, and with
/// one row for a definition that was replayed for more than one series: the asserted one.
pub(super) fn without_repeats(found: Vec<(bool, ArchViolation)>) -> Vec<ArchViolation> {
    let key = |v: &ArchViolation| (v.object.clone(), project_folder(&v.file));
    let own = found.iter().filter(|(side, _)| !side);
    let own: BTreeSet<_> = own.map(|(_, v)| key(v)).collect();
    let mut kept: Vec<ArchViolation> = Vec::new();
    for (side, v) in found {
        if side && own.contains(&key(&v)) {
            continue;
        }
        let same =
            |k: &&mut ArchViolation| (&k.object, &k.file, k.line) == (&v.object, &v.file, v.line);
        match kept.iter_mut().find(same) {
            Some(known) if known.grade != ViolationGrade::Defect => *known = v,
            Some(_) => {}
            None => kept.push(v),
        }
    }
    kept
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
            roles: Roles::default(),
            other_ways: other_ways(files, &[]),
            now: Now::default(),
            exposed,
            data_api,
        };
        for file in files {
            let undo_from = undo_from(file);
            let (path, content) = file;
            access.now.file.clone_from(path);
            access.now.in_series = series(path).is_some();
            let statements = split_statements(content);
            for (stmt, stays) in statements.iter().zip(stays(&statements)) {
                if undo_from.is_none_or(|line| stmt.line < line) {
                    access.now.stays = stays;
                    access.apply(stmt);
                }
            }
        }
        access
    }

    fn functions<T>(
        &self,
        parse: impl Fn(&SqlStatement, &str) -> Option<T>,
    ) -> Vec<(T, FunctionFacts)> {
        let outside = self.roles.outside();
        let mut living: Vec<&Function> = self.functions.iter().filter(|f| !f.dropped).collect();
        living.sort_by(|a, b| a.name.cmp(&b.name));
        living
            .into_iter()
            .filter_map(|f| {
                let mut reach = self.reach_of(f, self.exposed.schemas.as_ref(), &outside);
                let by_settings =
                    self.reach_of(f, self.exposed.listed.as_ref(), &outside) != Reach::No;
                let closed_by = if reach != Reach::No {
                    None
                } else if by_settings {
                    Some("the Supabase settings say that the API does not serve it".to_string())
                } else if f.closed_by.is_some() && self.has_another_way(f) {
                    reach = Reach::ByDefault;
                    None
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
                    reach_unsure: f.if_all_ran.as_ref().is_some_and(|other| {
                        let mut other = (**other).clone();
                        other.name.clone_from(&f.name);
                        self.reach_of(&other, self.exposed.schemas.as_ref(), &outside) == Reach::No
                    }),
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

    /// Whether people outside may have the right to call `f` through a role that the files don't
    /// account for.
    fn has_another_way(&self, f: &Function) -> bool {
        let known = ["service_role", "postgres"];
        self.other_ways || f.granted.iter().any(|role| !known.contains(&role.as_str()))
    }

    /// `outside`: the roles whose rights people outside have.
    fn reach_of(
        &self,
        f: &Function,
        exposed: Option<&BTreeSet<String>>,
        outside: &BTreeSet<String>,
    ) -> Reach {
        let schema = &f.name.0;
        let exposed = exposed.map(|names| names.contains(schema));
        let unknown = exposed.is_none() && schema != PLATFORM_SCHEMA;
        if f.kind == Kind::Trigger || exposed == Some(false) {
            Reach::No
        } else if !f.granted.is_disjoint(outside) {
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

    fn apply(&mut self, definition: &SqlStatement) {
        let raw: Vec<char> = definition.text.chars().collect();
        let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
        let stmt = Stmt {
            raw: &raw,
            upper: &upper,
        };
        let start = skip_ws(&upper, 0);
        if let Some(i) = stmt.words(start, &["CREATE"]) {
            self.create(&stmt, i, definition);
            self.roles.apply(&stmt, false);
        } else if let Some(i) = stmt.words(start, &["DROP"]) {
            self.drop_functions(&stmt, i);
        } else if let Some(i) = stmt.words(start, &["ALTER", "DEFAULT", "PRIVILEGES"]) {
            self.alter_defaults(&stmt, i);
        } else if let Some(i) = stmt.words(start, &["ALTER"]) {
            let place = format!("{}:{}", self.now.file, definition.line);
            self.alter_function(&stmt, i, &place);
            self.roles.apply(&stmt, false);
        } else if stmt.words(start, &["DO"]).is_some() {
            self.run_block(definition);
        } else {
            self.change_rights(&stmt, start);
            self.roles.apply(&stmt, self.now.surely_runs());
        }
    }

    /// The statements of a `DO` block that change a function.
    fn run_block(&mut self, definition: &SqlStatement) {
        const STARTS: &[&[&str]] = &[
            &["ALTER", "FUNCTION"],
            &["DROP", "FUNCTION"],
            &["REVOKE"],
            &["ALTER", "DEFAULT", "PRIVILEGES"],
        ];
        let Some(block) = DoBlock::read(&definition.text) else {
            return;
        };
        let in_supabase = project_folder(&self.now.file).is_some();
        let block_stays = self.now.stays;
        for statement in &block.statements {
            let line = definition.line + statement.line;
            let schemas: BTreeSet<String> =
                self.functions.iter().map(|f| f.name.0.clone()).collect();
            let schemas: Vec<String> = schemas.into_iter().collect();
            for text in statement.grants(&block, &schemas) {
                self.apply(&at_line(text, line));
            }
            for text in &statement.runs(STARTS) {
                self.now.stays = block_stays && statement.surely_runs(text, in_supabase);
                // A condition that asks for the function is false when no file made it yet.
                let held = statement.is_conditional().then(|| self.held.clone());
                self.apply_in_block(&at_line(text.clone(), line));
                self.held = held.unwrap_or_else(|| std::mem::take(&mut self.held));
                self.now.stays = block_stays;
            }
        }
    }

    /// Apply a statement of a block, and remember it for the functions that it closes.
    fn apply_in_block(&mut self, statement: &SqlStatement) {
        let outside = self.roles.outside();
        let open = |access: &Self| -> Vec<bool> {
            let listed = access.exposed.listed.as_ref();
            let all = access.functions.iter();
            all.map(|f| access.reach_of(f, listed, &outside) != Reach::No)
                .collect()
        };
        let before = open(self);
        self.apply(statement);
        let after = open(self);
        let place = format!("{}:{}", self.now.file, statement.line);
        for (i, f) in self.functions.iter_mut().enumerate() {
            if before.get(i) == Some(&true) && !after[i] {
                f.closed_by = Some(place.clone());
            }
        }
        let text = statement.text.to_ascii_lowercase();
        if text.starts_with("alter default") && self.now.surely_runs() {
            self.defaults.in_block = Some(place);
        }
    }

    fn create(&mut self, stmt: &Stmt<'_>, i: usize, definition: &SqlStatement) {
        let replaces = stmt.words(i, &["OR", "REPLACE"]);
        let i = replaces.unwrap_or(i);
        let (mut kind, i) = if let Some(i) = stmt.words(i, &["FUNCTION"]) {
            (Kind::Function, i)
        } else if let Some(i) = stmt.words(i, &["PROCEDURE"]) {
            (Kind::Procedure, i)
        } else {
            return;
        };
        let Some((name, types, after)) = stmt.routine(i) else {
            return;
        };
        let body = first_dollar_quote_start(stmt.raw, after).unwrap_or(stmt.raw.len());
        let returned = stmt.returned_type(after, body);
        if matches!(returned.as_deref(), Some("trigger" | "event_trigger")) {
            kind = Kind::Trigger;
        }
        let options = Options::read(&stmt.raw[after..]);
        let types = types.unwrap_or_default();
        let is_same = |f: &Function| !f.dropped && f.name == name && f.types == types;
        let known = self.functions.iter().rfind(|f| is_same(f)).cloned();
        let mut new = known.clone().unwrap_or_else(|| self.new_function(&name));
        // The same function again keeps the rights it has.
        new.file.clone_from(&self.now.file);
        new.definition = definition.clone();
        new.types.clone_from(&types);
        new.kind = kind;
        new.returns_boolean = matches!(returned.as_deref(), Some("boolean" | "bool"));
        new.returns_nothing = returned.as_deref() == Some("void");
        new.definer = options.definer == Some(true);
        new.invoker_by = None;
        new.path = options.path.unwrap_or(Path::Open);
        new.path_by = None;
        // A definition that may not have run stands beside the one before it.
        for f in self.functions.iter_mut().filter(|f| is_same(f)) {
            f.dropped = self.now.closes(f);
        }
        self.functions.push(new);
        let held = self.held.remove(&name).unwrap_or_default();
        for one in held {
            let types = one.types.as_deref();
            if one.loose {
                // Nobody knows whether it ran before or after this.
                for i in self.meant(&name, types) {
                    self.functions[i].change_if_all_ran(&one.change);
                }
            } else if one.change.grant || (known.is_none() && replaces.is_some()) {
                // A revoke before a plain `CREATE FUNCTION` was about a function that is gone.
                self.change_named(&name, types, &one.change);
            }
        }
    }

    /// A function with the rights that a new one gets.
    fn new_function(&self, name: &Name) -> Function {
        let mut granted = self.defaults.everywhere.clone();
        let in_schema = self.defaults.by_schema.get(&name.0);
        granted.extend(in_schema.into_iter().flatten().cloned());
        let platform = if name.0 == PLATFORM_SCHEMA {
            self.defaults.platform.clone()
        } else {
            BTreeSet::new()
        };
        Function {
            file: String::new(),
            definition: at_line(String::new(), 0),
            name: name.clone(),
            types: Vec::new(),
            kind: Kind::Function,
            returns_boolean: false,
            returns_nothing: false,
            definer: false,
            invoker_by: None,
            path: Path::Open,
            path_by: None,
            closed_by: self.defaults.in_block.clone(),
            if_all_ran: None,
            dropped: false,
            granted,
            default_right: self.defaults.public,
            platform,
        }
    }

    fn drop_functions(&mut self, stmt: &Stmt<'_>, i: usize) {
        let Some(i) = stmt.routine_word(i) else {
            return;
        };
        let i = stmt.words(i, &["IF", "EXISTS"]).unwrap_or(i);
        for (name, types) in stmt.routines(i).0 {
            for i in self.meant(&name, types.as_deref()) {
                self.functions[i].dropped = self.now.closes(&self.functions[i]);
            }
            // What was said about it before is over.
            if let Some(held) = self.held.get_mut(&name).filter(|_| self.now.surely_runs()) {
                held.retain(|one| one.change.grant || one.loose);
            }
        }
    }

    /// The living functions that a statement means: those with exactly these types, or the only one
    /// of that name when it lists none.
    fn meant(&self, name: &Name, types: Option<&[String]>) -> Vec<usize> {
        let living = |i: &usize| {
            let f = &self.functions[*i];
            !f.dropped && f.name == *name && types.is_none_or(|types| f.types == types)
        };
        let found: Vec<usize> = (0..self.functions.len()).filter(living).collect();
        let first = found.first().map(|i| &self.functions[*i].types);
        // PostgreSQL refuses a name alone when it has overloads.
        if found
            .iter()
            .all(|i| Some(&self.functions[*i].types) == first)
        {
            found
        } else {
            Vec::new()
        }
    }

    fn alter_function(&mut self, stmt: &Stmt<'_>, i: usize, place: &str) {
        let Some((name, types, after)) = stmt.routine_word(i).and_then(|i| stmt.routine(i)) else {
            return;
        };
        let renamed = if let Some(i) = stmt.words(after, &["SET", "SCHEMA"]) {
            parse_ident(stmt.raw, i).map(|(schema, _)| (schema, name.1.clone()))
        } else if let Some(i) = stmt.words(after, &["RENAME", "TO"]) {
            parse_ident(stmt.raw, i).map(|(new, _)| (name.0.clone(), new))
        } else {
            None
        };
        let meant = self.meant(&name, types.as_deref());
        if let Some(renamed) = renamed {
            for i in meant {
                let mut moved = self.functions[i].clone();
                moved.name = renamed.clone();
                if self.now.closes(&self.functions[i]) {
                    self.functions[i] = moved;
                } else {
                    // It may stand under both names.
                    self.functions.push(moved);
                }
            }
            return;
        }
        let options = Options::read(&stmt.raw[after..]);
        let text: String = stmt.raw[after..].iter().collect();
        let no_list = options.path == Some(Path::Fixed) && !fixes_the_path(&text);
        for i in meant {
            let f = &mut self.functions[i];
            let closes = self.now.closes(f);
            let options = Options {
                definer: options.definer.filter(|definer| *definer || closes),
                path: match options.path {
                    // What the definition itself fixes stays as it was judged before.
                    Some(_) if no_list => f.path_by.is_some().then_some(Path::Open),
                    path => path.filter(|path| *path == Path::Open || closes),
                },
            };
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
        // The migrations run as `postgres`: the defaults of another role are not theirs.
        let mut ours = true;
        if let Some(after) = for_role {
            let owners;
            (owners, i) = stmt.names(after);
            ours = owners
                .iter()
                .any(|o| matches!(o.as_str(), "postgres" | "current_user" | "session_user"));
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
        let Some(change) = stmt.change(i, grant) else {
            return;
        };
        let surely_ours = ours && self.now.surely_runs();
        if !(grant || surely_ours) {
            return;
        }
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
            if let Some(change) = stmt.change(i, grant) {
                for i in 0..self.functions.len() {
                    if schemas.contains(&self.functions[i].name.0) {
                        self.change_one(i, &change);
                    }
                }
            }
            return;
        }
        let Some(i) = stmt.routine_word(i) else {
            return;
        };
        let (targets, i) = stmt.routines(i);
        let Some(change) = stmt.change(i, grant) else {
            return;
        };
        for (name, types) in targets {
            if !self.change_named(&name, types.as_deref(), &change) && (grant || self.now.stays) {
                let held = self.held.entry(name).or_default();
                held.push(Held {
                    types,
                    change: change.clone(),
                    loose: !grant && !self.now.in_series,
                });
            }
        }
    }

    /// Apply `change` to the function(s) a statement means. `false` when none fits yet. A `GRANT`
    /// whose types fit none may be written in a way nobody knows here, so it reaches them all.
    fn change_named(
        &mut self,
        name: &Name,
        types: Option<&[String]>,
        change: &RightsChange,
    ) -> bool {
        let mut meant = self.meant(name, types);
        let fits = !meant.is_empty();
        if !fits && change.grant {
            meant = (0..self.functions.len())
                .filter(|&i| !self.functions[i].dropped && self.functions[i].name == *name)
                .collect();
        }
        for i in meant {
            self.change_one(i, change);
        }
        fits
    }

    fn change_one(&mut self, i: usize, change: &RightsChange) {
        let f = &mut self.functions[i];
        let counts = change.grant || self.now.closes(f);
        if (counts && f.if_all_ran.is_some()) || (!counts && self.now.stays) {
            f.change_if_all_ran(change);
        }
        if counts {
            f.change(change);
        }
    }
}

impl Function {
    fn change_if_all_ran(&mut self, change: &RightsChange) {
        let other = self.if_all_ran.take();
        let mut other = other.unwrap_or_else(|| Box::new(self.clone()));
        other.change(change);
        self.if_all_ran = Some(other);
    }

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

/// Whether an `ALTER FUNCTION` ends with a path that is a plain list of schemas: not `"$user"`,
/// which is whoever runs it, not `FROM CURRENT`, and `pg_temp`, where everybody can create, only at
/// the end.
fn fixes_the_path(options: &str) -> bool {
    let lower = options.to_lowercase();
    let value = lower.rsplit("search_path").next().unwrap_or_default();
    let value = value.trim_start_matches('"').trim_start();
    let Some(value) = value.strip_prefix('=').or_else(|| value.strip_prefix("to")) else {
        return false;
    };
    let names = value.trim_end_matches(';').split(',').map(str::trim);
    let names: Vec<&str> = names.map(|name| name.trim_matches(['\'', '"'])).collect();
    let plain = |name: &&str| name.chars().all(|c| c.is_alphanumeric() || c == '_');
    let temp = names.iter().position(|name| *name == "pg_temp");
    let only_empty = names.len() == 1 || !names.contains(&"");
    names.iter().all(plain) && only_empty && temp.is_none_or(|at| at > 0 && at + 1 == names.len())
}

/// A statement that a block runs, with the line it stands on.
fn at_line(text: String, line: usize) -> SqlStatement {
    SqlStatement {
        text,
        line,
        end_line: line,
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

    /// `TO|FROM role, ...`, or `None` when there is none.
    fn change(&self, i: usize, grant: bool) -> Option<RightsChange> {
        let i = self.words(i, &[if grant { "TO" } else { "FROM" }])?;
        let roles: BTreeSet<String> = self.roles(i).into_iter().collect();
        (!roles.is_empty()).then_some(RightsChange { grant, roles })
    }

    /// A comma-separated list of roles, each with or without the old word `GROUP`.
    pub(super) fn roles(&self, i: usize) -> Vec<String> {
        let mut found = Vec::new();
        let mut i = i;
        loop {
            i = self.words(i, &["GROUP"]).unwrap_or(i);
            let Some((role, after)) = parse_ident(self.raw, i) else {
                break;
            };
            found.push(role);
            i = skip_ws(self.raw, after);
            if self.raw.get(i) != Some(&',') {
                break;
            }
            i += 1;
        }
        found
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

    /// `[schema.]name[(parameters)]`: the name, the types of the input parameters (`None` without a
    /// list) and the index after it.
    fn routine(&self, i: usize) -> Option<(Name, Types, usize)> {
        let (name, after) = parse_qualified_name(self.raw, i)?;
        let open = skip_ws(self.raw, after);
        match closing_paren(self.raw, open) {
            Some(close) => {
                let inner: String = self.raw[open + 1..close].iter().collect();
                Some((
                    name,
                    Some(input_types(&inner)),
                    skip_ws(self.raw, close + 1),
                ))
            }
            None => Some((name, None, open)),
        }
    }

    fn routines(&self, mut i: usize) -> (Vec<(Name, Types)>, usize) {
        let mut found = Vec::new();
        while let Some((name, types, after)) = self.routine(i) {
            found.push((name, types));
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

/// Whether a statement uses what only a Supabase or PostgREST database has: its function for the
/// caller's id, or one of its roles. `authenticated` counts only where a role stands.
fn names_the_data_api(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .collect();
    let rights = ["grant", "revoke", "policy", "privileges"];
    let about_rights = words.iter().any(|word| rights.contains(word));
    lower.contains("auth.uid(")
        || words.iter().enumerate().any(|(i, word)| match *word {
            "anon" | "service_role" => true,
            "authenticated" => {
                let before = i.checked_sub(1).map(|i| words[i]);
                about_rights && matches!(before, Some("to" | "from" | "public" | "group"))
            }
            _ => false,
        })
}
