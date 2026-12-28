//! #559: the whole loop of a hold the client export finds. Every row of the clean project is
//! decided, so the export panel is clear, but the line one row quotes is not in the inspected
//! commit. The export is refused, the panel and Review show the row as held with the reason, the
//! reviewer confirms the row again and the next export goes through.

use std::path::Path;

use serde_json::Value;

use super::support::{self, Seed, Stack};
use super::{export_zip, start_export, Model};

/// A row the clean variant confirms by name.
const SITE: &str = "sql-04";

/// Replace the line `path:line` in the seeded clone, commit it and make that commit the inspected
/// one, so the report quotes code the inspected commit does not hold.
pub fn drop_the_quoted_line(data_dir: &Path, path: &str, line: usize) {
    let clone = data_dir.join("clones/acme-portal");
    let before = camerata_server::test_git::git(&clone, &["rev-parse", "HEAD"]);
    let file = clone.join(path);
    let text = std::fs::read_to_string(&file).expect("the cited file");
    let lines: Vec<&str> = text
        .lines()
        .enumerate()
        .map(|(i, l)| {
            if i + 1 == line {
                "// moved elsewhere"
            } else {
                l
            }
        })
        .collect();
    std::fs::write(&file, lines.join("\n") + "\n").expect("writable");
    let after = camerata_server::test_git::commit_all(&clone, "the quoted line is gone");
    let dir = data_dir.join("camerata/inspections");
    let mut changed = 0;
    for entry in std::fs::read_dir(&dir).expect("the inspections folder") {
        let saved = entry.expect("an entry").path();
        if saved.is_dir() {
            continue;
        }
        let json = std::fs::read_to_string(&saved).expect("readable");
        if json.contains(&before) {
            std::fs::write(&saved, json.replace(&before, &after)).expect("writable");
            changed += 1;
        }
    }
    assert!(changed > 0, "a saved inspection names the commit {before}");
}

/// The decision records the store holds for `key`, not counting the revoked ones.
pub fn live_records(stack: &Stack, key: &str) -> Vec<Value> {
    stack.store("decisions")["decisions"]
        .as_array()
        .expect("the decision records")
        .iter()
        .filter(|d| d["key"] == key && d["revoked_at"].is_null())
        .cloned()
        .collect()
}

#[test]
fn a_decided_row_the_export_holds_is_shown_confirmed_again_and_exported() {
    let model = Model::load();
    let site = model.site(SITE);
    let path = site["path"].as_str().expect("a path").to_string();
    let line = site["line"].as_u64().expect("a line") as usize;
    let place = format!("{path}:{line}");
    let stack = Stack::open_prepared(Seed::Clean, |data| drop_the_quoted_line(data, &path, line));

    // Every row is decided: the panel offers the export.
    stack.assert_shell_counts(&model.clean_strip());
    assert!(stack.gate_held().is_empty(), "{:?}", stack.gate_held());

    // The export is refused, and the panel shows the hold without a reload.
    let refused = start_export(&stack);
    stack.wait_for(
        "the refusal",
        "T.has('#export-refusal', 'the evidence re-check held 1 finding(s) for review')",
    );
    stack.wait_for("the held line", "T.count('.export-blocked') === 1");
    assert!(!refused.path.exists(), "no package is written");
    let held = stack.gate_held();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0]["reason"], "evidence_unverified", "{held:?}");
    let key = held[0]["key"].as_str().expect("a site key").to_string();
    assert_eq!(live_records(&stack, &key).len(), 1);

    // Review shows the row as held.
    stack.click(".export-blocked .export-open-review", "Open Review");
    stack.wait_for(
        "the held row in Review",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&place)
        ),
    );
    stack.wait_for(
        "the hold in the detail",
        "T.has('.site-detail', 'Held from export: evidence unverified. Decide it to release.')",
    );

    stack.look_at_the_next_row();
    // The answer is the one the row already had. Confirming it again is a new decision, made
    // knowing of the hold, so the hold falls.
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for(
        "the Export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    assert!(stack.gate_held().is_empty(), "{:?}", stack.gate_held());

    // The next export goes through.
    let zip_bytes = export_zip(&stack);
    assert!(zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).is_ok());
    stack.assert_shell_counts(&model.clean_strip());
    stack.assert_no_model_calls();
}
