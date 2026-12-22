//! JavaScript and TypeScript database libraries (#1735).
//!
//! Every other language maps its database library to the database rules (SeaORM, sqlx, SQLAlchemy,
//! GORM, Entity Framework Core). JavaScript had no such row, so an app whose tables live in a
//! `schema.prisma` or a Drizzle model got none of them unless it also held SQL files or used
//! Supabase.
//!
//! # What counts as evidence
//!
//! 1. A `package.json`, in any folder, that names the library under `dependencies`,
//!    `optionalDependencies` or `peerDependencies`. Under `devDependencies` alone it is a tool of
//!    the developers (a migration command, a test database) and says nothing about the app.
//! 2. Code outside the test folders that imports the library: a declared import, a `require`, a
//!    dynamic import or a Deno `npm:` specifier, read from the syntax tree. So a bundled app that
//!    lists its driver as a development dependency is still found, and a comment, a text or a type
//!    import is not.
//! 3. For Prisma, a `.prisma` file with a `datasource` block. Prisma 7 generates its client into
//!    the app, so the app may never import the package.
//!
//! A lock file never counts: it names what other packages need. Each package name was checked on
//! the publisher's own page on 2026-12-22; the pages are listed in the pull request of #1735.

use camerata_checks::extract::{self, paths::is_test_path};

/// The rules that make sense without tables: money stored exactly and a record of privileged
/// writes. Rules join it with `extra_domains`; there is no folder of that name.
pub(super) const DOCUMENT_DOMAIN: &str = "document-db";

/// Prisma whose schema names MongoDB: documents, not tables.
pub(super) const PRISMA_ON_MONGODB: &str = "Prisma on MongoDB";
/// Prisma with a database that has tables (or with no schema in the repository).
pub(super) const PRISMA: &str = "Prisma";

/// A library: the framework label it sets and the package names that prove it. A name ending in
/// `/` stands for every package of that scope.
struct DbLibrary {
    label: &'static str,
    packages: &'static [&'static str],
}

/// First match wins for one package name, so a MongoDB driver of MikroORM comes before the scope.
const DB_LIBRARIES: &[DbLibrary] = &[
    DbLibrary {
        label: PRISMA,
        packages: &["@prisma/client"],
    },
    DbLibrary {
        label: "Drizzle",
        packages: &["drizzle-orm"],
    },
    DbLibrary {
        label: "TypeORM",
        packages: &["typeorm"],
    },
    DbLibrary {
        label: "Sequelize",
        packages: &["sequelize"],
    },
    DbLibrary {
        label: "Knex",
        packages: &["knex"],
    },
    DbLibrary {
        label: "Kysely",
        packages: &["kysely"],
    },
    DbLibrary {
        label: "MikroORM on MongoDB",
        packages: &["@mikro-orm/mongodb"],
    },
    DbLibrary {
        label: "MikroORM",
        packages: &[
            "@mikro-orm/postgresql",
            "@mikro-orm/mysql",
            "@mikro-orm/mariadb",
            "@mikro-orm/sqlite",
            "@mikro-orm/libsql",
            "@mikro-orm/mssql",
            "@mikro-orm/oracledb",
        ],
    },
    DbLibrary {
        label: "Mongoose",
        packages: &["mongoose"],
    },
    DbLibrary {
        label: "MongoDB driver",
        packages: &["mongodb"],
    },
    DbLibrary {
        label: "node-postgres",
        packages: &["pg"],
    },
    DbLibrary {
        label: "Postgres.js",
        packages: &["postgres"],
    },
    DbLibrary {
        label: "mysql2",
        packages: &["mysql2"],
    },
    DbLibrary {
        label: "better-sqlite3",
        packages: &["better-sqlite3"],
    },
    // A database with no rules yet: Coverage names it (`general_rules_only_lines`).
    DbLibrary {
        label: "Neo4j driver",
        packages: &["neo4j-driver"],
    },
];

/// The labels of [`DB_LIBRARIES`] and the MongoDB form of Prisma.
pub(super) fn is_db_library(label: &str) -> bool {
    label == PRISMA_ON_MONGODB || DB_LIBRARIES.iter().any(|l| l.label == label)
}

/// The label of the library the package `name` (or a path inside it) belongs to.
fn label_of(name: &str) -> Option<&'static str> {
    DB_LIBRARIES
        .iter()
        .find(|l| {
            l.packages.iter().any(|p| {
                name.strip_prefix(p)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        })
        .map(|l| l.label)
}

/// The database libraries `path` proves, as framework labels.
pub(super) fn labels_in(path: &str, content: &str) -> Vec<&'static str> {
    let file = path.rsplit_once('/').map_or(path, |(_, f)| f);
    if file == "package.json" {
        return in_package_json(content);
    }
    if file.ends_with(".prisma") {
        return prisma_schema(content).into_iter().collect();
    }
    if is_test_path(path) {
        return Vec::new();
    }
    match extract::lang_for_path(path) {
        Some(
            lang @ (extract::SourceLang::TypeScript
            | extract::SourceLang::Tsx
            | extract::SourceLang::JavaScript),
        ) if DB_LIBRARIES
            .iter()
            .flat_map(|l| l.packages)
            .any(|p| content.contains(p)) =>
        {
            extract::imports(lang, content)
                .iter()
                .filter(|i| !i.type_only)
                .filter_map(|i| label_of(package_of(&i.specifier)))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// An import specifier without Deno's `npm:` prefix and version: `npm:pg@8` is `pg`,
/// `npm:@prisma/client@7` is `@prisma/client`.
fn package_of(specifier: &str) -> &str {
    let Some(name) = specifier.strip_prefix("npm:") else {
        return specifier;
    };
    let name = name.trim_start_matches('/');
    let scope = usize::from(name.starts_with('@'));
    name[scope..]
        .find('@')
        .map_or(name, |at| &name[..at + scope])
}

fn in_package_json(content: &str) -> Vec<&'static str> {
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(content) else {
        return Vec::new();
    };
    ["dependencies", "optionalDependencies", "peerDependencies"]
        .iter()
        .filter_map(|section| manifest.get(section)?.as_object())
        .flat_map(|deps| deps.keys())
        .filter_map(|name| label_of(name))
        .collect()
}

/// The label a Prisma schema proves: `None` for a file with no `datasource` block (a part of a
/// schema split over several files).
fn prisma_schema(content: &str) -> Option<&'static str> {
    let code: String = content
        .lines()
        .map(|l| l.split_once("//").map_or(l, |(code, _)| code))
        .collect::<Vec<_>>()
        .join("\n");
    let block = code
        .split_once("datasource ")
        .and_then(|(_, rest)| rest.split_once('}'))
        .map(|(block, _)| block)?;
    let mongodb = block.lines().any(|l| {
        l.split_once('=')
            .is_some_and(|(k, v)| k.trim() == "provider" && v.trim() == "\"mongodb\"")
    });
    Some(if mongodb { PRISMA_ON_MONGODB } else { PRISMA })
}

/// `@prisma/client` in a `package.json` can't say which database it talks to; a schema can. When
/// every schema of the repository names MongoDB, the package's own label goes.
pub(super) fn settle_prisma(
    frameworks: &mut std::collections::BTreeSet<String>,
    files: &[(String, String)],
) {
    let has_tables = files
        .iter()
        .any(|(p, c)| p.ends_with(".prisma") && prisma_schema(c) == Some(PRISMA));
    if frameworks.contains(PRISMA_ON_MONGODB) && !has_tables {
        frameworks.remove(PRISMA);
    }
}

#[cfg(test)]
pub(super) fn all_labels() -> Vec<&'static str> {
    DB_LIBRARIES
        .iter()
        .map(|l| l.label)
        .chain([PRISMA_ON_MONGODB])
        .collect()
}
