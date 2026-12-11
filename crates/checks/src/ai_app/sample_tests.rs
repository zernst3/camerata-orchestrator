//! The keyed sample app `acme-ai-sample`: its key files read, and each planted case points at a
//! real line. Rule and extractor stories add their cases; this test keeps the key honest.

use serde::Deserialize;
use std::path::{Path, PathBuf};

/// One planted case: one file under `planted/`, named after its `id`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlantedCase {
    pub id: String,
    pub issue: u32,
    /// The corpus rule the case is for, when it is a rule case.
    #[serde(default)]
    pub rule_id: Option<String>,
    /// The source file, relative to the sample root.
    pub file: String,
    /// A comment on the planted line, so the case survives edits that move lines.
    pub marker: String,
    pub expect: Expect,
    /// For a runtime case (#786) that expects an entry: the runtime the map must show
    /// (`browser`, `server`, `edge function` or `worker`).
    #[serde(default)]
    pub runtime: Option<String>,
    /// For a case that expects "not determined": words the reason must contain.
    #[serde(default)]
    pub reason: Option<String>,
    /// For a tools case (#460) that expects an entry: the call site's whole tool list, by name
    /// (`[]` for a call that gives the model none).
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    /// For a store case (#460): the vector store entry at the line, by name.
    #[serde(default)]
    pub store: Option<String>,
    /// For a store case (#460): the store's access (`read`, `write` or `read and write`).
    #[serde(default)]
    pub access: Option<String>,
    /// For a retrieval case (#460): the stores the call site at the line retrieves from, by name.
    #[serde(default)]
    pub stores: Option<Vec<String>>,
}

/// What the inspection must produce for a planted case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(crate) enum Expect {
    #[serde(rename = "finding")]
    Finding,
    #[serde(rename = "no finding")]
    NoFinding,
    #[serde(rename = "entry")]
    Entry,
    #[serde(rename = "not determined")]
    NotDetermined,
}

pub(crate) fn sample_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acme-ai-sample")
}

/// Every planted case, sorted by id.
pub(crate) fn planted_cases() -> Vec<PlantedCase> {
    let dir = sample_root().join("planted");
    let mut cases: Vec<PlantedCase> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            let case: PlantedCase =
                toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert_eq!(
                p.file_stem().and_then(|s| s.to_str()),
                Some(case.id.as_str()),
                "a key file is named after its case id"
            );
            case
        })
        .collect();
    cases.sort_by(|a, b| a.id.cmp(&b.id));
    cases
}

#[test]
fn the_sample_app_states_it_is_made_up() {
    let readme = std::fs::read_to_string(sample_root().join("README.md")).unwrap();
    assert!(readme.contains("made up"), "{readme}");
    assert!(sample_root().join("planted/README.md").is_file());
}

#[test]
fn every_planted_case_points_at_its_marker_line() {
    for case in planted_cases() {
        let source = std::fs::read_to_string(sample_root().join(&case.file))
            .unwrap_or_else(|e| panic!("{}: {}: {e}", case.id, case.file));
        assert_eq!(
            source.matches(&case.marker).count(),
            1,
            "{}: the marker must appear exactly once in {}",
            case.id,
            case.file
        );
        assert!(case.issue > 0, "{}", case.id);
        if matches!(case.expect, Expect::Finding | Expect::NoFinding) {
            assert!(
                case.rule_id.is_some(),
                "{}: a rule case names its rule",
                case.id
            );
        }
    }
}

#[test]
fn a_key_file_reads_in_the_documented_format() {
    let case: PlantedCase = toml::from_str(
        "id = \"literal-model-id\"\nissue = 458\nfile = \"js-service/src/literal.js\"\nmarker = \"planted: literal-model-id\"\nexpect = \"entry\"\n",
    )
    .unwrap();
    assert_eq!(case.expect, Expect::Entry);
    assert_eq!(case.rule_id, None);
    assert!(toml::from_str::<PlantedCase>(
        "id = \"x\"\nissue = 1\nfile = \"a\"\nmarker = \"m\"\nexpect = \"maybe\"\n"
    )
    .is_err());
}
