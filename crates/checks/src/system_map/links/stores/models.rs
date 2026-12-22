//! Tables that a name in the code stands for: the models of Prisma and Mongoose and the tables of
//! Drizzle.

use std::collections::BTreeSet;

use super::*;
use crate::client_server::syntax::module::Binding;
use crate::system_map::links::scan::Definition;
use crate::system_map::sql::table_name;

/// Relations followed from one query, each level and each key counted.
const MAX_RELATIONS: usize = 200;
/// Lists taken out of lists: `(await Order.find()).filter(...).at(0)`.
const MAX_OUT_OF_LISTS: usize = 8;

// ─── Prisma ─────────────────────────────────────────────────────────────────────────────

pub(super) fn prisma(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((model, method)) = code.method(at) else {
        return false;
    };
    let Some(does) = action(&[method], READS, WRITES) else {
        return false;
    };
    let of_prisma = |client: At| {
        let origin = code.origin(client);
        origin.is_some_and(|o| o.direct.is_none() && o.specifier.to_lowercase().contains("prisma"))
    };
    let Some((client, model)) = code.member(model) else {
        // `prisma[name].findMany()`
        let client = code.child(code.bare(model), "object");
        let by_key = code.kind(code.bare(model)) == "subscript_expression";
        if !by_key || !client.is_some_and(of_prisma) {
            return false;
        }
        let reason = NotDeterminedReason::NameBuiltAtRunTime;
        scan.not_shown(at, does, reason, PartKind::Store, None);
        return true;
    };
    let is_model = scan.known.models.contains_key(model);
    let origin = code.origin(client);
    let is_prisma = origin
        .as_ref()
        .is_some_and(|o| o.direct.is_none() && o.specifier.to_lowercase().contains("prisma"));
    // A client from a place the code does not show, with the name of a model of the schema.
    let is_sign = is_model && origin.is_none();
    if !is_prisma && !is_sign {
        return false;
    }
    scan.uses_if(at, does, What::Model(model.to_string()), is_prisma);
    if let Some(settings) = code.arguments(at).first().copied() {
        related(scan, at, model, settings, is_prisma);
    }
    true
}

/// The tables behind the relations of one query: `include: { items: true }` reads them and
/// `data: { items: { create: [...] } }` writes them.
fn related(scan: &mut Scan<'_, '_, '_>, at: At, model: &str, settings: At, sure: bool) {
    let code = scan.code;
    let known = scan.known;
    let mut open = vec![(settings, model.to_string(), Place::Settings)];
    let mut steps = 0;
    while let Some((object, model, place)) = open.pop() {
        steps += 1;
        if steps > MAX_RELATIONS {
            return not_followed(scan, at, None, "relations".to_string());
        }
        let Some(pairs) = pairs(code, object) else {
            // `include: withItems` whose value is not shown.
            if let Place::Relations(name) = place {
                not_followed(scan, at, Some(LinkKind::Reads), name.to_string());
            }
            continue;
        };
        let relations = known.models.get(&model);
        for (key, value) in pairs {
            let Some(key) = key else {
                if let Place::Relations(name) = place {
                    not_followed(scan, at, Some(LinkKind::Reads), name.to_string());
                }
                continue;
            };
            let relation = relations.and_then(|r| r.get(key));
            match place {
                Place::Settings => match key {
                    "include" => open.push((value, model.clone(), Place::Relations("include"))),
                    "select" => open.push((value, model.clone(), Place::Relations("select"))),
                    "data" | "create" | "update" => {
                        open.push((value, model.clone(), Place::Data));
                    }
                    _ => {}
                },
                Place::Relations(name) => {
                    if key == "_count" || code.text(code.bare(value)) == "false" {
                        continue;
                    }
                    match relation {
                        Some(to) => {
                            scan.uses_if(at, LinkKind::Reads, What::Model(to.clone()), sure);
                            if code.text(code.bare(value)) != "true" {
                                open.push((value, to.clone(), Place::Settings));
                            }
                        }
                        // A plain column in `select` is none. A model that is not in a schema here
                        // shows no difference.
                        None if name == "include" => {
                            not_followed(scan, at, Some(LinkKind::Reads), key.to_string());
                        }
                        None => {}
                    }
                }
                Place::Data => match relation {
                    Some(to) => open.push((value, to.clone(), Place::Nested)),
                    None if relations.is_none() && pairs_write(code, value) => {
                        not_followed(scan, at, Some(LinkKind::Writes), key.to_string());
                    }
                    None => {}
                },
                Place::Nested => {
                    // `connect` sets a column of one of the two sides.
                    scan.uses_if(at, LinkKind::Writes, What::Model(model.clone()), sure);
                    if key != "connect" {
                        open.push((value, model.clone(), Place::Data));
                    }
                }
            }
        }
    }
}

/// Where in a query an object stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// `{ where, include, data }`
    Settings,
    /// `{ items: true }` under `include` or `select`
    Relations(&'static str),
    /// `{ name, items: {...} }` under `data`
    Data,
    /// `{ create: [...] }` under a relation of `data`
    Nested,
}

fn not_followed(scan: &mut Scan<'_, '_, '_>, at: At, link: Option<LinkKind>, name: String) {
    let reason = NotDeterminedReason::ActionNotShown;
    scan.not_shown(at, link, reason, PartKind::Store, Some(name));
}

fn pairs_write(code: Code<'_, '_>, value: At) -> bool {
    const NESTED: &[&str] = &[
        "connect",
        "connectOrCreate",
        "create",
        "createMany",
        "delete",
        "deleteMany",
        "update",
        "updateMany",
        "upsert",
    ];
    let keys = pairs(code, value).unwrap_or_default();
    keys.iter()
        .any(|(key, _)| key.is_some_and(|k| NESTED.contains(&k)))
}

/// The keys of an object with their values, the ones of each object of a list included. The key is
/// `None` for a part whose keys are not shown. `None` when it is no object that is shown.
fn pairs<'s>(code: Code<'_, 's>, object: At) -> Option<Vec<(Option<&'s str>, At)>> {
    let Value::Code(object) = code.program.value(object) else {
        return None;
    };
    let mut out = Vec::new();
    match code.kind(object) {
        "object" => {
            for pair in code.children(object).into_iter().take(MAX_RELATIONS) {
                let key = code.child(pair, "key");
                match (code.kind(pair), key, code.child(pair, "value")) {
                    ("pair", Some(key), Some(value))
                        if code.kind(key) != "computed_property_name" =>
                    {
                        let key = crate::client_server::syntax::plain_key(code.text(key));
                        out.push((Some(key), value));
                    }
                    ("shorthand_property_identifier", ..) => {
                        out.push((Some(code.text(pair)), pair))
                    }
                    ("spread_element", ..) => {
                        let from = code.children(pair).first().copied()?;
                        match code.program.value(from) {
                            Value::Code(inner)
                                if code.kind(inner) == "object" && inner != object =>
                            {
                                for pair in code.children(inner).into_iter().take(MAX_RELATIONS) {
                                    let key = code.child(pair, "key").map(|k| code.text(k));
                                    out.push((key, code.child(pair, "value").unwrap_or(pair)));
                                }
                            }
                            _ => out.push((None, pair)),
                        }
                    }
                    ("comment" | "method_definition", ..) => {}
                    _ => out.push((None, pair)),
                }
            }
        }
        "array" => {
            for one in code.children(object).into_iter().take(MAX_RELATIONS) {
                if code.kind(one) == "object" {
                    out.extend(pairs(code, one)?);
                }
            }
        }
        "true" | "false" | "null" | "string" | "number" => {}
        _ => return None,
    }
    Some(out)
}

// ─── Drizzle and Mongoose: tables that the code defines ─────────────────────────────────

/// What a call that defines a table shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Table {
    Named(String, Option<&'static str>),
    /// It defines one whose name is put together while the app runs.
    NotNamed,
}

/// The table a call defines: `pgTable("orders", ...)`, `model("Order", schema)`,
/// `pgSchema("billing").table("invoices", ...)` or `createTable("orders", ...)` with
/// `const createTable = pgTableCreator((name) => ...)`.
fn definition(code: Code<'_, '_>, call: At) -> Option<Table> {
    if code.kind(call) != "call_expression" {
        return None;
    }
    let function = code.child(call, "function")?;
    let origin = code.origin(function)?;
    let system = match origin.specifier {
        "drizzle-orm/pg-core" => Some("Postgres"),
        "drizzle-orm/mysql-core" => Some("MySQL"),
        "drizzle-orm/sqlite-core" => Some("SQLite"),
        "mongoose" => Some("MongoDB"),
        _ => return None,
    };
    let is_mongo = system == Some("MongoDB");
    let by = origin.direct.as_ref().and_then(|path| path.last().copied());
    let name = code.arguments(call).first().copied()?;
    let text = || code.texts(name).into_iter().next().and_then(Shown::whole);
    let named = |name: Option<String>| name.map_or(Table::NotNamed, |n| Table::Named(n, system));
    if let Some(by) = by {
        let defines = match is_mongo {
            true => by == "model" && code.arguments(call).len() > 1,
            false => by.ends_with("Table") || by.ends_with("View"),
        };
        return defines.then(|| named(text()));
    }
    // The function that makes the tables was itself made by a call of the library.
    let (maker, method) = match code.member(function) {
        Some((object, method)) => (object, Some(method)),
        None => (function, None),
    };
    let Value::Code(maker) = code.program.value(maker) else {
        return None;
    };
    let made_by = code.child(maker, "function").and_then(|f| code.origin(f))?;
    let made_by = made_by.direct?.last().copied()?;
    let first = code.arguments(maker).first().copied();
    if is_mongo {
        // `mongoose.createConnection(url).model("Order", schema)`
        let is_model = method == Some("model") && code.arguments(call).len() > 1;
        let of_connection = made_by == "createConnection" && is_model;
        return of_connection.then(|| named(text()));
    }
    if made_by.ends_with("TableCreator") && method.is_none() {
        let around = first.and_then(|f| around_name(code, f));
        let name = around.zip(text());
        return Some(named(
            name.map(|((before, after), n)| format!("{before}{n}{after}")),
        ));
    }
    let of_schema = made_by.ends_with("Schema")
        && matches!(method, Some("table" | "view" | "materializedView"));
    if of_schema {
        let schema = first.and_then(|f| code.texts(f).into_iter().next()?.whole());
        let name = schema.zip(text());
        return Some(named(name.map(|(schema, n)| table_name(&schema, &n))));
    }
    None
}

/// What `` (name) => `shop_${name}` `` puts before and after the name.
fn around_name(code: Code<'_, '_>, maker: At) -> Option<(String, String)> {
    let Value::Code(function) = code.program.value(maker) else {
        return None;
    };
    if !code.is_function(function) {
        return None;
    }
    let [given] = code.program.returns(function)[..] else {
        return None;
    };
    let given = code.bare(given);
    let is_name = |at: At| code.parameter(at) == Some((function, 0));
    if is_name(given) {
        return Some(Default::default());
    }
    if code.kind(given) != "template_string" {
        return None;
    }
    let holes: Vec<At> = code
        .children(given)
        .into_iter()
        .filter(|c| code.kind(*c) == "template_substitution")
        .collect();
    // One hole that is the name, and texts the code shows in the others.
    let of_name = |hole: &At| code.children(*hole).first().is_some_and(|c| is_name(*c));
    if holes.iter().filter(|h| of_name(h)).count() != 1 {
        return None;
    }
    let text = code.texts(given).into_iter().next()?;
    let (before, after) = text.text().split_once(HOLE)?;
    (!after.contains(HOLE)).then(|| (before.to_string(), after.to_string()))
}

pub(super) fn defined(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let (table, system) = match definition(code, at) {
        Some(Table::Named(table, system)) => (table, system),
        Some(Table::NotNamed) => {
            let reason = NotDeterminedReason::NameBuiltAtRunTime;
            scan.not_shown(at, None, reason, PartKind::Store, None);
            return true;
        }
        None => return false,
    };
    let name = code
        .around(at)
        .filter(|up| code.kind(*up) == "variable_declarator")
        .and_then(|up| code.child(up, "name"))
        .map(|n| code.text(n).to_string());
    scan.out.definitions.push(Definition {
        node: at.node,
        name,
        table,
        system,
    });
    true
}

/// The one table an expression stands for, the first of several.
fn table_of(code: Code<'_, '_>, at: At) -> Option<Table> {
    tables_of(code, at).into_iter().next()
}

/// Every table an expression may stand for.
fn tables_of(code: Code<'_, '_>, at: At) -> Vec<Table> {
    let mut out: Vec<Table> = Vec::new();
    for table in code
        .values(at)
        .into_iter()
        .filter_map(|v| table_in(code, v))
    {
        if !out.contains(&table) {
            out.push(table);
        }
    }
    out
}

fn table_in(code: Code<'_, '_>, value: Value<'_>) -> Option<Table> {
    match value {
        Value::Code(call) => definition(code, call),
        // `mongoose.models.Order`
        Value::Outside(outside) if outside.specifier == "mongoose" => {
            match outside.path.as_slice() {
                [.., "models", name] => Some(Table::Named((*name).to_string(), Some("MongoDB"))),
                _ => None,
            }
        }
        _ => None,
    }
}

/// What a document of Mongoose does to itself.
const CHANGES_ITSELF: &[&str] = &["deleteOne", "remove", "replaceOne", "save", "updateOne"];

/// `Order.find()`, `new Order(body).save()` and `order.deleteOne()` on what a query gave, also on
/// one of many.
pub(super) fn mongoose(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    let mongo = |table: Option<Table>| match table {
        Some(Table::Named(name, Some("MongoDB"))) => Some(name),
        _ => None,
    };
    let store = |name| What::Store {
        system: Some("MongoDB"),
        name,
    };
    if let Some(name) = mongo(table_of(code, object)) {
        let does = action(&[method], READS, WRITES);
        scan.uses(at, does, store(name));
        return true;
    }
    if method == "populate" {
        return populated(scan, at, object);
    }
    if !CHANGES_ITSELF.contains(&method) {
        return false;
    }
    if let Some(name) = model_of(code, object, 0) {
        scan.uses(at, LinkKind::Writes, store(name));
        return true;
    }
    method == "save" && document(scan, at)
}

/// A document of Mongoose that is changed and whose model is not shown.
pub(super) fn document(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    // A method of the app with the same name is followed.
    let is_followed = code.child(at, "function").is_some_and(|function| {
        let mut values = code.values(function).into_iter();
        values.any(|value| matches!(value, Value::Code(_)))
    });
    let is_document = scan.known.has_mongoose
        && CHANGES_ITSELF.contains(&method)
        && !is_followed
        && code.kind(code.bare(object)) != "this"
        && code.origin(object).is_none()
        && !matches!(
            code.program.value(object),
            Value::Global(_) | Value::Instance(_)
        );
    if is_document {
        let name = crate::system_map::links::steps::name_of(code, object, 0);
        let reason = NotDeterminedReason::ActionNotShown;
        let subject = Some(format!("{name}.{method}"));
        scan.not_shown(at, LinkKind::Writes, reason, PartKind::Store, subject);
    }
    is_document
}

/// The model of the document, or of the documents, that an expression gives.
fn model_of(code: Code<'_, '_>, at: At, depth: usize) -> Option<String> {
    /// Methods of a list that give one or some of what it holds.
    const KEEPS: &[&str] = &[
        "at",
        "concat",
        "filter",
        "find",
        "findLast",
        "pop",
        "reverse",
        "shift",
        "slice",
        "sort",
        "toReversed",
        "toSorted",
    ];
    if depth > MAX_OUT_OF_LISTS {
        return None;
    }
    let mongo = |table: Option<Table>| match table {
        Some(Table::Named(name, Some("MongoDB"))) => Some(name),
        _ => None,
    };
    let bare = code.bare(at);
    // `const [order] = list`, `for (const order of list)`, `list.map((order) => ...)`, `list[0]`
    let list = code
        .program
        .list_of(bare)
        .or_else(|| match code.kind(bare) {
            "identifier" => list_of_callback(code, bare),
            "subscript_expression" => code.child(bare, "object"),
            _ => None,
        });
    if let Some(list) = list {
        return model_of(code, list, depth + 1);
    }
    code.values(bare).into_iter().find_map(|value| {
        let Value::Code(made) = value else {
            return None;
        };
        match code.kind(made) {
            "new_expression" => mongo(table_of(code, code.child(made, "constructor")?)),
            "call_expression" => {
                let (list, method) = code.method(made)?;
                if KEEPS.contains(&method) {
                    if let Some(name) = model_of(code, list, depth + 1) {
                        return Some(name);
                    }
                }
                let is_query = !gives_others(code, made);
                is_query.then(|| mongo(table_of(code, first_object(code, made)?)))?
            }
            _ => None,
        }
    })
}

/// Whether a list is turned into another one on the way: `(await Order.find()).map(wrap)`.
fn gives_others(code: Code<'_, '_>, call: At) -> bool {
    const TURNS: &[&str] = &[
        "entries",
        "flatMap",
        "keys",
        "map",
        "reduce",
        "reduceRight",
        "then",
        "transform",
    ];
    let mut at = call;
    for _ in 0..24 {
        match code.method(code.bare(at)) {
            Some((_, method)) if TURNS.contains(&method) => return true,
            Some((object, _)) => at = object,
            None => return false,
        }
    }
    true
}

/// `list` for the `order` of `list.map((order) => ...)`.
fn list_of_callback(code: Code<'_, '_>, name: At) -> Option<At> {
    const EACH: &[&str] = &[
        "every", "filter", "find", "flatMap", "forEach", "map", "some",
    ];
    let module = code.program.module(name.file)?;
    let binding = module.binding(module.tree.text(name.node), name.node)?;
    let Binding::Param(param) = binding else {
        return None;
    };
    if param.index != 0 || !param.path.is_empty() {
        return None;
    }
    let function = At {
        file: name.file,
        node: param.function,
    };
    let arguments = code.around(function)?;
    let call = code.around(arguments)?;
    let is_argument = code.kind(arguments) == "arguments";
    let (list, method) = code.method(call).filter(|_| is_argument)?;
    EACH.contains(&method).then_some(list)
}

/// `Order.find().populate("customer")` reads the model that the schema names for the field.
fn populated(scan: &mut Scan<'_, '_, '_>, at: At, object: At) -> bool {
    let code = scan.code;
    // `Order.find()` stands in front of it, also where a name was given to what it gave.
    let model = code
        .values(object)
        .into_iter()
        .find_map(|value| match value {
            Value::Code(made) if code.kind(made) == "call_expression" => {
                model_call(code, first_object(code, made)?)
            }
            Value::Code(made) if code.kind(made) == "new_expression" => {
                model_call(code, code.child(made, "constructor")?)
            }
            _ => None,
        });
    if model.is_none() && !scan.known.has_mongoose {
        return false;
    }
    let mut fields: Vec<At> = code.arguments(at).into_iter().take(1).collect();
    if let Some(Value::Code(list)) = fields.first().map(|f| code.program.value(*f)) {
        if code.kind(list) == "array" {
            fields = code.children(list);
        }
    }
    for field in fields.into_iter().take(MAX_RELATIONS) {
        let path = code.field(field, "path").unwrap_or(field);
        for shown in code.texts(path) {
            let Some(names) = shown.whole() else {
                not_followed(scan, at, Some(LinkKind::Reads), "populate".to_string());
                continue;
            };
            for name in names.split_whitespace() {
                match model.and_then(|call| reference(code, call, name)) {
                    Some(name) => {
                        let system = Some("MongoDB");
                        scan.uses(at, LinkKind::Reads, What::Store { system, name });
                    }
                    None => not_followed(scan, at, Some(LinkKind::Reads), name.to_string()),
                }
            }
        }
    }
    true
}

/// The call that makes the model an expression stands for.
fn model_call(code: Code<'_, '_>, at: At) -> Option<At> {
    code.values(at).into_iter().find_map(|value| match value {
        Value::Code(call) => match definition(code, call)? {
            Table::Named(_, Some("MongoDB")) => Some(call),
            _ => None,
        },
        _ => None,
    })
}

/// The model of `{ customer: { type: ObjectId, ref: "Customer" } }`, also in a list.
fn reference(code: Code<'_, '_>, call: At, name: &str) -> Option<String> {
    let schema = code.arguments(call).get(1).copied()?;
    let Value::Code(made) = code.program.value(schema) else {
        return None;
    };
    let fields = code.arguments(made).first().copied()?;
    let of_field = pairs(code, fields)?.into_iter();
    let (_, value) = of_field.into_iter().find(|(key, _)| *key == Some(name))?;
    // The pairs of the object, or of the objects of a list.
    let settings = pairs(code, value)?.into_iter();
    let (_, model) = settings.into_iter().find(|(key, _)| *key == Some("ref"))?;
    code.texts(model).into_iter().next()?.whole()
}

/// `Order` in `Order.findOne({}).sort("n").exec()`.
fn first_object(code: Code<'_, '_>, call: At) -> Option<At> {
    let mut object = code.method(call)?.0;
    for _ in 0..24 {
        match code.method(code.bare(object)) {
            Some((next, _)) if code.kind(code.bare(object)) == "call_expression" => object = next,
            _ => break,
        }
    }
    Some(object)
}

pub(super) fn drizzle(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    let is_drizzle = |object: At| {
        let origin = code.origin(object);
        origin.is_some_and(|o| o.specifier.starts_with("drizzle-orm"))
    };
    let link = match method {
        "from" | "leftJoin" | "rightJoin" | "innerJoin" | "fullJoin" | "crossJoin" | "$count" => {
            LinkKind::Reads
        }
        "insert" | "update" | "delete" => LinkKind::Writes,
        // `db.query.orders.findMany()`
        "findMany" | "findFirst" => {
            let Some((query, table)) = code.member(object) else {
                return false;
            };
            let from = code.member(query);
            let Some((client, "query")) = from else {
                return false;
            };
            let is_drizzle = is_drizzle(client);
            if is_drizzle {
                scan.uses(at, LinkKind::Reads, What::Defined(table.to_string()));
                if let Some(settings) = code.arguments(at).first().copied() {
                    with_related(scan, at, settings);
                }
            }
            return is_drizzle;
        }
        _ => return false,
    };
    let Some(first) = code.arguments(at).first().copied() else {
        return false;
    };
    let tables = tables_of(code, first);
    if tables.contains(&Table::NotNamed) {
        let reason = NotDeterminedReason::NameBuiltAtRunTime;
        let name = crate::system_map::links::steps::name_of(code, first, 0);
        scan.not_shown(at, link.clone(), reason, PartKind::Store, Some(name));
    }
    // One of several is shown, and not which one.
    let sure = tables.len() == 1;
    for table in &tables {
        match table {
            Table::Named(_, Some("MongoDB")) => return false,
            Table::Named(name, system) => {
                let (system, name) = (*system, name.clone());
                scan.uses_if(at, link.clone(), What::Store { system, name }, sure);
            }
            Table::NotNamed => {}
        }
    }
    match tables.first() {
        Some(_) => return true,
        None if !is_drizzle(object) => return false,
        // `from(late)` with `const late = db.select().from(users).as("late")`: what it reads
        // stands there.
        None if matches!(code.program.value(first), Value::Code(made) if is_drizzle(made)) => {
            return true;
        }
        None => {}
    }
    let reason = NotDeterminedReason::NameBuiltAtRunTime;
    let name = crate::system_map::links::steps::name_of(code, first, 0);
    scan.not_shown(at, link, reason, PartKind::Store, Some(name));
    true
}

/// `with: { items: { with: { goods: true } } }` of Drizzle. A relation has the name of a table or
/// one of its own, so a link that comes of it is put together, and a name that no table has is said.
fn with_related(scan: &mut Scan<'_, '_, '_>, at: At, settings: At) {
    let code = scan.code;
    let mut open = vec![settings];
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for _ in 0..MAX_RELATIONS {
        let Some(object) = open.pop() else { break };
        for (key, value) in pairs(code, object).unwrap_or_default() {
            if key != Some("with") {
                continue;
            }
            let Some(relations) = pairs(code, value) else {
                not_followed(scan, at, Some(LinkKind::Reads), "with".to_string());
                continue;
            };
            for (name, value) in relations {
                match name {
                    Some(name) => {
                        names.insert(name);
                        open.push(value);
                    }
                    None => not_followed(scan, at, Some(LinkKind::Reads), "with".to_string()),
                }
            }
        }
    }
    for name in names {
        scan.uses_if(at, LinkKind::Reads, What::Defined(name.to_string()), false);
    }
}
