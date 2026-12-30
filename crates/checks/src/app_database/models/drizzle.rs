//! The tables of a Drizzle schema: `pgTable("orders", { dueDate: text("due_date").notNull() })`.
//!
//! Only the files that make tables, and what stands beside them, are parsed for this.

mod columns;
mod config;
mod in_use;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_api_types::app_database::{
    Hides, Name, NotRead, Place, RepoDatabase, Schema, DEFAULT_SCHEMA,
};

use self::config::Configs;
use super::{nearest, Files, Model, ModelTable};
use crate::app_database::{words, Reader};
use crate::client_server::syntax::module::{is_function, Binding, Module, Origin};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{is_ecma, At, Program, Value};
use crate::client_server::text::{plain, Reader as Texts};
use crate::model_calls::skipped;

pub(in crate::app_database) struct Drizzle;

/// What makes a table, and what makes a function that does.
const TABLES: &[&str] = &["pgTable", "sqliteTable", "mysqlTable", "singlestoreTable"];
const CREATORS: &[&str] = &[
    "pgTableCreator",
    "sqliteTableCreator",
    "mysqlTableCreator",
    "singlestoreTableCreator",
];
const SCHEMAS: &[&str] = &["pgSchema", "mysqlSchema", "singlestoreSchema"];

impl Reader for Drizzle {
    fn read(&self, files: &Files) -> RepoDatabase {
        let own = files.iter().filter(|(p, t)| makes_tables(p, t));
        let own: Vec<&(String, String)> = own.collect();
        let mut found = RepoDatabase::default();
        let own = in_use::only(own, files, &mut found);
        if own.is_empty() {
            return found;
        }
        let folder = |path: &str| nearest(path, |_| true).unwrap_or_default().to_string();
        let folders: BTreeSet<String> = own.iter().map(|(p, _)| folder(p)).collect();
        let wanted = |path: &str| !skipped(path) && folders.iter().any(|f| path.starts_with(f));
        let (program, _) = Program::read(files, wanted);
        let configs = Configs::read(files);
        let read = Read::new(&program, configs.is_snake);
        let mut models: BTreeMap<String, Model> = BTreeMap::new();
        for (path, text) in own {
            let tables = read.of_file(path);
            if tables.is_empty() {
                found.schemas.push(not_read(path, text));
                continue;
            }
            let (folder, open) = configs.folder_of(path);
            let model = models.entry(folder.clone()).or_insert_with(|| Model {
                folder,
                ..Model::default()
            });
            if let Some(why) = open {
                model.not_read.push((at(path, 1), why.to_string()));
                found.schemas.push(not_read(path, text));
                continue;
            }
            for table in tables {
                if read.is_of_a_function(&table) && !has_the_name(files, &table.name.name) {
                    found.leave_out(IN_A_FUNCTION, &table.place);
                    let names = table.columns.into_iter().map(|c| c.name);
                    let names = names.chain([table.name.name]).collect();
                    found.schemas.push(hiding(path, table.place.line, names));
                } else if configs.manages(path, &table.name) {
                    model.tables.push(table);
                }
            }
        }
        for model in models.into_values() {
            found.add(model.told(files));
        }
        found
    }
}

/// The calls of a program that make a table, each with its name.
pub(in crate::app_database) fn tables_made(program: &Program<'_>) -> HashMap<At, Name> {
    Read::new(program, false).names
}

pub(in crate::app_database) fn makes_tables(path: &str, text: &str) -> bool {
    let mut makers = TABLES.iter().chain(SCHEMAS).chain(CREATORS);
    is_ecma(path)
        && !skipped(path)
        && (makers.any(|t| in_a_line(text, &format!("{t}("))) || uses_a_creator(text))
}

/// `import { createTable } from "./creator"` and a table made with it, as a starter does.
fn uses_a_creator(text: &str) -> bool {
    text.contains("drizzle-orm") && in_a_line(text, "createTable(")
}

/// Whether a line that is no comment as a whole holds the call. A schema that was put aside line by
/// line makes no table.
fn in_a_line(text: &str, call: &str) -> bool {
    text.contains(call)
        && text
            .lines()
            .any(|line| line.contains(call) && !line.trim_start().starts_with("//"))
}

fn at(path: &str, line: usize) -> Place {
    Place {
        path: path.to_string(),
        line,
        end_line: line,
    }
}

/// A file whose tables are not shown may name anything that it writes.
fn not_read(path: &str, text: &str) -> Schema {
    hiding(path, 1, words(text))
}

fn hiding(path: &str, line: usize, names: Vec<String>) -> Schema {
    Schema {
        database: path.to_string(),
        not_read: vec![NotRead {
            more: 0,
            place: at(path, line),
            reason: "a Drizzle schema is not read".to_string(),
            hides: Hides::Names(names),
        }],
        ..Schema::default()
    }
}

/// How the coverage line calls the tables that only a function makes, as a test does for itself.
const IN_A_FUNCTION: &str = "Drizzle tables that a function makes and no SQL file names";

fn has_the_name(files: &Files, name: &str) -> bool {
    let mut sql = files.iter().filter(|(path, _)| path.ends_with(".sql"));
    sql.any(|(_, text)| text.contains(name))
}

/// Reads the tables of a program.
struct Read<'p, 's> {
    program: &'p Program<'s>,
    /// Whether a column without a name of its own gets its key in snake case.
    is_snake: bool,
    /// Each call that makes a table, with the name of that.
    names: HashMap<At, Name>,
}

impl<'p, 's> Read<'p, 's> {
    fn new(program: &'p Program<'s>, is_snake: bool) -> Self {
        let mut read = Read {
            program,
            is_snake,
            names: HashMap::new(),
        };
        for (file, module) in program.files() {
            for call in &module.calls {
                let at = At { file, node: *call };
                if let Some(name) = read.name_of(at, module) {
                    read.names.insert(at, name);
                }
            }
        }
        read
    }

    /// Whether the table is made inside a function, and so perhaps only while that runs.
    fn is_of_a_function(&self, table: &ModelTable) -> bool {
        let Some(file) = self.program.file_at(&table.place.path) else {
            return false;
        };
        let Some(module) = self.program.module(file) else {
            return false;
        };
        let tree = &module.tree;
        let mut made = self.names.iter().filter(|(at, name)| {
            at.file == file
                && **name == table.name
                && tree.line(at.node) as usize == table.place.line
        });
        made.any(|(at, _)| {
            let mut node = at.node;
            while node != tree.root() {
                node = tree.parent(node);
                if is_function(tree.kind(node)) {
                    return true;
                }
            }
            false
        })
    }

    fn of_file(&self, path: &str) -> Vec<ModelTable> {
        let Some(file) = self.program.file_at(path) else {
            return Vec::new();
        };
        let Some(module) = self.program.module(file) else {
            return Vec::new();
        };
        let calls = module.calls.iter().map(|node| At { file, node: *node });
        let made = calls.filter_map(|call| Some((call, self.names.get(&call)?)));
        let table = |(call, name): (At, &Name)| {
            let (columns, unique, not_whole) = self.columns(call);
            ModelTable {
                unique,
                name: name.clone(),
                place: at(path, module.tree.line(call.node) as usize),
                columns,
                not_whole,
            }
        };
        made.map(table).collect()
    }

    /// The name of the table that a call makes, or `None` when it makes none.
    fn name_of(&self, call: At, module: &Module<'s>) -> Option<Name> {
        let tree = &module.tree;
        let callee = module.bare(tree.child(call.node, "function")?);
        let first = At {
            node: *module.arguments(call.node).first()?,
            ..call
        };
        let here = |node| At { node, ..call };
        if let Some(name) = self.imported(here(callee)) {
            let name = TABLES.contains(&name).then(|| self.text(first)).flatten()?;
            return Some(Name::new(DEFAULT_SCHEMA, name));
        }
        if tree.is(callee, "member_expression") {
            // `shop.table("orders", ...)`, with `shop = pgSchema("shop")`
            let method = tree.child(callee, "property").map(|p| tree.text(p));
            if method != Some("table") {
                return None;
            }
            let schema = self.made_by(here(tree.child(callee, "object")?), SCHEMAS)?;
            let schema = self.argument(schema, 0).and_then(|at| self.text(at))?;
            return Some(Name::new(schema, self.text(first)?));
        }
        let creator = self.made_by(here(callee), CREATORS)?;
        let naming = match self.program.value(self.argument(creator, 0)?) {
            Value::Code(at) => at,
            _ => return None,
        };
        let returns = self.program.returns(naming);
        let [only] = returns.as_slice() else {
            return None;
        };
        let name = filled(self.program, *only, &self.text(first)?)?;
        Some(Name::new(DEFAULT_SCHEMA, name))
    }

    /// The call of one of these functions of Drizzle that gives the value at `at`.
    fn made_by(&self, at: At, names: &[&str]) -> Option<At> {
        let Value::Code(call) = self.program.value(at) else {
            return None;
        };
        let tree = &self.program.module(call.file)?.tree;
        let callee = tree.child(call.node, "function")?;
        let name = self.imported(At {
            node: callee,
            ..call
        })?;
        names.contains(&name).then_some(call)
    }

    /// What a name is called in the package of Drizzle that it comes from.
    fn imported(&self, at: At) -> Option<&'s str> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        if !tree.is(at.node, "identifier") {
            return None;
        }
        match module.binding(tree.text(at.node), at.node)? {
            Binding::Import {
                specifier,
                origin: Origin::Named(name),
            } if specifier.starts_with("drizzle-orm") => Some(*name),
            _ => None,
        }
    }

    fn argument(&self, call: At, index: usize) -> Option<At> {
        let module = self.program.module(call.file)?;
        let node = *module.arguments(call.node).get(index)?;
        Some(At { node, ..call })
    }

    /// The one text that stands at `at`.
    fn text(&self, at: At) -> Option<String> {
        let texts = Texts::new(self.program).read(at);
        match texts.as_slice() {
            [only] => plain(only),
            _ => None,
        }
    }
}

/// The text of a creator for a name: `` `shop_${name}` ``.
fn filled(program: &Program<'_>, at: At, name: &str) -> Option<String> {
    let tree = &program.module(at.file)?.tree;
    match tree.kind(at.node) {
        "identifier" => Some(name.to_string()),
        "template_string" => {
            let text = tree.text(at.node).trim_matches('`');
            let holes: Vec<NodeId> = tree.children(at.node).collect();
            let mut inside = holes
                .iter()
                .filter(|n| tree.is(**n, "template_substitution"));
            let (hole, None) = (inside.next()?, inside.next()) else {
                return None;
            };
            let only = tree.children(*hole).next()?;
            let hole = tree.text(*hole);
            tree.is(only, "identifier")
                .then(|| text.replacen(hole, name, 1))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
