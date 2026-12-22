//! What the SQL files of a repository make: its tables, from the timeline of its migrations
//! ([`crate::supabase::timeline`]), its storage buckets and its scheduled jobs.
//!
//! The files are read as one database for each package that holds them ([`super::databases`]).

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartKind};

use super::build::{Builder, Found, Gap};
use super::databases::{Database, Databases};
use super::history::{self, Unclear};
use super::jobs;
use super::services::Services;
use crate::arch_checker::RepoView;
use crate::model_calls::skipped;
use crate::supabase::splitter::split_statements;
use crate::supabase::timeline::{build_timeline_from_globs, is_platform_managed_schema};

/// The name the map gives to the hosted Postgres, storage and functions of Supabase.
pub(super) const SUPABASE: &str = "Supabase";

/// The declared end state overrides the migrations, as the Supabase checks read it.
const SCHEMA_GLOBS: &[&str] = &["**/supabase/schemas/*.sql"];

pub(super) fn read(
    repository: &str,
    files: &[(String, String)],
    databases: &Databases<'_>,
    services: &Services,
    map: &mut Builder,
) {
    let mut by_database: BTreeMap<Database, Vec<(String, String)>> = BTreeMap::new();
    for (path, text) in files {
        map.work.add(1);
        if !path.ends_with(".sql") || skipped(path) {
            continue;
        }
        if takes_back(path) {
            map.gap(Gap {
                service: services.of(path),
                part_kind: Some(PartKind::Store),
                at: Some(CodeSpot::new(path, 1)),
                ..Gap::new(NotDeterminedReason::FileNotRead)
            });
            continue;
        }
        let database = databases.of(path, names_clickhouse(path, text).then_some("ClickHouse"));
        let of = by_database.entry(database).or_default();
        of.push((path.clone(), text.clone()));
    }
    for (database, mut files) in by_database {
        files.sort();
        let mut unclear = Vec::new();
        for (path, text) in &mut files {
            let found;
            (*text, found) = history::replayed(path, text);
            unclear.extend(found.into_iter().map(|one| (path.clone(), one)));
        }
        let known = tables(repository, &database, &files, map);
        say_unclear(unclear, &known, &database, map);
        let mut jobs = Jobs::default();
        for (path, text) in &files {
            statements(path, text, &database, &mut jobs, map);
        }
        jobs.finish(services, map);
    }
}

/// `engine = MergeTree()` is only written for ClickHouse, often beside the main database. A later
/// file of the same folder may not repeat it, so the name of the folder counts too.
fn names_clickhouse(path: &str, text: &str) -> bool {
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    folders
        .split('/')
        .any(|f| f.eq_ignore_ascii_case("clickhouse"))
        || text.contains("MergeTree")
}

/// A migration that undoes another one is not part of the history: `0002_orders.down.sql`,
/// `down.sql`, `rollback_orders.sql`. Supabase has none, so there every file goes forward.
fn takes_back(path: &str) -> bool {
    if format!("/{path}").contains("/supabase/migrations/") {
        return false;
    }
    const WORDS: &[&str] = &["down", "rollback", "undo", "revert"];
    let file = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let stem = file.strip_suffix(".sql").unwrap_or(&file);
    let mut parts = stem.split(['.', '_', '-']);
    let first = parts.next().unwrap_or_default();
    let last = parts.next_back().unwrap_or_default();
    WORDS.contains(&first) || WORDS.contains(&last)
}

/// The tables at the end of the history. Gives the name of each.
fn tables(
    repository: &str,
    database: &Database,
    files: &[(String, String)],
    map: &mut Builder,
) -> BTreeSet<String> {
    let mut known = BTreeSet::new();
    let view = RepoView {
        spec: repository,
        files,
    };
    let timeline = build_timeline_from_globs(&view, &["**/*.sql"], SCHEMA_GLOBS);
    for table in timeline.tables.values() {
        map.work.add(1);
        if !table.repo_created && is_platform_managed_schema(&table.schema) {
            continue;
        }
        let name = table_name(&table.schema, &table.table);
        let at = &table.created_at;
        map.part(Found {
            kind: PartKind::Store,
            name: &name,
            home: &database.folder,
            system: database.system,
            apart: database.apart,
            at: CodeSpot::new(&at.file, line(at.line)),
            made: true,
            told_apart: None,
            seen_in: database.service.clone(),
        });
        known.insert(name);
    }
    known
}

fn say_unclear(
    unclear: Vec<(String, Unclear)>,
    known: &BTreeSet<String>,
    database: &Database,
    map: &mut Builder,
) {
    for (path, one) in unclear {
        let (at, subject, reason) = match one {
            Unclear::Removed {
                schema,
                table,
                line,
            } => {
                let name = table_name(&schema, &table);
                // A table that no file makes can't be missing.
                if !known.contains(&name) {
                    continue;
                }
                (line, Some(name), NotDeterminedReason::ActionNotShown)
            }
            Unclear::Schema { name, line } => {
                (line, Some(name), NotDeterminedReason::ActionNotShown)
            }
            Unclear::Form { line } => (line, None, NotDeterminedReason::FileNotRead),
        };
        map.gap(Gap {
            service: database.service.clone(),
            part_kind: Some(PartKind::Store),
            subject: subject.map(Into::into),
            at: Some(CodeSpot::new(&path, line(at))),
            ..Gap::new(reason)
        });
    }
}

/// `orders`, or `billing.invoices` outside the default schema.
pub(super) fn table_name(schema: &str, table: &str) -> String {
    let is_default = ["public", "dbo"]
        .iter()
        .any(|s| schema.eq_ignore_ascii_case(s));
    if schema.is_empty() || is_default {
        table.to_string()
    } else {
        format!("{schema}.{table}")
    }
}

fn bucket(name: &str, database: &Database, at: CodeSpot, map: &mut Builder) {
    map.part(Found {
        kind: PartKind::Bucket,
        name,
        home: &database.folder,
        system: Some(SUPABASE),
        apart: Some(SUPABASE),
        at,
        made: true,
        told_apart: None,
        seen_in: database.service.clone(),
    });
}

fn line(line: usize) -> u32 {
    u32::try_from(line).unwrap_or(u32::MAX).max(1)
}

/// The jobs of one database: a later migration may stop one that an earlier one starts.
#[derive(Default)]
struct Jobs {
    /// The places that schedule each name, with the SQL that it runs.
    named: BTreeMap<String, Vec<(String, u32, String)>>,
    /// Schedules with a name from elsewhere, and in a text that a block runs.
    open: Vec<(String, u32)>,
}

impl Jobs {
    fn finish(self, services: &Services, map: &mut Builder) {
        for (name, places) in self.named {
            for (path, line, runs) in places {
                jobs::postgres(Some(&name), &runs, &path, line, services, map);
            }
        }
        for (path, line) in self.open {
            jobs::postgres(None, "", &path, line, services, map);
        }
    }
}

/// The buckets and jobs that the statements of one file make, and the tables a `do` block makes:
/// the timeline does not run a block, so those are said and not named.
fn statements(path: &str, text: &str, database: &Database, jobs: &mut Jobs, map: &mut Builder) {
    let lower = text.to_lowercase();
    let buckets = lower.contains("buckets");
    let cron = lower.contains("cron");
    let blocks = lower.contains("table");
    if !buckets && !cron && !blocks {
        return;
    }
    for statement in split_statements(text) {
        let tokens = tokens(&statement.text);
        map.work.add(tokens.len());
        let at = line(statement.line);
        let is_block = tokens.first() == Some(&Token::Word("do".into()));
        if blocks && is_block && makes_table(&statement.text) {
            map.gap(Gap {
                service: database.service.clone(),
                part_kind: Some(PartKind::Store),
                at: Some(CodeSpot::new(path, at)),
                ..Gap::new(NotDeterminedReason::NameBuiltAtRunTime)
            });
        }
        let said = |kind: PartKind, subject, reason| Gap {
            service: database.service.clone(),
            part_kind: Some(kind),
            subject: Option::<&str>::map(subject, Into::into),
            at: Some(CodeSpot::new(path, at)),
            ..Gap::new(reason)
        };
        if buckets {
            for from in after_words(&tokens, &["insert", "into", "storage", "buckets"]) {
                inserted_buckets(&tokens[from..], database, &CodeSpot::new(path, at), map);
            }
            // Which ones go is a question to the database.
            for _ in after_words(&tokens, &["delete", "from", "storage", "buckets"]) {
                let reason = NotDeterminedReason::ActionNotShown;
                map.gap(said(PartKind::Bucket, None, reason));
            }
        }
        if cron {
            scheduled(&tokens, path, at, jobs, |subject| {
                let reason = NotDeterminedReason::ActionNotShown;
                map.gap(said(PartKind::Job, Some(subject), reason));
            });
        }
        // `execute 'insert into storage.buckets ...'`
        for token in &tokens {
            let Token::Text(text) = token else { continue };
            let text = text.to_lowercase();
            if cron && text.contains("cron.schedule") {
                jobs.open.push((path.to_string(), at));
            }
            if buckets && text.contains("insert into storage.buckets") {
                let reason = NotDeterminedReason::NameBuiltAtRunTime;
                map.gap(said(PartKind::Bucket, None, reason));
            }
        }
    }
}

/// Every `cron.schedule` and `cron.unschedule` of a statement, in order.
fn scheduled(
    tokens: &[Token],
    path: &str,
    line: u32,
    jobs: &mut Jobs,
    mut not_clear: impl FnMut(&'static str),
) {
    let mut calls: Vec<(usize, bool)> = Vec::new();
    for (word, starts) in [
        ("schedule", true),
        ("schedule_in_database", true),
        ("unschedule", false),
    ] {
        let found = after_words(tokens, &["cron", word]);
        calls.extend(found.into_iter().map(|from| (from, starts)));
    }
    calls.sort_unstable();
    for (from, starts) in calls {
        let (arguments, _) = group(tokens, from);
        // The name, the time and the SQL. In `schedule_in_database` the database comes after them.
        let runs = match arguments.get(2) {
            Some(Argument::Text(sql)) => sql.clone(),
            _ => String::new(),
        };
        match (arguments.into_iter().next(), starts) {
            (Some(Argument::Text(name)), true) => {
                let places = jobs.named.entry(name).or_default();
                places.push((path.to_string(), line, runs));
            }
            (_, true) => jobs.open.push((path.to_string(), line)),
            (Some(Argument::Text(name)), false) if history::is_history(path) => {
                jobs.named.remove(&name);
            }
            // A script says nothing about when it runs, and a number names no job.
            (Some(Argument::Text(name)), false) if !jobs.named.contains_key(&name) => {}
            (_, false) => not_clear("Postgres cron"),
        }
    }
}

/// The table may be made by the block itself or by a text that it runs.
fn makes_table(block: &str) -> bool {
    let words: Vec<&str> = block.split_whitespace().collect();
    let is = |word: &str, end: &str| word.to_lowercase().ends_with(end);
    words
        .windows(2)
        .any(|w| is(w[0], "create") && is(w[1], "table"))
}

/// `(id, name, public) values ('avatars', 'avatars', true), ('files', ...)`
fn inserted_buckets(tokens: &[Token], database: &Database, at: &CodeSpot, map: &mut Builder) {
    let mut next = 0;
    let mut position = 0;
    if tokens.first() == Some(&Token::Sign('(')) {
        let (columns, after) = group(tokens, 0);
        let is = |c: &Argument, name: &str| matches!(c, Argument::Word(w) if w == name);
        position = columns.iter().position(|c| is(c, "id")).unwrap_or(0);
        next = after;
    }
    let mut named = false;
    if tokens.get(next) == Some(&Token::Word("values".into())) {
        next += 1;
        while tokens.get(next) == Some(&Token::Sign('(')) {
            let (row, after) = group(tokens, next);
            let Some(Argument::Text(name)) = row.get(position) else {
                named = false;
                break;
            };
            bucket(name, database, at.clone(), map);
            named = true;
            next = after;
            if tokens.get(next) == Some(&Token::Sign(',')) {
                next += 1;
            }
        }
    }
    if !named {
        map.gap(Gap {
            service: database.service.clone(),
            part_kind: Some(PartKind::Bucket),
            at: Some(at.clone()),
            ..Gap::new(NotDeterminedReason::NameBuiltAtRunTime)
        });
    }
}

/// The buckets of `supabase/config.toml` (`[storage.buckets.avatars]`).
pub(super) fn declared_buckets(
    files: &[(String, String)],
    services: &Services,
    databases: &Databases<'_>,
    map: &mut Builder,
) {
    for (path, text) in files {
        map.work.add(1);
        if skipped(path) || !format!("/{path}").ends_with("/supabase/config.toml") {
            continue;
        }
        let Ok(table) = crate::extract::nesting::toml_guard::parse_table(text) else {
            map.gap(Gap {
                service: services.of(path),
                part_kind: Some(PartKind::Bucket),
                at: Some(CodeSpot::new(path, 1)),
                ..Gap::new(NotDeterminedReason::FileNotRead)
            });
            continue;
        };
        let buckets = table
            .get("storage")
            .and_then(|s| s.get("buckets"))
            .and_then(|b| b.as_table());
        for name in buckets.into_iter().flat_map(|b| b.keys()) {
            let header = format!("storage.buckets.{name}");
            let found = text.lines().position(|l| l.contains(&header));
            let at = CodeSpot::new(path, line(found.map_or(1, |i| i + 1)));
            bucket(name, &databases.of(path, None), at, map);
        }
    }
}

/// One value between commas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Argument {
    /// A text, whole in the code.
    Text(String),
    /// One word, in lower case.
    Word(String),
    /// Anything else.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Token {
    /// A name or a keyword in lower case, with or without double quotes.
    Word(String),
    Text(String),
    Sign(char),
}

pub(super) fn tokens(statement: &str) -> Vec<Token> {
    let chars: Vec<char> = statement.chars().collect();
    let mut out = Vec::new();
    // Texts that never end: each look for the end reads the rest of the statement.
    let mut unclosed = 0;
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        match c {
            '\'' | '"' => {
                let mut text = String::new();
                i += 1;
                while let Some(&c2) = chars.get(i) {
                    i += 1;
                    if c2 == c {
                        // A doubled quote is one quote in the text.
                        if chars.get(i) != Some(&c) {
                            break;
                        }
                        i += 1;
                    }
                    text.push(c2);
                }
                out.push(match c {
                    '"' => Token::Word(text.to_lowercase()),
                    _ => Token::Text(text),
                });
            }
            c if c.is_alphanumeric() || c == '_' => {
                let start = i;
                while chars
                    .get(i)
                    .is_some_and(|c| c.is_alphanumeric() || *c == '_')
                {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                out.push(Token::Word(word.to_lowercase()));
            }
            c if c.is_whitespace() => i += 1,
            // `cron.schedule('a', '0 3 * * *', $$ delete from carts $$)`. The body of a function
            // or a `do` block stands behind a word and is read with the statement.
            '$' if unclosed < 20 && matches!(out.last(), Some(Token::Sign(',' | '('))) => {
                match dollar_quoted(&chars[i..]) {
                    Some((text, after)) => {
                        out.push(Token::Text(text));
                        i += after;
                    }
                    None => {
                        unclosed += 1;
                        out.push(Token::Sign(c));
                        i += 1;
                    }
                }
            }
            c => {
                out.push(Token::Sign(c));
                i += 1;
            }
        }
    }
    out
}

/// The text of `$$ ... $$` or `$tag$ ... $tag$` at the start of `chars`, and where it ends.
fn dollar_quoted(chars: &[char]) -> Option<(String, usize)> {
    let tag = chars[1..].iter().position(|c| *c == '$')? + 2;
    let fits = |c: &char| c.is_alphanumeric() || *c == '_';
    if !chars[1..tag - 1].iter().all(fits) {
        return None;
    }
    let (open, body) = chars.split_at(tag);
    let end = body.windows(tag).position(|w| w == open)?;
    Some((body[..end].iter().collect(), end + 2 * tag))
}

/// Where the tokens go on after each `words`, with dots between words left out.
fn after_words(tokens: &[Token], words: &[&str]) -> Vec<usize> {
    let after = |start: usize| {
        let mut at = start;
        for word in words {
            while at > start && tokens.get(at) == Some(&Token::Sign('.')) {
                at += 1;
            }
            match tokens.get(at) {
                Some(Token::Word(w)) if w == word => at += 1,
                _ => return None,
            }
        }
        Some(at)
    };
    (0..tokens.len()).filter_map(after).collect()
}

/// The values of the group that opens at `open`, and where the tokens go on after it.
fn group(tokens: &[Token], open: usize) -> (Vec<Argument>, usize) {
    let mut out = Vec::new();
    let mut current: Vec<&Token> = Vec::new();
    let mut depth = 0usize;
    let mut at = open;
    while let Some(token) = tokens.get(at) {
        at += 1;
        match token {
            Token::Sign('(') => {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            Token::Sign(')') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            Token::Sign(',') if depth == 1 => {
                out.push(argument(&current));
                current.clear();
                continue;
            }
            _ if depth == 0 => return (out, at),
            _ => {}
        }
        current.push(token);
    }
    if !current.is_empty() {
        out.push(argument(&current));
    }
    (out, at)
}

fn argument(tokens: &[&Token]) -> Argument {
    match tokens {
        [Token::Text(text)] => Argument::Text(text.clone()),
        // `'avatars'::text`
        [Token::Text(text), Token::Sign(':'), Token::Sign(':'), Token::Word(_)] => {
            Argument::Text(text.clone())
        }
        [Token::Word(word)] => Argument::Word(word.clone()),
        _ => Argument::Other,
    }
}
