#![allow(clippy::unwrap_used)]
//! The never-panicking writers are copied, on purpose, into each crate that prints inside a run
//! (#944, owner ruling on PR 1038: no shared crate, no shared public function). The copies must stay
//! identical: a fix made to one and not the others would leave a crate that can still panic on a
//! closed terminal. This test compares, line for line, the part of each copy between
//! `// -- writers` and `// -- end of writers`. The one allowed difference is visibility: the
//! command line's writers are `pub` (its exported macros call them from other crates), the
//! private copies `pub(crate)`.

use std::path::Path;

/// Every copy, the command line's first.
const COPIES: [&str; 5] = [
    "cli/src/print.rs",
    "server/src/print.rs",
    "llm/src/print.rs",
    "checks/src/print.rs",
    "api-types/src/print.rs",
];

/// The writers of the copy at `path` (under `crates/`), visibility made equal.
fn writers(path: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path);
    let text = std::fs::read_to_string(&file)
        .unwrap_or_else(|e| panic!("{} is read: {e}", file.display()));
    // The markers are whole lines: the docs quote them inside a sentence.
    let lines: Vec<&str> = text.lines().collect();
    let marker = |m: &str| {
        let at: Vec<usize> = (0..lines.len())
            .filter(|&i| lines[i].starts_with(m))
            .collect();
        assert_eq!(at.len(), 1, "{path} has one line starting `{m}`");
        at[0]
    };
    let start = marker("// -- writers");
    let end = marker("// -- end of writers");
    assert!(start < end, "{path}: the writers start before they end");
    lines[start..end]
        .join("\n")
        .replace("pub(crate) fn ", "pub fn ")
}

#[test]
fn every_copy_of_the_writers_matches_the_command_lines() {
    let first = writers(COPIES[0]);
    assert!(
        first.contains("let _ = std::io::stderr().lock().write_fmt(args);")
            && first.contains("let _ = std::io::stdout().lock().write_fmt(args);"),
        "the command line's writers drop a failed write:\n{first}"
    );
    for copy in &COPIES[1..] {
        assert_eq!(
            writers(copy),
            first,
            "{copy} keeps the same writers as cli/src/print.rs"
        );
    }
}

/// Each crate that holds a copy denies bare prints outside its tests, so the copy is the only
/// way it prints.
#[test]
fn every_crate_with_a_copy_denies_bare_prints() {
    for (lib, copy) in [
        ("cli/src/lib.rs", "cli"),
        ("server/src/lib.rs", "server"),
        ("llm/src/lib.rs", "llm"),
        ("checks/src/lib.rs", "checks"),
        ("api-types/src/lib.rs", "api-types"),
    ] {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(lib);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("deny(clippy::print_stdout, clippy::print_stderr)"),
            "{copy}: {lib} denies clippy::print_stdout and clippy::print_stderr"
        );
    }
}
