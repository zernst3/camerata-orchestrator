//! Which calls on a database handle read or write the app's tables. Shared by the checks of
//! `ARCH-STRICT-LAYERING-1`, whose text calls the rest correct wherever it stands: opening a
//! transaction and handing it on, sign-in, storage and realtime through the same client, a health
//! check, and the code that is no part of the app's layers (migrations, seeds, scripts, tests,
//! browser code).

use crate::extract::paths::is_test_path;
use crate::extract::MethodCall;

/// Folders whose code is no part of the running app's layers.
const OUTSIDE_FOLDERS: &[&str] = &[
    "alembic",
    "migration",
    "migrations",
    "scripts",
    "seed",
    "seeders",
    "seeds",
];

/// Whether the file is one the rule does not judge: a migration, a seed, a script, a test, or
/// browser code, which can't import the server's layer.
pub(crate) fn is_outside_the_layers(path: &str, content: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let (folder, file) = lower.rsplit_once('/').unwrap_or(("", &lower));
    let stem = file.split('.').next().unwrap_or(file);
    let is_browser_code = content
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("//"))
        .is_some_and(|line| line.starts_with("\"use client\"") || line.starts_with("'use client'"));
    is_test_path(path)
        || is_browser_code
        || matches!(stem, "seed" | "seeds" | "migrate")
        || folder.split('/').any(|f| OUTSIDE_FOLDERS.contains(&f))
}

/// Whether the call opens a transaction. What runs inside it is judged by its own calls, on the
/// handle that the transaction gives out.
pub(crate) fn opens_a_transaction(call: &MethodCall) -> bool {
    matches!(
        call.method.to_ascii_lowercase().as_str(),
        "transaction"
            | "$transaction"
            | "begin"
            | "begin_nested"
            | "begintransaction"
            | "starttransaction"
            | "start_transaction"
    )
}

/// Whether the call may read or write a table, going by its method and its line `code`.
pub(crate) fn may_touch_tables(call: &MethodCall, code: &str) -> bool {
    /// Ends of a transaction, the connection itself, realtime channels, and the methods of a
    /// thread pool or a message channel that is only named like a handle.
    const NO_TABLE: &[&str] = &[
        "$connect",
        "$disconnect",
        "$on",
        "$use",
        "$extends",
        "acquire",
        "blocking_send",
        "channel",
        "close",
        "commit",
        "connect",
        "disconnect",
        "end",
        "getchannels",
        "is_closed",
        "on",
        "ping",
        "release",
        "removeallchannels",
        "removechannel",
        "rollback",
        "send",
        "shutdown",
        "spawn",
        "submit",
        "subscribe",
        "try_send",
        "wait",
    ];
    !NO_TABLE.contains(&call.method.to_ascii_lowercase().as_str()) && !is_health_check(code)
}

/// `select 1`, and nothing after it.
fn is_health_check(code: &str) -> bool {
    let lower = code.to_ascii_lowercase();
    lower.match_indices("select 1").any(|(at, text)| {
        lower[at + text.len()..]
            .trim_start_matches([' ', ';'])
            .starts_with(['"', '\'', '`'])
    })
}
