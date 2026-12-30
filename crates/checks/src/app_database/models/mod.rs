//! Models: the tables as the code of the app writes them down, in a Prisma or a Drizzle schema.
//!
//! Beside migrations the SQL is the schema, and a model only claims what it says ([`Claim`]).
//! Without any the model itself is the schema (`prisma db push`, `drizzle-kit push`).

mod by_script;
pub(super) mod drizzle;
mod prisma;

pub(super) use drizzle::Drizzle;
pub(super) use prisma::Prisma;

use camerata_api_types::app_database::{
    Claim, Claimed, Column, ForeignKey, Hides, Name, NotRead, Place, RepoDatabase, Schema, Table,
};

use crate::model_calls::skipped;
use crate::supabase::replay_files::series;

/// Beside migrations a name in a model may well be in the database, made by hand or by a push.
pub(super) const NAMED_BY_A_MODEL: &str =
    "a model names it, and no migration was found that makes it";

type Files = [(String, String)];

/// The models of one folder, which describe one database.
#[derive(Debug, Default)]
struct Model {
    folder: String,
    tables: Vec<ModelTable>,
    not_read: Vec<(Place, String)>,
}

#[derive(Debug)]
struct ModelTable {
    name: Name,
    place: Place,
    columns: Vec<ModelColumn>,
    /// The columns that keep two rows apart together: the key, and each rule over some of them.
    unique: Vec<Vec<String>>,
    /// Why it may have more columns.
    not_whole: Option<String>,
}

#[derive(Debug, Default)]
struct ModelColumn {
    name: String,
    line: usize,
    required: bool,
    unique: bool,
    /// It alone is the primary key.
    is_key: bool,
    default: bool,
    /// The table that the column leads to by a key.
    to: Option<Name>,
}

impl Model {
    /// What the model says of the database, by what else the repository holds.
    fn told(mut self, files: &Files) -> RepoDatabase {
        let is_migration =
            |path: &str| path.ends_with(".sql") && !skipped(path) && series(path).is_some();
        let has_migrations = files.iter().any(|(path, _)| is_migration(path));
        let open = self.tables.iter().filter_map(|t| {
            let why = t.not_whole.as_ref()?;
            let reason = format!("the model of `{}` is read in part: {why}", t.name);
            Some((t.place.clone(), reason))
        });
        self.not_read.extend(open.collect::<Vec<_>>());
        let not_read = self.not_read.iter().map(|(place, reason)| NotRead {
            more: 0,
            place: place.clone(),
            reason: reason.clone(),
            hides: Hides::Nothing,
        });
        let mut found = RepoDatabase {
            queries_not_read: not_read.collect(),
            ..RepoDatabase::default()
        };
        if has_migrations {
            found.schemas.extend(self.hides());
            found.schemas.extend(by_script::rules(&self, files));
            found.claims = self.claims();
        } else if !self.tables.is_empty() {
            found.schemas.push(self.schema());
        }
        found
    }

    /// What a query may ask for although no migration makes it.
    fn hides(&self) -> Option<Schema> {
        let first = self.tables.first()?;
        let mut names: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for table in &self.tables {
            let columns = table.columns.iter().map(|c| c.name.clone());
            names
                .entry(table.name.name.clone())
                .or_default()
                .extend(columns);
        }
        Some(Schema {
            database: self.folder.clone(),
            not_read: vec![NotRead {
                more: 0,
                place: first.place.clone(),
                reason: NAMED_BY_A_MODEL.to_string(),
                hides: Hides::Models(names),
            }],
            ..Schema::default()
        })
    }

    fn claims(self) -> Vec<Claim> {
        let mut claims = Vec::new();
        for table in self.tables {
            for column in table.columns {
                let mut say = |says| {
                    claims.push(Claim {
                        table: table.name.clone(),
                        column: column.name.clone(),
                        says,
                        model: self.folder.clone(),
                        place: Place {
                            path: table.place.path.clone(),
                            line: column.line,
                            end_line: column.line,
                        },
                    });
                };
                say(Claimed::Exists);
                if column.required {
                    say(Claimed::Required);
                }
                if column.unique {
                    say(Claimed::Unique);
                }
                if let Some(to) = column.to.clone() {
                    say(Claimed::ForeignKey(to));
                }
            }
        }
        claims
    }

    fn schema(self) -> Schema {
        let table = |t: ModelTable| {
            let place = |line| Place {
                path: t.place.path.clone(),
                line,
                end_line: line,
            };
            let keys = t.columns.iter().filter_map(|c| {
                Some(ForeignKey {
                    name: None,
                    columns: vec![c.name.clone()],
                    to: c.to.clone()?,
                    may_be_gone: false,
                })
            });
            Table {
                foreign_keys: keys.collect(),
                keys_removed: Vec::new(),
                unique: {
                    let alone = t.columns.iter().filter(|c| c.unique || c.is_key);
                    let alone = alone.map(|c| vec![c.name.clone()]);
                    alone.chain(t.unique.iter().cloned()).collect()
                },
                columns: t
                    .columns
                    .iter()
                    .map(|c| Column {
                        name: c.name.clone(),
                        place: place(c.line),
                        required: c.required,
                        default: c.default,
                        may_be_filled: None,
                        may_be_required: false,
                        unique: c.unique,
                        unique_may_be_gone: false,
                    })
                    .collect(),
                name: t.name,
                place: t.place,
                made: true,
                not_whole: t.not_whole,
            }
        };
        Schema {
            database: self.folder,
            tables: self.tables.into_iter().map(table).collect(),
            ..Schema::default()
        }
    }
}

/// The folder of `path` or one above it for which `is_it` holds, the nearest first. Each ends with
/// a slash, and the top is empty.
fn nearest(path: &str, is_it: impl Fn(&str) -> bool) -> Option<&str> {
    let slashes = path.rmatch_indices('/').map(|(at, _)| at + 1);
    let mut folders = slashes.chain([0]).map(|end| &path[..end]);
    folders.find(|folder| is_it(folder))
}
