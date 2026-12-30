//! The names of settings that hold the address of a database, and what they say of it:
//! `CRM_DATABASE_URL` is about another one than `DATABASE_URL`.

use std::collections::BTreeSet;

use crate::client_server::syntax::{At, Program, Value};
use crate::extract::paths::is_test_path;

/// Words in the name of an address that say nothing of what is stored there. A region has the same
/// tables as the next one.
const PLAIN_WORDS: &[&str] = &[
    "ACCELERATE",
    "ADDRESS",
    "ADMIN",
    "ADMINISTRATOR",
    "APAC",
    "API",
    "APP",
    "ASIA",
    "BASE",
    "BROWSER",
    "CI",
    "CLEAN",
    "CLIENT",
    "CONFIG",
    "CONN",
    "CONNECTION",
    "CONNECTIONS",
    "CONNECTIONSTRING",
    "CREDENTIALS",
    "DATABASE",
    "DATABASES",
    "DATABASEURL",
    "DB",
    "DBS",
    "DBURL",
    "DEFAULT",
    "DEV",
    "DEVELOPMENT",
    "DIRECT",
    "DRIZZLE",
    "DSN",
    "E2E",
    "EAST",
    "EDGE",
    "ENDPOINT",
    "ENV",
    "EU",
    "EXPO",
    "GATSBY",
    "GLOBAL",
    "HOST",
    "HOSTNAME",
    "INTEGRATION",
    "INTERNAL",
    "KONG",
    "LOCAL",
    "MAIN",
    "MARIADB",
    "MASTER",
    "MAX",
    "MIGRATE",
    "MIGRATION",
    "MIGRATIONS",
    "MY",
    "MYSQL",
    "NAME",
    "NEON",
    "NEXT",
    "NO",
    "NODE",
    "NON",
    "NORMALIZED",
    "NUXT",
    "OPTIONS",
    "OPTS",
    "OWNER",
    "PASS",
    "PASSWORD",
    "PATH",
    "PG",
    "PGDATABASE",
    "PGHOST",
    "PGPASSWORD",
    "PGPORT",
    "PGUSER",
    "POOL",
    "POOLED",
    "POOLER",
    "POOLING",
    "PORT",
    "POSTGRES",
    "POSTGRESQL",
    "PREVIEW",
    "PRIMARY",
    "PRISMA",
    "PRIVATE",
    "PROCESS",
    "PROD",
    "PRODUCTION",
    "PROJECT",
    "PROPS",
    "PUBLIC",
    "REACT",
    "READ",
    "READER",
    "READONLY",
    "REGION",
    "REPLICA",
    "RESOLVED",
    "REST",
    "ROLE",
    "SB",
    "SECRET",
    "SERVER",
    "SERVICE",
    "SETTINGS",
    "SHADOW",
    "SIZE",
    "SQL",
    "SQLITE",
    "SSL",
    "STAGING",
    "STRING",
    "SUPA",
    "SUPABASE",
    "TEST",
    "TESTS",
    "TIMEOUT",
    "TRANSACTION",
    "TRIMMED",
    "UK",
    "UNPOOLED",
    "URI",
    "URL",
    "US",
    "USER",
    "USERNAME",
    "VALUE",
    "VERCEL",
    "VITE",
    "VUE",
    "WEST",
    "WRITE",
    "WRITER",
];

/// Plain words that an app uses for its own database and, beside the usual name, also for a second
/// one: `INTERNAL_SUPABASE_URL` and `SUPABASE_URL`.
const DOUBTFUL_WORDS: &[&str] = &["ADMIN", "INTERNAL", "MASTER", "OWNER", "PRIVATE", "SERVICE"];

/// Whether the name has one of these words.
pub(super) fn is_doubtful(name: &str) -> bool {
    name.split('_').any(|word| DOUBTFUL_WORDS.contains(&word))
}

/// What the name of an address says of the database beyond those words: `CRM` of
/// `CRM_DATABASE_URL`, and nothing of `DATABASE_URL`.
pub(super) type About = BTreeSet<String>;

/// How deep one address may stand in what a client is made with.
const DEEPEST: usize = 5;

/// A test or a script asks a database of its own, under a name of its own.
pub(super) fn is_beside_the_app(path: &str) -> bool {
    let is_beside = |part: &str| matches!(part, "scripts" | "testing" | "testcontainers");
    is_test_path(path) || path.contains(".integration.") || path.split('/').any(is_beside)
}

/// `CRM_DATABASE_URL`
pub(super) fn is_a_setting(word: &str) -> bool {
    word.len() > 3
        && word.starts_with(|c: char| c.is_ascii_uppercase())
        && word
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

pub(super) fn is_an_address(word: &str) -> bool {
    const ENDS: &[&str] = &["URL", "URI", "DSN", "HOST", "DATABASE", "STRING", "DB"];
    ENDS.iter().any(|end| word.ends_with(end))
}

/// The words of `CRM_DATABASE_URL` and of `crmDatabaseUrl` that say something.
pub(super) fn words_of(name: &str) -> About {
    let mut spaced = String::with_capacity(name.len() + 8);
    let mut was_small = false;
    for c in name.chars() {
        if was_small && c.is_ascii_uppercase() {
            spaced.push('_');
        }
        was_small = c.is_ascii_lowercase();
        spaced.push(c.to_ascii_uppercase());
    }
    let words = spaced.split('_').filter(|word| {
        !word.is_empty() && !PLAIN_WORDS.contains(word) && !word.chars().all(|c| c.is_ascii_digit())
    });
    words.map(str::to_string).collect()
}

/// What a client is about that takes its address from these settings: more than one thing when the
/// code chooses between two databases.
pub(super) fn abouts(names: &BTreeSet<String>) -> BTreeSet<About> {
    names.iter().map(|name| words_of(name)).collect()
}

/// The settings that a value is made from.
pub(super) fn addresses(program: &Program<'_>, at: At) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    collect(program, at, DEEPEST, &mut found);
    found
}

fn collect(program: &Program<'_>, at: At, deep: usize, found: &mut BTreeSet<String>) {
    let Some(module) = program.module(at.file) else {
        return;
    };
    let tree = &module.tree;
    let mut left = vec![at.node];
    while let Some(node) = left.pop() {
        let here = At { node, ..at };
        // `process.env.CRM_DATABASE_URL?.trim()`
        let object = tree.child(tree.parent(node), "function") == Some(node);
        let object = object.then(|| tree.child(node, "object")).flatten();
        if let Some(object) = object {
            let is_kept = tree.child(node, "property").map(|p| tree.text(p));
            if matches!(is_kept, Some("trim" | "replace" | "toString")) {
                left.push(object);
                continue;
            }
        }
        let name = match tree.kind(node) {
            "member_expression" => {
                let last = tree.child(node, "property").map(|p| tree.text(p));
                last.unwrap_or_default()
            }
            "string" => tree.text(node).trim_matches(['"', '\'']),
            "identifier" | "shorthand_property_identifier" => tree.text(node),
            _ => {
                left.extend(tree.children(node));
                continue;
            }
        };
        if is_a_setting(name) && is_an_address(name) {
            found.insert(name.to_string());
            continue;
        }
        match program.value(here) {
            // `settings.crm`, with `{ crm: process.env.CRM_DATABASE_URL }`
            Value::Global(path) => {
                let last = path.last().copied().unwrap_or_default();
                if is_a_setting(last) && is_an_address(last) {
                    found.insert(last.to_string());
                }
            }
            Value::Code(value) if value != here && deep > 0 => {
                collect(program, value, deep - 1, found);
            }
            // `getUrl().crm`
            _ if tree.is(node, "member_expression") => {
                left.extend(tree.child(node, "object"));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_an_address_says_what_is_stored_there() {
        let about = |name: &str| words_of(name).into_iter().collect::<Vec<_>>().join(" ");
        for plain in [
            "DATABASE_URL",
            "POSTGRES_URL_NON_POOLING",
            "TEST_DB_URL",
            "databaseUrl",
        ] {
            assert_eq!(about(plain), "", "{plain}");
        }
        assert_eq!(about("CRM_DATABASE_URL"), "CRM");
        assert_eq!(about("crmDatabaseUrl"), "CRM");
        assert_eq!(about("ANALYTICS_PG_URL_2"), "ANALYTICS");
    }
}
