//! The schema of a database from the SQL files of its repository: the tables with their columns, the
//! views and the functions at the end of its history.
//!
//! # What counts
//!
//! A folder of migrations is run in its order. Each such folder may be a database of its own and
//! gives a schema of its own. Any other SQL file, a seed among them, may have run: what it makes is
//! there, what it takes away may still be there. The same holds for a statement in a `DO` block. A
//! file or a half that only undoes a migration never ran.
//!
//! A name that needs none of this is read as it stands. A statement that can't be read says which
//! names it may hide ([`Hides`]).

pub(super) mod dialect;
mod empty_table;
mod extensions;
mod fills;
mod in_code;
mod numbered;
pub(super) mod other_dialects;
mod psql;
mod risk;
mod state;
mod statement;
pub(super) mod tokens;
mod triggers;
mod unique;
mod view;

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use camerata_api_types::app_database::{Hides, Name, NotRead, Place, RepoDatabase, Schema};

use self::state::{State, Sure};
use self::statement::{Change, Part};
use self::triggers::Take;
use super::{words, Reader};
use crate::model_calls::skipped;
use crate::supabase::do_block::{DoBlock, DoStatement};
use crate::supabase::replay_files::{
    describes_the_database, is_seed, number_order, run_order, series, stays,
};
use crate::supabase::splitter::{split_statements, split_statements_strict, SqlStatement};
use crate::system_map::{history, tools};

pub(super) use in_code::migration_in_code;

pub(super) struct SqlFiles;

type File = (String, String);

/// The files of SQL that say what the database holds.
pub(super) fn counted(files: &[File]) -> Vec<&File> {
    let has_refinery = tools::uses_crate(files, "refinery");
    let counts = |path: &str| {
        path.ends_with(".sql")
            && !skipped(path)
            // What the tool keeps for itself of a database on one computer.
            && !path.contains("supabase/.")
            && (is_seed(path)
                || (describes_the_database(path) && !takes_back(path, files, has_refinery)))
    };
    let all = files.iter();
    all.filter(|(path, text)| counts(path) && !is_of_another_store(path, text))
        .collect()
}

impl Reader for SqlFiles {
    fn read(&self, files: &[File]) -> RepoDatabase {
        let sql = counted(files);
        let mut folders: Vec<String> = sql.iter().filter_map(|f| series(&f.0)).collect();
        folders.sort();
        folders.dedup();
        let numbered = match folders.is_empty() {
            true => numbered::folder(files, &sql),
            false => None,
        };
        let is_numbered = |path: &str| {
            let mut folder = numbered.iter();
            folder.any(|folder| numbered::is_in(path, folder))
        };
        folders.extend(numbered.clone());
        let only_changes = without_a_table(&folders, &sql);
        folders.retain(|folder| !only_changes.contains(folder));
        let is_loose = |path: &str| {
            !is_numbered(path) && series(path).is_none_or(|folder| only_changes.contains(&folder))
        };
        let mut loose: Vec<&File> = sql.iter().filter(|f| is_loose(&f.0)).copied().collect();
        loose.sort_by(|a, b| run_order(&a.0, &b.0));
        let loose_rewritten = other_dialects::rewritten(&loose);
        let loose = loose_rewritten
            .as_ref()
            .map_or(loose, |files| files.iter().collect());
        let mut schemas = Vec::new();
        let named = folders.iter().map(String::as_str).collect();
        let scripts = in_code::scripts(files, &named);
        for folder in &folders {
            let is_in = |path: &str| {
                in_code::folder_of(path).as_deref() == Some(folder) || is_numbered(path)
            };
            let mut own: Vec<&File> = sql.iter().filter(|f| is_in(&f.0)).copied().collect();
            own.extend(scripts.iter().map(|s| &s.file).filter(|f| is_in(&f.0)));
            let rewritten = other_dialects::rewritten(&own);
            let own = rewritten
                .as_ref()
                .map_or(own, |files| files.iter().collect());
            let beside = loose.iter().filter(|f| is_beside(&f.0, folder, &folders));
            let kinds: BTreeSet<_> = own.iter().flat_map(|f| dialect::shown(&f.1)).collect();
            let (beside, other): (Vec<&File>, Vec<&File>) = beside
                .copied()
                .partition(|f| !is_of_another_kind(f, &kinds));
            let mut made = schema(folder.clone(), own, &scripts, &beside);
            for file in other {
                made.not_read.push(NotRead {
                    place: top(&file.0),
                    reason: OTHER_KIND.to_string(),
                    hides: Hides::Tables(tables_made(&file.1)),
                    more: 0,
                });
            }
            schemas.push(made);
        }
        if let ([], Some(first)) = (folders.as_slice(), loose.first()) {
            schemas.push(schema(first.0.clone(), Vec::new(), &[], &loose));
        }
        RepoDatabase {
            schemas,
            ..RepoDatabase::default()
        }
    }
}

/// The folders that make nothing and only change tables, where another folder makes some: they are
/// about the database of that one.
fn without_a_table(folders: &[String], sql: &[&File]) -> BTreeSet<String> {
    let has = |folder: &str, words: [&str; 2]| {
        let own = sql
            .iter()
            .filter(|f| series(&f.0).as_deref() == Some(folder));
        let mut texts = own.map(|f| f.1.to_lowercase());
        texts.any(|text| {
            let words_of = |line: &str| line.split_whitespace().map(str::to_string).collect();
            let said: Vec<String> = words_of(&text);
            said.windows(2)
                .any(|two| two[0] == words[0] && two[1] == words[1])
        })
    };
    let (making, other): (Vec<&String>, Vec<&String>) =
        folders.iter().partition(|f| has(f, ["create", "table"]));
    let changes = other.into_iter().filter(|f| has(f, ["alter", "table"]));
    match making.is_empty() {
        true => BTreeSet::new(),
        false => changes.cloned().collect(),
    }
}

/// Why a table of such a file is open.
pub(super) const OTHER_KIND: &str = "a file for another kind of database makes it";

/// Whether a file beside the migrations is written for another kind of database, as an old dump.
/// Its tables have the columns of that one.
fn is_of_another_kind(file: &File, own: &BTreeSet<dialect::Dialect>) -> bool {
    if own.is_empty() {
        return false;
    }
    let mut kinds = dialect::shown(&file.1);
    if kinds.is_empty() && other_dialects::is_other(&file.1) {
        kinds.insert(dialect::Dialect::MySql);
    }
    !kinds.is_empty() && own.is_disjoint(&kinds)
}

/// The names behind `create table`.
fn tables_made(text: &str) -> Vec<String> {
    let all = tokens::tokens(&dialect::without_comments(text));
    let mut names = BTreeSet::new();
    for at in 0..all.len() {
        let mut one = tokens::Cursor::new(&all[at..]);
        if one.take(&["create", "table"]) {
            one.take(&["if", "not", "exists"]);
            names.extend(one.qualified("public").map(|name| name.name));
        }
    }
    names.into_iter().collect()
}

/// Whether a file that stands in no folder of migrations is about the database of this one: no other
/// folder stands nearer to it.
fn is_beside(path: &str, folder: &str, folders: &[String]) -> bool {
    let shared = |of: &str| {
        let both = path.split('/').zip(of.split('/'));
        both.take_while(|(a, b)| a == b).count()
    };
    let own = shared(folder);
    folders.iter().all(|other| shared(other) <= own)
}

/// Whether the file only undoes another one. With no other file of its number there is nothing that
/// it undoes, and its last word says what it is about: `0007_orders_revert.sql`.
fn takes_back(path: &str, files: &[File], has_refinery: bool) -> bool {
    if !tools::takes_back(path, has_refinery) {
        return false;
    }
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let words = file.strip_suffix(".sql").unwrap_or(file);
    let end = file.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
    let is_word = end > 0 && file[end..].starts_with(['_', '-']) && !words.contains('.');
    let is_same = |other: &str| {
        let rest = other
            .strip_prefix(folder)
            .map(|r| r.trim_start_matches('/'));
        let rest = rest.and_then(|r| r.strip_prefix(&file[..end]));
        other != path && rest.is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_digit()))
    };
    let own_folder = folder.rsplit('/').next().unwrap_or_default();
    let is_half = matches!(own_folder, "down" | "undo" | "rollback" | "revert");
    !is_word || is_half || files.iter().any(|(other, _)| is_same(other))
}

/// The database that the files of one folder make, with what `loose` files may add to it.
fn schema(
    database: String,
    mut own: Vec<&File>,
    scripts: &[in_code::Script],
    loose: &[&File],
) -> Schema {
    let is_end = |f: &File| f.0.contains("supabase/schemas/");
    let as_text = |a: &&File, b: &&File| is_end(a).cmp(&is_end(b)).then_with(|| a.0.cmp(&b.0));
    own.sort_by(as_text);
    let by_text = own.clone();
    own.sort_by(|a, b| {
        is_end(a)
            .cmp(&is_end(b))
            .then_with(|| run_order(&a.0, &b.0))
    });
    // Two orders that differ leave open what ran last: a tool may sort `10_` before `2_`.
    let mut by_number = own.clone();
    by_number.sort_by(|a, b| {
        is_end(a)
            .cmp(&is_end(b))
            .then_with(|| number_order(&a.0, &b.0))
    });
    // Prisma runs its folders in the order of their names.
    let is_prisma = own.iter().all(|f| f.0.contains("/migration."));
    if is_prisma {
        own.clone_from(&by_text);
    }
    let is_clear = own == by_text && (is_prisma || own == by_number);
    let sure = if is_clear { Sure::Yes } else { Sure::No };
    let mut state = State::default();
    state.order_is_clear = sure == Sure::Yes;
    state.triggers.order_is_clear = state.order_is_clear;
    let all = own.iter().chain(loose);
    let names = all.filter_map(|f| f.0.rsplit('/').next());
    state.files = names.map(str::to_string).collect();
    if let Some(first) = own.first().filter(|f| f.0.contains("supabase/")) {
        for name in extensions::ALWAYS_THERE {
            extension(&mut state, name, None, top(&first.0));
        }
    }
    for file in &own {
        let script = scripts.iter().find(|s| s.file.0 == file.0);
        let sure = match script {
            Some(script) if !script.is_sure => Sure::No,
            _ => sure,
        };
        replay(&mut state, file, sure);
        if let Some(script) = script.filter(|s| !s.hidden.is_empty()) {
            let hides = Hides::Names(script.hidden.clone());
            state.not_read(top(&file.0), "a migration that is code may make it", hides);
        }
    }
    state.triggers.order_is_clear = false;
    state.is_loose = true;
    let known: BTreeSet<Name> = state.known();
    for file in loose {
        replay(&mut state, file, Sure::No);
    }
    state.without_leftovers(&known);
    state.hide_decrypted();
    state.into_schema(database)
}

/// `like 'a\_%' escape '\'`: there the sign is a text of its own, and nothing is left unclear.
fn without_escape_sign(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(r"'\'") {
        let before = rest[..at].trim_end().as_bytes();
        let word = &before[before.len().saturating_sub(6)..];
        out.push_str(&rest[..at]);
        out.push_str(match word.eq_ignore_ascii_case(b"escape") {
            true => "'!'",
            false => r"'\'",
        });
        rest = &rest[at + 3..];
    }
    out.push_str(rest);
    out
}

fn top(path: &str) -> Place {
    Place {
        path: path.to_string(),
        line: 1,
        end_line: 1,
    }
}

fn extension(state: &mut State, name: &str, schema: Option<&str>, place: Place) {
    let why = format!("the extension {name} may make it");
    for hides in extensions::all_hidden(name) {
        let hides = match (hides, schema) {
            (Hides::TablesAndFunctions | Hides::AllFunctions | Hides::Names(_), Some(schema)) => {
                Hides::InSchema(schema.to_string())
            }
            (hides, _) => hides,
        };
        state.not_read(place.clone(), &why, hides);
    }
    if name == extensions::WITH_DECRYPTED_VIEWS {
        state.decrypts = Some(place);
    }
}

fn replay(state: &mut State, (path, text): &File, sure: Sure) {
    let orders = psql::without_orders(text);
    let text = orders.as_ref().map_or(text, |orders| &orders.text);
    let text = without_escape_sign(text);
    let (plain, unclear_at) = history::plain(path, &text);
    let orders = orders.unwrap_or_default();
    say_what_orders_run(state, path, &orders);
    let mut sure = sure;
    let statements = split_statements_strict(&plain).unwrap_or_else(|_| {
        let why = "the file could not be parted into its statements";
        state.not_read(top(path), why, Hides::Names(words(&plain)));
        sure = Sure::No;
        split_statements(&plain)
    });
    let lines: Vec<&str> = plain.lines().collect();
    let mut schema = "public".to_string();
    for (statement, stays) in statements.iter().zip(not_undone(&statements)) {
        if !stays {
            continue;
        }
        // Below a comment that may start the half that takes back, nothing is sure.
        let line = statement.line.saturating_sub(1);
        let unclear = unclear_at.get(line);
        let sure = match unclear.copied().flatten() {
            Some(_) => Sure::No,
            None if orders.sometimes.contains(&line) => Sure::No,
            None => sure,
        };
        let place = Place {
            path: path.clone(),
            line: statement.line,
            end_line: statement.end_line.max(statement.line),
        };
        let one = One {
            text: &statement.text,
            place,
            lines: &lines,
            sure,
            in_block: false,
        };
        one.apply(state, &mut schema);
    }
}

/// A file that is not here, and an answer that is run, may make something that nothing shows.
fn say_what_orders_run(state: &mut State, path: &str, orders: &psql::Plain) {
    let at = |line: &usize| Place {
        line: line + 1,
        end_line: line + 1,
        ..top(path)
    };
    for (line, file) in &orders.files {
        let name = file.rsplit('/').next().unwrap_or(file);
        if !state.files.contains(name) {
            let why = "it reads another file, which is not there";
            state.not_read(at(line), why, Hides::TablesAndFunctions);
        }
    }
    // `create role`, `create database` and `grant` make nothing that a query asks for.
    let makes = ["table", "view", "function", "procedure", "column", "schema"];
    let built = orders.built.iter().filter(|(_, query)| {
        let query = dialect::without_comments(query).to_lowercase();
        makes.iter().any(|kind| query.contains(kind))
    });
    for (line, query) in built {
        let why = "it runs what a query answers";
        for hides in risk::hides(&format!("execute {query}")) {
            state.not_read(at(line), why, hides);
        }
    }
}

/// For each statement whether no `ROLLBACK` undoes it. A statement that sets the search path
/// changes where a name stands and nothing here.
fn not_undone(statements: &[SqlStatement]) -> Vec<bool> {
    let plain: Vec<SqlStatement> = statements
        .iter()
        .map(|s| SqlStatement {
            text: s.text.replace("search_path", "path"),
            ..s.clone()
        })
        .collect();
    stays(&plain)
}

/// One statement, with where it stands.
struct One<'a> {
    text: &'a str,
    place: Place,
    lines: &'a [&'a str],
    sure: Sure,
    /// Whether a `DO` block runs it. There `select ... into x` fills a variable.
    in_block: bool,
}

impl One<'_> {
    fn apply(&self, state: &mut State, schema: &mut String) {
        let place = &self.place;
        let is_sure = self.sure == Sure::Yes;
        let mut from = place.line;
        let mut line_of = |name: &str| self.line_of(name, &mut from);
        match statement::read(self.text, schema, self.in_block) {
            Change::Nothing => {}
            Change::MakeTable {
                name,
                parts,
                not_whole,
            } => {
                let parts = state.without_removed(&name, parts);
                let Some(parts) = parts else { return };
                let columns = parts.iter().filter_map(|part| match part {
                    Part::Column(new) => Some(new.name.clone()),
                    _ => None,
                });
                state.make_table(&name, place, not_whole, &columns.collect());
                state.change(&name, parts, place, self.sure, &mut line_of);
                state.makes_again = false;
            }
            Change::AlterTable { name, parts } => {
                state.change(&name, parts, place, self.sure, &mut line_of);
            }
            Change::Drop(names) => {
                let mut drop = |name| state.drop(name, place, self.sure);
                names.iter().for_each(&mut drop);
            }
            Change::DropFunctions { all, cascade } => {
                for (name, types) in all {
                    state.drop_function(&name, types.as_deref(), cascade, place, self.sure);
                }
            }
            Change::DropSchemas(names) => {
                let mut drop = |name: &String| state.drop_schema(name, place, self.sure);
                names.iter().for_each(&mut drop);
            }
            Change::MakeView(name) => {
                let of = |name: &Name| state.columns_of(name);
                let columns = view::columns(self.text, schema, &of);
                state.make_view(name, place.clone(), columns, self.sure);
            }
            Change::RenameInView { view, from, to } => {
                state.rename_in_view(&view, &from, to, self.sure);
            }
            Change::MakeFunction(new) if is_sure => {
                state.make_function(new, place.clone(), self.text);
            }
            Change::MakeFunction(new) => state.may_make_function(new, place.clone(), self.text),
            Change::Rename { from, to } => state.rename(&from, &to, place, self.sure),
            Change::RenameFunction { from, types, to } => {
                state.rename_function(&from, types.as_deref(), &to, place, self.sure);
            }
            Change::Extension { name, schema } => {
                extension(state, &name, schema.as_deref(), place.clone());
            }
            Change::SearchPath(name) => *schema = name,
            Change::MakeTrigger {
                name,
                table,
                function,
                on_new_rows,
            } => {
                let of = (&table, &function);
                let triggers = &mut state.triggers;
                triggers.make(name, of, on_new_rows, place.clone(), self.sure);
            }
            Change::DropTrigger { name, table } => {
                state.take(&Take::trigger(Some(name), &table), place, self.sure);
            }
            Change::RenameTrigger { table, from, to } => {
                state.triggers.rename(&table, (&from, to), place, self.sure);
            }
            Change::UniqueIndex { name, table, rules } => {
                for columns in rules {
                    state.unique.add(&table, name.clone(), columns);
                }
            }
            Change::DropIndexes(names) if is_sure => {
                names.iter().for_each(|name| state.unique.drop_index(name));
            }
            Change::DropIndexes(names) => {
                (names.iter()).for_each(|name| state.unique.may_drop_index(name));
            }
            Change::RenameIndex { from, to } => state.unique.rename(&from, &to),
            Change::TypeWithDefault(name) => state.type_with_default(name),
            Change::Runs(names) => self.runs(state, &names),
            Change::RunsOnEach(name) => self.runs(state, &[name]),
            Change::Block => self.block(state, schema),
            Change::ManyTables => {
                let why = "it brings tables from another database";
                state.not_read(place.clone(), why, Hides::TablesAndFunctions);
            }
            Change::Unread(table) => {
                let why = "the statement could not be read";
                if let Some(table) = table {
                    state.not_whole(&table, place, "a change to it could not be read");
                }
                state.not_read(place.clone(), why, Hides::Names(words(self.text)));
            }
        }
    }

    /// The statement runs functions that may make something themselves.
    fn runs(&self, state: &mut State, names: &[Name]) {
        let texts: Vec<String> = state.texts_of(names).map(str::to_string).collect();
        for text in &texts {
            // Which schema a name in a function is of depends on who runs it.
            state.triggers.script(text, &self.place, None);
            let why = "it runs a function that makes something in the database";
            for hides in risk::hides(text) {
                state.not_read(self.place.clone(), why, hides);
            }
            if let Some(rules) = risk::hidden_rules(text) {
                state.not_read(self.place.clone(), why, rules);
            }
        }
    }

    fn block(&self, state: &mut State, schema: &mut String) {
        let Some(block) = DoBlock::read(self.text) else {
            let why = "the block could not be read";
            let hides = Hides::Names(words(self.text));
            return state.not_read(self.place.clone(), why, hides);
        };
        let sure = match empty_table::changes_an_empty_table(&block) {
            true => self.sure,
            false => Sure::No,
        };
        let mut code = Vec::new();
        for statement in &block.statements {
            let runs = statement.runs(&[
                &["CREATE"],
                &["ALTER"],
                &["DROP"],
                &["PERFORM"],
                &["SELECT"],
            ]);
            for text in &runs {
                let one = One {
                    text,
                    place: self.place.clone(),
                    lines: self.lines,
                    sure,
                    in_block: true,
                };
                one.apply(state, schema);
            }
            if let Some(fixed) = fixed(&statement.text) {
                for inside in split_statements(fixed) {
                    let one = One {
                        text: &inside.text,
                        place: self.place.clone(),
                        lines: self.lines,
                        sure: Sure::No,
                        in_block: false,
                    };
                    one.apply(state, &mut schema.clone());
                }
                continue;
            }
            if let Some(text) = built(statement, &block).filter(|_| runs.is_empty()) {
                let why = "it is put together while the block runs";
                for hides in risk::hides(text) {
                    state.not_read(self.place.clone(), why, hides);
                }
                if let Some(rules) = risk::hidden_rules(text) {
                    state.not_read(self.place.clone(), why, rules);
                }
                code.push(text);
            }
        }
        // `execute query` twice gives the whole block twice.
        code.dedup();
        state
            .triggers
            .script(&code.join("; "), &self.place, Some(schema));
    }

    /// The line on which the statement writes the name, looked for from the last one on.
    fn line_of(&self, name: &str, from: &mut usize) -> Place {
        let has = |line: usize| {
            let text = self.lines.get(line - 1).copied().unwrap_or_default();
            let code = text.split("--").next().unwrap_or_default();
            let mut found = code.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'));
            found.any(|word| word.eq_ignore_ascii_case(name))
                || code.contains(&format!("\"{name}\""))
        };
        let (start, end) = (self.place.line, self.place.end_line);
        let line = (*from..=end).chain(start..*from).find(|l| has(*l));
        let line = line.unwrap_or(start);
        *from = line;
        Place {
            path: self.place.path.clone(),
            line,
            end_line: line,
        }
    }
}

/// The text of `execute $sql$ ... $sql$`, which holds whole statements and nothing that is put in.
fn fixed(statement: &str) -> Option<&str> {
    let start = statement.get(..7)?;
    let text = statement[7..].trim_end_matches(';').trim();
    let mark = text.strip_prefix('$')?;
    let mark = &text[..mark.find('$')? + 2];
    let inside = text.strip_prefix(mark)?.strip_suffix(mark)?;
    (start.eq_ignore_ascii_case("execute") && !inside.contains(mark)).then_some(inside)
}

/// Whether the SQL is for a store of another kind than the one of the app.
pub(super) fn is_of_another_store(path: &str, text: &str) -> bool {
    path.split('/').any(|part| part.contains("clickhouse"))
        || text.to_ascii_lowercase().contains("mergetree")
}

/// Where the text stands that a statement of a block puts together and runs.
fn built<'b>(statement: &'b DoStatement, block: &'b DoBlock) -> Option<&'b str> {
    if !statement.text.to_lowercase().starts_with("execute") {
        return None;
    }
    // `execute query`: the text is somewhere else in the block.
    let has_text = statement.text.contains(['\'', '$']);
    Some(match has_text {
        true => &statement.text,
        false => &block.body,
    })
}
