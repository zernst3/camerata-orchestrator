//! The statements that change the protection of a table without naming Row Level Security for it:
//! rights, a move to another schema, `DO` blocks and event triggers. The timeline replays them
//! between the plain statements, in the same order.

use std::collections::BTreeMap;

use super::function_access::Stmt;
use super::rls_blocks::{AutoEnable, Block, Does, Reach, Step};
use super::splitter::SqlStatement;
use super::sql_parse::{contains_kw_seq, parse_ident, parse_qualified_name, skip_ws, ParsedStmt};
use super::table_rights::RightsReplay;
use super::timeline::{
    apply_statement, Location, PolicyRecord, ProtectionEvent, ProtectionKind, TableState, Timeline,
};

/// What a table made from now on starts with.
#[derive(Debug, Clone, Default)]
pub(super) struct Replay {
    pub(super) rights: RightsReplay,
    /// Functions that switch Row Level Security on for the table an event is about.
    functions: BTreeMap<(String, String), AutoEnable>,
    /// Event triggers by name: the function each calls, and whether it is switched on.
    triggers: BTreeMap<String, ((String, String), bool)>,
}

impl Replay {
    /// A table that a `CREATE TABLE` makes: the rights it starts with, and what an event trigger
    /// does to it.
    pub(super) fn on_new_table(&mut self, state: &mut TableState) {
        self.on_known_table(state);
        let reach = self
            .triggers
            .values()
            .filter(|(_, on)| *on)
            .filter_map(|(function, _)| self.functions.get(function))
            .map(|f| f.reaches(&state.schema));
        for reach in reach {
            match reach {
                Reach::Sure => {
                    state.rls_enabled = true;
                    state.rls_by = Some(state.created_at.clone());
                }
                Reach::Unsure => state.rls_unsure = Some(state.created_at.clone()),
                Reach::No => {}
            }
        }
    }

    /// A table that another statement names first.
    pub(super) fn on_known_table(&mut self, state: &mut TableState) {
        let name = (state.schema.clone(), state.table.clone());
        state.rights = self.rights.of_new_table(&name);
    }
}

impl Timeline {
    /// Replay a statement that [`super::sql_parse`] has no form for. Anything else is left alone.
    pub(super) fn replay_other(&mut self, file: &str, definition: &SqlStatement) {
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
            if let Some(block) = Block::read(&definition.text) {
                self.run_block(&block, at);
            }
        } else if first(&["GRANT"]).is_some()
            || first(&["REVOKE"]).is_some()
            || first(&["ALTER", "DEFAULT", "PRIVILEGES"]).is_some()
        {
            let tables = self.tables.iter_mut().map(|(k, t)| (k, &mut t.rights));
            self.replay.rights.apply(&stmt, &at(0), tables);
        } else if let Some(i) = first(&["ALTER", "TABLE"]) {
            self.move_table(&stmt, i);
        } else if let Some(i) = first(&["DROP", "SCHEMA"]) {
            let i = stmt.words(i, &["IF", "EXISTS"]).unwrap_or(i);
            let schemas = stmt.names(i).0;
            self.tables
                .retain(|(schema, _), _| !schemas.contains(schema));
        } else {
            self.event_trigger(&stmt, start, &definition.text);
        }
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

    /// `CREATE FUNCTION` that returns `event_trigger`, and `CREATE`, `ALTER` and `DROP EVENT
    /// TRIGGER`.
    fn event_trigger(&mut self, stmt: &Stmt<'_>, start: usize, text: &str) {
        let replay = &mut self.replay;
        if let Some(i) = stmt.words(start, &["CREATE", "EVENT", "TRIGGER"]) {
            let Some((name, after)) = parse_ident(stmt.raw, i) else {
                return;
            };
            let calls = (after..stmt.raw.len()).find_map(|i| {
                stmt.words(i, &["EXECUTE", "FUNCTION"])
                    .or_else(|| stmt.words(i, &["EXECUTE", "PROCEDURE"]))
            });
            let function = calls.and_then(|i| parse_qualified_name(stmt.raw, i));
            let after_ddl = contains_kw_seq(stmt.upper, &["ON", "DDL_COMMAND_END"]);
            let lower = text.to_lowercase();
            let for_tables = !lower.contains(" tag in") || lower.contains("'create table'");
            if let Some((function, _)) = function.filter(|_| after_ddl && for_tables) {
                replay.triggers.insert(name, (function, true));
            }
        } else if let Some(i) = stmt.words(start, &["DROP", "EVENT", "TRIGGER"]) {
            let i = stmt.words(i, &["IF", "EXISTS"]).unwrap_or(i);
            if let Some((name, _)) = parse_ident(stmt.raw, i) {
                replay.triggers.remove(&name);
            }
        } else if let Some(i) = stmt.words(start, &["ALTER", "EVENT", "TRIGGER"]) {
            if let Some((name, after)) = parse_ident(stmt.raw, i) {
                if let Some((_, on)) = replay.triggers.get_mut(&name) {
                    let disable = stmt.words(after, &["DISABLE"]).is_some();
                    let enable = stmt.words(after, &["ENABLE"]).is_some();
                    *on = !disable && (*on || enable);
                }
            }
        } else if let Some(i) = stmt.words(start, &["CREATE"]) {
            let i = stmt.words(i, &["OR", "REPLACE"]).unwrap_or(i);
            let name = stmt
                .words(i, &["FUNCTION"])
                .and_then(|i| parse_qualified_name(stmt.raw, i));
            if let Some((name, _)) = name {
                match AutoEnable::read(text) {
                    Some(function) => replay.functions.insert(name, function),
                    None => replay.functions.remove(&name),
                };
            }
        }
    }

    fn run_block(&mut self, block: &Block, at: impl Fn(usize) -> Location) {
        for step in &block.steps {
            match step {
                Step::Plain { stmt, sure, line } => self.run_plain(stmt, *sure, &at(*line)),
                Step::Built { does, schema, line } => {
                    for (name, state) in &mut self.tables {
                        let reach = block.reaches(schema.as_deref(), &name.0, &name.1);
                        change(state, *does, reach, &at(*line));
                    }
                }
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
        let name = (schema.clone(), table.clone());
        let Some(state) = self.tables.get_mut(&name) else {
            return;
        };
        match stmt {
            ParsedStmt::AlterRls { enabled, .. } if !sure => {
                if state.rls_enabled != *enabled {
                    state.rls_enabled = false;
                    state.rls_unsure = Some(at.clone());
                }
            }
            ParsedStmt::DropPolicy { .. } if !sure => state.policies_unsure = true,
            _ => {
                let on = state.rls_enabled && state.rls_by.is_none();
                let written = |name: &str| {
                    let plain = state.policies.iter().filter(|p| p.name == name);
                    plain.count() > 0 && !state.policies_by_block.iter().any(|p| p == name)
                };
                let kept = match stmt {
                    ParsedStmt::AlterRls { enabled: true, .. } => on,
                    ParsedStmt::CreatePolicy { name, .. } => written(name),
                    _ => false,
                };
                apply_statement(self, &at.file, at.line, stmt.clone());
                if kept {
                    return;
                }
                let Some(state) = self.tables.get_mut(&name) else {
                    return;
                };
                match stmt {
                    ParsedStmt::AlterRls { enabled: true, .. } => state.rls_by = Some(at.clone()),
                    ParsedStmt::CreatePolicy { name, .. } => {
                        state.policies_by_block.push(name.clone());
                    }
                    _ => {}
                }
            }
        }
    }
}

fn change(state: &mut TableState, does: Does, reach: Reach, at: &Location) {
    match (does, reach) {
        (_, Reach::No) => {}
        (Does::Enable, Reach::Sure) if state.rls_enabled => {}
        (Does::Enable, Reach::Sure) => {
            state.rls_enabled = true;
            state.rls_unsure = None;
            state.rls_established_at = Some(at.clone());
            state.rls_by = Some(at.clone());
        }
        (Does::Enable, Reach::Unsure) if state.rls_enabled => {}
        // A loop that switches it off may be a step of a bigger change, so it is asked about.
        (Does::Enable, Reach::Unsure) | (Does::Disable, _) => {
            if does == Does::Enable || state.rls_enabled {
                state.rls_enabled = false;
                state.rls_unsure = Some(at.clone());
            }
        }
        (Does::AddPolicy, Reach::Sure) => {
            let name = "a policy written in a loop".to_string();
            state.policies_by_block.push(name.clone());
            state.policies.push(PolicyRecord {
                name,
                established_at: at.clone(),
            });
        }
        (Does::AddPolicy, Reach::Unsure) => state.policies_unsure = true,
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
