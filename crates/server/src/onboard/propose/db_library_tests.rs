//! #1735: an app that keeps its data through a JavaScript database library is asked the database
//! rules, whether or not it holds a SQL file. One small app for each library, found by its package
//! file and by its use in the code, and a twin that only names the library.

use std::collections::BTreeSet;

use super::db_libraries::{all_labels, DOCUMENT_DOMAIN};
use super::*;

/// The rules that only make sense for a database with tables.
const ONLY_FOR_TABLES: [&str; 4] = [
    "SQL-TIMESTAMPTZ-1",
    "SQL-DB-INDEX-1",
    "SQL-FK-CASCADE-FINANCIAL-1",
    "SQL-ENUM-TEXT-CONSTRAINT-1",
];
/// The rules for every database, with or without tables. The first two reach every app with an
/// API, so only the third shows that the database was seen.
const FOR_EVERY_DATABASE: [&str; 3] = [
    "ARCH-EXACT-DECIMALS-1",
    "SQL-DB-NPLUSONE-1",
    "SQL-PRIVILEGED-WRITE-AUDIT-1",
];

/// `(label, package, code that uses it, documents instead of tables)`.
const LIBRARIES: &[(&str, &str, &str, bool)] = &[
    ("Prisma", "@prisma/client", "import { PrismaClient } from '@prisma/client';\nexport const db = new PrismaClient();\n", false),
    // Prisma 8: one package for each database.
    ("Prisma", "@prisma/orm-postgres", "import postgres from '@prisma/orm-postgres/runtime';\nexport const db = postgres({ contractJson, url });\n", false),
    ("Prisma", "@prisma/orm-mysql", "import mysql from '@prisma/orm-mysql/runtime';\nexport const db = mysql({ contractJson, url });\n", false),
    ("Prisma", "@prisma/orm-mariadb", "import mariadb from '@prisma/orm-mariadb/runtime';\nexport const db = mariadb({ contractJson, url });\n", false),
    ("Prisma", "@prisma/orm-sqlite", "import sqlite from '@prisma/orm-sqlite/runtime';\nexport const db = sqlite({ contractJson, path });\n", false),
    ("Prisma", "@prisma/orm-target-postgres", "import target from '@prisma/orm-target-postgres/runtime';\nexport default target;\n", false),
    ("Prisma on MongoDB", "@prisma/orm-mongo", "import mongo from '@prisma/orm-mongo/runtime';\nexport const db = mongo({ contractJson, url });\n", true),
    ("Prisma on MongoDB", "@prisma/orm-target-mongo", "import target from '@prisma/orm-target-mongo/runtime';\nexport default target;\n", true),
    ("Drizzle", "drizzle-orm", "import { pgTable, real } from 'drizzle-orm/pg-core';\nexport const items = pgTable('items', { price: real() });\n", false),
    ("TypeORM", "typeorm", "import { Column, Entity } from 'typeorm';\n@Entity()\nexport class Item { @Column('float') price: number; }\n", false),
    ("Sequelize", "sequelize", "const { Sequelize } = require('sequelize');\nmodule.exports = new Sequelize(process.env.DATABASE_URL);\n", false),
    ("Sequelize", "@sequelize/core", "import { Sequelize } from '@sequelize/core';\nexport const db = new Sequelize({ dialect });\n", false),
    ("Knex", "knex", "const knex = require('knex')({ client: 'pg' });\nmodule.exports = knex;\n", false),
    ("Kysely", "kysely", "import { Kysely } from 'kysely';\nexport const db = new Kysely({ dialect });\n", false),
    ("MikroORM", "@mikro-orm/postgresql", "import { MikroORM } from '@mikro-orm/postgresql';\nexport const orm = await MikroORM.init(config);\n", false),
    ("MikroORM on MongoDB", "@mikro-orm/mongodb", "import { MikroORM } from '@mikro-orm/mongodb';\nexport const orm = await MikroORM.init(config);\n", true),
    ("Mongoose", "mongoose", "import mongoose from 'mongoose';\nexport const Item = mongoose.model('Item', new mongoose.Schema({ price: Number }));\n", true),
    ("MongoDB driver", "mongodb", "import { MongoClient } from 'mongodb';\nexport const client = new MongoClient(process.env.MONGO_URL);\n", true),
    ("Firestore", "@google-cloud/firestore", "import { Firestore } from '@google-cloud/firestore';\nexport const db = new Firestore();\n", true),
    ("Firestore", "@react-native-firebase/firestore", "import firestore from '@react-native-firebase/firestore';\nexport const db = firestore();\n", true),
    ("node-postgres", "pg", "import { Pool } from 'pg';\nexport const pool = new Pool();\n", false),
    ("Postgres.js", "postgres", "import postgres from 'postgres';\nexport const sql = postgres(process.env.DATABASE_URL);\n", false),
    ("mysql", "mysql", "const mysql = require('mysql');\nmodule.exports = mysql.createPool(process.env.DATABASE_URL);\n", false),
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
    for id in FOR_EVERY_DATABASE {
        assert!(rules.contains(id), "{label}: {id} is checked by default");
    }
    for id in ONLY_FOR_TABLES {
        assert_eq!(rules.contains(id), !documents, "{label}: {id}");
    }
}

/// No database library, no group of rules for one and none of the rules that only a database
/// brings.
async fn assert_gets_nothing(s: &RepoStack, label: &str) {
    assert!(database_labels(s).is_empty(), "{label}: {s:?}");
    let domains = domains_for_stack(s);
    for group in ["sql", DOCUMENT_DOMAIN] {
        assert!(!domains.iter().any(|d| d == group), "{label}: {domains:?}");
    }
    let rules = checked_by_default(s).await;
    for id in ONLY_FOR_TABLES
        .iter()
        .chain(&["SQL-PRIVILEGED-WRITE-AUDIT-1"])
    {
        assert!(!rules.contains(*id), "{label}: {id}");
    }
}

#[tokio::test]
async fn each_library_in_the_package_file_brings_its_rules() {
    for &(label, package, _, documents) in LIBRARIES {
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
    for &(label, package, code, documents) in LIBRARIES {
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
    for &(label, package, code, _) in LIBRARIES {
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
            // A made-up app that the tests read, with its package file and its schema.
            (
                "tests/fixtures/shop/package.json",
                &package_json("dependencies", package),
            ),
            ("tests/fixtures/shop/schema.prisma", SCHEMA),
            // A name that only starts the same way.
            (
                "src/other.ts",
                &format!("import x from '{package}-extra';\nexport default x;\n"),
            ),
        ]);
        assert_gets_nothing(&s, label).await;
    }
}

/// A Prisma schema of version 7 on PostgreSQL.
pub(super) const SCHEMA: &str = "generator client {\n  provider = \"prisma-client\"\n  output   = \"../src/generated/prisma\"\n}\n\ndatasource db {\n  provider = \"postgresql\"\n}\n\nmodel Item {\n  id    Int   @id\n  price Float\n}\n";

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
    assert_gets_nothing(&s, "no database").await;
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
        general_rules_only_lines(&s, &LanguageParking::none()),
        ["Neo4j driver: read under the general rules only; no rules written for Neo4j driver yet."]
    );
    for &(label, package, ..) in LIBRARIES {
        let s = stack(&[("package.json", &package_json("dependencies", package))]);
        assert!(
            general_rules_only_lines(&s, &LanguageParking::none()).is_empty(),
            "{label}"
        );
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

/// Firestore is a part of packages that also stand for sign-in and file storage, so the whole
/// package proves nothing: an import of the part does, and so do its own files.
#[tokio::test]
async fn firestore_is_found_by_its_import_and_its_files_and_not_by_the_firebase_package() {
    let firebase = package_json("dependencies", "firebase");
    let s = stack(&[
        ("package.json", &firebase),
        (
            "src/login.ts",
            "import { getAuth } from 'firebase/auth';\nexport const auth = getAuth();\n",
        ),
    ]);
    assert_gets_nothing(&s, "Firebase without Firestore").await;

    for (path, text) in [
        (
            "src/db.ts",
            "import { getFirestore } from 'firebase/firestore';\nexport const db = getFirestore();\n",
        ),
        (
            "src/db.ts",
            "const { getFirestore } = require('firebase-admin/firestore');\nmodule.exports = getFirestore();\n",
        ),
        ("firestore.rules", "service cloud.firestore {}\n"),
        ("firestore.indexes.json", "{\"indexes\":[]}\n"),
        (
            "app/pubspec.yaml",
            "name: shop\ndependencies:\n  cloud_firestore: ^6.0.0\n",
        ),
    ] {
        let s = stack(&[("package.json", &firebase), (path, text)]);
        assert_gets_its_rules(&s, "Firestore", true).await;
    }
}

/// Only a file that could import a library is parsed. `pg` stands in every `.jpg`, and reading
/// the syntax tree of each such page took seven times as long.
#[test]
fn a_page_that_only_holds_the_letters_of_a_name_is_not_parsed() {
    for text in [
        "<img src=\"/photos/cat.jpg\" />",
        "const mongodbUrl = 1;",
        "import a from './knexfile-reader';",
    ] {
        assert!(!db_libraries::may_import_a_library(text), "{text}");
    }
    for text in [
        "import { Pool } from 'pg';",
        "import { Pool } from \"npm:pg@8\";",
        "import x from `drizzle-orm/pg-core`;",
    ] {
        assert!(db_libraries::may_import_a_library(text), "{text}");
    }
}
