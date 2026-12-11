//! Pattern rules of the `ai-app` domain: deterministic checks that read source code directly,
//! beside the AI surface map (epic #369).
//!
//! # Map checks and pattern checkers
//!
//! The map ([`super::inventory`]) is where the thin slice's checks will live once the extractors
//! fill it (wave 3 on #369). A pattern checker answers a rule that the code settles on its own,
//! today: a named switch in an SDK's options, a call shape, a keyword argument. It is an ordinary
//! [`ArchChecker`], so the inspection runs it now, gated like every other checker by the rules
//! the repo has selected (`ai-app` rules are listed for every repo and recommended where stack
//! detection found an AI library, #370).
//!
//! The building blocks here are also what the map's extractors need: which runtime a file runs
//! in ([`runtime`], which answers with the map's own [`Runtime`](super::inventory::Runtime) and
//! [`Fact`](super::inventory::Fact)), and the code tokens and string literals of a file
//! ([`code`]). The call-site extractor (#458) fills `CallContext::runtime` from [`runtime`], and
//! the browser rule (#371) can then move onto the map with the same decision.
//!
//! # The shape every pattern checker follows
//!
//! - **One file per rule**, named after the rule's subject (`browser_provider.rs`), holding one
//!   unit struct that implements [`ArchChecker`], its rule id as a `pub const`, and its tests in
//!   a `tests.rs` beside it (`browser_provider/tests.rs`).
//! - **One line in [`checkers`]** registers it. [`crate::arch_checker::all_checkers`] takes the
//!   whole list, so a new pattern rule never edits `arch_checker.rs`, and
//!   `every_pattern_checker_is_in_the_registry` (below) proves the list reaches it.
//! - **Code tokens only.** Read a file through [`code::CodeView`]: comments and string
//!   literals are masked out of `code`, so a comment or a string that only mentions a switch is
//!   never matched, and string literals are listed separately for the rules whose match target
//!   is a literal (a provider host). Read it with [`code::CodeView::read`] within the run's
//!   highlight budget (`RepoView::highlight_budget`, #1023). A file the highlighter cannot read
//!   within its limits (the budget, line length and nesting depth) yields no view but the reason
//!   ([`code::Unread`]); the rule then says so with a `NotAssessed` row carrying
//!   [`code::Unread::reason`] instead of reading as clean, as the browser rule does.
//! - **Test code is not read** ([`crate::extract::paths::is_test_path`]), and neither is
//!   vendored or built code ([`skipped_path`]).
//! - **A planted case per finding, and its twin,** in the keyed sample app
//!   (`crates/checks/tests/fixtures/acme-ai-sample/`), each in its own file with its own key
//!   file. `planted_tests` runs every checker in [`checkers`] over the sample app and holds each
//!   rule case to its key, so a new rule only adds its files.
//! - **Literal values only.** A switch set from a variable the file does not settle is not
//!   reported (the deterministic layer never guesses).
//!
//! # Before the Python rules (#372)
//!
//! Two helpers here are JavaScript-only today. `set_to_true` (the literal `true` after `:` or
//! `=`) is private to [`browser_provider`], and [`skipped_path`] lists only JavaScript's
//! vendored and built folders: it lacks `.venv/`, `venv/`, `site-packages/` and
//! `__pycache__/`. #372 moves `set_to_true` into [`code`] with Python's `True` and adds those
//! folders to [`skipped_path`], so each rule shares one helper instead of a copy.

pub mod browser_provider;
pub mod code;
pub mod runtime;

#[cfg(test)]
mod planted_tests;

use crate::arch_checker::ArchChecker;

/// Every pattern checker of the `ai-app` domain, one line per rule. Taken whole by
/// [`crate::arch_checker::all_checkers`].
pub fn checkers() -> Vec<Box<dyn ArchChecker>> {
    vec![Box::new(browser_provider::BrowserProviderChecker)]
}

/// JavaScript and TypeScript source files, the languages the browser rules read.
pub const JS_TS_GLOBS: &[&str] = &[
    "**/*.ts", "**/*.tsx", "**/*.mts", "**/*.cts", "**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs",
];

/// Vendored and built code: never read by a pattern checker.
pub fn skipped_path(path: &str) -> bool {
    const FRAGMENTS: &[&str] = &[
        "node_modules/",
        "/dist/",
        "/build/",
        "/.next/",
        ".min.js",
        "vendor/",
    ];
    let padded = format!("/{path}");
    FRAGMENTS.iter().any(|f| padded.contains(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_checker_is_in_the_registry() {
        let registered: std::collections::HashSet<&str> = crate::arch_checker::all_checkers()
            .iter()
            .flat_map(|c| c.rule_ids().iter().copied())
            .collect();
        for checker in checkers() {
            for id in checker.rule_ids() {
                assert!(registered.contains(id), "{id} is not in all_checkers()");
            }
        }
    }

    #[test]
    fn built_and_vendored_code_is_skipped() {
        for path in [
            "node_modules/openai/index.js",
            "web/.next/static/chunks/app.js",
            "dist/app.js",
            "web/build/app.js",
            "public/app.min.js",
            "vendor/sdk.js",
        ] {
            assert!(skipped_path(path), "{path}");
        }
        assert!(!skipped_path("web/src/components/ChatBox.tsx"));
        assert!(!skipped_path("src/builder/plan.ts"));
    }
}
