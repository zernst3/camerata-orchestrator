//! Which tables, collections, caches and buckets a call reads and writes: Supabase, Prisma,
//! Drizzle, Mongoose, MongoDB, Firestore, Redis, S3 and SQL in the code.

mod documents;
mod queries;

use camerata_api_types::system_map::{LinkKind, NotDeterminedReason, PartKind};

use super::code::{Code, Origin, Shown, HOLE};
use super::scan::{Definition, Scan, What};
use crate::client_server::syntax::{At, Value};
use crate::system_map::outside;
use crate::system_map::sql::SUPABASE;
use crate::system_map::sql_text::{self, Tables};

/// Packages that use a store and that no reader here follows whole. What they do is said.
const NOT_READ: &[&str] = &[
    "@aws-sdk/client-dynamodb",
    "@aws-sdk/lib-dynamodb",
    "@clickhouse/client",
    "@elastic/elasticsearch",
    "@google-cloud/bigquery",
    "@mikro-orm/core",
    "@pinecone-database/pinecone",
    "cassandra-driver",
    "knex",
    "kysely",
    "mssql",
    "neo4j-driver",
    "objection",
    "oracledb",
    "pg-promise",
    "sequelize",
    "tedious",
    "typeorm",
];

const READS: &[&str] = &[
    "aggregate",
    "count",
    "countDocuments",
    "distinct",
    "estimatedDocumentCount",
    "exists",
    "find",
    "findAll",
    "findById",
    "findFirst",
    "findFirstOrThrow",
    "findMany",
    "findOne",
    "findUnique",
    "findUniqueOrThrow",
    "get",
    "getAll",
    "getAggregateFromServer",
    "getCountFromServer",
    "getDoc",
    "getDocs",
    "groupBy",
    "onSnapshot",
    "select",
    "stream",
    "watch",
];
const WRITES: &[&str] = &[
    "add",
    "addDoc",
    "bulkWrite",
    "create",
    "createMany",
    "createManyAndReturn",
    "delete",
    "deleteDoc",
    "deleteMany",
    "deleteOne",
    "findByIdAndDelete",
    "findByIdAndUpdate",
    "findOneAndDelete",
    "findOneAndReplace",
    "findOneAndUpdate",
    "insert",
    "insertMany",
    "insertOne",
    "replaceOne",
    "save",
    "set",
    "setDoc",
    "update",
    "updateDoc",
    "updateMany",
    "updateManyAndReturn",
    "updateOne",
    "upsert",
];
const BUCKET_READS: &[&str] = &[
    "createSignedUrl",
    "createSignedUrls",
    "download",
    "exists",
    "getPublicUrl",
    "info",
    "list",
];
const BUCKET_WRITES: &[&str] = &[
    "copy",
    "createSignedUploadUrl",
    "move",
    "remove",
    "update",
    "upload",
    "uploadToSignedUrl",
];

pub(super) use self::documents::{command, sends_command};
pub(super) use self::queries::handed;

/// The package when it is one whose use of a store is not read whole.
pub(super) fn not_read(specifier: &str) -> Option<&'static str> {
    let is = |p: &str| {
        let rest = specifier.strip_prefix(p);
        rest.is_some_and(|r| r.is_empty() || r.starts_with('/'))
    };
    NOT_READ.iter().find(|p| is(p)).copied()
}

/// What the calls after a table do. A write that gives the row back is a write.
fn action(names: &[&str], reads: &[&str], writes: &[&str]) -> Option<LinkKind> {
    if names.iter().any(|n| writes.contains(n)) {
        Some(LinkKind::Writes)
    } else if names.iter().any(|n| reads.contains(n)) {
        Some(LinkKind::Reads)
    } else {
        None
    }
}

/// Whether `at` is a call to a store.
pub(super) fn call(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    defined(scan, at)
        || queries::sql(scan, at)
        || supabase(scan, at)
        || drizzle(scan, at)
        || queries::builder(scan, at)
        || prisma(scan, at)
        || documents::collection(scan, at)
        || documents::redis(scan, at)
}

/// The names of the calls that follow `call`, also where a name it is given to is used.
fn followed<'s>(code: Code<'_, 's>, call: At) -> Vec<&'s str> {
    code.carried(call)
        .into_iter()
        .flat_map(|at| code.chain(at))
        .map(|step| step.name)
        .collect()
}

/// A store whose name is the text at `name`.
fn named(
    scan: &mut Scan<'_, '_, '_>,
    at: At,
    link: Option<LinkKind>,
    name: At,
    sure: bool,
    make: impl Fn(String) -> What,
    kind: &PartKind,
) {
    for shown in scan.code.texts(name) {
        match shown.whole() {
            Some(text) => scan.uses_if(at, link.clone(), make(text), sure),
            None => scan.not_shown(
                at,
                link.clone(),
                NotDeterminedReason::NameBuiltAtRunTime,
                kind.clone(),
                None,
            ),
        }
    }
}

// ─── Supabase ───────────────────────────────────────────────────────────────────────────

fn supabase(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    if !matches!(method, "from" | "table" | "rpc") {
        return false;
    }
    let Some(name) = code.arguments(at).first().copied() else {
        return false;
    };
    let origin = code.origin(object);
    let is_supabase = origin
        .as_ref()
        .is_some_and(|o| o.specifier.contains("supabase"));
    let after = followed(code, at);
    let does = action(
        &after,
        &["select"],
        &["insert", "upsert", "update", "delete"],
    );
    if !is_supabase {
        // The client came from somewhere the code does not show. The library, the shape and the
        // name together are sign enough, and the link says it was put together.
        let is_package = |o: &Origin<'_>| {
            let listed =
                queries::RUNS_SQL.contains(&o.specifier) || not_read(o.specifier).is_some();
            !listed && outside::by_js_package(o.specifier).is_none()
        };
        let is_open = origin.as_ref().is_none_or(is_package)
            && !matches!(code.program.value(object), Value::Global(_));
        let is_sign = method == "from" && does.is_some() && scan.known.has_supabase;
        if !is_open || !is_sign || code.texts(name).iter().any(|t| t.text().is_empty()) {
            return false;
        }
    }
    scan.out.companies.insert(SUPABASE);
    let is_storage = code.member(object).is_some_and(|(_, n)| n == "storage")
        || followed_from_storage(code, object);
    if method == "rpc" {
        for shown in code.texts(name) {
            let subject = shown.whole().map(|n| format!("{n}()"));
            scan.not_shown(
                at,
                LinkKind::Calls,
                NotDeterminedReason::ActionNotShown,
                PartKind::Store,
                subject,
            );
        }
        return true;
    }
    if is_storage {
        let does = action(&after, BUCKET_READS, BUCKET_WRITES);
        let make = |name| What::Bucket {
            system: SUPABASE,
            name,
        };
        named(scan, at, does, name, is_supabase, make, &PartKind::Bucket);
        return true;
    }
    let make = |name| What::Store {
        system: Some(SUPABASE),
        name,
    };
    named(
        scan,
        at,
        does.clone(),
        name,
        is_supabase,
        make,
        &PartKind::Store,
    );
    embedded(scan, at);
    true
}

/// `const files = supabase.storage`
fn followed_from_storage(code: Code<'_, '_>, object: At) -> bool {
    let Some(module) = code.program.module(object.file) else {
        return false;
    };
    let bare = code.bare(object);
    if code.kind(bare) != "identifier" {
        return false;
    }
    use crate::client_server::syntax::module::Binding;
    match module.binding(code.text(bare), bare.node) {
        Some(Binding::Value(node)) => code
            .member(At {
                file: object.file,
                node: *node,
            })
            .is_some_and(|(_, name)| name == "storage"),
        _ => false,
    }
}

/// `.select("id, buyer:customers!inner(name)")` reads `customers` as well.
fn embedded(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let selects = code
        .carried(at)
        .into_iter()
        .flat_map(|a| code.chain(a))
        .filter(|step| step.name == "select");
    let texts: Vec<Shown> = selects
        .filter_map(|step| code.arguments(step.call).first().copied())
        .flat_map(|first| code.texts(first))
        .collect();
    for text in texts {
        for name in embedded_names(text.text()) {
            // The name may be a column that leads to the table, so it is only taken when the app
            // has such a table.
            let what = What::Defined(name);
            scan.uses(at, LinkKind::Reads, what);
        }
    }
}

fn embedded_names(columns: &str) -> Vec<String> {
    const SUMS: &[&str] = &["count", "sum", "avg", "min", "max"];
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in columns.chars() {
        match c {
            '(' => {
                let name = word.split('!').next().unwrap_or_default();
                let name = name.rsplit([':', '.']).next().unwrap_or_default();
                if !name.is_empty() && !SUMS.contains(&name) && !name.contains(HOLE) {
                    out.push(name.to_string());
                }
                word.clear();
            }
            ',' | ')' => word.clear(),
            c if c.is_whitespace() => {}
            c => word.push(c),
        }
    }
    out.sort();
    out.dedup();
    out
}

// ─── Prisma ─────────────────────────────────────────────────────────────────────────────

fn prisma(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((model, method)) = code.method(at) else {
        return false;
    };
    let Some(does) = action(&[method], READS, WRITES) else {
        return false;
    };
    let Some((client, model)) = code.member(model) else {
        return false;
    };
    let is_model = scan.known.models.contains(model);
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
    true
}

// ─── Drizzle and Mongoose: tables that the code defines ─────────────────────────────────

/// The table a call defines: `pgTable("orders", ...)` or `model("Order", schema)`.
fn definition(code: Code<'_, '_>, call: At) -> Option<(String, Option<&'static str>)> {
    if code.kind(call) != "call_expression" {
        return None;
    }
    let origin = code.origin(code.child(call, "function")?)?;
    let by = origin.direct.as_ref()?.last().copied()?;
    let system = match origin.specifier {
        "drizzle-orm/pg-core" => Some("Postgres"),
        "drizzle-orm/mysql-core" => Some("MySQL"),
        "drizzle-orm/sqlite-core" => Some("SQLite"),
        "mongoose" => Some("MongoDB"),
        _ => return None,
    };
    let defines = by.ends_with("Table") || (system == Some("MongoDB") && by == "model");
    let name = code.arguments(call).first().copied()?;
    let text = code.texts(name).into_iter().next()?.whole()?;
    defines.then_some((text, system))
}

fn defined(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((table, system)) = definition(code, at) else {
        return false;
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

fn drizzle(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    let table_of = |at: At| match code.program.value(at) {
        Value::Code(call) => definition(code, call),
        _ => None,
    };
    // `Order.find()`: the object is the table.
    if let Some((name, system @ Some("MongoDB"))) = table_of(object) {
        let does = action(&[method], READS, WRITES);
        scan.uses(at, does, What::Store { system, name });
        return true;
    }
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
            let is_drizzle = code
                .origin(client)
                .is_some_and(|o| o.specifier.starts_with("drizzle-orm"));
            if is_drizzle {
                scan.uses(at, LinkKind::Reads, What::Defined(table.to_string()));
            }
            return is_drizzle;
        }
        _ => return false,
    };
    let table = code.arguments(at).first().copied().and_then(table_of);
    let Some((name, system)) = table else {
        // Drizzle with a table the code puts together.
        return false;
    };
    scan.uses(at, link, What::Store { system, name });
    true
}
