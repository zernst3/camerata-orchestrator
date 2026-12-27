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
//! 2. Code that imports the library: a declared import, a `require`, a dynamic import or a Deno
//!    `npm:` specifier, read from the syntax tree. So a bundled app that lists its driver as a
//!    development dependency is still found, and a comment, a text or a type import is not.
//! 3. For Prisma, a `.prisma` file with a `datasource` block (Prisma 7 generates its client into
//!    the app, so the app may never import the package) or with a `model` (a schema of Prisma 8 has
//!    no `datasource`).
//! 4. For Firestore, its rules or index file and the Flutter package.
//!
//! Nothing in a test folder counts, and neither does a lock file: it names what other packages
//! need. The `prisma` package alone doesn't count either: since version 8 it is the command line
//! of a whole platform. Where each name was checked, and when, is in
//! `docs/design/js-database-libraries.md`.

use std::collections::BTreeSet;

use camerata_checks::extract::{self, paths::is_test_path};

/// The rules that make sense without tables: a record of privileged writes. (Exact values and one
/// query for each row reach every app with an API already.) Rules join it with `extra_domains`;
/// there is no folder of that name.
pub(super) const DOCUMENT_DOMAIN: &str = "document-db";

/// Prisma on MongoDB: documents, not tables.
const PRISMA_ON_MONGODB: &str = "Prisma on MongoDB";
/// Prisma with a database that has tables, or with one that the repository doesn't name.
const PRISMA: &str = "Prisma";
/// The package of Prisma 7 and earlier. It doesn't say which database it talks to; the schema does.
const PRISMA_CLIENT: &str = "@prisma/client";
/// Cloud Firestore, also found by its rules and index files.
const FIRESTORE: &str = "Firestore";

/// A library: the framework label it sets and the package names that prove it. A path inside a
/// package counts as the package.
struct DbLibrary {
    label: &'static str,
    packages: &'static [&'static str],
}

const DB_LIBRARIES: &[DbLibrary] = &[
    // Prisma 8 has one package for each database. An app that puts Prisma together itself lists
    // the target package alone.
    DbLibrary {
        label: PRISMA,
        packages: &[
            "@prisma/orm-postgres",
            "@prisma/orm-mysql",
            "@prisma/orm-mariadb",
            "@prisma/orm-sqlite",
            "@prisma/orm-target-postgres",
            "@prisma/orm-target-mysql",
            "@prisma/orm-target-mariadb",
            "@prisma/orm-target-sqlite",
        ],
    },
    DbLibrary {
        label: PRISMA_ON_MONGODB,
        packages: &["@prisma/orm-mongo", "@prisma/orm-target-mongo"],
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
        // Sequelize 7 has the second name.
        packages: &["sequelize", "@sequelize/core"],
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
            "@mikro-orm/pglite",
            "@mikro-orm/mysql",
            "@mikro-orm/mariadb",
            "@mikro-orm/sqlite",
            // Up to version 6.
            "@mikro-orm/better-sqlite",
            "@mikro-orm/libsql",
            "@mikro-orm/sql-js",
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
        label: FIRESTORE,
        packages: &[
            "@google-cloud/firestore",
            "@react-native-firebase/firestore",
            // Part of a package that also stands for sign-in or file storage, so only an import
            // proves these.
            "firebase/firestore",
            "firebase/compat/firestore",
            "firebase-admin/firestore",
            "@angular/fire/firestore",
            "@angular/fire/compat/firestore",
        ],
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
        label: "mysql",
        packages: &["mysql"],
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

/// Whether `label` is one of [`DB_LIBRARIES`].
pub(super) fn is_db_library(label: &str) -> bool {
    DB_LIBRARIES.iter().any(|l| l.label == label)
}

/// What the files of one repository show about its database libraries.
#[derive(Default)]
pub(super) struct DbEvidence {
    labels: BTreeSet<&'static str>,
    prisma_client: bool,
    /// A Prisma schema with a `datasource` that isn't MongoDB.
    schema_on_tables: bool,
    /// A Prisma schema with a `datasource` that is MongoDB.
    schema_on_mongodb: bool,
    /// A Prisma schema with models and no `datasource`.
    schema_without_datasource: bool,
}

impl DbEvidence {
    /// Take in one file. A file of the tests says nothing about the app, whatever it is.
    pub(super) fn read(&mut self, path: &str, content: &str) {
        if is_test_path(path) {
            return;
        }
        let file = path.rsplit_once('/').map_or(path, |(_, f)| f);
        match file {
            "package.json" => self.read_package_json(content),
            "firestore.rules" | "firestore.indexes.json" => {
                self.labels.insert(FIRESTORE);
            }
            // Flutter.
            "pubspec.yaml"
                if content
                    .lines()
                    .any(|l| l.trim_start().starts_with("cloud_firestore:")) =>
            {
                self.labels.insert(FIRESTORE);
            }
            _ if file.ends_with(".prisma") => self.read_prisma_schema(content),
            _ => self.read_imports(path, content),
        }
    }

    /// The framework labels of everything read.
    pub(super) fn labels(&self) -> BTreeSet<&'static str> {
        let mut labels = self.labels.clone();
        if self.schema_on_mongodb {
            labels.insert(PRISMA_ON_MONGODB);
        }
        // Models with no `datasource` are a part of a schema that has one elsewhere, or a schema of
        // Prisma 8, where the package names the database.
        let models_alone = self.schema_without_datasource
            && !self.schema_on_tables
            && !labels.contains(PRISMA_ON_MONGODB);
        if self.schema_on_tables || models_alone || (self.prisma_client && !self.schema_on_mongodb)
        {
            labels.insert(PRISMA);
        }
        labels
    }

    fn add_package(&mut self, name: &str) {
        if is_or_is_inside(name, PRISMA_CLIENT) {
            self.prisma_client = true;
        } else if let Some(library) = DB_LIBRARIES
            .iter()
            .find(|l| l.packages.iter().any(|p| is_or_is_inside(name, p)))
        {
            self.labels.insert(library.label);
        }
    }

    fn read_package_json(&mut self, content: &str) {
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(content) else {
            return;
        };
        for section in ["dependencies", "optionalDependencies", "peerDependencies"] {
            let packages = manifest.get(section).and_then(|s| s.as_object());
            for name in packages.into_iter().flat_map(|p| p.keys()) {
                self.add_package(name);
            }
        }
    }

    fn read_imports(&mut self, path: &str, content: &str) {
        let Some(
            lang @ (extract::SourceLang::TypeScript
            | extract::SourceLang::Tsx
            | extract::SourceLang::JavaScript),
        ) = extract::lang_for_path(path)
        else {
            return;
        };
        if !may_import_a_library(content) {
            return;
        }
        for import in extract::imports(lang, content) {
            if !import.type_only {
                self.add_package(package_of(&import.specifier));
            }
        }
    }

    fn read_prisma_schema(&mut self, content: &str) {
        let code = without_comments(content);
        let mut in_datasource = false;
        let (mut datasource, mut mongodb, mut models) = (false, false, false);
        for line in code.lines().map(str::trim) {
            let mut words = line.split_whitespace();
            match words.next() {
                Some("datasource") if line.contains('{') => {
                    datasource = true;
                    in_datasource = !line.contains('}');
                }
                Some("model") if line.contains('{') => models = true,
                _ => {}
            }
            if in_datasource {
                mongodb |= line.split_once('=').is_some_and(|(key, value)| {
                    key.trim() == "provider" && value.trim() == "\"mongodb\""
                });
                in_datasource = !line.starts_with('}');
            }
        }
        self.schema_on_mongodb |= mongodb;
        self.schema_on_tables |= datasource && !mongodb;
        self.schema_without_datasource |= models && !datasource;
    }
}

/// Whether `name` is the package `package` or a path inside it.
fn is_or_is_inside(name: &str, package: &str) -> bool {
    name.strip_prefix(package)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether the text holds a package name where an import could have it: behind a quote or `npm:`
/// and before a quote, a path or a version. Only such a file is parsed, so a page full of `.jpg`
/// isn't parsed for `pg`.
pub(super) fn may_import_a_library(content: &str) -> bool {
    let text = content.as_bytes();
    std::iter::once(&PRISMA_CLIENT)
        .chain(DB_LIBRARIES.iter().flat_map(|l| l.packages))
        .any(|package| {
            content.match_indices(package).any(|(at, _)| {
                let before = at.checked_sub(1).map(|i| text[i]);
                let after = text.get(at + package.len());
                matches!(before, Some(b'"' | b'\'' | b'`' | b':' | b'/'))
                    && matches!(after, Some(b'"' | b'\'' | b'`' | b'/' | b'@'))
            })
        })
}

/// An import specifier without Deno's `npm:` prefix and version: `npm:pg@8` is `pg`,
/// `npm:@prisma/client@7` is `@prisma/client`, `npm:drizzle-orm@0.45/pg-core` is `drizzle-orm`.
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

/// A Prisma schema with `// ...` and `/* ... */` left out. An address in a text holds `//` too.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut quoted, mut in_block) = (false, false);
    for line in text.lines() {
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            if in_block {
                let Some((_, after)) = rest.split_once("*/") else {
                    break;
                };
                (in_block, rest) = (false, after);
                continue;
            }
            if !quoted && rest.starts_with("//") {
                break;
            }
            if !quoted && rest.starts_with("/*") {
                (in_block, rest) = (true, &rest[2..]);
                continue;
            }
            if quoted && c == '\\' {
                let escaped = rest[1..].chars().next().map_or(0, char::len_utf8);
                out.push_str(&rest[..1 + escaped]);
                rest = &rest[1 + escaped..];
                continue;
            }
            quoted ^= c == '"';
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
        // A text ends with its line.
        quoted = false;
        out.push('\n');
    }
    out
}

#[cfg(test)]
pub(super) fn all_labels() -> Vec<&'static str> {
    DB_LIBRARIES.iter().map(|l| l.label).collect()
}
