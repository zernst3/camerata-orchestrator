//! What the models of the app claim against what the migrations make: each column, and the rules on
//! it that code relies on.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{
    Claim, Claimed, Column, Comparison, Difference, ForeignKey, Name, NotCompared, RepoDatabase,
    Rule, Schema, Table, What, Why,
};

use crate::app_database::models::NAMED_BY_A_MODEL;

use super::look::{self, Database, Found, Look, Seen};
use super::{reasons, Pass};

const MOSTLY_ELSEWHERE: &str =
    "no folder of migrations makes most of the tables of this model, so \
                                nothing says what the database really has";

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
    without_migrations(&mut to.not_compared, &repos);
    to.not_compared = super::once::each_once(std::mem::take(&mut to.not_compared));
    to.in_types_only.extend(pass.in_types_only);
}

/// Where no migrations make most of a model, each table that only the model names stays open for that
/// one cause. It is said once, with how many places ask for such a table.
fn without_migrations(all: &mut Vec<NotCompared>, repos: &BTreeMap<String, RepoDatabase>) {
    let causes: Vec<NotCompared> = all
        .iter()
        .filter(|one| one.reason == MOSTLY_ELSEWHERE)
        .cloned()
        .collect();
    for cause in causes {
        let Some(claims) = repos.get(&cause.repo).map(|found| &found.claims) else {
            continue;
        };
        let Some(first) = claims.iter().find(|c| c.place == cause.place) else {
            continue;
        };
        let own = claims.iter().filter(|c| c.model == first.model);
        let files: BTreeSet<&str> = own.map(|c| c.place.path.as_str()).collect();
        let is_of_it = |one: &NotCompared| {
            let at = one.reason.split_once(NAMED_BY_A_MODEL);
            let at = at.and_then(|(_, at)| at.strip_prefix(" ("));
            let path = at.and_then(|at| at.split(" line ").next());
            one.repo == cause.repo && path.is_some_and(|path| files.contains(path))
        };
        let more: usize = all.iter().filter(|o| is_of_it(o)).map(|o| 1 + o.more).sum();
        all.retain(|one| !is_of_it(one));
        if let Some(one) = all.iter_mut().find(|one| **one == cause) {
            one.more += more;
        }
    }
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
                // One thing that is not clear is said once, with every column it is about.
                let mut open: BTreeMap<String, Vec<&'a Claim>> = BTreeMap::new();
                let from = pass.differences.len();
                for claim in claims {
                    let why = column(pass, database, (&seen, table), claim);
                    if let Some(why) = why {
                        let of = open.entry(why).or_default();
                        if of.last().is_none_or(|last| last.column != claim.column) {
                            of.push(claim);
                        }
                    }
                }
                if !is_described {
                    made_by_hand(pass, name, from);
                }
                for (why, of) in open {
                    pass.place = of.first().map(|claim| &claim.place);
                    let columns: Vec<&str> = of.iter().map(|c| c.column.as_str()).collect();
                    pass.leave_open(Some(format!("{name}.{}", columns.join(", "))), &why);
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

/// Several columns of one table that no migration makes, in an app with several such tables: the
/// models fill this database and not the migrations, so the columns are one open point. One column
/// alone may as well be forgotten, and stays a difference.
fn made_by_hand(pass: &mut Pass<'_>, table: &Name, from: usize) {
    let is_new = |one: &Difference| {
        one.of == *table && one.what == What::Column && matches!(one.why, Why::NeverMade)
    };
    let own = pass.differences.split_off(from);
    let (new, other): (Vec<Difference>, Vec<Difference>) = own.into_iter().partition(is_new);
    if new.len() < super::SEVERAL {
        pass.differences.extend(new);
        pass.differences.extend(other);
        return;
    }
    pass.differences.extend(other);
    let names: Vec<&str> = new.iter().filter_map(|one| one.name.as_deref()).collect();
    let name = format!("{table}.{}", names.join(", "));
    if let Some(first) = new.first() {
        let open = pass.open(&first.place, Some(name), reasons::NOT_DESCRIBED);
        pass.not_compared.insert(open);
    }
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

/// Compare one claim. `Some` reason: it is not clear whether the database keeps it.
fn column<'a>(
    pass: &mut Pass<'a>,
    database: Database<'a>,
    (seen, table): (&Seen<'a>, Option<&'a Table>),
    claim: &'a Claim,
) -> Option<String> {
    pass.place = Some(&claim.place);
    let look = pass.look;
    let named = (Some(claim.column.as_str()), None);
    let rule = match &claim.says {
        Claimed::Exists => {
            return match look.column(database, seen, &claim.table, &claim.column) {
                Found::There => look.may_be_gone(database, &claim.table, Some(&claim.column)),
                Found::Hidden(why) => Some(of_a_model(&why)),
                Found::Gone(gone) => {
                    pass.missing(What::Column, &claim.table, named, gone);
                    None
                }
            };
        }
        Claimed::Required => Rule::Required,
        Claimed::Unique => Rule::Unique,
        Claimed::ForeignKey(to) => Rule::ForeignKey(to.clone()),
    };
    // A rule on a column that is not there is no difference of its own, and none on one that may not
    // be there.
    let may_be_gone_itself = look.may_be_gone(database, &claim.table, Some(&claim.column));
    let table = table.filter(|_| may_be_gone_itself.is_none())?;
    let there = table.columns.iter().find(|c| c.name == claim.column)?;
    if has(table, there, &rule) {
        return may_be_gone(table, there, &rule).map(str::to_string);
    }
    if rule == Rule::Required && there.may_be_required {
        return Some(reasons::MAY_BE_REQUIRED.to_string());
    }
    if let Rule::ForeignKey(to) = &rule {
        let mut gone = table.keys_removed.iter();
        if gone.any(|k| k.to.name == to.name && k.columns.contains(&claim.column)) {
            return Some(reasons::KEY_REMOVED.to_string());
        }
    }
    if let Some(why) = &table.not_whole {
        return Some(format!("not all of {} is read: {why}", claim.table));
    }
    if let Some(why) = look.may_change(database, &claim.table, &claim.column) {
        return Some(why);
    }
    let gone = look::Gone {
        why: Why::OnlyInModel(rule),
        at: database.map(|(repo, _)| (repo, &there.place)),
        other_spelling: None,
    };
    pass.missing(What::Column, &claim.table, named, gone);
    None
}

/// Why a rule that the files make may not be there any more.
fn may_be_gone(table: &Table, column: &Column, rule: &Rule) -> Option<&'static str> {
    match rule {
        Rule::Required => None,
        Rule::Unique => column
            .unique_may_be_gone
            .then_some(reasons::UNIQUE_MAY_BE_GONE),
        Rule::ForeignKey(to) => {
            let mut keys = keys_of(table, column, to);
            keys.all(|k| k.may_be_gone)
                .then_some(reasons::KEY_MAY_BE_GONE)
        }
    }
}

fn keys_of<'a>(
    table: &'a Table,
    column: &'a Column,
    to: &'a Name,
) -> impl Iterator<Item = &'a ForeignKey> {
    let keys = table.foreign_keys.iter();
    keys.filter(|key| key.to.name == to.name && key.columns.contains(&column.name))
}

fn has(table: &Table, column: &Column, rule: &Rule) -> bool {
    match rule {
        Rule::Required => column.required,
        Rule::Unique => column.unique,
        Rule::ForeignKey(to) => keys_of(table, column, to).next().is_some(),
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
