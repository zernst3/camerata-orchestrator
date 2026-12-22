//! [`FirebaseRulesTestsChecker`]: FIREBASE-RULES-TESTS-1 (rule 13).
//!
//! A repository that deploys security rules but depends on no rules unit-testing library has no
//! rules tests. The absence is a plain fact, graded as a defect and emitted at a low severity.
//! It is held when the rules refuse everything or when a test runs against the emulator without that
//! library. Tests in a separate repository are invisible; the message says how to close the gap.

use super::config::{resolve, Doubt};
use super::functions::manifest_depends_on;
use super::grants::{sites, Grant};
use super::rtdb::Key;
use super::rules_checker::load;
use super::{held, RULE_RULES_TESTS};
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};
use crate::extract::paths::is_test_path;

const INTEREST_GLOBS: &[&str] = &[
    "**/package.json",
    "**/*.rules",
    "**/firebase.json",
    "**/database.rules.json",
    // Tests that run against the emulator with another library.
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.mjs",
    "**/*.cjs",
    "**/*.dart",
    "**/*.py",
    "**/*.kt",
    "**/*.java",
    "**/*.swift",
    "**/*.go",
];

/// Calls and settings that connect a client to the emulator of a service with rules.
const EMULATORS: &[&str] = &[
    "connectFirestoreEmulator(",
    "connectDatabaseEmulator(",
    "connectStorageEmulator(",
    "useFirestoreEmulator(",
    "useDatabaseEmulator(",
    "useStorageEmulator(",
    "FIRESTORE_EMULATOR_HOST",
    "FIREBASE_DATABASE_EMULATOR_HOST",
    "FIREBASE_STORAGE_EMULATOR_HOST",
];

/// The libraries Firebase provides to run rules against the emulator.
const TESTING_LIBRARIES: &[&str] = &["@firebase/rules-unit-testing", "@firebase/testing"];

/// What the tests of the repository show without the library of Firebase.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum OtherTests {
    None,
    /// A client runs against the emulator, but no refusal is expected.
    Emulator,
    /// A refusal is expected there too, so the test is about the rules.
    Refusal,
}

fn other_tests(files: &[(String, String)]) -> OtherTests {
    let of_file = |(path, content): &(String, String)| {
        let mut folders = path.split('/');
        if folders.clone().any(|s| s == "node_modules")
            || !(is_test_path(path) || folders.any(|s| s == "integration_test"))
        {
            return OtherTests::None;
        }
        let code: String = content
            .lines()
            .filter(|line| {
                let line = line.trim_start();
                !["//", "/*", "*", "#"]
                    .iter()
                    .any(|mark| line.starts_with(mark))
            })
            .flat_map(|line| [line, "\n"])
            .collect();
        if !EMULATORS.iter().any(|call| code.contains(call)) {
            return OtherTests::None;
        }
        let lower = code.to_ascii_lowercase().replace('_', "-");
        if lower.contains("permission-denied") || lower.contains("permissiondenied") {
            OtherTests::Refusal
        } else if lower.contains("firebase-admin") {
            // The Admin SDK passes every rule, also in the emulator.
            OtherTests::None
        } else {
            OtherTests::Emulator
        }
    };
    files.iter().map(of_file).max().unwrap_or(OtherTests::None)
}

/// The checker for the absence of rules tests.
#[derive(Debug, Clone, Copy, Default)]
pub struct FirebaseRulesTestsChecker;

impl ArchChecker for FirebaseRulesTestsChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        &[RULE_RULES_TESTS]
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let set = resolve(repo.files);
        let Some(first) = set.assessed.first() else {
            return Vec::new();
        };
        let has_tests = repo.files.iter().any(|(path, content)| {
            path.rsplit('/').next() == Some("package.json")
                && !path.split('/').any(|s| s == "node_modules")
                && TESTING_LIBRARIES
                    .iter()
                    .any(|lib| manifest_depends_on(content, lib))
        });
        if has_tests {
            return Vec::new();
        }
        // The row says the repository DEPLOYS rules, so it names only files `firebase.json`
        // confirms. When none is confirmed it is held for review and says why.
        let confirmed: Vec<_> = set
            .assessed
            .iter()
            .filter(|a| a.doubts.is_empty())
            .collect();
        let (grade, listed, doubts) = if confirmed.is_empty() {
            let mut doubts: Vec<Doubt> = set
                .assessed
                .iter()
                .flat_map(|a| a.doubts.iter().copied())
                .collect();
            doubts.sort_unstable();
            doubts.dedup();
            (
                ViolationGrade::Review,
                set.assessed.iter().collect(),
                doubts,
            )
        } else {
            (ViolationGrade::Defect, confirmed, Vec::new())
        };
        // Every listed file was read in full and lets nobody in.
        let loaded = load(repo.files, &set);
        let refuses_everything = listed.iter().all(|file| {
            let rules = loaded.rules.iter().find(|r| r.path == file.path);
            let rtdb = loaded.rtdb.iter().find(|r| r.path == file.path);
            rules.is_some_and(|r| sites(r).iter().all(|s| s.grant == Grant::Lock))
                || rtdb.is_some_and(|r| {
                    r.parsed.flatten().iter().all(|flat| {
                        [Key::Read, Key::Write]
                            .iter()
                            .all(|key| flat.node.rule(*key).is_none_or(|rule| rule.cond.is_false()))
                    })
                })
        });
        let others = other_tests(repo.files);
        let correct = if refuses_everything {
            Some("the rules refuse everything, so there is no access to test")
        } else if others == OtherTests::Refusal {
            Some("a test runs against the emulator with another library and expects a refusal")
        } else {
            None
        };
        let deployed: Vec<String> = listed.iter().map(|a| format!("`{}`", a.path)).collect();
        let mut message = format!(
            "This repo deploys security rules ({}) but has no rules tests: no package depends on `@firebase/rules-unit-testing`, the library Firebase provides to run rules against the emulator. If the rules are tested another way, for example against the emulator from another language or from a separate repo, that is not visible here.",
            deployed.join(", ")
        );
        if let Some(why) = correct {
            message = format!("{} {message}", held(why));
        } else if others == OtherTests::Emulator {
            message.push_str(" Tests in this repo do run against the emulator without that library. If they exercise the rules, no change is needed.");
        }
        for doubt in doubts {
            message.push(' ');
            message.push_str(doubt.sentence());
        }
        vec![ArchViolation {
            grade: if correct.is_some() || others == OtherTests::Emulator {
                ViolationGrade::Review
            } else {
                grade
            },
            rule_id: RULE_RULES_TESTS.to_string(),
            file: first.path.clone(),
            line: 0,
            object: None,
            message,
            severity: SEVERITY_MEDIUM,
        }]
    }

    /// Absence-based and advisory: a scan and CI rule, never a write-time bounce.
    fn runs_at_write_time(&self) -> bool {
        false
    }

    /// No assessed rules file: there is nothing to test.
    fn config_unsatisfied_for(&self, repo: &RepoView<'_>) -> bool {
        resolve(repo.files).assessed.is_empty()
    }
}
