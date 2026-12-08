//! The fixture the cases share: a throwaway workspace in the system temp folder, with one
//! crate (`crates/a`, package `pkg-a`), checked against an allowlist given as text.

use crate::check::{check_tree, Outcome};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const LIST: &str = "allow.txt";

/// A throwaway workspace under the system temp folder, removed on drop.
pub struct Fixture {
    pub root: PathBuf,
}

impl Fixture {
    pub fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "camerata-ignore-allowlist-{}-{tag}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Every fixture has one crate, `crates/a`, named `pkg-a`.
        let fx = Fixture { root };
        fx.file("crates/a/Cargo.toml", "[package]\nname = \"pkg-a\"\n");
        fx
    }

    pub fn file(&self, rel: &str, text: &str) -> &Self {
        let path = self.root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self
    }

    pub fn check(&self, list: &str) -> Outcome {
        check_tree(&self.root, list, LIST)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub fn all(outcome: &Outcome) -> String {
    outcome.refusals.join("\n")
}

#[track_caller]
pub fn assert_passes(outcome: &Outcome) {
    assert!(
        outcome.refusals.is_empty(),
        "expected no refusal, got:\n{}",
        all(outcome)
    );
}

/// Asserts that one refusal holds every needle. Needles split across two refusals do not
/// count: each case proves the sentence a reader of that one refusal sees.
#[track_caller]
pub fn assert_refuses(outcome: &Outcome, needles: &[&str]) {
    assert!(!outcome.refusals.is_empty(), "expected a refusal, got none");
    assert!(
        outcome
            .refusals
            .iter()
            .any(|refusal| needles.iter().all(|needle| refusal.contains(needle))),
        "no one refusal holds all of {needles:?}:\n{}",
        all(outcome)
    );
}

/// One ignored test whose own reason is a harness reason.
pub const ONE_IGNORE: &str = r#"
#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "perf harness: times the totals over a large ledger"]
    fn totals_add_up() {
        assert_eq!(1 + 1, 2);
    }
}
"#;

/// The same test, ignored with a reason that admits a known failure.
///
/// The attribute is split across two literals so this file never holds the exact text the full
/// gate's bug-ignore search looks for; the joined fixture is the same planted ignore.
pub const BUG_IGNORE: &str = concat!(
    r#"
#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "bu"#,
    r#"g: returns the wrong total"]
    fn totals_add_up() {
        assert_eq!(1 + 1, 2);
    }
}
"#
);
