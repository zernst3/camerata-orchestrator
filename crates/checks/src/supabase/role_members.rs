//! Which roles the people outside have beside their own: `grant web_user to anon` hands them every
//! right of `web_user`.

use std::collections::{BTreeMap, BTreeSet};

use super::do_block::{has_word, one_line, DoBlock};
use super::function_access::Stmt;
use super::splitter::split_statements;
use super::sql_parse::{parse_ident, skip_ws};
use super::sql_quotes::strip_sql_comments;

/// The members of each role, from the statements replayed so far.
#[derive(Debug, Clone, Default)]
pub(super) struct Roles {
    members: BTreeMap<String, BTreeSet<String>>,
}

impl Roles {
    /// Apply one statement, when it makes a role a member of another. `closes`: it surely runs, so a
    /// `REVOKE` counts too.
    pub(super) fn apply(&mut self, stmt: &Stmt<'_>, closes: bool) {
        let start = skip_ws(stmt.upper, 0);
        if let Some(i) = stmt.words(start, &["GRANT"]) {
            let (groups, i) = stmt.names(i);
            if let Some(i) = stmt.words(i, &["TO"]) {
                self.add(&groups, &stmt.roles(i));
            }
        } else if let Some(i) = stmt.words(start, &["REVOKE"]).filter(|_| closes) {
            let (groups, i) = stmt.names(i);
            if let Some(i) = stmt.words(i, &["FROM"]) {
                let gone = stmt.roles(i);
                for group in groups {
                    let members = self.members.entry(group).or_default();
                    members.retain(|m| !gone.contains(m));
                }
            }
        } else if let Some(i) = stmt.words(start, &["CREATE"]) {
            let kinds = ["ROLE", "USER", "GROUP"];
            let made = kinds.iter().find_map(|kind| stmt.words(i, &[kind]));
            if let Some((name, i)) = made.and_then(|i| parse_ident(stmt.raw, i)) {
                self.options(stmt, &name, i);
            }
        } else if let Some(i) = stmt.words(start, &["ALTER", "GROUP"]) {
            if let Some((name, i)) = parse_ident(stmt.raw, i) {
                if let Some(i) = stmt.words(i, &["ADD", "USER"]) {
                    self.add(&[name], &stmt.names(i).0);
                }
            }
        }
    }

    /// `CREATE ROLE name ... IN ROLE groups ROLE members ADMIN members`.
    fn options(&mut self, stmt: &Stmt<'_>, name: &str, from: usize) {
        let own = [name.to_string()];
        let mut i = from;
        while i < stmt.raw.len() {
            let groups = ["ROLE", "GROUP"]
                .iter()
                .find_map(|kind| stmt.words(i, &["IN", kind]));
            let members = ["ROLE", "USER", "ADMIN"]
                .iter()
                .find_map(|kind| stmt.words(i, &[kind]));
            if let Some(after) = groups {
                let (groups, after) = stmt.names(after);
                self.add(&groups, &own);
                i = after.max(i + 1);
            } else if let Some(after) = members {
                let (members, after) = stmt.names(after);
                self.add(&own, &members);
                i = after.max(i + 1);
            } else {
                i += 1;
            }
        }
    }

    fn add(&mut self, groups: &[String], members: &[String]) {
        for group in groups {
            let known = self.members.entry(group.clone()).or_default();
            known.extend(members.iter().cloned());
        }
    }

    /// Every role whose rights `anon`, `authenticated` or everybody has, those three included.
    pub(super) fn outside(&self) -> BTreeSet<String> {
        let start = ["anon", "authenticated", "public"];
        let mut found: BTreeSet<String> = start.iter().map(ToString::to_string).collect();
        loop {
            let more: Vec<String> = self
                .members
                .iter()
                .filter(|(group, members)| !found.contains(*group) && !found.is_disjoint(members))
                .map(|(group, _)| group.clone())
                .collect();
            if more.is_empty() {
                return found;
            }
            found.extend(more);
        }
    }
}

type File = (String, String);

/// Whether these files leave open who else has the rights of a role: one makes or changes a role,
/// makes one a member of another or hands something over to another owner. Then nobody can tell from
/// a `REVOKE` alone that a table is out of reach. `beside`: files that no replay of the table reads,
/// in which a right given on a table or a schema counts, too.
pub(super) fn other_ways(files: &[&File], beside: &[&File]) -> bool {
    let holds = |files: &[&File], asks: fn(&str) -> bool| {
        files.iter().any(|(_, content)| {
            let mut all = split_statements(content).into_iter();
            all.any(|stmt| asks(&strip_sql_comments(&stmt.text)))
        })
    };
    let names_a_role = |files| holds(files, brings_in_a_role);
    names_a_role(files) || names_a_role(beside) || holds(beside, gives_a_right)
}

fn brings_in_a_role(statement: &str) -> bool {
    let text = one_line(statement).replace('"', "");
    if DoBlock::read(statement).is_some() {
        let words = ["role", "user", "group", "owner", "authorization"];
        let member = text.contains("grant ") && !text.contains(" on ");
        return member || words.iter().any(|word| has_word(&text, word));
    }
    let words: Vec<&str> = text.split(' ').collect();
    let other_owner = || {
        let owner = text.split(" owner to ").nth(1);
        owner.is_some_and(|owner| owner.trim_end_matches(';').trim() != "postgres")
    };
    match words.as_slice() {
        ["grant", ..] => !words.contains(&"on"),
        // `alter role authenticator set statement_timeout = '8s'`
        ["alter", "role" | "user", _, "set" | "reset" | "in", ..] => false,
        ["create" | "alter", "role" | "user" | "group", ..] | ["reassign", ..] => true,
        ["create", "schema", ..] => words.contains(&"authorization"),
        ["set", "role", ..] | ["set", "local" | "session", "role" | "authorization", ..] => true,
        ["alter", ..] => other_owner(),
        _ => false,
    }
}

/// `GRANT` on anything but functions and sequences to anybody but the server, or any in a block.
fn gives_a_right(statement: &str) -> bool {
    let text = one_line(statement).replace('"', "");
    let Some((before, given)) = text.split_once("grant ") else {
        return false;
    };
    if before.starts_with("do ") {
        return true;
    }
    let others = ["function", "functions", "routines", "sequence", "sequences"];
    let to = given.rsplit(" to ").next().unwrap_or_default();
    let mut to = to.trim_end_matches(';').split(',').map(str::trim);
    (before.is_empty() || before.starts_with("alter default privileges "))
        && !others.iter().any(|word| has_word(given, word))
        && !to.all(|role| matches!(role, "service_role" | "postgres"))
}
