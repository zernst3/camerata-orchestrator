//! Which roles the people outside have beside their own: `grant web_user to anon` hands them every
//! right of `web_user`.

use std::collections::{BTreeMap, BTreeSet};

use super::function_access::Stmt;
use super::sql_parse::{parse_ident, skip_ws};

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
