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
pub mod compare;
mod coverage;
mod generated_types;
mod left_out;
mod models;
mod other_sources;
mod settings;
mod sql_files;
mod sql_in_code;
mod supabase_js;
mod tag_types;

pub use left_out::{
    describes_a_database, left_out, makes_a_table, not_read_at_all, text_of, without_queries_of,
};

use camerata_api_types::app_database::RepoDatabase;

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
    for reader in readers {
        found.add(reader.read(files));
    }
    found.named_in_sql = behind::named_in_sql(files, &found);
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
