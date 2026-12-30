//! What asks a database for something in a way that no reader reads: a package that builds the
//! queries itself, another language, a request to the address of the database. Nothing of it is
//! compared, and one line for each says so. The signs are texts, so this knows every file and
//! understands none.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{Place, RepoDatabase};

use super::supabase_js::bare;
use super::Reader;
use crate::client_server::syntax::is_ecma;
use crate::model_calls::skipped;

pub(super) struct Coverage;

/// Packages of JavaScript that build queries of their own.
const BUILDERS: &[&str] = &[
    "@databases/pg-typed",
    "@mikro-orm/core",
    "@mikro-orm/postgresql",
    "drizzle-orm",
    "knex",
    "kysely",
    "objection",
    "sequelize",
    "sequelize-typescript",
    "typeorm",
];

/// Packages for a database on the phone itself. No file of the repository has to describe it.
const ON_THE_DEVICE: &[&str] = &[
    "@capacitor-community/sqlite",
    "@op-engineering/op-sqlite",
    "expo-sqlite",
    "react-native-quick-sqlite",
    "react-native-sqlite-storage",
];

/// What `drizzle-orm` gives to a file that describes tables and asks for nothing.
const DESCRIBES: &[&str] = &[
    "InferInsertModel",
    "InferModel",
    "InferSelectModel",
    "defineRelations",
    "relations",
    "sql",
];

/// Calls of a Prisma client.
const PRISMA: &[&str] = &[
    ".aggregate(",
    ".create(",
    ".createMany(",
    ".delete(",
    ".deleteMany(",
    ".findFirst(",
    ".findFirstOrThrow(",
    ".findMany(",
    ".findUnique(",
    ".findUniqueOrThrow(",
    ".groupBy(",
    ".update(",
    ".updateMany(",
    ".upsert(",
];

/// The endings of a language, its name, and the signs that a line of it asks a database, each with
/// the name of what asks. A sign counts at the start of a line.
type Language = (
    &'static [&'static str],
    &'static str,
    &'static [(&'static str, &'static str)],
);

const LANGUAGES: &[Language] = &[
    (
        &[".py"],
        "Python",
        &[
            ("from sqlalchemy", "sqlalchemy"),
            ("import sqlalchemy", "sqlalchemy"),
            ("from sqlmodel", "sqlmodel"),
            ("from django.db", "django"),
            ("import psycopg", "psycopg"),
            ("from psycopg", "psycopg"),
            ("import asyncpg", "asyncpg"),
            ("from asyncpg", "asyncpg"),
            ("import sqlite3", "sqlite3"),
            ("import aiosqlite", "aiosqlite"),
            ("from peewee", "peewee"),
            ("from tortoise", "tortoise"),
            ("import pymysql", "pymysql"),
        ],
    ),
    (
        &[".go"],
        "Go",
        &[
            ("\"database/sql\"", "database/sql"),
            ("\"gorm.io/gorm\"", "gorm"),
            ("\"github.com/jackc/pgx", "pgx"),
            ("\"github.com/jmoiron/sqlx\"", "sqlx"),
            ("\"entgo.io/ent\"", "ent"),
            ("\"github.com/uptrace/bun\"", "bun"),
        ],
    ),
    (
        &[".rb"],
        "Ruby",
        &[
            ("class ApplicationRecord", "Active Record"),
            ("require \"pg\"", "pg"),
            ("require 'pg'", "pg"),
            ("require \"sequel\"", "sequel"),
            ("require 'sequel'", "sequel"),
        ],
    ),
    (
        &[".php"],
        "PHP",
        &[
            ("use Illuminate\\Database", "Laravel"),
            ("use Illuminate\\Support\\Facades\\DB", "Laravel"),
            ("use Doctrine\\", "Doctrine"),
        ],
    ),
    (
        &[".java", ".kt", ".scala"],
        "Java and its kin",
        &[
            ("import jakarta.persistence", "JPA"),
            ("import javax.persistence", "JPA"),
            ("import java.sql", "JDBC"),
            ("import org.springframework.data", "Spring Data"),
            ("import org.springframework.jdbc", "Spring JDBC"),
            ("import org.jooq", "jOOQ"),
            ("import org.jetbrains.exposed", "Exposed"),
        ],
    ),
    (
        &[".cs"],
        "C#",
        &[
            ("using Microsoft.EntityFrameworkCore", "Entity Framework"),
            ("using Npgsql", "Npgsql"),
            ("using Dapper", "Dapper"),
            ("using System.Data", "System.Data"),
        ],
    ),
    (
        &[".rs"],
        "Rust",
        &[
            ("use sqlx", "sqlx"),
            ("use diesel", "diesel"),
            ("use sea_orm", "sea-orm"),
            ("use tokio_postgres", "tokio-postgres"),
            ("use rusqlite", "rusqlite"),
        ],
    ),
    (
        &[".ex", ".exs"],
        "Elixir",
        &[("import Ecto.Query", "Ecto"), ("use Ecto.Schema", "Ecto")],
    ),
    (
        &[".dart"],
        "Dart",
        &[
            ("import 'package:postgres/", "postgres"),
            ("import 'package:drift/", "drift"),
        ],
    ),
];

/// The parts of the address of a Supabase project that lead to its tables.
const API: &[&str] = &["rest/v1", "graphql/v1"];

impl Reader for Coverage {
    fn read(&self, files: &[(String, String)]) -> RepoDatabase {
        let mut found = RepoDatabase::default();
        for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
            let mut said: BTreeSet<String> = BTreeSet::new();
            let mut say = |what: String, line: usize| {
                if said.insert(what.clone()) {
                    found.leave_out(&what, &at(path, line));
                }
            };
            if holds_script(path) {
                for (line, name) in packages(text, BUILDERS) {
                    say(format!("queries that `{name}` builds"), line);
                }
                for (line, name) in packages(text, ON_THE_DEVICE) {
                    say(format!("queries of `{name}` on the device"), line);
                }
                for line in requests(text) {
                    say("requests to the address of the database".to_string(), line);
                }
                if text.contains("prisma") {
                    let asks = |line: &str| PRISMA.iter().any(|call| line.contains(call));
                    if let Some(line) = text.lines().position(asks) {
                        say("queries that Prisma builds".to_string(), line + 1);
                    }
                }
            }
            for (line, language, name) in other_languages(path, text) {
                say(format!("queries in {language} through {name}"), line);
            }
        }
        found
    }
}

fn at(path: &str, line: usize) -> Place {
    Place {
        path: path.to_string(),
        line,
        end_line: line,
    }
}

fn holds_script(path: &str) -> bool {
    is_ecma(path)
        || [".vue", ".svelte", ".astro"]
            .iter()
            .any(|end| path.ends_with(end))
}

/// The packages that a file loads and that build queries, each with its line. A part of one that
/// only describes tables asks nothing.
fn packages<'a>(text: &'a str, of: &'a [&str]) -> impl Iterator<Item = (usize, &'a str)> {
    let lines = text.lines().enumerate().map(|(at, line)| (at + 1, line));
    lines.filter_map(|(at, line)| {
        let line = line.trim();
        if !of.iter().any(|one| line.contains(one)) || line.starts_with("import type") {
            return None;
        }
        let before = ["from ", "require(", "import(", "import "];
        let start = before.iter().find_map(|word| {
            let after = &line[line.find(word)? + word.len()..];
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            after[1..].split(quote).next()
        })?;
        let name = bare(start);
        let describes = start.ends_with("-core") || start.contains("-core/");
        let taken = line.split_once('{').and_then(|(_, l)| l.split_once('}'));
        let mut taken = taken.into_iter().flat_map(|(names, _)| names.split(','));
        let only_describes = name == "drizzle-orm"
            && line.contains('{')
            && line.contains('}')
            && taken.all(|one| {
                let one = one.trim();
                one.is_empty() || one.starts_with("type ") || DESCRIBES.contains(&one)
            });
        (of.contains(&name) && !describes && !only_describes).then_some((at, name))
    })
}

fn requests(text: &str) -> Vec<usize> {
    if !API.iter().any(|part| text.contains(part)) {
        return Vec::new();
    }
    let lines = text.lines().enumerate();
    let asks = |line: &str| {
        let is_comment = ["//", "*", "/*", "#", "<!--"];
        let line = line.trim_start();
        !is_comment.iter().any(|c| line.starts_with(c)) && API.iter().any(|p| line.contains(p))
    };
    lines
        .filter(|(_, line)| asks(line))
        .map(|(at, _)| at + 1)
        .collect()
}

fn other_languages<'t>(
    path: &str,
    text: &'t str,
) -> impl Iterator<Item = (usize, &'static str, &'static str)> + use<'t> {
    let mut all = LANGUAGES.iter();
    let own = all.find(|(ends, _, _)| ends.iter().any(|end| path.ends_with(end)));
    own.into_iter().flat_map(move |(_, language, signs)| {
        text.lines().enumerate().filter_map(move |(at, line)| {
            let line = line.trim_start();
            let (_, name) = signs.iter().find(|(sign, _)| line.starts_with(sign))?;
            Some((at + 1, *language, *name))
        })
    })
}

#[cfg(test)]
mod tests;
