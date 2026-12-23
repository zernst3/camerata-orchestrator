//! What people outside may do with a table: the rights of `anon`, `authenticated` and `public`,
//! replayed from `GRANT`, `REVOKE` and `ALTER DEFAULT PRIVILEGES`.
//!
//! Older Supabase projects gave `anon` and `authenticated` every right on each new table in the
//! schema `public`, and no migration shows whether this project did. So a table there starts with
//! all of them, and only a revoke takes them away. In another schema nobody outside has a right
//! until a statement gives one.
//!
//! A right reaches people outside through a role that they are members of, too
//! ([`super::role_members`]).

use std::collections::{BTreeMap, BTreeSet};

use super::function_access::Stmt;
use super::role_members::Roles;
use super::sql_parse::{parse_ident, parse_qualified_name, skip_ws};
use super::sql_quotes::closing_paren;
use super::timeline::Location;

const API_ROLES: &[&str] = &["anon", "authenticated"];
const OUTSIDE: &[&str] = &["anon", "authenticated", "public"];
const SERVER: &str = "service_role";
/// The migrations run as this role, so it owns what they make.
const OWNER: &str = "postgres";

const READ: u8 = 1;
const CHANGE: u8 = 2 | 4 | 8;
const EVERY: u8 = READ | CHANGE;

/// The rights on one table, as a set of `SELECT`, `INSERT`, `UPDATE` and `DELETE` for each role.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableRights {
    held: BTreeMap<String, u8>,
    /// More roles that people outside have.
    through: BTreeSet<String>,
    /// Whether anything shows who has rights on the table.
    shown: bool,
    /// The last statement that gave or took a right of people outside names this table.
    about_this: bool,
    /// What a statement gave to a role outside, by any form of `GRANT`.
    given: u8,
    /// Given to `anon` or `authenticated` by a statement that names this table, and where.
    named: u8,
    named_at: Option<Location>,
    /// The same for `service_role`. A dump and the diff of the Supabase command line write the
    /// grants of all roles for every table, so what the server role gets too says nothing.
    server: u8,
}

/// What people outside can do with a table when nothing else holds them back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outside {
    Nothing,
    /// They can only read it, and a statement about exactly this table says so.
    ReadOnly,
    /// They can change it, or a statement about all tables lets them read it.
    Change,
    /// No file says.
    NotShown,
}

impl TableRights {
    pub(super) fn outside(&self) -> Outside {
        let named = OUTSIDE.iter().filter_map(|role| self.held.get(*role));
        let own = named.fold(0, |sum, one| sum | one);
        let more = self.through.iter().filter_map(|role| self.held.get(role));
        let all = more.fold(own, |sum, one| sum | one);
        if all & CHANGE != 0 || (all & READ != 0 && !(self.about_this && own & READ != 0)) {
            Outside::Change
        } else if all & READ != 0 {
            Outside::ReadOnly
        } else if self.shown {
            Outside::Nothing
        } else {
            Outside::NotShown
        }
    }

    /// Whether a role that no Supabase project has by itself holds a right on it. The files do not
    /// show who may act as that role.
    pub(super) fn held_by_another_role(&self) -> bool {
        let mut held = self.held.iter().filter(|(_, verbs)| **verbs != 0);
        held.any(|(role, _)| !is_known(role) && role != OWNER)
    }

    /// `roles`: every role whose rights people outside have.
    pub(super) fn reach_through(&mut self, roles: &BTreeSet<String>) {
        self.through.clone_from(roles);
    }

    /// Whether a statement gives people outside a right, beside what the project may have given.
    pub(super) fn given_by_a_statement(&self) -> bool {
        let more = self.through.iter().filter(|role| !is_known(role));
        let more = more.filter_map(|role| self.held.get(role));
        self.given != 0 || more.fold(0, |sum, one| sum | one) != 0
    }

    /// Where a migration gives `anon` or `authenticated` a right on exactly this table.
    pub(super) fn given_by_name(&self) -> Option<&Location> {
        (self.named & !self.server != 0)
            .then_some(self.named_at.as_ref())
            .flatten()
    }

    fn apply(&mut self, change: &Change, by_name: bool, at: &Location) {
        for (role, verbs) in &change.roles {
            let held = self.held.entry(role.clone()).or_default();
            if change.grant {
                *held |= verbs;
            } else {
                *held &= !verbs;
            }
            let api = API_ROLES.contains(&role.as_str());
            // A role in between hides whether somebody decided it for this table.
            if OUTSIDE.contains(&role.as_str()) {
                self.about_this = by_name;
            }
            if OUTSIDE.contains(&role.as_str()) {
                self.shown = true;
                self.given = if change.grant {
                    self.given | verbs
                } else {
                    self.given & !verbs
                };
            }
            if !change.grant && api {
                self.named &= !verbs;
            } else if by_name && api {
                self.named |= verbs;
                self.named_at.get_or_insert_with(|| at.clone());
            } else if by_name && role == SERVER {
                self.server |= verbs;
            }
        }
    }
}

/// `GRANT` or `REVOKE` of some rights, for the roles that matter here.
#[derive(Debug, Clone)]
struct Change {
    grant: bool,
    roles: BTreeMap<String, u8>,
}

type Name = (String, String);

/// The rights a new table starts with, and what was said about tables not made yet.
#[derive(Debug, Clone, Default)]
pub struct RightsReplay {
    everywhere: BTreeMap<String, u8>,
    by_schema: BTreeMap<String, BTreeMap<String, u8>>,
    /// Schemas by the roles that lost `USAGE` on them.
    closed: BTreeMap<String, BTreeSet<String>>,
    /// Schemas that another role than the known ones may use.
    shared: BTreeSet<String>,
    /// The files leave open who has the rights of a role ([`super::role_members::other_ways`]).
    pub(super) other_ways: bool,
    held: BTreeMap<Name, Vec<(Change, Location)>>,
    roles: Roles,
}

impl RightsReplay {
    /// The rights of the table `name` at the moment it is created, or first named. `is_new`: a
    /// plain `CREATE TABLE` makes it, so what was taken away before was about another one.
    pub(super) fn of_new_table(&mut self, name: &Name, is_new: bool) -> TableRights {
        let mut rights = TableRights {
            held: self.everywhere.clone(),
            shown: name.0 == "public" || self.everywhere.keys().any(|role| is_known(role)),
            ..TableRights::default()
        };
        let in_schema = self.by_schema.get(&name.0);
        if let Some(verbs) = in_schema {
            rights.shown = true;
            for (role, verbs) in verbs {
                *rights.held.entry(role.clone()).or_default() |= verbs;
                if name.0 != "public" && is_known(role) {
                    rights.given |= verbs;
                }
            }
        } else if name.0 == "public" {
            for role in API_ROLES {
                rights.held.insert((*role).to_string(), EVERY);
            }
        }
        for (change, at) in self.held.remove(name).unwrap_or_default() {
            if change.grant || !is_new {
                rights.apply(&change, true, &at);
            }
        }
        rights
    }

    /// Whether nobody outside may use anything in `schema`.
    pub(super) fn is_closed(&self, schema: &str) -> bool {
        let lost = self
            .closed
            .get(schema)
            .filter(|_| !self.shared.contains(schema));
        lost.is_some_and(|roles| OUTSIDE.iter().all(|role| roles.contains(*role)))
    }

    /// The roles beside the three known ones whose rights people outside have.
    pub(super) fn through(&self) -> BTreeSet<String> {
        self.roles.outside()
    }

    /// Apply one statement, when it is about rights. `table` gives the rights of a known table.
    /// `closes`: it surely runs, so that a `REVOKE` counts too.
    pub(super) fn apply<'t>(
        &mut self,
        stmt: &Stmt<'_>,
        closes: bool,
        at: &Location,
        tables: impl Iterator<Item = (&'t Name, &'t mut TableRights)>,
    ) {
        let start = skip_ws(stmt.upper, 0);
        self.roles.apply(stmt, closes);
        if let Some(i) = stmt.words(start, &["ALTER", "DEFAULT", "PRIVILEGES"]) {
            self.defaults(stmt, i, closes);
            return;
        }
        let Some((grant, verbs, i)) = verbs(stmt, start).filter(|v| v.0 || closes) else {
            return;
        };
        if let Some(i) = stmt.words(i, &["SCHEMA"]) {
            let uses = (start..i).any(|i| {
                let word = |word| stmt.words(i, &[word]).is_some();
                word("USAGE") || word("ALL")
            });
            let (schemas, i) = stmt.names(i);
            for role in roles(stmt, i, grant).into_iter().filter(|_| uses) {
                if grant && !is_known(&role) && role != OWNER {
                    self.shared.extend(schemas.iter().cloned());
                }
                for schema in &schemas {
                    let lost = self.closed.entry(schema.clone()).or_default();
                    if grant {
                        lost.remove(&role);
                    } else {
                        lost.insert(role.clone());
                    }
                }
            }
            return;
        }
        if let Some(i) = stmt.words(i, &["ALL", "TABLES", "IN", "SCHEMA"]) {
            let (schemas, i) = stmt.names(i);
            let change = change(stmt, i, grant, verbs);
            for (name, rights) in tables {
                if schemas.contains(&name.0) {
                    rights.apply(&change, false, at);
                }
            }
            return;
        }
        let (names, i) = table_names(stmt, i);
        let change = change(stmt, i, grant, verbs);
        let mut missing: BTreeSet<Name> = names.into_iter().collect();
        for (name, rights) in tables {
            if missing.remove(name) {
                rights.apply(&change, true, at);
            }
        }
        // File names do not always sort in the order the files ran.
        for name in missing {
            let held = self.held.entry(name).or_default();
            held.push((change.clone(), at.clone()));
        }
    }

    /// `ALTER DEFAULT PRIVILEGES [FOR ROLE ...] [IN SCHEMA ...] GRANT|REVOKE ... ON TABLES`.
    fn defaults(&mut self, stmt: &Stmt<'_>, mut i: usize, closes: bool) {
        let for_role = stmt
            .words(i, &["FOR", "ROLE"])
            .or_else(|| stmt.words(i, &["FOR", "USER"]));
        // The migrations run as `postgres`, so what the defaults of another role take away is not
        // taken from their tables.
        let mut ours = true;
        if let Some(after) = for_role {
            let (owners, after) = stmt.names(after);
            let is_ours = |o: &String| matches!(o.as_str(), OWNER | "current_user");
            ours = owners.iter().any(is_ours);
            i = skip_ws(stmt.upper, after);
        }
        let mut schemas = Vec::new();
        if let Some(after) = stmt.words(i, &["IN", "SCHEMA"]) {
            (schemas, i) = stmt.names(after);
        }
        let Some((grant, verbs, i)) = verbs(stmt, i).filter(|v| v.0 || (closes && ours)) else {
            return;
        };
        let Some(i) = stmt.words(i, &["TABLES"]) else {
            return;
        };
        let change = change(stmt, i, grant, verbs);
        if schemas.is_empty() {
            // A revoke without a schema does not undo a default given for one.
            merge(&mut self.everywhere, &change);
        }
        for schema in schemas {
            let start = || {
                let api = API_ROLES.iter().filter(|_| schema == "public");
                api.map(|role| ((*role).to_string(), EVERY)).collect()
            };
            merge(
                self.by_schema.entry(schema.clone()).or_insert_with(start),
                &change,
            );
        }
    }
}

/// One of the roles that every Supabase project has for its API.
fn is_known(role: &str) -> bool {
    role == SERVER || OUTSIDE.contains(&role)
}

fn merge(rights: &mut BTreeMap<String, u8>, change: &Change) {
    for (role, verbs) in &change.roles {
        let held = rights.entry(role.clone()).or_default();
        if change.grant {
            *held |= verbs;
        } else {
            *held &= !verbs;
        }
    }
}

/// `GRANT|REVOKE <rights> ON`: whether it grants, which of the four rights, and what follows `ON`.
/// `REVOKE GRANT OPTION FOR` leaves the right itself alone and is not matched.
fn verbs(stmt: &Stmt<'_>, i: usize) -> Option<(bool, u8, usize)> {
    let (grant, mut i) = match stmt.words(i, &["GRANT"]) {
        Some(i) => (true, i),
        None => (false, stmt.words(i, &["REVOKE"])?),
    };
    if stmt.words(i, &["GRANT", "OPTION"]).is_some() {
        return None;
    }
    let mut found = 0;
    loop {
        let (word, after) = parse_ident(stmt.raw, i)?;
        found |= match word.as_str() {
            "select" => READ,
            "insert" => 2,
            "update" => 4,
            "delete" => 8,
            "all" => EVERY,
            _ => 0,
        };
        i = skip_ws(stmt.raw, after);
        if word == "all" {
            i = stmt.words(i, &["PRIVILEGES"]).unwrap_or(i);
        }
        // The columns of `UPDATE (title)`.
        if let Some(close) = closing_paren(stmt.raw, i) {
            // Taken from single columns, the right on the table stays.
            if !grant {
                return None;
            }
            i = skip_ws(stmt.raw, close + 1);
        }
        if stmt.raw.get(i) != Some(&',') {
            break;
        }
        i += 1;
    }
    Some((grant, found, stmt.words(i, &["ON"])?))
}

fn roles(stmt: &Stmt<'_>, i: usize, grant: bool) -> Vec<String> {
    match stmt.words(i, &[if grant { "TO" } else { "FROM" }]) {
        Some(i) => stmt.roles(i),
        None => Vec::new(),
    }
}

fn change(stmt: &Stmt<'_>, i: usize, grant: bool, verbs: u8) -> Change {
    let named = roles(stmt, i, grant).into_iter();
    Change {
        grant,
        roles: named.map(|role| (role, verbs)).collect(),
    }
}

/// `[TABLE] name, ...`, or nothing when the statement is about another kind of object.
fn table_names(stmt: &Stmt<'_>, i: usize) -> (Vec<Name>, usize) {
    const OTHER_KINDS: &[&str] = &[
        "ALL",
        "SEQUENCE",
        "FUNCTION",
        "PROCEDURE",
        "ROUTINE",
        "DATABASE",
        "DOMAIN",
        "FOREIGN",
        "LANGUAGE",
        "LARGE",
        "PARAMETER",
        "TABLESPACE",
        "TYPE",
    ];
    if OTHER_KINDS
        .iter()
        .any(|kind| stmt.words(i, &[kind]).is_some())
    {
        return (Vec::new(), i);
    }
    let mut i = stmt.words(i, &["TABLE"]).unwrap_or(i);
    let mut names = Vec::new();
    while let Some((name, after)) = parse_qualified_name(stmt.raw, i) {
        names.push(name);
        i = skip_ws(stmt.raw, after);
        if stmt.raw.get(i) != Some(&',') {
            break;
        }
        i += 1;
    }
    (names, i)
}
