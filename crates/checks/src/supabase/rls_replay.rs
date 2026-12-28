//! The statements that change the protection of a table without naming Row Level Security for it:
//! rights, a move to another schema and `DO` blocks. The timeline replays them between the plain
//! statements, in the same order. An event trigger protects no table here: which tables it reaches
//! depends on more than its text.

use std::collections::{BTreeMap, BTreeSet};

use super::function_access::Stmt;
use super::rls_blocks::{Block, Step};
use super::rls_loops::EachTable;
use super::splitter::SqlStatement;
use super::sql_parse::{parse_ident, parse_qualified_name, skip_ws, ParsedStmt};
use super::table_rights::RightsReplay;
use super::timeline::{
    apply_statement, Location, ProtectionEvent, ProtectionKind, TableState, Timeline,
};

/// What a table made from now on starts with.
#[derive(Debug, Clone, Default)]
pub(super) struct Replay {
    pub(super) rights: RightsReplay,
    /// The last block or event trigger that may switch Row Level Security on and isn't read in full.
    /// A finding names it.
    pub(super) not_read: Option<Location>,
    /// The blocks that may write a policy which the timeline doesn't hold, in order.
    pub(super) policies_not_read: Vec<Location>,
}

impl Replay {
    /// A table that a `CREATE TABLE` makes. `is_new`: no `IF NOT EXISTS` leaves an older table in
    /// place.
    pub(super) fn on_new_table(&mut self, state: &mut TableState, is_new: bool) {
        let name = (state.schema.clone(), state.table.clone());
        state.rights = self.rights.of_new_table(&name, is_new);
    }

    /// A table that another statement names first.
    pub(super) fn on_known_table(&mut self, state: &mut TableState) {
        let name = (state.schema.clone(), state.table.clone());
        state.rights = self.rights.of_new_table(&name, false);
    }
}

impl Timeline {
    /// Whether a statement that may never have run against this database changes anything. What it
    /// takes away stays, unless the same file made it: then both ran or neither did.
    pub(super) fn may_apply(
        &mut self,
        file: &str,
        line: usize,
        stays: bool,
        stmt: &ParsedStmt,
    ) -> bool {
        let (schema, table) = match stmt {
            ParsedStmt::CreateTable { schema, table, .. }
            | ParsedStmt::DropTable { schema, table }
            | ParsedStmt::AlterRls {
                schema,
                table,
                enabled: true,
            } => (schema, table),
            ParsedStmt::RenameTable { schema, from, .. } => (schema, from),
            _ => return true,
        };
        let Some(state) = self.tables.get_mut(&(schema.clone(), table.clone())) else {
            return true;
        };
        let set_at = state.rls_established_at.as_ref();
        if stays && set_at.unwrap_or(&state.created_at).file == file {
            return true;
        }
        if stays && matches!(stmt, ParsedStmt::AlterRls { .. }) && !state.rls_enabled {
            state.rls_unsure = Some(Location {
                file: file.to_string(),
                line,
            });
        }
        false
    }

    /// Gives every table the roles that people outside are members of.
    pub(super) fn settle_rights(&mut self) {
        let through = self.replay.rights.through();
        for state in self.tables.values_mut() {
            state.rights.reach_through(&through);
        }
    }

    /// Replay a statement that [`super::sql_parse`] has no form for. Anything else is left alone.
    /// `in_series`: its file surely runs. `stays`: nothing in the file undoes it. With both, what it
    /// takes away is gone.
    pub(super) fn replay_other(
        &mut self,
        file: &str,
        definition: &SqlStatement,
        in_series: bool,
        stays: bool,
    ) {
        let closes = in_series && stays;
        let raw: Vec<char> = definition.text.chars().collect();
        let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
        let stmt = Stmt {
            raw: &raw,
            upper: &upper,
        };
        let at = |line: usize| Location {
            file: file.to_string(),
            line: definition.line + line,
        };
        let start = skip_ws(&upper, 0);
        let first = |words: &[&str]| stmt.words(start, words);
        if first(&["DO"]).is_some() {
            let schemas: BTreeSet<String> = self.tables.keys().map(|(s, _)| s.clone()).collect();
            let schemas: Vec<String> = schemas.into_iter().collect();
            if let Some(block) = Block::read(&definition.text, &schemas) {
                self.run_block(&block, in_series, stays, at);
            }
        } else if first(&["GRANT"]).is_some()
            || first(&["REVOKE"]).is_some()
            || first(&["ALTER", "DEFAULT", "PRIVILEGES"]).is_some()
            || ["ROLE", "USER", "GROUP"]
                .iter()
                .any(|kind| first(&["CREATE", kind]).is_some())
            || first(&["ALTER", "GROUP"]).is_some()
        {
            self.change_rights(&stmt, closes, &at(0));
        } else if first(&["CREATE"]).is_some() {
            let lower = definition.text.to_lowercase();
            if lower.contains("event_trigger") && lower.contains("enable row level security") {
                self.replay.not_read = Some(at(0));
            }
        } else if !closes {
            // The rest moves or drops tables.
        } else if let Some(i) = first(&["ALTER", "TABLE"]) {
            self.move_table(&stmt, i);
        } else if let Some(i) = first(&["DROP", "SCHEMA"]) {
            let i = stmt.words(i, &["IF", "EXISTS"]).unwrap_or(i);
            let schemas = stmt.names(i).0;
            self.tables
                .retain(|(schema, _), _| !schemas.contains(schema));
        }
    }

    fn change_rights(&mut self, stmt: &Stmt<'_>, closes: bool, at: &Location) {
        let tables = self.tables.iter_mut().map(|(k, t)| (k, &mut t.rights));
        self.replay.rights.apply(stmt, closes, at, tables);
    }

    /// `ALTER TABLE name SET SCHEMA other`.
    fn move_table(&mut self, stmt: &Stmt<'_>, i: usize) {
        let i = stmt.words(i, &["IF", "EXISTS"]).unwrap_or(i);
        let i = stmt.words(i, &["ONLY"]).unwrap_or(i);
        let Some((name, after)) = parse_qualified_name(stmt.raw, i) else {
            return;
        };
        let Some((schema, _)) = stmt
            .words(after, &["SET", "SCHEMA"])
            .and_then(|i| parse_ident(stmt.raw, i))
        else {
            return;
        };
        if let Some(mut state) = self.tables.remove(&name) {
            state.schema.clone_from(&schema);
            self.tables.insert((schema, name.1), state);
        }
    }

    fn run_block(
        &mut self,
        block: &Block,
        in_series: bool,
        stays: bool,
        at: impl Fn(usize) -> Location,
    ) {
        let closes = in_series && stays;
        for step in &block.steps {
            match step {
                Step::Plain { stmt, sure, line } => {
                    self.run_plain(stmt, *sure && closes, &at(*line));
                }
                Step::Rights { text, line } => {
                    let raw: Vec<char> = text.chars().collect();
                    let upper: Vec<char> = raw.iter().map(|c| c.to_ascii_uppercase()).collect();
                    let stmt = Stmt {
                        raw: &raw,
                        upper: &upper,
                    };
                    self.change_rights(&stmt, closes, &at(*line));
                }
                Step::EnableEach(tables) => self.enable_each(tables, closes, stays, &at(0)),
                Step::MayDisable(statement) => {
                    for (name, state) in &mut self.tables {
                        if block.may_reach(statement, &name.0, &name.1) {
                            state.may_be_off(&at(statement.line));
                        }
                    }
                }
            }
        }
        if block.switch_not_read {
            self.replay.not_read = Some(at(0));
        }
        if block.policy_not_read {
            self.replay.policies_not_read.push(at(0));
        }
    }

    /// A loop that switches Row Level Security on for `tables`. In a file that may not run it counts
    /// as the plain statement does there.
    fn enable_each(&mut self, tables: &EachTable, closes: bool, stays: bool, at: &Location) {
        let known = self.tables.keys();
        let reached = known.filter(|(schema, table)| tables.holds(schema, table));
        for name in reached.cloned().collect::<Vec<_>>() {
            let plain = ParsedStmt::AlterRls {
                schema: name.0.clone(),
                table: name.1.clone(),
                enabled: true,
            };
            if !closes && !self.may_apply(&at.file, at.line, stays, &plain) {
                continue;
            }
            let Some(state) = self.tables.get_mut(&name) else {
                continue;
            };
            state.rls_maybe_off = None;
            if !state.rls_enabled {
                state.rls_enabled = true;
                state.rls_unsure = None;
                state.rls_established_at = Some(at.clone());
                state.rls_by = Some(at.clone());
            }
        }
    }

    /// A statement in a block. It counts for tables that are known already: a block makes none.
    fn run_plain(&mut self, stmt: &ParsedStmt, sure: bool, at: &Location) {
        let (schema, table) = match stmt {
            ParsedStmt::AlterRls { schema, table, .. }
            | ParsedStmt::CreatePolicy { schema, table, .. }
            | ParsedStmt::DropPolicy { schema, table, .. } => (schema, table),
            _ => return,
        };
        let Some(state) = self.tables.get_mut(&(schema.clone(), table.clone())) else {
            return;
        };
        if !sure {
            match stmt {
                ParsedStmt::AlterRls { enabled: false, .. } => state.may_be_off(at),
                ParsedStmt::DropPolicy { name, .. } if state.policies_by_block.contains(name) => {
                    state.policies.retain(|p| p.name != *name);
                }
                _ => {}
            }
            return;
        }
        // What a plain statement set already stays with that statement.
        let kept = match stmt {
            ParsedStmt::AlterRls { enabled: true, .. } => {
                state.rls_enabled && state.rls_by.is_none()
            }
            ParsedStmt::CreatePolicy { name, .. } => {
                let plain = !state.policies_by_block.contains(name);
                plain && state.policies.iter().any(|p| p.name == *name)
            }
            _ => false,
        };
        if kept {
            state.rls_maybe_off = None;
            return;
        }
        apply_statement(self, &at.file, at.line, stmt.clone());
        let Some(state) = self.tables.get_mut(&(schema.clone(), table.clone())) else {
            return;
        };
        match stmt {
            ParsedStmt::AlterRls { enabled: true, .. } => state.rls_by = Some(at.clone()),
            ParsedStmt::CreatePolicy { name, .. } => state.policies_by_block.push(name.clone()),
            _ => {}
        }
    }
}

impl TableState {
    /// A statement at `at` may switch Row Level Security off. What only a block switched on is as
    /// good as off then.
    fn may_be_off(&mut self, at: &Location) {
        if self.rls_by.take().is_some() {
            self.rls_enabled = false;
        } else if self.rls_enabled {
            self.rls_maybe_off = Some(at.clone());
        }
    }
}

/// Whether a plain statement at `at` switched Row Level Security off for the table.
pub(super) fn switched_off_at(
    events: &BTreeMap<String, Vec<ProtectionEvent>>,
    state: &TableState,
    at: &Location,
) -> bool {
    events.get(&at.file).is_some_and(|events| {
        events.iter().any(|ev| {
            ev.kind == ProtectionKind::Rls
                && ev.schema == state.schema
                && ev.object == state.table
                && !ev.enabled
                && ev.line == at.line
        })
    })
}
