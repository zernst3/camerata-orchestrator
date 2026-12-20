//! A Rust file nested deep enough to find out whether a scan path leaves room on its stack for
//! the parsers that read client files (#738).
//!
//! `camerata_checks::extract::nesting` lets `syn` read a Rust file nested up to
//! [`camerata_checks::extract::nesting::MAX_RUST_NESTING`] brackets deep, a limit measured on a
//! fresh 2 MiB thread. A scan path does not parse on a fresh thread: `syn` runs inside the AI
//! audit, under every poll frame of the path that is polling it, and in a debug build each level
//! of braces costs `syn` about 22 KB. A path whose frames take a large share of the stack overflows
//! on a file far under the limit, and an overflow aborts the process.
//!
//! Both 2 MiB stack tests (the command line's and the app job's) scan this same file, so the two
//! paths are held to the same input.

use std::path::Path;

/// How deep [`deep_rust_source`] nests its braces: half the nesting guard's limit. Before the app
/// job's body was boxed the app path overflowed a 2 MiB worker at 24 levels, while the command
/// line read 48.
pub const STACK_TEST_BRACE_DEPTH: usize = 32;

/// Where [`add_deep_rust_file`] puts the file, relative to the repository.
pub const DEEP_RUST_FILE: &str = "src/main.rs";

/// `fn main` with [`STACK_TEST_BRACE_DEPTH`] levels of braces, its own body included, one brace
/// per line. `main` is never dead code, so the file adds no finding of its own.
pub fn deep_rust_source() -> String {
    deep_rust_source_at(STACK_TEST_BRACE_DEPTH)
}

/// [`deep_rust_source`] with `depth` levels of braces. The synchronous inspection route's 2 MiB
/// test reads one at the nesting guard's own limit (#991): on the code before its stages were
/// boxed it overflowed a 2 MiB worker at 48 levels, while the boxed job reads 64.
pub fn deep_rust_source_at(depth: usize) -> String {
    let mut text = String::from("fn main() {\n");
    for level in 1..depth {
        text.push_str(&"    ".repeat(level));
        text.push_str("{\n");
    }
    text.push_str(&"    ".repeat(depth));
    text.push_str("let _ = 1;\n");
    for level in (0..depth).rev() {
        text.push_str(&"    ".repeat(level));
        text.push_str("}\n");
    }
    text
}

/// How many inline arrays [`deep_cargo_manifest`] nests: inside the `toml` crate's own recursion
/// limit (128), so its parser recurses all the way down, and past the about 106 levels at which it
/// overflows even a fresh 2 MiB thread in a debug build (#990).
pub const DEEP_TOML_ARRAYS: usize = 120;

/// A `Cargo.toml` whose `[package.metadata]` holds [`DEEP_TOML_ARRAYS`] nested inline arrays: a
/// hostile manifest no real project writes.
pub fn deep_cargo_manifest() -> String {
    format!(
        "[package]\nname = \"acme-three\"\nversion = \"0.1.0\"\n\n[package.metadata]\n\
         deep = {}1{}\n",
        "[".repeat(DEEP_TOML_ARRAYS),
        "]".repeat(DEEP_TOML_ARRAYS)
    )
}

/// A top-level key holding `depth` nested inline tables (`deep = {a = {a = ... 1}}`), the shape
/// that costs the `toml` parser the most stack per level (about 21 KB in a debug build, #990). Its
/// depth as the TOML depth check counts it is `depth`.
pub fn toml_inline_tables(depth: usize) -> String {
    format!("deep = {}1{}\n", "{a = ".repeat(depth), "}".repeat(depth))
}

/// A top-level key holding `depth` nested inline arrays (`deep = [[[...1...]]]`).
pub fn toml_inline_arrays(depth: usize) -> String {
    format!("deep = {}1{}\n", "[".repeat(depth), "]".repeat(depth))
}

/// A `Cargo.toml` whose deepest value is [`toml_inline_tables`]`(depth)`, ahead of a plain
/// `[package]` table.
pub fn cargo_manifest_with_inline_tables(depth: usize) -> String {
    format!(
        "{}\n[package]\nname = \"acme-three\"\nversion = \"0.1.0\"\n",
        toml_inline_tables(depth)
    )
}

/// A `pyproject.toml` whose deepest value is [`toml_inline_tables`]`(depth)`, ahead of a
/// `[project]` table that declares a Python version and Django (so stack detection, the dead code
/// checks and the runtime audit all have something to read in it).
pub fn pyproject_with_inline_tables(depth: usize) -> String {
    format!(
        "{}\n[project]\nname = \"acme-three\"\nrequires-python = \">=3.11\"\n\
         dependencies = [\"django>=4.2\"]\n",
        toml_inline_tables(depth)
    )
}

/// Write [`deep_rust_source`] to [`DEEP_RUST_FILE`] in the git repository at `repo` and commit it,
/// so the scan sees it as part of the checkout.
pub fn add_deep_rust_file(repo: &Path) {
    add_deep_rust_file_at(repo, STACK_TEST_BRACE_DEPTH);
}

/// [`add_deep_rust_file`] with [`deep_rust_source_at`]`(depth)`.
pub fn add_deep_rust_file_at(repo: &Path, depth: usize) {
    commit_file(repo, DEEP_RUST_FILE, &deep_rust_source_at(depth));
}

/// Write `text` to `rel` in the git repository at `repo` and commit it, so the scan sees it as
/// part of the checkout.
pub fn commit_file(repo: &Path, rel: &str, text: &str) {
    let path = repo.join(rel);
    std::fs::create_dir_all(path.parent().expect("the file has a folder"))
        .expect("the file's folder can be made");
    std::fs::write(&path, text).expect("the file can be written");
    for args in [
        &["add", rel][..],
        &["commit", "-q", "-m", "a deeply nested file"][..],
    ] {
        let out = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(repo)
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file is as deep as it says, and within what the nesting guard lets `syn` read, so the
    /// scan does parse it.
    #[test]
    fn the_deep_file_is_as_deep_as_it_says_and_the_guard_lets_it_through() {
        use camerata_checks::extract::{nesting, SourceLang};
        let text = deep_rust_source();
        assert_eq!(
            nesting::max_bracket_depth(SourceLang::Rust, &text),
            STACK_TEST_BRACE_DEPTH
        );
        assert!(nesting::parseable(SourceLang::Rust, &text));
        let at_limit = deep_rust_source_at(nesting::MAX_RUST_NESTING);
        assert_eq!(
            nesting::max_bracket_depth(SourceLang::Rust, &at_limit),
            nesting::MAX_RUST_NESTING
        );
        assert!(nesting::parseable(SourceLang::Rust, &at_limit));
        const { assert!(STACK_TEST_BRACE_DEPTH <= nesting::MAX_RUST_NESTING / 2) };
    }

    /// The TOML helpers are as deep as they say, and the at-limit manifests are what the depth
    /// check lets through.
    #[test]
    fn the_toml_helpers_are_as_deep_as_they_say() {
        use camerata_ai_detect::toml_guard::{toml_depth, within_limit, MAX_TOML_NESTING};
        assert_eq!(toml_depth(&toml_inline_tables(7)), 7);
        assert_eq!(toml_depth(&toml_inline_arrays(7)), 7);
        for at_limit in [
            cargo_manifest_with_inline_tables(MAX_TOML_NESTING),
            pyproject_with_inline_tables(MAX_TOML_NESTING),
        ] {
            assert_eq!(toml_depth(&at_limit), MAX_TOML_NESTING, "{at_limit}");
            assert!(within_limit(&at_limit));
        }
        assert!(!within_limit(&toml_inline_arrays(MAX_TOML_NESTING + 1)));
    }
}
