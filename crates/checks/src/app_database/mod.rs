//! What an app asks its database for and what the database holds, read from the code alone (#1776),
//! and the comparison of the two. No model, no network, no clock. The design is
//! `docs/design/2026-12-23_compare-app-and-database.md`.
//!
//! # Readers and the comparison
//!
//! Each client and each schema source has a [`Reader`] of its own: it reads one repository into the
//! common form ([`camerata_api_types::app_database`]) and says what it could not read. The
//! comparison ([`compare`]) knows the form and no reader, so another client or tool is one more
//! reader here and no change there.
//!
//! # The rule when in doubt
//!
//! A wrong problem costs more than a missed one. A reader never leaves out in silence what it can't
//! read, and a name that something unread may make is never called missing.

mod aliases;
mod behind;
mod built;
pub mod compare;
mod coverage;
mod generated_types;
mod left_out;
mod models;
mod other_kind;
mod other_sources;
mod settings;
mod sql_files;
mod sql_in_code;
mod supabase_js;
mod tag_types;

pub use left_out::{
    asks_for_nothing, describes_a_database, left_out, makes_a_table, not_read_at_all, text_of,
    without_queries_of,
};

use camerata_api_types::app_database::{NotRead, RepoDatabase};

/// Why a query in a language is open that no reader knows.
const FILE_TYPE: &str = "queries in this file type are not read";

/// How the reason begins when the file is not there that a client comes from.
const NO_FILE: &str = "its client comes from a file that the repo does not hold: ";

/// The file that names the packages of a repository beside its `package.json`. Imports from one
/// package into another are found only with it.
const WORKSPACE: &str = "pnpm-workspace.yaml";

/// Reads one client or one schema source of a repository.
pub trait Reader {
    /// `files` are all files of the repository, each with its path from the top.
    fn read(&self, files: &[(String, String)]) -> RepoDatabase;
}

/// The readers of version 1.
pub fn readers() -> Vec<Box<dyn Reader>> {
    vec![
        Box::new(supabase_js::SupabaseJs),
        Box::new(sql_in_code::SqlInCode),
        Box::new(sql_files::SqlFiles),
        Box::new(generated_types::GeneratedTypes),
        Box::new(models::Prisma),
        Box::new(models::Drizzle),
        Box::new(other_sources::OtherSources),
        Box::new(coverage::Coverage),
    ]
}

/// What `readers` find in a repository, put together.
pub fn read(files: &[(String, String)], readers: &[Box<dyn Reader>]) -> RepoDatabase {
    let mut found = RepoDatabase::default();
    built::say(files, &mut found);
    let without = built::without(files);
    let files = without.as_deref().unwrap_or(files);
    for reader in readers {
        found.add(reader.read(files));
    }
    other_kind::leave_open(files, &mut found);
    found.queries_not_read = one_cause_once(std::mem::take(&mut found.queries_not_read));
    supabase_js::settle(&mut found);
    found.named_in_sql = behind::named_in_sql(files, &found);
    found
}

/// Many queries whose client comes from one file that is not there are one question, with their
/// number, and so are the queries in all files of one language that is not read.
fn one_cause_once(all: Vec<NotRead>) -> Vec<NotRead> {
    let mut found: Vec<NotRead> = Vec::with_capacity(all.len());
    for one in all {
        let is_one = one.reason.starts_with(NO_FILE);
        let is_of_a_type = one.reason == FILE_TYPE;
        let ends = |one: &NotRead| one.place.path.rsplit('.').next().map(str::to_string);
        let known = found.iter_mut().find(|n| {
            n.reason == one.reason && (is_one || (is_of_a_type && ends(n) == ends(&one)))
        });
        match known {
            Some(known) => known.more += 1 + one.more,
            None => found.push(one),
        }
    }
    found
}

/// The words of a text, each once: what a part that can't be read may name.
fn words(text: &str) -> Vec<String> {
    let split = text.split(|c: char| !(c.is_alphanumeric() || c == '_'));
    let words: std::collections::BTreeSet<&str> = split
        .filter(|w| w.starts_with(|c: char| c.is_alphabetic() || c == '_'))
        .collect();
    words.into_iter().map(str::to_string).collect()
}
