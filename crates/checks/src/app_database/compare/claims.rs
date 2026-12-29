//! What the models of the app claim against what the migrations make: each column, and the rules on
//! it that code relies on.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{
    Claim, Claimed, Column, Comparison, Name, RepoDatabase, Rule, Schema, Table, What, Why,
};

use crate::app_database::models::NAMED_BY_A_MODEL;

use super::look::{self, Database, Found, Look, Seen};
use super::{reasons, Pass};

const MOSTLY_ELSEWHERE: &str =
    "no folder of migrations makes most of the tables of this model, so \
                                nothing says what the database really has";
const MAY_BE_SET: &str =
    "a statement that may not have run makes the column required, and nothing shows whether it did";

/// The columns of one table of a model, with every claim on it.
type Claims<'a> = BTreeMap<&'a Name, Vec<&'a Claim>>;

/// Compare the claims of all models, and put what that gives beside what the queries gave.
pub(super) fn add(to: &mut Comparison, repos: &BTreeMap<String, RepoDatabase>) {
    if repos.values().all(|found| found.claims.is_empty()) {
        return;
    }
    let repos = as_a_model_sees_them(repos);
    let look = Look::new(&repos);
    let mut pass = Pass::new(&look);
    pass.by_model = true;
    to.models = compare(&mut pass, &repos);
    to.differences.extend(pass.differences);
    to.not_compared.extend(pass.not_compared);
    to.not_compared.sort();
    to.in_types_only.extend(pass.in_types_only);
}

/// Gives the number of tables that were compared.
fn compare<'a>(pass: &mut Pass<'a>, repos: &'a BTreeMap<String, RepoDatabase>) -> usize {
    let mut compared = 0;
    for (repo, found) in repos {
        let mut models: BTreeMap<&str, Claims<'a>> = BTreeMap::new();
        for claim in &found.claims {
            let tables = models.entry(claim.model.as_str()).or_default();
            tables.entry(&claim.table).or_default().push(claim);
        }
        pass.repo = repo;
        for (folder, tables) in models {
            compared += model(pass, folder, &tables);
        }
    }
    compared
}

fn model<'a>(pass: &mut Pass<'a>, folder: &str, tables: &Claims<'a>) -> usize {
    let first = tables.values().flatten().next();
    let Some(first) = first else {
        return 0;
    };
    pass.place = Some(&first.place);
    pass.does = &[];
    let Some((repo, schema)) = schema_of(pass.look, pass.repo, folder, tables) else {
        // Without a table of its own in any file the model is the schema, and it claims nothing.
        if pass.look.schemas().any(|(_, s)| makes(s, tables) > 0) {
            pass.leave_open(None, MOSTLY_ELSEWHERE);
        }
        return 0;
    };
    let database: Database<'a> = Some((repo, schema.database.as_str()));
    let seen: Vec<(&Vec<&'a Claim>, Seen<'a>)> = tables
        .iter()
        .map(|(name, claims)| (claims, pass.look.table(database, name)))
        .collect();
    let never = |s: &&(&Vec<&Claim>, Seen<'_>)| matches!(s.1, Seen::Never(_));
    let is_described = seen.iter().filter(never).count() < super::SEVERAL;
    let mut compared = 0;
    for ((name, _), (claims, seen)) in tables.iter().zip(seen) {
        let Some(first) = claims.first() else {
            continue;
        };
        pass.place = Some(&first.place);
        let said = Some(name.to_string());
        match &seen {
            Seen::Found { tables, .. } => {
                compared += 1;
                let table = tables.iter().find(|(_, t)| t.made).map(|(_, t)| *t);
                for claim in claims {
                    column(pass, database, (&seen, table), claim);
                }
            }
            Seen::Hidden(why) => pass.leave_open(said, &of_a_model(why)),
            Seen::NotMade => {
                let why = "the schema files change this table and none of them makes it";
                pass.leave_open(said, why);
            }
            Seen::Gone(gone) => {
                compared += 1;
                pass.missing(What::Table, name, (None, None), gone.clone());
            }
            Seen::Never(_) if !is_described => {
                pass.leave_open(said, reasons::NOT_DESCRIBED);
            }
            Seen::Never(other_spelling) => {
                compared += 1;
                let gone = look::Gone {
                    other_spelling: other_spelling.clone(),
                    ..look::Gone::never()
                };
                pass.missing(What::Table, name, (None, None), gone);
            }
        }
    }
    compared
}

/// The schema that makes the most of the tables, when it makes half of them or more. Of two that
/// make as many it is the one that stands closest to the model.
fn schema_of<'a>(
    look: &Look<'a>,
    repo: &str,
    folder: &str,
    tables: &Claims<'_>,
) -> Option<(&'a str, &'a Schema)> {
    let near = |(of, schema): &(&str, &Schema)| {
        let both = folder.split('/').zip(schema.database.split('/'));
        (*of == repo, both.take_while(|(a, b)| a == b).count())
    };
    let best = look
        .schemas()
        .max_by_key(|one| (makes(one.1, tables), near(one)))?;
    (makes(best.1, tables) * 2 >= tables.len()).then_some(best)
}

fn makes(schema: &Schema, tables: &Claims<'_>) -> usize {
    let own = schema.tables.iter().filter(|t| t.made);
    let own: BTreeSet<_> = own.map(|t| &t.name).collect();
    tables.keys().filter(|name| own.contains(*name)).count()
}

/// The reason why a name may be elsewhere speaks of a client. A model has none.
fn of_a_model(why: &str) -> String {
    why.replace(
        "the project of its client is the one in",
        "its migrations are the ones in",
    )
}

fn column<'a>(
    pass: &mut Pass<'a>,
    database: Database<'a>,
    (seen, table): (&Seen<'a>, Option<&'a Table>),
    claim: &'a Claim,
) {
    pass.place = Some(&claim.place);
    let look = pass.look;
    let said = || Some(format!("{}.{}", claim.table, claim.column));
    let rule = match &claim.says {
        Claimed::Exists => {
            return match look.column(database, seen, &claim.table, &claim.column) {
                Found::There => {
                    if let Some(why) = look.may_be_gone(database, &claim.table, Some(&claim.column))
                    {
                        pass.leave_open(said(), &why);
                    }
                }
                Found::Hidden(why) => pass.leave_open(said(), &of_a_model(&why)),
                Found::Gone(gone) => {
                    pass.missing(
                        What::Column,
                        &claim.table,
                        (Some(&claim.column), None),
                        gone,
                    );
                }
            };
        }
        Claimed::Required => Rule::Required,
        Claimed::Unique => Rule::Unique,
        Claimed::ForeignKey(to) => Rule::ForeignKey(to.clone()),
    };
    // A rule on a column that is not there is no difference of its own.
    let Some(table) = table else { return };
    let mut own = table.columns.iter().filter(|c| c.name == claim.column);
    let Some(there) = own.next() else { return };
    if has(table, there, &rule) {
        return;
    }
    if rule == Rule::Required && there.may_be_required {
        return pass.leave_open(said(), MAY_BE_SET);
    }
    if let Some(why) = look.may_change(database, &claim.table, &claim.column) {
        return pass.leave_open(said(), &why);
    }
    let gone = look::Gone {
        why: Why::OnlyInModel(rule),
        at: database.map(|(repo, _)| (repo, &there.place)),
        other_spelling: None,
    };
    pass.missing(
        What::Column,
        &claim.table,
        (Some(&claim.column), None),
        gone,
    );
}

fn has(table: &Table, column: &Column, rule: &Rule) -> bool {
    match rule {
        Rule::Required => column.required,
        Rule::Unique => column.unique,
        Rule::ForeignKey(to) => {
            let mut keys = table.foreign_keys.iter();
            keys.any(|key| key.to.name == to.name && key.columns.contains(&column.name))
        }
    }
}

/// The repositories as a model sees them. What a model hides is left out, because it is the model
/// that is compared. What migrations in code may make counts for every folder of SQL beside them.
fn as_a_model_sees_them(repos: &BTreeMap<String, RepoDatabase>) -> BTreeMap<String, RepoDatabase> {
    let mut repos = repos.clone();
    for found in repos.values_mut() {
        for schema in &mut found.schemas {
            schema.not_read.retain(|n| n.reason != NAMED_BY_A_MODEL);
        }
        let in_code = found.schemas.iter().filter(|s| !look::makes_something(s));
        let in_code: Vec<_> = in_code.flat_map(|s| s.not_read.clone()).collect();
        let made = found.schemas.iter_mut();
        for schema in made.filter(|s| look::makes_something(s)) {
            schema.not_read.extend(in_code.iter().cloned());
        }
    }
    repos
}
