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

#[track_caller]
pub fn assert_refuses(outcome: &Outcome, needles: &[&str]) {
    let text = all(outcome);
    assert!(!outcome.refusals.is_empty(), "expected a refusal, got none");
    for needle in needles {
        assert!(
            text.contains(needle),
            "the refusal lacks {needle:?}:\n{text}"
        );
    }
}

pub const ONE_IGNORE: &str = r#"
#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "bug: returns the wrong total"]
    fn totals_add_up() {
        assert_eq!(1 + 1, 2);
    }
}
"#;
