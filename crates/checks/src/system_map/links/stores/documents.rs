//! Collections, caches and files: MongoDB, Mongoose, Firestore, Redis and S3.

use super::*;

/// Every package that is read here.
pub(super) const PACKAGES: &[&str] = &[
    "mongodb",
    "mongoose",
    "firebase",
    "firebase-admin",
    "@google-cloud/firestore",
    "ioredis",
    "redis",
    "@upstash/redis",
    "@vercel/kv",
    S3,
];
/// Methods of a library itself that only look like a query: `mongoose.set("strictQuery", true)`.
const SETS_UP: &[&str] = &["get", "set", "add", "stream", "watch"];
const REDIS: &[&str] = &["ioredis", "redis", "@upstash/redis", "@vercel/kv"];

// ─── Collections ────────────────────────────────────────────────────────────────────────

fn system_of(origin: &Origin<'_>) -> Option<&'static str> {
    let is = |package: &str| {
        origin
            .specifier
            .strip_prefix(package)
            .is_some_and(|r| r.is_empty() || r.starts_with('/'))
    };
    if is("mongodb") || is("mongoose") {
        Some("MongoDB")
    } else if is("firebase") || is("firebase-admin") || is("@google-cloud/firestore") {
        Some("Firestore")
    } else {
        None
    }
}

pub(super) fn collection(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some(function) = code.child(at, "function") else {
        return false;
    };
    let Some(origin) = code.origin(function) else {
        return false;
    };
    let Some(system) = system_of(&origin) else {
        return false;
    };
    if system == "Firestore" {
        scan.out.companies.insert("Firebase");
    }
    let arguments = code.arguments(at);
    let direct = origin.direct.as_ref().and_then(|p| p.last().copied());
    if origin.specifier == "firebase/firestore" {
        // `collection(db, "orders")` and `doc(db, "orders", id)`; everything else of the package
        // works on what these two give.
        let is_doc = direct == Some("doc");
        if !is_doc && !matches!(direct, Some("collection" | "collectionGroup")) {
            return true;
        }
        if arguments.len() < 2 {
            return true;
        }
        let mut segments: Vec<String> = Vec::new();
        for argument in &arguments[1..] {
            let text = code.texts(*argument).into_iter().next();
            let text = text.map_or(HOLE.to_string(), |t| t.text().to_string());
            segments.extend(
                text.split('/')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            );
            if text.is_empty() {
                segments.push(HOLE.to_string());
            }
        }
        // The first argument may be a document, whose own call names what lies above it.
        let last = segments.len().checked_sub(if is_doc { 2 } else { 1 });
        let name = last.and_then(|i| segments.get(i)).cloned();
        let Some(name) = name.filter(|n| !n.contains(HOLE)) else {
            let from_collection = is_doc && segments.len() < 2;
            if !from_collection {
                let reason = NotDeterminedReason::NameBuiltAtRunTime;
                scan.not_shown(at, None, reason, PartKind::Store, None);
            }
            return true;
        };
        // Each function that gets it stands alone: one may read and the next one write.
        let chains: Vec<Vec<&str>> = modular(code, at).into_iter().map(|n| vec![n]).collect();
        for does in actions(&chains, READS, WRITES) {
            let (system, name) = (Some(system), name.clone());
            scan.uses(at, does, What::Store { system, name });
        }
        return true;
    }
    if code.method(at).map(|(_, name)| name) != Some("collection") {
        // `.get()` and the others were read with the collection they follow.
        if system != "MongoDB" || in_collection(code, at) {
            return in_collection(code, at);
        }
        // A query on something of the library that names no collection here.
        let name = code.method(at).map_or("", |(_, name)| name);
        let is_answer = code
            .method(at)
            .is_some_and(|(object, _)| code.kind(code.bare(object)) == "call_expression");
        if !is_answer
            && (READS.contains(&name) || WRITES.contains(&name))
            && !SETS_UP.contains(&name)
        {
            let reason = NotDeterminedReason::ActionNotShown;
            scan.not_shown(
                at,
                action(&[name], READS, WRITES),
                reason,
                PartKind::Store,
                None,
            );
        }
        return true;
    }
    let after = followed(code, at);
    if after.iter().any(|c| c.contains(&"collection")) {
        return true;
    }
    if let Some(name) = arguments.first().copied() {
        let does = actions(&after, READS, WRITES);
        let make = |name| What::Store {
            system: Some(system),
            name,
        };
        named(scan, at, &does, name, true, make, &PartKind::Store);
    }
    true
}

fn in_collection(code: Code<'_, '_>, at: At) -> bool {
    let mut one = at;
    for _ in 0..24 {
        let Some((object, _)) = code.method(one) else {
            return false;
        };
        one = code.bare(object);
        if code
            .method(one)
            .is_some_and(|(_, name)| name == "collection")
        {
            return true;
        }
    }
    false
}

/// The functions that get what `at` gives: `getDocs(query(collection(...)))`.
fn modular<'s>(code: Code<'_, 's>, at: At) -> Vec<&'s str> {
    let mut out = Vec::new();
    let mut open = code.carried(at);
    let mut steps = 0;
    while let (Some(one), true) = (open.pop(), steps < 200) {
        steps += 1;
        let arguments = code.around(one).filter(|a| code.kind(*a) == "arguments");
        let Some(call) = arguments.and_then(|a| code.around(a)) else {
            continue;
        };
        let Some(function) = code.child(call, "function") else {
            continue;
        };
        let name = code.text(function);
        if matches!(name, "query" | "doc" | "withConverter") {
            open.extend(code.carried(call));
        } else {
            out.push(name);
        }
    }
    out
}

// ─── Redis and S3 ───────────────────────────────────────────────────────────────────────

pub(super) fn redis(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    const GETS: &[&str] = &[
        "exists",
        "get",
        "hexists",
        "hget",
        "hgetall",
        "hkeys",
        "hmget",
        "keys",
        "lindex",
        "llen",
        "lrange",
        "mget",
        "scan",
        "scard",
        "sismember",
        "smembers",
        "ttl",
        "type",
        "zcard",
        "zrange",
        "zrank",
        "zscore",
    ];
    const SETS: &[&str] = &[
        "append",
        "decr",
        "decrby",
        "del",
        "eval",
        "expire",
        "flushall",
        "flushdb",
        "getdel",
        "getset",
        "hdel",
        "hincrby",
        "hmset",
        "hset",
        "incr",
        "incrby",
        "lpop",
        "lpush",
        "ltrim",
        "mset",
        "pexpire",
        "rpop",
        "rpush",
        "sadd",
        "set",
        "setex",
        "setnx",
        "spop",
        "srem",
        "unlink",
        "zadd",
        "zincrby",
        "zrem",
        "zremrangebyscore",
    ];
    let code = scan.code;
    let Some((object, method)) = code.method(at) else {
        return false;
    };
    let Some(origin) = code.origin(object) else {
        return false;
    };
    if !REDIS.contains(&origin.specifier) {
        return false;
    }
    if let Some(company) = outside::by_js_package(origin.specifier) {
        scan.out.companies.insert(company);
    }
    let method = method.to_lowercase();
    if let Some(does) = action(&[method.as_str()], GETS, SETS) {
        let what = What::Store {
            system: Some("Redis"),
            name: "Redis".to_string(),
        };
        scan.uses(at, does, what);
    }
    true
}

const S3: &str = "@aws-sdk/client-s3";

/// Whether the call `at` is given a command for a bucket.
pub(in crate::system_map::links) fn sends_command(code: Code<'_, '_>, at: At) -> bool {
    code.arguments(at).into_iter().any(|argument| {
        let Value::Code(made) = code.program.value(argument) else {
            return false;
        };
        let class = code.child(made, "constructor").and_then(|c| code.origin(c));
        class.is_some_and(|c| c.specifier == S3)
    })
}

/// `new PutObjectCommand({ Bucket: "files" })`
pub(in crate::system_map::links) fn command(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let class = code.child(at, "constructor").and_then(|c| code.origin(c));
    let Some(Origin {
        specifier: S3,
        direct: Some(path),
    }) = class
    else {
        return;
    };
    let Some(name) = path.last().and_then(|n| n.strip_suffix("Command")) else {
        return;
    };
    scan.out.companies.insert("Amazon Web Services");
    let is = |starts: &[&str]| starts.iter().any(|s| name.starts_with(s));
    let does = if is(&["Get", "Head", "List"]) {
        LinkKind::Reads
    } else {
        LinkKind::Writes
    };
    let settings = code.arguments(at).first().copied();
    let bucket = settings.and_then(|s| code.field(s, "Bucket"));
    if bucket.is_none() && !name.starts_with("ListBuckets") {
        let reason = NotDeterminedReason::NameBuiltAtRunTime;
        scan.not_shown(at, does.clone(), reason, PartKind::Bucket, None);
    }
    if let Some(bucket) = bucket {
        let make = |name| What::Bucket {
            system: "Amazon S3",
            name,
        };
        named(
            scan,
            at,
            &[Some(does)],
            bucket,
            true,
            make,
            &PartKind::Bucket,
        );
    }
}
