//! #725: the AI coverage statement in the package a reviewer exports. The seed is the clean
//! project whose saved inspection records the AI layer of its repo (`camerata seed-review
//! --variant ai-coverage`): the stack with its AI signals and the map of model call sites, built by
//! the real detection and the real extractor. The reviewer presses Export product; the package's
//! `json/inspection.json` and its workbook state the AI coverage, and every figure equals the
//! saved record the test reads from the store's own file.

use std::io::Read;

use serde_json::Value;

use super::support::{Seed, Stack};
use super::{export_zip, workbook_text};

#[allow(non_upper_case_globals)]
impl Seed {
    /// The clean project whose inspection records its AI layer (#725).
    pub const AiCoverage: Seed = Seed::variant("ai-coverage");
}

/// A JSON file of the export zip.
fn zip_json(zip_bytes: &[u8], name: &str) -> Value {
    let mut outer = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).unwrap();
    let mut data = String::new();
    outer
        .by_name(name)
        .unwrap_or_else(|e| panic!("{name} is in the package: {e}"))
        .read_to_string(&mut data)
        .unwrap();
    serde_json::from_str(&data).unwrap()
}

#[test]
fn the_exported_package_states_the_ai_coverage_from_the_run_record() {
    let stack = Stack::open(Seed::AiCoverage);

    // The run record, as the store keeps it: the repo's stack and its map of model call sites.
    let saved = stack.store("inspections");
    let entry = saved["entries"]
        .as_array()
        .and_then(|e| e.last())
        .expect("the seeded inspection")
        .clone();
    let recorded = &entry["report"]["stacks"][0];
    let repo = recorded["repo"].as_str().expect("the stack's repo");
    let calls = entry["report"]["ai_call_map"]["repos"][0]["map"]["call_sites"]
        .as_array()
        .expect("the map's call sites in the record");
    let named = calls
        .iter()
        .filter(|c| c["model"]["status"] != "not determined")
        .count();
    assert_eq!(
        (calls.len(), named),
        (3, 2),
        "the seed's record: {recorded}"
    );

    // The reviewer exports the package.
    let zip_bytes = export_zip(&stack);
    let inspection = zip_json(&zip_bytes, "json/inspection.json");
    let statements = inspection["coverage"]["ai_coverage"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "no AI coverage in inspection.json: {}",
                inspection["coverage"]
            )
        });
    assert_eq!(statements.len(), 1, "{statements:?}");
    let s = &statements[0];
    assert_eq!(s["repo"], repo);
    assert_eq!(s["state"], "mapped");
    let headline = format!(
        "AI use found. The inspection found {} model call sites.",
        calls.len()
    );
    assert_eq!(s["headline"], headline.as_str());
    assert_eq!(s["call_sites"], calls.len());
    let model = s["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["field"] == "Model id")
        .expect("the Model id figure");
    assert_eq!(model["determined"], named, "{model}");
    assert_eq!(model["not_determined"], calls.len() - named, "{model}");
    assert_eq!(s["found_in"], "Found in: package.json (openai)");
    let read_only =
        "This is a read-only inspection. It finds the paths. It does not try to exploit them.";
    assert_eq!(s["read_only"], read_only);

    // The workbook prints the same statement.
    let sheets = workbook_text(&zip_bytes);
    for line in [
        headline.as_str(),
        model["text"].as_str().unwrap(),
        read_only,
    ] {
        assert!(sheets.contains(line), "the workbook lacks {line:?}");
    }
    stack.assert_no_model_calls();
}
