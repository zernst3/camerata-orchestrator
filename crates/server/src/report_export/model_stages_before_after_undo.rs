//! The changes that made the package say what the reviewer saw and decided, taken back from an
//! export of today, each checked on the way, so the rest can be compared with the old one.

use serde_json::{json, Value};

use crate::xlsx_export::vocabulary as v;

/// The Glossary rows whose words changed with it, by term.
const REWORDED: [&str; 8] = [
    "Fix order",
    "First",
    "Next",
    "Later",
    "Confidence",
    "Review budget",
    "Decision so far",
    "Why the severity changed",
];

/// Take the changes back from `after`; `was` is the old export. An undecided row reads in one
/// wording, with its counts; the day the package was made stands beside the inspection's.
pub(super) fn take_back(after: &mut Value, was: &Value, name: &str) {
    for file in ["pdf", "inspection"] {
        let review = after[file]["counts"]["review"]
            .as_object_mut()
            .expect("the review counts");
        assert!(review.remove("waiting_for_a_decision").is_some(), "{name}");
        assert!(review.remove("edited_not_decided").is_some(), "{name}");
        let undecided = review
            .remove("not_individually_reviewed")
            .expect("what nobody decided");
        assert_eq!(undecided["state"], v::NOT_INDIVIDUALLY_REVIEWED, "{name}");
        let dates = if file == "pdf" { "cover" } else { "provenance" };
        let made = after[file][dates]
            .as_object_mut()
            .and_then(|c| c.remove("package_made_on"));
        assert_eq!(made, Some(json!("<time>")), "{name}: {file}");
    }
    shorten(&mut after["pdf"]["escalations"]["review_line"], name);
    for row in after["inspection"]["findings"]
        .as_array_mut()
        .expect("rows")
    {
        if row["disposition_kind"] == v::NOT_INDIVIDUALLY_REVIEWED {
            row["disposition_kind"] = json!("Unresolved");
            let label = row["disposition_label"].as_str().expect("a label");
            row["disposition_label"] =
                json!(label.replacen(v::NOT_INDIVIDUALLY_REVIEWED, "Open", 1));
        }
    }
    let old = |sheet: &str| {
        was["workbook"]
            .as_array()
            .and_then(|sheets| sheets.iter().find(|s| s["name"] == sheet))
            .and_then(|s| s["rows"].as_array())
            .unwrap_or_else(|| panic!("the old {sheet}"))
    };
    for sheet in after["workbook"].as_array_mut().expect("sheets") {
        let sheet_name = sheet["name"].as_str().expect("a name").to_string();
        let rows = sheet["rows"].as_array_mut().expect("rows");
        match sheet_name.as_str() {
            v::START_HERE => {
                let made = json!([["A", v::P_PACKAGE_MADE_ON], ["B", "<time>"]]);
                let before = rows.len();
                rows.retain(|r| *r != made);
                assert_eq!(before - rows.len(), 1, "{name}: the day it was made");
                for row in rows.iter_mut().filter(|r| r[0][1] == "Reviewed in person") {
                    shorten(&mut row[1][1], name);
                }
            }
            v::GLOSSARY => glossary(rows, old(v::GLOSSARY), name),
            // The Decision so far column is new here. Where it stands depends on the columns before
            // it: one with no value in any row is left out.
            v::YOUR_CONVENTIONS => {
                let gone = rows
                    .iter()
                    .filter_map(Value::as_array)
                    .flatten()
                    .find(|c| c[1] == v::H_DECISION_SO_FAR)
                    .and_then(|c| c[0].as_str())
                    .expect("the Decision so far column")
                    .as_bytes()[0];
                for cells in rows.iter_mut().filter_map(Value::as_array_mut) {
                    cells.retain(|c| c[1] != v::H_DECISION_SO_FAR);
                    for cell in cells.iter_mut() {
                        let column = cell[0].as_str().expect("a column").as_bytes()[0];
                        if column > gone {
                            cell[0] = json!(((column - 1) as char).to_string());
                        }
                    }
                }
            }
            _ => {
                for cells in rows.iter_mut().filter_map(Value::as_array_mut) {
                    if sheet_name == v::FIX_PLAN {
                        for cell in cells
                            .iter_mut()
                            .filter(|c| c[1] == v::NOT_INDIVIDUALLY_REVIEWED)
                        {
                            cell[1] = json!("Open");
                        }
                    }
                    // Blank before.
                    cells.retain(|c| c[1] != v::NOT_INDIVIDUALLY_REVIEWED);
                }
            }
        }
    }
}

/// `text` without the sentence that counts what nobody decided, which is its last.
fn shorten(text: &mut Value, name: &str) {
    let said = text.as_str().expect("the review line");
    let at = said
        .find(&format!(" {}: ", v::NOT_INDIVIDUALLY_REVIEWED))
        .unwrap_or_else(|| panic!("{name}: {said}"));
    assert!(
        said.ends_with(v::NOT_INDIVIDUALLY_REVIEWED_MEANING),
        "{name}: {said}"
    );
    *text = json!(said[..at]);
}

/// "Open" is the new wording now, and the entries of [`REWORDED`] have new words. The two that
/// are also key terms keep their short entry.
fn glossary(rows: &mut [Value], old: &[Value], name: &str) {
    let mut reworded = std::collections::BTreeSet::new();
    for row in rows {
        let term = row[0][1].as_str().unwrap_or_default().to_string();
        let (was_term, key_term) = (
            if term == v::NOT_INDIVIDUALLY_REVIEWED {
                "Open"
            } else {
                term.as_str()
            },
            row[2][1] == "Key terms",
        );
        if key_term || !(was_term == "Open" || REWORDED.contains(&was_term)) {
            continue;
        }
        let was = old
            .iter()
            .find(|r| r[0][1] == was_term && r[2][1] != "Key terms")
            .unwrap_or_else(|| panic!("{name}: the old entry of {was_term}"));
        assert_ne!(row[1], was[1], "{name}: {was_term} has new words");
        row[0] = was[0].clone();
        row[1] = was[1].clone();
        // The older change to this row's place is checked by the test itself.
        if was_term != "Why the severity changed" {
            row[2] = was[2].clone();
        }
        reworded.insert(was_term.to_string());
    }
    assert_eq!(reworded.len(), REWORDED.len() + 1, "{name}: {reworded:?}");
}
