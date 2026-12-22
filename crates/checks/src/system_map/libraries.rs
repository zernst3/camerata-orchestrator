//! What an app names in a way that no reader here follows: tables that a library makes from code,
//! timers and queues in code, file stores behind a library and schedules of other platforms. Each is
//! said with its kind and place, so an app built like that never looks like an app without them.
//!
//! Add a row to [`LIBRARIES`], [`SETTINGS`] or [`SIGNS`] for one more. Take the row out when a
//! reader for it is there.

use std::collections::BTreeSet;

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartKind, ServiceId};

use super::build::{Builder, Gap};
use super::code_text::CodeText;
use super::screens::{FRAMEWORKS, SERVERS_READ};
use super::services::Services;
use crate::extract::{Import, SourceLang};
use crate::model_calls::{normalize_specifier, skipped};

/// The libraries for JavaScript and TypeScript that `links/` follows. One is only said to be not read
/// when no part of its kind came out of the service that names it.
const FOLLOWED: &[&str] = &[
    "Amazon S3",
    "BullMQ",
    "Croner",
    "Drizzle",
    "Firestore",
    "Inngest",
    "MongoDB",
    "Mongoose",
    "MySQL",
    "Postgres",
    "Prisma",
    "Redis",
    "SQLite",
    "Supabase",
    "Supabase Storage",
    "Trigger.dev",
    "cron",
    "node-cron",
    "node-schedule",
];

/// A library that names parts in code.
struct Library {
    name: &'static str,
    kind: PartKind,
    /// Packages of npm as they are imported.
    js: &'static [&'static str],
    /// Packages of PyPI, in lower case.
    pip: &'static [&'static str],
    /// The modules that these give.
    python: &'static [&'static str],
    /// It uses tables that something else makes, so it is only said when no file names one.
    client: bool,
}

macro_rules! libraries {
    ($( $kind:ident $name:literal: js $js:expr, pip $pip:expr, python $python:expr $(, $client:ident)?; )+) => {
        &[ $( Library {
            name: $name,
            kind: PartKind::$kind,
            js: &$js,
            pip: &$pip,
            python: &$python,
            client: libraries!(@ $($client)?),
        }, )+ ]
    };
    (@ client) => { true };
    (@) => { false };
}

#[rustfmt::skip]
const LIBRARIES: &[Library] = libraries! {
    // Tables and collections that code defines.
    Store "Django": js [], pip ["django"], python ["django.db"];
    Store "SQLAlchemy": js [], pip ["sqlalchemy", "flask-sqlalchemy"], python ["sqlalchemy", "flask_sqlalchemy"];
    Store "SQLModel": js [], pip ["sqlmodel"], python ["sqlmodel"];
    Store "Peewee": js [], pip ["peewee"], python ["peewee"];
    Store "Tortoise ORM": js [], pip ["tortoise-orm"], python ["tortoise"];
    Store "Pony ORM": js [], pip ["pony"], python ["pony"];
    Store "MongoEngine": js [], pip ["mongoengine"], python ["mongoengine"];
    Store "Beanie": js [], pip ["beanie"], python ["beanie"];
    Store "PynamoDB": js [], pip ["pynamodb"], python ["pynamodb"];
    Store "Drizzle": js ["drizzle-orm"], pip [], python [];
    Store "Mongoose": js ["mongoose", "@typegoose/typegoose"], pip [], python [];
    Store "TypeORM": js ["typeorm"], pip [], python [];
    Store "Sequelize": js ["sequelize", "sequelize-typescript"], pip [], python [];
    Store "MikroORM": js ["@mikro-orm/core"], pip [], python [];
    Store "Objection.js": js ["objection"], pip [], python [];
    Store "Knex": js ["knex"], pip [], python [];
    Store "Kysely": js ["kysely"], pip [], python [];
    Store "Convex": js ["convex"], pip [], python [];
    Store "MongoDB": js ["mongodb"], pip ["pymongo", "motor"], python ["pymongo", "motor"];
    Store "Firestore": js ["firebase", "firebase-admin", "@react-native-firebase/firestore", "@google-cloud/firestore"], pip ["firebase-admin", "google-cloud-firestore"], python ["firebase_admin", "google.cloud.firestore"];
    Store "Redis": js ["ioredis", "redis", "@upstash/redis", "@vercel/kv"], pip ["redis", "upstash-redis"], python ["redis", "upstash_redis"];
    Store "DynamoDB": js ["@aws-sdk/client-dynamodb", "@aws-sdk/lib-dynamodb"], pip [], python [];
    Store "Elasticsearch": js ["@elastic/elasticsearch"], pip ["elasticsearch"], python ["elasticsearch"];
    Store "BigQuery": js ["@google-cloud/bigquery"], pip ["google-cloud-bigquery"], python ["google.cloud.bigquery"];
    Store "Cassandra": js ["cassandra-driver"], pip ["cassandra-driver"], python ["cassandra"];
    Store "Neo4j": js ["neo4j-driver"], pip ["neo4j"], python ["neo4j"];
    // Clients of a database whose tables stand in SQL or in a schema.
    Store "Prisma": js ["@prisma/client", "prisma"], pip ["prisma"], python ["prisma"], client;
    Store "Supabase": js ["@supabase/supabase-js", "@supabase/ssr"], pip ["supabase"], python ["supabase"], client;
    Store "Postgres": js ["pg", "postgres", "pg-promise", "slonik", "@neondatabase/serverless", "@vercel/postgres"], pip ["psycopg", "psycopg2", "psycopg2-binary", "asyncpg"], python ["psycopg", "psycopg2", "asyncpg"], client;
    Store "MySQL": js ["mysql", "mysql2", "@planetscale/database"], pip ["pymysql", "mysqlclient", "mysql-connector-python", "aiomysql"], python ["pymysql", "MySQLdb", "mysql.connector", "aiomysql"], client;
    Store "SQLite": js ["sqlite3", "better-sqlite3", "@libsql/client"], pip ["aiosqlite"], python ["sqlite3", "aiosqlite"], client;
    Store "SQL Server": js ["mssql", "tedious"], pip ["pymssql", "pyodbc"], python ["pymssql", "pyodbc"], client;
    // File stores.
    Bucket "Amazon S3": js ["@aws-sdk/client-s3"], pip [], python [];
    Bucket "Google Cloud Storage": js ["@google-cloud/storage"], pip ["google-cloud-storage"], python ["google.cloud.storage"];
    Bucket "Azure Blob Storage": js ["@azure/storage-blob"], pip ["azure-storage-blob"], python ["azure.storage.blob"];
    Bucket "Firebase Storage": js ["firebase/storage", "firebase-admin/storage", "@react-native-firebase/storage"], pip [], python ["firebase_admin.storage"];
    Bucket "Vercel Blob": js ["@vercel/blob"], pip [], python [];
    Bucket "MinIO": js ["minio"], pip ["minio"], python ["minio"];
    Bucket "django-storages": js [], pip ["django-storages"], python ["storages"];
    // Timers, queues and workers.
    Job "node-cron": js ["node-cron"], pip [], python [];
    Job "cron": js ["cron"], pip [], python [];
    Job "Croner": js ["croner"], pip [], python [];
    Job "node-schedule": js ["node-schedule"], pip [], python [];
    Job "toad-scheduler": js ["toad-scheduler"], pip [], python [];
    Job "NestJS schedule": js ["@nestjs/schedule"], pip [], python [];
    Job "BullMQ": js ["bullmq", "bull", "@nestjs/bullmq", "@nestjs/bull"], pip [], python [];
    Job "Bree": js ["bree"], pip [], python [];
    Job "Agenda": js ["agenda", "@hokify/agenda"], pip [], python [];
    Job "pg-boss": js ["pg-boss"], pip [], python [];
    Job "Graphile Worker": js ["graphile-worker"], pip [], python [];
    Job "Inngest": js ["inngest"], pip ["inngest"], python ["inngest"];
    Job "Trigger.dev": js ["@trigger.dev/sdk"], pip [], python [];
    Job "Firebase Functions": js ["firebase-functions"], pip ["firebase-functions"], python ["firebase_functions"];
    Job "Celery": js [], pip ["celery", "django-celery-beat"], python ["celery"];
    Job "APScheduler": js [], pip ["apscheduler"], python ["apscheduler"];
    Job "RQ": js [], pip ["rq", "rq-scheduler", "django-rq"], python ["rq", "rq_scheduler", "django_rq"];
    Job "Dramatiq": js [], pip ["dramatiq"], python ["dramatiq"];
    Job "Huey": js [], pip ["huey"], python ["huey"];
    Job "arq": js [], pip ["arq"], python ["arq"];
    Job "schedule": js [], pip ["schedule"], python ["schedule"];
    Job "django-crontab": js [], pip ["django-crontab"], python [];
    Job "Django Q": js [], pip ["django-q", "django-q2"], python ["django_q"];
    Job "Temporal": js ["@temporalio/worker"], pip ["temporalio"], python ["temporalio"];
};

/// Settings that name parts and are not read: how the file ends, the sign in it, whose it is.
const SETTINGS: &[(&[&str], &str, &str, PartKind)] = &[
    (&["netlify.toml"], "schedule", "Netlify", PartKind::Job),
    (
        &["render.yaml", "render.yml"],
        "type: cron",
        "Render",
        PartKind::Job,
    ),
    (
        &["railway.json", "railway.toml"],
        "cronSchedule",
        "Railway",
        PartKind::Job,
    ),
    (
        &["serverless.yml", "serverless.yaml"],
        "schedule",
        "Serverless Framework",
        PartKind::Job,
    ),
    (&["/cron.yaml"], "schedule", "App Engine", PartKind::Job),
    (&["/crontab", ".cron"], "*", "crontab", PartKind::Job),
    (
        &[".yaml", ".yml"],
        "kind: CronJob",
        "Kubernetes",
        PartKind::Job,
    ),
    (
        &[".yaml", ".yml"],
        "Type: Schedule",
        "AWS SAM",
        PartKind::Job,
    ),
    (&[".tf"], "schedule_expression", "Terraform", PartKind::Job),
    (
        &[".tf"],
        "google_cloud_scheduler_job",
        "Terraform",
        PartKind::Job,
    ),
    (&[".tf"], "\"aws_s3_bucket\"", "Terraform", PartKind::Bucket),
    (
        &[".tf"],
        "\"google_storage_bucket\"",
        "Terraform",
        PartKind::Bucket,
    ),
    (
        &[".tf"],
        "\"aws_dynamodb_table\"",
        "Terraform",
        PartKind::Store,
    ),
    (
        &[".yaml", ".yml", ".json"],
        "createTable:",
        "Liquibase",
        PartKind::Store,
    ),
    (&[".xml"], "<createTable", "Liquibase", PartKind::Store),
    (&[".pgsql", ".psql", ".ddl"], "", "SQL", PartKind::Store),
];

/// Signs in the code itself: the text, whether it stands in a string, what it tells of.
const SIGNS: &[(&str, bool, &str, PartKind)] = &[
    (".storage", false, "Supabase Storage", PartKind::Bucket),
    ("create table ", true, "SQL in the code", PartKind::Store),
    ("dynamodb", true, "DynamoDB", PartKind::Store),
    ("s3", true, "Amazon S3", PartKind::Bucket),
];

/// The libraries that a package file names, each with the service of that file: an import of one in
/// the same service, or below a package file that all share, adds nothing.
pub(super) struct Named {
    by: BTreeSet<(&'static str, Option<ServiceId>)>,
    /// The frameworks of [`FRAMEWORKS`], by their package.
    frameworks: BTreeSet<&'static str>,
    root: Option<ServiceId>,
}

impl Named {
    fn has(&self, name: &'static str, path: &str, services: &Services) -> bool {
        [None, self.root.clone(), services.of(path)]
            .into_iter()
            .any(|service| self.by.contains(&(name, service)))
    }
}

/// Say what the package files and the settings name. The tables of the schemas and of the SQL are
/// in the map already.
pub(super) fn read(files: &[(String, String)], services: &Services, map: &mut Builder) -> Named {
    let mut named = Named {
        by: BTreeSet::new(),
        frameworks: BTreeSet::new(),
        root: services.of("package.json"),
    };
    for manifest in services.manifests() {
        let mut said: Vec<(&str, &PartKind)> = Vec::new();
        let frameworks = FRAMEWORKS.iter().map(|(package, _, _)| *package);
        named
            .frameworks
            .extend(frameworks.filter(|p| manifest.has(p)));
        for library in LIBRARIES {
            let packages = if manifest.python {
                library.pip
            } else {
                library.js
            };
            let Some(line) = packages.iter().find_map(|p| manifest.depends_on.get(*p)) else {
                continue;
            };
            named.by.insert((library.name, services.of(&manifest.path)));
            let read = library.client && map.has_tables_for(&manifest.path, services);
            if read || said.contains(&(library.name, &library.kind)) {
                continue;
            }
            said.push((library.name, &library.kind));
            let at = CodeSpot::new(&manifest.path, *line);
            let library = (library.name, &library.kind);
            say_or_keep(library, manifest.python, at, services, map);
        }
    }
    for (path, text) in files {
        if !skipped(path) {
            settings(path, text, services, map);
        }
    }
    named
}

/// Say the libraries of [`FOLLOWED`] and of [`SERVERS_READ`] that gave no part.
pub(super) fn rest(services: &Services, map: &mut Builder) {
    let kinds = map.kinds();
    for (name, kind, at) in std::mem::take(&mut map.followed) {
        let service = services.of(&at.path);
        // A package file that several services share is used by any of them.
        let is_there = match service {
            Some(_) => kinds.contains(&(kind.clone(), service)),
            None => kinds.iter().any(|(k, _)| *k == kind),
        };
        if !is_there {
            say(name, &kind, at, services, map);
        }
    }
}

/// Say a library now, or keep it for [`rest`] when `links/` follows it.
fn say_or_keep(
    (name, kind): (&'static str, &PartKind),
    python: bool,
    at: CodeSpot,
    services: &Services,
    map: &mut Builder,
) {
    let is_server = *kind == PartKind::Endpoint && SERVERS_READ.contains(&name);
    if !python && (FOLLOWED.contains(&name) || is_server) {
        map.followed.push((name, kind.clone(), at));
    } else {
        say(name, kind, at, services, map);
    }
}

fn say(name: &str, kind: &PartKind, at: CodeSpot, services: &Services, map: &mut Builder) {
    map.gap(Gap {
        service: services.of(&at.path),
        part_kind: Some(kind.clone()),
        subject: Some(name.into()),
        at: Some(at),
        ..Gap::new(NotDeterminedReason::FrameworkNotRead)
    });
}

fn settings(path: &str, text: &str, services: &Services, map: &mut Builder) {
    let padded = format!("/{path}");
    for (ends, sign, name, kind) in SETTINGS {
        if !ends.iter().any(|end| padded.ends_with(end)) {
            continue;
        }
        let is_comment = |line: &str| line.trim_start().starts_with(['#', '/']);
        // `kind: "CronJob"` and `"createTable": {` say the same as without the quotes.
        let has = |line: &str| {
            line.contains(sign) || {
                let bare = line.replace(['"', '\''], "");
                bare.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .contains(sign)
            }
        };
        let found = text.lines().position(|line| !is_comment(line) && has(line));
        if let Some(line) = found {
            let line = u32::try_from(line + 1).unwrap_or(u32::MAX);
            say(name, kind, CodeSpot::new(path, line), services, map);
        }
    }
}

/// Say what one code file names by an import that no package file has, and by the signs in it.
pub(super) fn code(
    (path, lang): (&str, SourceLang),
    imports: &[Import],
    text: &CodeText,
    named: &Named,
    services: &Services,
    map: &mut Builder,
) {
    let python = lang == SourceLang::Python;
    let mut said: BTreeSet<(&str, &str)> = BTreeSet::new();
    for import in imports.iter().filter(|i| !i.type_only) {
        let line = u32::try_from(import.line).unwrap_or(u32::MAX).max(1);
        let mut found: Vec<(&'static str, &PartKind)> = Vec::new();
        for library in LIBRARIES {
            let takes = if python {
                library.python.iter().any(|m| takes_module(import, m))
            } else {
                library.js.iter().any(|p| is_package(&import.specifier, p))
            };
            let left_out = |map: &Builder| {
                named.has(library.name, path, services)
                    || (library.client && map.has_tables_for(path, services))
            };
            if takes && !left_out(map) {
                found.push((library.name, &library.kind));
            }
        }
        for (package, name, kind) in FRAMEWORKS {
            let takes = if python {
                takes_module(import, package)
            } else {
                is_package(&import.specifier, package)
            };
            if takes && !named.frameworks.contains(package) {
                found.push((name, kind));
            }
        }
        for (name, kind) in found {
            if said.insert((name, kind.as_str())) {
                let at = CodeSpot::new(path, line);
                say_or_keep((name, kind), python, at, services, map);
            }
        }
    }
    for (sign, quoted, name, kind) in SIGNS {
        for at in text.find(sign, *quoted) {
            let end = at + sign.chars().count();
            let name = match *sign {
                ".storage" => match storage(text, end) {
                    Some(name) => name,
                    None => continue,
                },
                // A name of its own and no part of a longer text.
                "dynamodb" | "s3" => {
                    let is_quote = |c: Option<&char>| matches!(c, Some('"' | '\''));
                    let before = at.checked_sub(1).and_then(|i| text.chars.get(i));
                    if !python || !is_quote(before) || !is_quote(text.chars.get(end)) {
                        continue;
                    }
                    name
                }
                _ => name,
            };
            if !named.has(name, path, services) {
                let at = CodeSpot::new(path, text.line(at));
                say_or_keep((name, kind), python, at, services, map);
            }
        }
    }
}

/// Whose files `.storage` leads to: `supabase.storage.from("files")` or `admin.storage().bucket()`.
fn storage(text: &CodeText, end: usize) -> Option<&'static str> {
    let word = |from: usize| -> String {
        let rest = text.chars[from.min(text.chars.len())..].iter();
        rest.take_while(|c| c.is_alphanumeric() || **c == '_')
            .collect()
    };
    let next = text.next(end);
    match text.chars.get(next)? {
        '(' => {
            let after = text.next(next + 1);
            let is_call = text.chars.get(after) == Some(&')');
            is_call.then_some("Firebase Storage")
        }
        '.' => {
            let method = word(text.next(next + 1));
            let is_storage = matches!(
                method.as_str(),
                "from" | "from_" | "createBucket" | "create_bucket" | "getBucket" | "get_bucket"
            );
            is_storage.then_some("Supabase Storage")
        }
        _ => None,
    }
}

fn is_package(specifier: &str, package: &str) -> bool {
    let rest = normalize_specifier(specifier);
    rest.strip_prefix(package)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether a Python import takes `module`: `import a.b`, `from a.b import c` or `from a import b`.
pub(super) fn takes_module(import: &Import, module: &str) -> bool {
    let is = |taken: &str| {
        taken
            .strip_prefix(module)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    let name = import.names.first();
    is(&import.specifier) || name.is_some_and(|n| is(&format!("{}.{n}", import.specifier)))
}
