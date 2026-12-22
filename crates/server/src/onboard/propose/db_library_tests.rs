//! #1735: an app that keeps its data through a JavaScript database library is asked the database
//! rules, whether or not it holds a SQL file. One small app for each library, found by its package
//! file and by its use in the code, and a twin that only names the library.

use std::collections::BTreeSet;

use super::db_libraries::{all_labels, DOCUMENT_DOMAIN};
use super::*;

const TABLE_RULES: [&str; 5] = [
    "SQL-MONEY-FLOAT-1",
    "SQL-TIMESTAMPTZ-1",
    "SQL-DB-INDEX-1",
    "SQL-FK-CASCADE-FINANCIAL-1",
    "SQL-DB-NPLUSONE-1",
];
const DOCUMENT_RULES: [&str; 2] = ["SQL-MONEY-FLOAT-1", "SQL-PRIVILEGED-WRITE-AUDIT-1"];

/// `(label, package, code that uses it, documents instead of tables)`.
const LIBRARIES: [(&str, &str, &str, bool); 14] = [
    ("Prisma", "@prisma/client", "import { PrismaClient } from '@prisma/client';\nexport const db = new PrismaClient();\n", false),
    ("Drizzle", "drizzle-orm", "import { pgTable, real } from 'drizzle-orm/pg-core';\nexport const items = pgTable('items', { price: real() });\n", false),
    ("TypeORM", "typeorm", "import { Column, Entity } from 'typeorm';\n@Entity()\nexport class Item { @Column('float') price: number; }\n", false),
    ("Sequelize", "sequelize", "const { Sequelize } = require('sequelize');\nmodule.exports = new Sequelize(process.env.DATABASE_URL);\n", false),
    ("Knex", "knex", "const knex = require('knex')({ client: 'pg' });\nmodule.exports = knex;\n", false),
    ("Kysely", "kysely", "import { Kysely } from 'kysely';\nexport const db = new Kysely({ dialect });\n", false),
    ("MikroORM", "@mikro-orm/postgresql", "import { MikroORM } from '@mikro-orm/postgresql';\nexport const orm = await MikroORM.init(config);\n", false),
    ("MikroORM on MongoDB", "@mikro-orm/mongodb", "import { MikroORM } from '@mikro-orm/mongodb';\nexport const orm = await MikroORM.init(config);\n", true),
    ("Mongoose", "mongoose", "import mongoose from 'mongoose';\nexport const Item = mongoose.model('Item', new mongoose.Schema({ price: Number }));\n", true),
    ("MongoDB driver", "mongodb", "import { MongoClient } from 'mongodb';\nexport const client = new MongoClient(process.env.MONGO_URL);\n", true),
    ("node-postgres", "pg", "import { Pool } from 'pg';\nexport const pool = new Pool();\n", false),
    ("Postgres.js", "postgres", "import postgres from 'postgres';\nexport const sql = postgres(process.env.DATABASE_URL);\n", false),
    ("mysql2", "mysql2", "import mysql from 'mysql2/promise';\nexport const pool = mysql.createPool(process.env.DATABASE_URL);\n", false),
    ("better-sqlite3", "better-sqlite3", "import Database from 'better-sqlite3';\nexport const db = new Database('shop.db');\n", false),
];

fn stack(files: &[(&str, &str)]) -> RepoStack {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    detect_stack("acme/shop", &files)
}

fn package_json(section: &str, package: &str) -> String {
    format!(r#"{{"name":"shop","{section}":{{"{package}":"1.0.0"}}}}"#)
}

fn database_labels(s: &RepoStack) -> Vec<&str> {
    s.frameworks
        .iter()
        .map(String::as_str)
        .filter(|f| all_labels().contains(f))
        .collect()
}

async fn checked_by_default(s: &RepoStack) -> BTreeSet<String> {
    propose_corpus_rules(&[(s.repo.clone(), domains_for_stack(s))])
        .await
        .into_iter()
        .filter(|r| r.is_auto_recommended)
        .map(|r| r.id)
        .collect()
}

async fn assert_gets_its_rules(s: &RepoStack, label: &str, documents: bool) {
    assert_eq!(database_labels(s), [label], "{s:?}");
    let rules = checked_by_default(s).await;
    let wanted: &[&str] = if documents {
        &DOCUMENT_RULES
    } else {
        &TABLE_RULES
    };
    for id in wanted {
        assert!(rules.contains(*id), "{label}: {id} is checked by default");
    }
    if documents {
        for id in [
            "SQL-DB-INDEX-1",
            "SQL-FK-CASCADE-FINANCIAL-1",
            "SQL-TIMESTAMPTZ-1",
        ] {
            assert!(!rules.contains(id), "{label}: {id} is about tables");
        }
    }
}

#[tokio::test]
async fn each_library_in_the_package_file_brings_its_rules() {
    for (label, package, _, documents) in LIBRARIES {
        for section in ["dependencies", "optionalDependencies", "peerDependencies"] {
            let s = stack(&[
                ("package.json", &package_json(section, package)),
                ("src/index.ts", "export const ok = true;\n"),
            ]);
            assert_gets_its_rules(&s, label, documents).await;
        }
    }
}

/// A bundled app may list its driver as a development dependency, and a workspace package may
/// lean on the root's. The code that uses the library proves it.
#[tokio::test]
async fn each_library_used_in_the_code_brings_its_rules() {
    for (label, package, code, documents) in LIBRARIES {
        for manifest in [
            package_json("devDependencies", package),
            r#"{"name":"shop"}"#.to_string(),
        ] {
            let s = stack(&[("package.json", &manifest), ("src/db.ts", code)]);
            assert_gets_its_rules(&s, label, documents).await;
        }
    }
}

/// The twin: the library is named and never used by the app.
#[tokio::test]
async fn a_library_that_is_only_named_brings_nothing() {
    for (label, package, code, _) in LIBRARIES {
        let commented: String = code.lines().map(|l| format!("// {l}\n")).collect();
        let s = stack(&[
            // A tool of the developers, a keyword and a script.
            (
                "package.json",
                &format!(
                    r#"{{"name":"shop","keywords":["{package}"],"scripts":{{"seed":"{package} seed"}},"devDependencies":{{"{package}":"1.0.0"}}}}"#
                ),
            ),
            // Only a lock file knows it: another package needs it.
            (
                "package-lock.json",
                &format!(
                    r#"{{"lockfileVersion":3,"packages":{{"node_modules/{package}":{{"version":"1.0.0"}}}},"dependencies":{{"{package}":{{"version":"1.0.0"}}}}}}"#
                ),
            ),
            ("src/notes.ts", &commented),
            (
                "src/text.ts",
                &format!("export const tip = \"npm install {package}\";\n"),
            ),
            // A type is gone when the app runs, and a test database is not the app's.
            (
                "src/types.ts",
                &format!("import type {{ Row }} from '{package}';\nexport type R = Row;\n"),
            ),
            ("tests/db.test.ts", code),
            // A name that only starts the same way.
            (
                "src/other.ts",
                &format!("import x from '{package}-extra';\nexport default x;\n"),
            ),
        ]);
        assert!(database_labels(&s).is_empty(), "{label}: {s:?}");
        let domains = domains_for_stack(&s);
        for group in ["sql", DOCUMENT_DOMAIN] {
            assert!(!domains.iter().any(|d| d == group), "{label}: {domains:?}");
        }
        assert!(
            !checked_by_default(&s).await.contains("SQL-MONEY-FLOAT-1"),
            "{label}"
        );
    }
}

const SCHEMA: &str = "generator client {\n  provider = \"prisma-client\"\n  output   = \"../src/generated/prisma\"\n}\n\ndatasource db {\n  provider = \"postgresql\"\n}\n\nmodel Item {\n  id    Int   @id\n  price Float\n}\n";

/// The smoke test's app: a Prisma schema, no SQL file and no import of the package (Prisma 7
/// generates its client into the app).
#[tokio::test]
async fn a_prisma_schema_alone_brings_the_table_rules() {
    let s = stack(&[
        ("package.json", &package_json("devDependencies", "prisma")),
        ("prisma/schema.prisma", SCHEMA),
        ("src/index.ts", "export const ok = true;\n"),
    ]);
    assert_gets_its_rules(&s, "Prisma", false).await;
}

/// A schema that names MongoDB holds documents, also when the package file names the client. A
/// provider in a comment decides nothing, and a schema with tables beside it brings both.
#[tokio::test]
async fn a_prisma_schema_on_mongodb_brings_the_rules_without_tables() {
    let mongo = SCHEMA.replace("\"postgresql\"", "\"mongodb\"");
    let manifest = package_json("dependencies", "@prisma/client");
    let s = stack(&[
        ("package.json", &manifest),
        ("prisma/schema.prisma", &mongo),
    ]);
    assert_gets_its_rules(&s, "Prisma on MongoDB", true).await;

    let commented = SCHEMA.replace(
        "provider = \"postgresql\"",
        "// provider = \"mongodb\"\n  provider = \"postgresql\"",
    );
    let s = stack(&[
        ("package.json", &manifest),
        ("prisma/schema.prisma", &commented),
    ]);
    assert_gets_its_rules(&s, "Prisma", false).await;

    let s = stack(&[
        ("package.json", &manifest),
        ("apps/a/schema.prisma", &mongo),
        ("apps/b/schema.prisma", SCHEMA),
    ]);
    assert_eq!(database_labels(&s), ["Prisma", "Prisma on MongoDB"]);
}

/// A workspace with several packages: one of them talks to the database.
#[tokio::test]
async fn one_package_of_a_workspace_is_enough() {
    let s = stack(&[
        (
            "package.json",
            r#"{"private":true,"workspaces":["apps/*","packages/*"]}"#,
        ),
        (
            "apps/web/package.json",
            r#"{"dependencies":{"next":"15.0.0"}}"#,
        ),
        (
            "packages/data/package.json",
            &package_json("dependencies", "drizzle-orm"),
        ),
        ("apps/web/app/page.tsx", "export default () => null;\n"),
    ]);
    assert_gets_its_rules(&s, "Drizzle", false).await;
}

/// Deno names the package in the import itself.
#[test]
fn a_deno_import_counts() {
    for (code, label) in [
        ("import { Pool } from 'npm:pg@8';\n", "node-postgres"),
        (
            "import { PrismaClient } from 'npm:@prisma/client@7';\n",
            "Prisma",
        ),
    ] {
        let s = stack(&[("supabase/functions/sync/index.ts", code)]);
        assert_eq!(database_labels(&s), [label], "{code}");
    }
}

#[tokio::test]
async fn an_app_without_a_database_gets_no_database_rule() {
    let s = stack(&[
        (
            "package.json",
            r#"{"dependencies":{"next":"15.0.0","zod":"3.0.0"}}"#,
        ),
        ("app/page.tsx", "export default () => null;\n"),
    ]);
    assert!(database_labels(&s).is_empty());
    let rules = checked_by_default(&s).await;
    for id in TABLE_RULES.iter().chain(&DOCUMENT_RULES) {
        assert!(!rules.contains(*id), "{id}");
    }
}

/// Coverage names a database library that has no rules, like every other stack without a group of
/// its own.
#[test]
fn a_database_library_without_rules_is_named() {
    let s = stack(&[(
        "package.json",
        &package_json("dependencies", "neo4j-driver"),
    )]);
    assert_eq!(
        general_rules_only_lines(&s),
        ["Neo4j driver: read under the general rules only; no rules written for Neo4j driver yet."]
    );
    for (label, package, _, _) in LIBRARIES {
        let s = stack(&[("package.json", &package_json("dependencies", package))]);
        assert!(general_rules_only_lines(&s).is_empty(), "{label}");
    }
}

/// Every label has a row, so no library is detected and then forgotten.
#[test]
fn every_library_has_a_row_and_a_case() {
    for label in all_labels() {
        assert!(
            FRAMEWORK_DOMAINS.iter().any(|(f, _)| *f == label),
            "{label}"
        );
        assert!(
            LIBRARIES.iter().any(|(l, ..)| *l == label)
                || ["Prisma on MongoDB", "Neo4j driver"].contains(&label),
            "{label}"
        );
    }
}

/// A project saved before keeps its choices. The operator is told which rules are offered now.
#[tokio::test]
async fn a_saved_project_is_told_which_rules_are_newly_offered() {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let app = stack(&[
        (
            "package.json",
            &package_json("dependencies", "@prisma/client"),
        ),
        ("src/index.ts", "export const ok = true;\n"),
    ]);
    let saved: BTreeSet<String> = ["SQL-DB-INDEX-1".to_string()].into();
    let note = newly_offered_database_rules(&app, &saved, &library).expect("a note");
    assert!(
        note.contains("acme/shop") && note.contains("Prisma"),
        "{note}"
    );
    assert!(note.contains("SQL-MONEY-FLOAT-1"), "{note}");
    assert!(!note.contains("SQL-DB-INDEX-1"), "already chosen: {note}");
    assert!(note.contains("Its saved choices are unchanged"), "{note}");

    // Everything chosen, no library or rules that were offered before: nothing to say.
    let all = checked_by_default(&app).await;
    assert_eq!(newly_offered_database_rules(&app, &all, &library), None);
    let plain = stack(&[("src/index.ts", "export const ok = true;\n")]);
    assert_eq!(newly_offered_database_rules(&plain, &saved, &library), None);
    let with_sql = stack(&[
        (
            "package.json",
            &package_json("dependencies", "@prisma/client"),
        ),
        ("db/schema.sql", "create table t (id int);\n"),
    ]);
    assert_eq!(
        newly_offered_database_rules(&with_sql, &saved, &library),
        None
    );
}

/// The same line through a whole inspection (deterministic checks only, so no model is called): a
/// project whose saved selection predates the detection, over an app with a Prisma schema.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_of_a_saved_project_names_the_newly_offered_rules() {
    // No download of the dependency audit tool.
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let dir = tempfile::tempdir().expect("a temp dir");
    for (path, text) in [
        (
            "package.json",
            package_json("dependencies", "@prisma/client"),
        ),
        ("prisma/schema.prisma", SCHEMA.to_string()),
    ] {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(path, text).expect("the file");
    }
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let saved = crate::onboard::SelectedRule {
        id: "SQL-DB-INDEX-1".to_string(),
        directive: "Index every foreign key.".to_string(),
        repos: vec!["acme/shop".to_string()],
    };
    let (report, _) = crate::onboard::audit_repos(
        &crate::credentials::MemoryCredentialStore::new(),
        &[("acme/shop".to_string(), dir.path().to_path_buf())],
        std::slice::from_ref(&saved),
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false, // no AI review
        true,
        None,
        crate::llm::BackendResolution::Api,
        Some(&library),
        &std::collections::HashMap::new(),
    )
    .await;
    let message = report.message.unwrap_or_default();
    assert!(
        message.contains("acme/shop: this app uses Prisma")
            && message.contains("SQL-MONEY-FLOAT-1")
            && message.contains("Its saved choices are unchanged"),
        "{message}"
    );
}
