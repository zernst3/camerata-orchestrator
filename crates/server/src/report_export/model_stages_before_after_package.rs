//! The eight fixes of the client package (`docs/design/2026-12-28_client-package-eight-fixes.md`),
//! taken back from an export of today, each checked on the way, so the rest can be compared with
//! the old one.

use serde_json::{json, Value};

use super::{cells_of, column_letters, column_number};
use crate::xlsx_export::vocabulary as v;

const BUDGET: &str = " The review budget for this inspection is 20 places.";

/// The Glossary rows with new words, by the term as it reads now.
const REWORDED: [(&str, &str); 3] = [
    ("Effort", "Effort"),
    (v::H_ESTIMATED_HOURS, "Estimated hours"),
    (v::H_GENERAL_ADVICE, "Example from your code"),
];

pub(super) fn take_back(after: &mut Value, was: &Value, name: &str) {
    let taken = |of: &mut Value, key: &str| {
        of.as_object_mut()
            .and_then(|o| o.remove(key))
            .unwrap_or_else(|| panic!("{name}: no {key}"))
    };
    // Point 5: how many wait for the client. Nothing does in a saved run.
    for file in ["pdf", "inspection"] {
        let waiting = taken(
            &mut after[file]["counts"]["review"],
            "waiting_for_the_client",
        );
        assert_eq!(waiting["state"], v::NEEDS_CLIENT_CONFIRMATION, "{name}");
        assert_eq!(waiting["problems"], 0, "{name}");
    }
    // Point 7: the budget is on Start here only, and the summary opens in words.
    let line = &mut after["pdf"]["escalations"]["review_line"];
    let said = line.as_str().expect("the review line").to_string();
    let end = said.find(". ").expect("its first sentence") + 1;
    *line = json!(format!("{}{BUDGET}{}", &said[..end], &said[end..]));
    let summary = &mut after["pdf"]["executive_summary"];
    let opening = taken(summary, "opening");
    let opening = opening.as_str().expect("the opening");
    assert!(
        opening.starts_with("No critical problem is open, but the code has serious ones: 1 high"),
        "{name}: {opening}"
    );
    assert_eq!(taken(summary, "exposure")["secrets_in_the_code"], 0);
    assert_eq!(taken(summary, "critical_first"), false);
    taken(summary, "not_in_full_line");
    // Point 8: who may share it and rely on it.
    let note = after
        .pointer_mut("/pdf/confidentiality/handling_note")
        .expect("the handling note");
    assert!(note
        .as_str()
        .unwrap()
        .contains("may share it as it sees fit"));
    *note = was["pdf"]["confidentiality"]["handling_note"].clone();
    // Points 2 and 4: the totals and the reasons.
    let things = &mut after["pdf"]["three_things"];
    taken(things, "work");
    assert_eq!(taken(things, "dependency_line"), "", "{name}");
    let total = taken(things, "work_lines")[0].clone();
    for item in things["items"].as_array_mut().expect("the three") {
        assert_eq!(
            taken(item, "why_here"),
            "Why it stands here: its severity is high.",
            "{name}"
        );
    }
    taken(&mut after["inspection"]["summary"], "work_estimate");
    for task in after["inspection"]["tasks"].as_array_mut().expect("tasks") {
        assert_eq!(taken(task, "estimate"), "not yet estimated", "{name}");
    }

    let old = |sheet: &str| {
        let sheets = was["workbook"].as_array().expect("sheets");
        sheets.iter().find(|s| s["name"] == sheet).cloned()
    };
    for sheet in after["workbook"].as_array_mut().expect("sheets") {
        let sheet_name = sheet["name"].as_str().expect("a name").to_string();
        match sheet_name.as_str() {
            v::START_HERE => {
                let rows = sheet["rows"].as_array_mut().expect("rows");
                let before = rows.len();
                rows.retain(|r| r[0][1] != total);
                assert_eq!(before - rows.len(), 1, "{name}: the total");
                let count = rows.iter_mut().find(|r| r[0][1] == v::GLOSSARY);
                let count = &mut count.expect("the Glossary's row")[2][1];
                let n: usize = count.as_str().unwrap().parse().unwrap();
                *count = json!((n - 1).to_string());
            }
            v::GLOSSARY => glossary(sheet, &old(v::GLOSSARY).expect("it"), name),
            v::TASKS => {
                drop_column(sheet, v::H_ESTIMATE);
                // Point 3: What to do is never empty.
                for cells in cells_of(sheet).skip(1) {
                    cells.retain(|c| c[0] != "I" || c[1] == v::NO_FIX_WRITTEN);
                }
            }
            v::FIX_PLAN => {
                drop_column(sheet, v::H_ESTIMATED_HOURS);
                for (row, cells) in cells_of(sheet).enumerate() {
                    if row == 0 {
                        cells[8][1] = json!("Example from your code");
                        continue;
                    }
                    // The fix for this code came second, and nothing stood in What to do.
                    cells.retain(|c| c[1] != v::NO_GENERAL_ADVICE);
                    if cells.iter().any(|c| c[1] == v::NO_FIX_WRITTEN) {
                        cells.retain(|c| c[1] != v::GENERAL_IS_WHAT_TO_DO);
                        continue;
                    }
                    for cell in cells.iter_mut().filter(|c| c[0] == "H") {
                        cell[0] = json!("I");
                    }
                }
            }
            _ => {
                for cell in cells_of(sheet).flatten() {
                    if cell[1] == v::H_ESTIMATED_HOURS {
                        cell[1] = json!("Estimated hours");
                    }
                }
            }
        }
    }
}

/// Leave the column of `header` out and move those behind it one place to the left.
fn drop_column(sheet: &mut Value, header: &str) {
    let at = cells_of(sheet)
        .flat_map(|cells| cells.iter())
        .find(|c| c[1] == header)
        .and_then(|c| c[0].as_str())
        .map(column_number)
        .unwrap_or_else(|| panic!("no column {header}"));
    for cells in cells_of(sheet) {
        cells.retain(|c| column_number(c[0].as_str().unwrap_or_default()) != at);
        for cell in cells {
            let n = column_number(cell[0].as_str().unwrap_or_default());
            if n > at {
                cell[0] = column_letters(n - 1).into();
            }
        }
    }
}

fn glossary(sheet: &mut Value, old: &Value, name: &str) {
    let rows = sheet["rows"].as_array_mut().expect("rows");
    let before = rows.len();
    rows.retain(|r| r[0][1] != v::NEEDS_CLIENT_CONFIRMATION);
    assert_eq!(before - rows.len(), 1, "{name}: the new term");
    let old = old["rows"].as_array().expect("the old rows");
    for (now, was) in REWORDED {
        let row = rows.iter_mut().find(|r| r[0][1] == now);
        let row = row.unwrap_or_else(|| panic!("{name}: {now}"));
        let was = old.iter().find(|r| r[0][1] == was);
        let was = was.unwrap_or_else(|| panic!("{name}: the old entry of {now}"));
        assert_ne!(row[1], was[1], "{name}: {now} has new words");
        *row = was.clone();
    }
}
