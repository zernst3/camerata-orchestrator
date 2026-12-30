//! The names in the type of a row: `(chat: TablesInsert<"chats">)`, `(row: { name: string })`.
//!
//! A type of the live database (what `supabase gen types` writes) holds every name that the table
//! has, and the compiler checks the row against it. A type of the app holds the names that the code
//! writes down. A value may hold more than its type says, so such a row is never called too short.

use std::collections::BTreeSet;

use super::clients::Clients;
use super::listed;
use super::schema;
use crate::client_server::syntax::module::{Binding, Origin, Param};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Value};
use crate::extract::ecma_walk::unquote;

/// Types followed from one row.
const MAX_STEPS: usize = 12;

/// What a type says of a row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Typed {
    /// The names that the app writes down itself.
    pub(super) names: BTreeSet<String>,
    /// The ones of these that a row may lack: `{ id } | { note }`, `{ author?: User }`.
    pub(super) sometimes: BTreeSet<String>,
    /// The tables and functions whose types from the live database it takes.
    pub(super) of: BTreeSet<String>,
}

impl Typed {
    /// One of several forms.
    pub(super) fn or(mut self, other: Typed) -> Self {
        let both = |name: &&String| self.always(name) && other.always(name);
        let always: BTreeSet<String> = self.names.iter().filter(both).cloned().collect();
        self.names.extend(other.names);
        self.of.extend(other.of);
        self.sometimes = self.names.difference(&always).cloned().collect();
        self
    }

    fn keep(&mut self, is_kept: impl Fn(&String) -> bool) {
        self.names.retain(&is_kept);
        self.sometimes.retain(&is_kept);
    }

    /// The same row with none of its names for certain: `Partial<Order>`.
    fn in_part(mut self) -> Self {
        self.sometimes = self.names.clone();
        self
    }

    /// Whether every form has the name.
    fn always(&self, name: &str) -> bool {
        self.names.contains(name) && !self.sometimes.contains(name)
    }

    pub(super) fn with(mut self, other: Typed) -> Self {
        let unsure = |name: &&String| !self.always(name) && !other.always(name);
        let all = self.sometimes.union(&other.sometimes);
        self.sometimes = all.filter(unsure).cloned().collect();
        self.names.extend(other.names);
        self.of.extend(other.of);
        self
    }
}

/// The type parameters of an alias with what they are given: `Row<"orders">`.
type Given<'s> = Vec<(&'s str, At)>;

/// What the type of the value at `at` says: of a parameter, of a name with a type, or of a value
/// that is given one (`row as Order`). `None` when it has none, or one that does not show all of
/// its names.
pub(super) fn of_value(program: &Clients<'_, '_>, at: At) -> Option<Typed> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
    if tree.is(at.node, "as_expression") || tree.is(at.node, "satisfies_expression") {
        let mut sides = tree.children(at.node);
        let (value, typed) = (sides.next()?, sides.next()?);
        // `row as never` only quiets the compiler: what the row holds is what its own type says.
        if matches!(tree.text(typed), "never" | "any" | "unknown") {
            return of_value(program, here(value));
        }
        return read(program, here(typed), &Vec::new(), MAX_STEPS);
    }
    let node = module.bare(at.node);
    if !tree.is(node, "identifier") && !tree.is(node, "shorthand_property_identifier") {
        return match program.value(here(node)) {
            Value::Param(file, param) => of_param(program, file, &param),
            _ => None,
        };
    }
    match module.binding(tree.text(node), node)? {
        Binding::Param(param) => of_param(program, at.file, param),
        Binding::Value(value) => {
            let Some(typed) = tree.child(tree.parent(*value), "type") else {
                let is_given = tree.is(*value, "as_expression");
                return is_given.then(|| of_value(program, here(*value)))?;
            };
            read(program, here(typed), &Vec::new(), MAX_STEPS)
        }
        _ => match program.value(here(node)) {
            Value::Param(file, param) => of_param(program, file, &param),
            _ => None,
        },
    }
}

fn of_param(program: &Clients<'_, '_>, file: FileId, param: &Param<'_>) -> Option<Typed> {
    let Some((at, given)) = type_of_param(program, file, param) else {
        return schema::of_param(program, file, param);
    };
    read(program, at, &given, MAX_STEPS)
}

/// What the type at `at` says.
pub(super) fn of_type(program: &Clients<'_, '_>, at: At) -> Option<Typed> {
    read(program, at, &Vec::new(), MAX_STEPS)
}

pub(super) fn type_of_param<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    param: &Param<'_>,
) -> Option<(At, Given<'s>)> {
    let tree = &program.module(file)?.tree;
    let list = tree.child(param.function, "parameters")?;
    let one = tree.children(list).nth(param.index)?;
    let node = tree.child(one, "type")?;
    let mut at = At { file, node };
    let mut given = Vec::new();
    for key in &param.path {
        (at, given) = member(program, at, key, given, MAX_STEPS)?;
    }
    Some((at, given))
}

/// The texts that the type of a parameter allows: `by: "name" | "created_at"`.
pub(super) fn texts_of_param(
    program: &Clients<'_, '_>,
    file: FileId,
    param: &Param<'_>,
) -> Option<BTreeSet<String>> {
    let (mut at, _) = type_of_param(program, file, param)?;
    for _ in 0..MAX_STEPS {
        let tree = &program.module(at.file)?.tree;
        at = match tree.kind(at.node) {
            "type_annotation" | "parenthesized_type" => At {
                node: only(program, at)?,
                ..at
            },
            "type_identifier" => declared(program, at, &Vec::new())?.0,
            _ => return texts(program, at),
        };
    }
    None
}

/// The type of the member `key` of a type: `item` in `{ item: Item }`.
fn member<'s>(
    program: &Clients<'_, 's>,
    at: At,
    key: &str,
    given: Given<'s>,
    left: usize,
) -> Option<(At, Given<'s>)> {
    let left = left.checked_sub(1)?;
    let tree = &program.module(at.file)?.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
    match tree.kind(at.node) {
        "type_annotation" | "parenthesized_type" | "readonly_type" => {
            member(program, here(only(program, at)?), key, given, left)
        }
        "object_type" | "interface_body" => {
            let mut members = tree.children(at.node);
            let found = members.find(|m| {
                tree.is(*m, "property_signature")
                    && tree
                        .child(*m, "name")
                        .is_some_and(|n| plain_key(tree.text(n)) == key)
            })?;
            Some((here(tree.child(found, "type")?), given))
        }
        "type_identifier" | "generic_type" => {
            let (at, given) = declared(program, at, &given)?;
            member(program, at, key, given, left)
        }
        _ => None,
    }
}

fn only(program: &Clients<'_, '_>, at: At) -> Option<NodeId> {
    let tree = &program.module(at.file)?.tree;
    let mut inside = tree.children(at.node);
    let first = inside.next()?;
    inside.next().is_none().then_some(first)
}

/// Every name of the type at `at`.
fn read<'s>(program: &Clients<'_, 's>, at: At, given: &Given<'s>, left: usize) -> Option<Typed> {
    let left = left.checked_sub(1)?;
    let tree = &program.module(at.file)?.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
    let go_on = |node| read(program, here(node), given, left);
    match tree.kind(at.node) {
        "type_annotation" | "parenthesized_type" | "readonly_type" | "array_type" => {
            go_on(only(program, at)?)
        }
        "object_type" => own_names(program, at),
        "interface_body" => {
            let own = own_names(program, at)?;
            let above = tree.child_of_kind(tree.parent(at.node), "extends_type_clause");
            let above = above.into_iter().flat_map(|above| tree.children(above));
            let above: Option<Vec<Typed>> = above.map(go_on).collect();
            Some(above?.into_iter().fold(own, Typed::with))
        }
        "intersection_type" => {
            let sides: Option<Vec<Typed>> = tree.children(at.node).map(go_on).collect();
            Some(sides?.into_iter().fold(Typed::default(), Typed::with))
        }
        "union_type" => {
            let is_row = |n: &NodeId| !matches!(tree.text(*n), "null" | "undefined");
            let sides: Option<Vec<Typed>> =
                tree.children(at.node).filter(is_row).map(go_on).collect();
            sides?.into_iter().reduce(Typed::or)
        }
        "lookup_type" => live(program, at, given),
        "type_identifier" | "generic_type" => named(program, at, given, left),
        _ => None,
    }
}

/// The names that an object type writes down. `None` when it may have others.
fn own_names(program: &Clients<'_, '_>, at: At) -> Option<Typed> {
    let tree = &program.module(at.file)?.tree;
    let mut found = Typed::default();
    for member in tree.children(at.node) {
        if !tree.is(member, "property_signature") {
            return None;
        }
        let name = tree.child(member, "name")?;
        if tree.is(name, "computed_property_name") {
            return None;
        }
        let key = plain_key(tree.text(name)).to_string();
        // `author?: User`: what a query with a join gives back, and a written row lacks.
        let behind = tree.between(tree.span(name).1, tree.span(member).1);
        if behind.trim_start().starts_with('?') {
            found.sometimes.insert(key.clone());
        }
        found.names.insert(key);
    }
    Some(found)
}

/// The types of the language that take a row and keep its names.
const KEEP: &[&str] = &[
    "Required",
    "Readonly",
    "NonNullable",
    "Array",
    "ReadonlyArray",
];

fn named<'s>(program: &Clients<'_, 's>, at: At, given: &Given<'s>, left: usize) -> Option<Typed> {
    let tree = &program.module(at.file)?.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
    let arguments = arguments(program, at);
    // `z.infer<typeof Order>`
    let written = tree.child(at.node, "name");
    let written = written.filter(|n| tree.is(*n, "nested_type_identifier"));
    if let Some(name) = written.and_then(|w| tree.text(w).rsplit('.').next()) {
        let query = arguments.first().filter(|a| tree.is(**a, "type_query"));
        let schema = tree.children(*query?).next()?;
        let is_schema = schema::TYPES.contains(&name);
        let names = is_schema.then(|| schema::names(program, here(schema), left))?;
        return names;
    }
    let name = name_of(program, at)?;
    if let Some((_, given)) = given.iter().find(|(n, _)| *n == name) {
        return read(program, *given, &Vec::new(), left);
    }
    if tree.is(at.node, "generic_type") && !is_declared(program, at.file, name) {
        let mut row = read(program, here(*arguments.first()?), given, left)?;
        if name == "Partial" {
            return Some(row.in_part());
        }
        if name == "Required" {
            row.sometimes.clear();
        }
        if KEEP.contains(&name) {
            return Some(row);
        }
        let keys = || Some(texts(program, here(*arguments.get(1)?)));
        match name {
            "Omit" => {
                // A key that the code does not show may be any of them.
                let keys = keys()??;
                row.keep(|n| !keys.contains(n));
                return Some(row);
            }
            "Pick" => {
                let keys = keys()??;
                row.keep(|n| keys.contains(n));
                return Some(row);
            }
            _ => return None,
        }
    }
    let (declared, inside) = declared(program, at, given)?;
    // `TablesInsert<"orders">` is written by the same tool, in the same file.
    if is_live(program, declared.file) {
        let names = arguments
            .iter()
            .filter_map(|a| literal(program, here(*a), given));
        // `Tables<{ schema: "public" }, "orders">`
        let table = names.last();
        if let Some(table) = table {
            return Some(Typed {
                of: BTreeSet::from([table]),
                ..Typed::default()
            });
        }
    }
    (declared != at).then(|| read(program, declared, &inside, left))?
}

/// The texts of a type like `"a" | "b"`.
fn texts(program: &Clients<'_, '_>, at: At) -> Option<BTreeSet<String>> {
    if let Some(texts) = listed::of_type(program, at) {
        return Some(texts);
    }
    let tree = &program.module(at.file)?.tree;
    if !tree.is(at.node, "union_type") {
        return literal(program, at, &Vec::new()).map(|text| BTreeSet::from([text]));
    }
    let mut found = BTreeSet::new();
    for node in tree.children(at.node) {
        found.extend(texts(program, At { node, ..at })?);
    }
    Some(found)
}

/// The text that a type is: `"orders"`, or a type parameter that is given one.
fn literal(program: &Clients<'_, '_>, at: At, given: &Given<'_>) -> Option<String> {
    let tree = &program.module(at.file)?.tree;
    match tree.kind(at.node) {
        "literal_type" => {
            let inside = tree.children(at.node).next()?;
            let is_text = tree.is(inside, "string");
            is_text.then(|| unquote(tree.text(inside)).to_string())
        }
        "type_identifier" => {
            let name = tree.text(at.node);
            let (_, given) = given.iter().find(|(n, _)| *n == name)?;
            literal(program, *given, &Vec::new())
        }
        _ => None,
    }
}

/// `Database["public"]["Tables"]["orders"]["Insert"]`
fn live(program: &Clients<'_, '_>, at: At, given: &Given<'_>) -> Option<Typed> {
    let tree = &program.module(at.file)?.tree;
    let mut keys = Vec::new();
    let mut node = at.node;
    while tree.is(node, "lookup_type") {
        let mut sides = tree.children(node);
        let (inner, key) = (sides.next()?, sides.next()?);
        let key = At {
            file: at.file,
            node: key,
        };
        keys.push(literal(program, key, given)?);
        node = inner;
    }
    let base = At {
        file: at.file,
        node,
    };
    let (declared, _) = declared(program, base, &Vec::new())?;
    let [part, table, group, ..] = keys.as_slice() else {
        return None;
    };
    let is_row = match group.as_str() {
        "Tables" | "Views" => matches!(part.as_str(), "Row" | "Insert" | "Update"),
        "Functions" => part == "Args",
        _ => false,
    };
    (is_row && is_live(program, declared.file)).then(|| Typed {
        of: BTreeSet::from([table.clone()]),
        ..Typed::default()
    })
}

/// Whether a tool wrote the types of the file from the live database.
fn is_live(program: &Clients<'_, '_>, file: FileId) -> bool {
    program.module(file).is_some_and(|module| {
        let text = module.tree.text(module.tree.root());
        ["Tables:", "Row:", "Insert:"]
            .iter()
            .all(|w| text.contains(w))
    })
}

fn name_of<'s>(program: &Clients<'_, 's>, at: At) -> Option<&'s str> {
    let tree = &program.module(at.file)?.tree;
    let name = match tree.kind(at.node) {
        "type_identifier" => at.node,
        "generic_type" => tree.child(at.node, "name")?,
        _ => return None,
    };
    tree.is(name, "type_identifier").then(|| tree.text(name))
}

fn arguments(program: &Clients<'_, '_>, at: At) -> Vec<NodeId> {
    let Some(module) = program.module(at.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    let list = tree.child(at.node, "type_arguments");
    list.map_or(Vec::new(), |list| tree.children(list).collect())
}

fn is_declared<'s>(program: &Clients<'_, 's>, file: FileId, name: &'s str) -> bool {
    let is_import = program
        .module(file)
        .is_some_and(|m| matches!(m.binding_of_file(name), Some(Binding::Import { .. })));
    is_import
        || program
            .names(file)
            .is_some_and(|n| n.types.contains_key(name))
}

/// Where the repository says what the type at `at` is, with what its parameters are given.
fn declared<'s>(program: &Clients<'_, 's>, at: At, given: &Given<'s>) -> Option<(At, Given<'s>)> {
    let name = name_of(program, at)?;
    let (mut file, mut name) = match program.module(at.file)?.binding_of_file(name) {
        Some(Binding::Import {
            specifier,
            origin: Origin::Named(name),
        }) => (program.import(at.file, specifier)?, *name),
        Some(Binding::Import { .. }) => return None,
        _ => (at.file, name),
    };
    for _ in 0..MAX_STEPS {
        if let Some(node) = program.names(file)?.types.get(name) {
            let found = At { file, node: *node };
            let inside = parameters(program, found).into_iter();
            let own = arguments(program, at).into_iter().map(|node| {
                let own = At {
                    file: at.file,
                    node,
                };
                // `Row<T>` inside another alias stands for what that one is given.
                let known =
                    name_of(program, own).and_then(|name| given.iter().find(|(n, _)| *n == name));
                known.map_or(own, |(_, at)| *at)
            });
            return Some((found, inside.zip(own).collect()));
        }
        // `export { Row } from "./types"`, `export * from "./types"`
        (file, name) = program.given_on(file, name)?;
    }
    None
}

/// The type parameters of the alias or the interface whose type stands at `at`.
fn parameters<'s>(program: &Clients<'_, 's>, at: At) -> Vec<&'s str> {
    let Some(module) = program.module(at.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    let list = tree.child(tree.parent(at.node), "type_parameters");
    let all = list.into_iter().flat_map(|list| tree.children(list));
    let names = all.filter_map(|one| tree.child(one, "name"));
    names.map(|name| tree.text(name)).collect()
}
