//! Which tables, collections, caches and buckets a call reads and writes: Supabase, Prisma,
//! Drizzle, Mongoose, MongoDB, Firestore, Redis, S3 and SQL in the code.

mod behind;
mod documents;
mod models;
mod queries;

use camerata_api_types::system_map::{LinkKind, NotDeterminedReason, PartKind};

use super::code::{Code, Origin, Shown, HOLE};
use super::scan::{Scan, What};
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

/// Whether a package reaches a store or a service of the tables here.
pub(super) fn reaches(specifier: &str) -> bool {
    let is = |p: &str| {
        let rest = specifier.strip_prefix(p);
        rest.is_some_and(|r| r.is_empty() || r.starts_with('/'))
    };
    outside::by_js_package(specifier).is_some()
        || not_read(specifier).is_some()
        || queries::RUNS_SQL.iter().any(|p| is(p))
        || documents::PACKAGES.iter().any(|p| is(p))
        || specifier.to_lowercase().contains("prisma")
}

/// What one chain of calls after a table does. A write that gives the row back is a write.
fn action(names: &[&str], reads: &[&str], writes: &[&str]) -> Option<LinkKind> {
    if names.iter().any(|n| writes.contains(n)) {
        Some(LinkKind::Writes)
    } else if names.iter().any(|n| reads.contains(n)) {
        Some(LinkKind::Reads)
    } else {
        None
    }
}

/// Everything that is done with a table: a name it is given to may read it in one place and write
/// it in another. One `None` when none of it is shown.
fn actions(chains: &[Vec<&str>], reads: &[&str], writes: &[&str]) -> Vec<Option<LinkKind>> {
    let shown = chains.iter().filter_map(|c| action(c, reads, writes));
    let mut out: Vec<Option<LinkKind>> = shown.map(Some).collect();
    // `const c = db.collection("orders")` that is used in a way no table here knows.
    let is_raw = chains.first().is_none_or(Vec::is_empty);
    let is_open = |c: &Vec<&str>| !c.is_empty() && action(c, reads, writes).is_none();
    if out.is_empty() || (is_raw && chains.iter().any(is_open)) {
        out.push(None);
    }
    out.sort();
    out.dedup();
    out
}

/// Whether `at` is a call to a store.
pub(super) fn call(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    models::defined(scan, at)
        || queries::sql(scan, at)
        || supabase(scan, at)
        || models::mongoose(scan, at)
        || models::drizzle(scan, at)
        || queries::builder(scan, at)
        || models::prisma(scan, at)
        || documents::collection(scan, at)
        || documents::redis(scan, at)
        || models::document(scan, at)
}

/// The names of the calls that follow `call`, and those of each place a name it is given to is used.
fn followed<'s>(code: Code<'_, 's>, call: At) -> Vec<Vec<&'s str>> {
    let names = |at| code.chain(at).into_iter().map(|step| step.name).collect();
    code.carried(call).into_iter().map(names).collect()
}

/// A store whose name is the text at `name`.
fn named(
    scan: &mut Scan<'_, '_, '_>,
    at: At,
    links: &[Option<LinkKind>],
    name: At,
    sure: bool,
    make: impl Fn(String) -> What,
    kind: &PartKind,
) {
    for shown in scan.code.texts(name) {
        let name = shown.whole();
        for link in links {
            match &name {
                Some(text) => scan.uses_if(at, link.clone(), make(text.clone()), sure),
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
    let does = actions(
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
        let is_sign = method == "from" && does != [None] && scan.known.has_supabase;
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
        let does = actions(&after, BUCKET_READS, BUCKET_WRITES);
        let make = |name| What::Bucket {
            system: SUPABASE,
            name,
        };
        named(scan, at, &does, name, is_supabase, make, &PartKind::Bucket);
        return true;
    }
    let make = |name| What::Store {
        system: Some(SUPABASE),
        name,
    };
    named(scan, at, &does, name, is_supabase, make, &PartKind::Store);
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
