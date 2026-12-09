//! Source pin (#284): every wait table and the one retry loop for model calls live in
//! `crates/llm/src/retry/`. A second backoff table, a second jitter or a second loop that walks
//! the network wait's steps elsewhere in production code fails this test, so the retry schedule,
//! the spend it drives and the outage wait cannot drift apart again.
//!
//! It reads source text only (no build of the other crates, nothing spawned). Test code is left
//! out: files named `tests.rs` or `*_tests.rs`, anything under a `tests/` folder, and the tail of a file from
//! its `#[cfg(test)]` test module on.

use std::path::{Path, PathBuf};

/// The workspace's `crates/` folder.
fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/llm sits in crates/")
        .to_path_buf()
}

/// The one place wait tables and the retry loop may live.
fn is_retry_module(path: &Path) -> bool {
    path.starts_with(crates_dir().join("llm/src/retry"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" && name != "target" && name != "fixtures" {
                rust_files(&path, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "tests.rs" {
            out.push(path);
        }
    }
}

/// Every production source file of every crate, with its test module cut off.
fn production_sources() -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let Ok(crates) = std::fs::read_dir(crates_dir()) else {
        panic!("cannot read {}", crates_dir().display());
    };
    for krate in crates.flatten() {
        rust_files(&krate.path().join("src"), &mut files);
    }
    assert!(
        files.len() > 100,
        "the walk found only {} source files: the pin would prove nothing",
        files.len()
    );
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
            let production = match text.find("#[cfg(test)]\nmod tests") {
                Some(at) => text[..at].to_string(),
                None => text,
            };
            (path, production)
        })
        .collect()
}

/// The places outside the retry module whose production text contains any of `needles`.
fn found_outside_retry(needles: &[&str]) -> Vec<String> {
    let mut hits = Vec::new();
    for (path, text) in production_sources() {
        if is_retry_module(&path) {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if needles.iter().any(|needle| code.contains(needle)) {
                hits.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
            }
        }
    }
    hits
}

/// The name of a `const` a line declares, if it declares one.
fn const_name(line: &str) -> Option<&str> {
    let code = line.trim_start();
    let rest = code
        .strip_prefix("pub(crate) const ")
        .or_else(|| code.strip_prefix("pub(super) const "))
        .or_else(|| code.strip_prefix("pub const "))
        .or_else(|| code.strip_prefix("const "))?;
    rest.split(':').next().map(str::trim)
}

/// Whether a `const` line declares a text constant (`&str`), which cannot hold a wait table.
fn is_text_const(line: &str) -> bool {
    let Some((_, ty)) = line.split_once(':') else {
        return false;
    };
    let ty = ty.split('=').next().unwrap_or("").trim();
    ty == "&str" || ty == "&'static str"
}

#[test]
fn a_text_constant_is_not_a_wait_table_but_a_number_or_list_is() {
    assert!(is_text_const("pub const NO_SCHEDULE: &str ="));
    assert!(is_text_const(
        "pub const SCHEDULED_SPEND_HELP: &'static str = \"x\";"
    ));
    assert!(!is_text_const(
        "pub const BACKOFF_SCHEDULE: [u64; 3] = [2, 8, 30];"
    ));
    assert!(!is_text_const(
        "const WAIT_OUT: Duration = Duration::from_secs(1800);"
    ));
    assert!(!is_text_const("pub const JITTER: u8 = 20;"));
}

#[test]
fn only_the_retry_module_declares_a_wait_table() {
    const TABLE_WORDS: [&str; 7] = [
        "BACKOFF",
        "SCHEDULE",
        "WAIT_STEPS",
        "WAIT_OUT",
        "JITTER",
        "RETRY_AFTER",
        "SPREAD",
    ];
    let mut hits = Vec::new();
    for (path, text) in production_sources() {
        if is_retry_module(&path) {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            if let Some(name) = const_name(line) {
                // A text constant (a message, a help line) is never a wait table, so a name like
                // `NO_SCHEDULE` for the schedule command's message does not count.
                if is_text_const(line) {
                    continue;
                }
                if TABLE_WORDS.iter().any(|w| name.contains(w)) {
                    hits.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "a retry wait table outside crates/llm/src/retry/ (put it in the one RetryPolicy):\n{}",
        hits.join("\n")
    );
}

#[test]
fn only_the_retry_module_jitters_a_wait_or_walks_the_network_steps() {
    let hits = found_outside_retry(&[
        "fn jittered(",
        "fn spread_up(",
        "NETWORK_WAIT_STEPS[",
        "NETWORK_WAIT_STEPS.get(",
        "NETWORK_WAIT_STEPS.len()",
    ]);
    assert!(
        hits.is_empty(),
        "a second retry loop outside crates/llm/src/retry/ (run it through retry::run):\n{}",
        hits.join("\n")
    );
}

#[test]
fn the_finder_and_the_long_network_wait_retry_through_the_one_loop() {
    for (file, policy) in [
        (
            "server/src/ai_audit/agent_finder/api_agent.rs",
            "RetryPolicy::AGENT_FINDER",
        ),
        ("llm/src/network_wait.rs", "RetryPolicy::NETWORK_WAIT"),
        ("llm/src/retry.rs", "RetryPolicy::ENGINE"),
    ] {
        let path = crates_dir().join(file);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        assert!(
            text.contains("retry::run(") || text.contains(" run(&RetryPolicy::"),
            "{file} must retry through the one loop"
        );
        assert!(text.contains(policy), "{file} must use {policy}");
    }
}
