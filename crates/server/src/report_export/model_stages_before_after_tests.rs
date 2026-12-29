//! #584 done-when: an export of a saved run made by this build differs from the export the build
//! before the model stages list made of the same run ONLY by the new section, and by the one Key
//! terms row the PO allowed with it (2026-12-01): "Model stages", which points to the list. The Key
//! terms diagram (#743) came after it and is set aside the same way: its PDF data and its Glossary
//! rows. The Reviewer decisions sheet's Ruling scope and Carrier columns (#333) are set aside the
//! same way: the two columns, the two Glossary rows and the Glossary's row count on Start here.
//!
//! `saved_runs.json` holds two synthetic saved runs (`report.json` as a run folder stores it): an
//! older run with no stage record, and a run whose stages were recorded. `before_export.json` is
//! what the build before #584 (feat/audit-report-export at the merge base of this branch) exported
//! from each, reduced by [`super::export_surfaces::export_surfaces`]. To regenerate it, run that
//! function over the same saved runs on that build.

use serde_json::Value;

use super::export_surfaces::export_surfaces;
use super::{model_stages, ModelStagesJson};
use crate::onboard::ScanReport;
use crate::xlsx_export::vocabulary::{
    DEPENDENCIES, GLOSSARY, H_CARRIER, H_RULING_SCOPE, KEY_TERMS_DIAGRAM, MODEL_STAGES,
    P_MODELS_BY_STAGE, REVIEWER_DECISIONS, START_HERE,
};

const SAVED_RUNS: &str =
    include_str!("../../tests/fixtures/model_stages_before_after/saved_runs.json");
const BEFORE_EXPORT: &str =
    include_str!("../../tests/fixtures/model_stages_before_after/before_export.json");

/// The fault of the one problem of each saved run, which titles its Task.
const FAULT: &str = "detail for SEC-1";

/// The columns no row of a saved run has a value for, by sheet.
const LEFT_OUT: [&str; 12] = [
    "Fix plan: Same change in",
    "All problems: Also found at",
    "All problems: Carried from",
    "All problems: Merged into",
    "Needs a decision: Also found at",
    "Needs a decision: Carried from",
    "Needs a decision: Merged into",
    "Your conventions: Also found at",
    "All source rows: Also found at",
    "All source rows: Carried from",
    "All source rows: Merged into",
    "Reviewer decisions: Merged into",
];

fn column_number(letters: &str) -> usize {
    letters
        .bytes()
        .fold(0, |n, b| n * 26 + usize::from(b - b'A') + 1)
}

fn column_letters(mut n: usize) -> String {
    let mut out = String::new();
    while n > 0 {
        out.insert(0, char::from(b'A' + ((n - 1) % 26) as u8));
        n = (n - 1) / 26;
    }
    out
}

/// The cells of each row of a sheet, each with its column's letters.
fn cells_of(sheet: &mut Value) -> impl Iterator<Item = &mut Vec<Value>> {
    let rows = sheet["rows"].as_array_mut().into_iter().flatten();
    rows.filter_map(Value::as_array_mut)
}

/// Leave the columns of `workbook` out that a sheet prints only when a row has a value for them
/// and move the columns behind each one place to the left. Returns what was left out, as
/// "sheet: header".
fn leave_out_unused_columns(workbook: &mut Value) -> Vec<String> {
    use crate::xlsx_export::vocabulary as v;
    let mut out = Vec::new();
    for sheet in workbook.as_array_mut().expect("sheets") {
        let name = sheet["name"].as_str().unwrap_or_default().to_string();
        if name == GLOSSARY {
            continue;
        }
        for header in [
            v::H_ALSO_FOUND_AT,
            v::H_CARRIED_FROM,
            v::H_MERGED_INTO,
            v::H_SAME_CHANGE_IN,
        ] {
            let cells: Vec<Value> = cells_of(sheet).flat_map(|r| r.clone()).collect();
            let Some(at) = cells.iter().find(|c| c[1] == header) else {
                continue;
            };
            let at = at[0].as_str().unwrap_or_default().to_string();
            // A row above the header (a note over the table) stands in the first column.
            if cells.iter().filter(|c| c[0] == at.as_str()).count() > 1 {
                continue;
            }
            for cells in cells_of(sheet) {
                cells.retain(|c| c[0] != at.as_str());
                for cell in cells {
                    let n = column_number(cell[0].as_str().unwrap_or_default());
                    if n > column_number(&at) {
                        cell[0] = column_letters(n - 1).into();
                    }
                }
            }
            out.push(format!("{name}: {header}"));
        }
    }
    out
}

/// Give the Task cells of `after` the title they had `before`, after checking the new one.
fn name_tasks_as_before(after: &mut Value, before: &Value) {
    use crate::xlsx_export::vocabulary as v;
    let sheets = after.as_array_mut().expect("sheets");
    for (sheet, old) in sheets.iter_mut().zip(before.as_array().expect("sheets")) {
        if ![v::TASKS, v::FIX_PLAN].contains(&sheet["name"].as_str().unwrap_or_default()) {
            continue;
        }
        let mut named = 0;
        for (r, row) in cells_of(sheet).enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                let was = &old["rows"][r][c][1];
                if cell[1] == FAULT && *was != FAULT {
                    cell[1] = was.clone();
                    named += 1;
                }
            }
        }
        assert_eq!(named, 1, "one Task cell on {}", old["name"]);
    }
}

/// The rows the Start here sheet gains: the heading (with the note in column B when there is
/// one), then one row per stage.
fn section_rows(stages: &ModelStagesJson) -> Vec<Value> {
    let mut heading = vec![serde_json::json!(["A", P_MODELS_BY_STAGE])];
    if let Some(note) = &stages.note {
        heading.push(serde_json::json!(["B", note]));
    }
    let mut rows = vec![Value::Array(heading)];
    for stage in &stages.stages {
        rows.push(serde_json::json!([["A", stage.label], ["B", stage.detail]]));
    }
    rows
}

#[test]
fn an_export_before_and_after_the_list_differs_only_by_the_new_section() {
    let saved: Value = serde_json::from_str(SAVED_RUNS).expect("saved runs");
    let mut before: Value = serde_json::from_str(BEFORE_EXPORT).expect("the before export");
    for name in ["older_run", "recorded_run"] {
        let report: ScanReport =
            serde_json::from_value(saved[name].clone()).expect("the saved run loads");
        let stages = model_stages(&report);
        assert!(!stages.stages.is_empty(), "{name}: the run used models");
        let list = serde_json::to_value(&stages).expect("serializes");
        let mut after = export_surfaces(&report);
        // #850: the executive summary's legacy row tally `open`, which nothing printed or read,
        // is gone from the PDF data. It is the one key the export before has and this one lacks.
        let retired = before[name]["pdf"]["executive_summary"]
            .as_object_mut()
            .and_then(|s| s.remove("open"));
        assert!(retired.is_some(), "{name}: the export before had the tally");
        assert!(
            after["pdf"]["executive_summary"].get("open").is_none(),
            "{name}: the tally is retired"
        );
        // #487: the framework wording contract refuses "certification" in a client file, so the
        // disclaimer says "assurance" where the export before said "certification". The one
        // word, in the PDF data's disclaimer; nothing else of it changes.
        let disclaimer = before[name]["pdf"]["disclaimer"]
            .as_str()
            .expect("the export before had a disclaimer")
            .to_string();
        assert!(
            disclaimer.contains("It is not a certification, warranty"),
            "{name}: {disclaimer}"
        );
        before[name]["pdf"]["disclaimer"] =
            Value::String(disclaimer.replace("not a certification,", "not an assurance,"));
        let was = &before[name];
        package_undo::take_back(&mut after, was, name);
        undo::take_back(&mut after, was, name);

        // The PDF data's cover gains the list; nothing else in the PDF data changes.
        let added = after["pdf"]["cover"]
            .as_object_mut()
            .and_then(|c| c.remove("model_stages"));
        assert_eq!(added.as_ref(), Some(&list), "{name}: the PDF data");
        // The one Key terms row the PO allowed: last on the PDF's Key terms page.
        let terms = after["pdf"]["words"]["key_terms"]
            .as_array_mut()
            .expect("the PDF's key terms");
        let last = terms.pop().expect("a key term");
        assert_eq!(
            last["term"], MODEL_STAGES,
            "{name}: the new key term is last"
        );
        // #646 (the report version, #720): the cover gains the version it is and the date that
        // version was sealed. Neither saved run is a recheck, so each is version 1, dated the
        // inspection date (a time, so `<time>` once normalized). `replaces_note` is absent.
        let cover = after["pdf"]["cover"].as_object_mut().expect("the cover");
        assert_eq!(
            cover.remove("report_version"),
            Some(serde_json::json!(1)),
            "{name}: the cover's report version"
        );
        assert_eq!(
            cover.remove("version_dated"),
            Some(serde_json::json!("<time>")),
            "{name}: the cover's version date"
        );
        // #743: the PDF data gains the Key terms diagram, with the run's own counts.
        let diagram = after["pdf"]
            .as_object_mut()
            .and_then(|d| d.remove("key_terms_diagram"))
            .expect("the Key terms diagram");
        assert_eq!(diagram["heading"], KEY_TERMS_DIAGRAM, "{name}: the diagram");
        // #855: Coverage states the areas applied to each repo. This export has no rule library,
        // so the line says it is not stated; it is the only Coverage key a run with no gap gains.
        let not_stated = serde_json::to_value(crate::report_export::coverage_gaps::rules_applied(
            &report, None,
        ))
        .expect("serializes");
        let applied = after["pdf"]["coverage_gaps"]
            .as_object_mut()
            .and_then(|g| g.remove("rules_applied"));
        assert_eq!(
            applied.as_ref(),
            Some(&not_stated),
            "{name}: the PDF's Rules applied"
        );
        // The scorecard says what was not fully checked, and Dependencies why it cannot say that
        // none are vulnerable. Neither saved run has a gap, so only the empty values are new.
        for row in after["pdf"]["scorecard"]["rows"]
            .as_array_mut()
            .expect("the scorecard")
        {
            let row = row.as_object_mut().expect("a scorecard row");
            for key in ["rules_with_gap", "rules_nothing_to_check"] {
                assert_eq!(row.remove(key), Some(serde_json::json!(0)), "{name}: {key}");
            }
            // The one rule of each area reported something.
            let line = "1 rule: 1 with something reported";
            assert_eq!(row.remove("rules_line"), Some(line.into()), "{name}");
        }
        // #1789: the line under the scorecard says that Security counts the known vulnerabilities.
        let footnote = &mut after["pdf"]["scorecard"]["footnote"];
        let said = footnote.as_str().expect("the footnote").to_string();
        let new = " Security also counts every known vulnerability in a package you use.";
        assert!(said.contains(new), "{name}: {said}");
        *footnote = said.replace(new, "").into();
        let empty_line = after["pdf"]["dependency_snapshot"]
            .as_object_mut()
            .and_then(|d| d.remove("empty_line"));
        assert_eq!(empty_line, Some("".into()), "{name}: Dependencies");
        for file in ["pdf", "inspection"] {
            let gaps = after[file]["counts"]["other"]
                .as_object_mut()
                .and_then(|c| c.remove("rules_with_gap"));
            assert_eq!(gaps, Some(serde_json::json!(0)), "{name}: {file} counts");
        }
        // #1609: the PDF's Dependencies section lists the upgrades to make. Neither saved run has a
        // dependency advisory, so the list is there and empty and no line counts the rest.
        let snapshot = after["pdf"]["dependency_snapshot"]
            .as_object_mut()
            .expect("the dependency snapshot");
        assert_eq!(
            snapshot.remove("upgrades"),
            Some(serde_json::json!([])),
            "{name}: the upgrades to make"
        );
        assert_eq!(
            snapshot.remove("upgrades_more_line"),
            Some(serde_json::json!("")),
            "{name}: the line that counts the rest"
        );
        // #1772: a repeated critical or high problem with no fix text says so where it said nothing.
        for (pattern, old) in after["pdf"]["sub_group_patterns"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .zip(
                was["pdf"]["sub_group_patterns"]
                    .as_array()
                    .into_iter()
                    .flatten(),
            )
        {
            if old["fix"] == "" && pattern["fix"] == crate::xlsx_export::vocabulary::NO_FIX_WRITTEN
            {
                pattern["fix"] = "".into();
            }
        }
        // The owner's line of 2026-12-23: what was not done names legal requirements, right after
        // the penetration test.
        let [_, legal] = crate::report_export::OUTSIDE_THE_INSPECTION;
        let not_done = after["pdf"]["methodology"]["not_done"]
            .as_array_mut()
            .expect("what was not done");
        assert_eq!(not_done.remove(1), legal, "{name}: the legal line");
        // The Task is titled by the fault of its one Fix, no longer by the name of the rule.
        for at in [
            "/pdf/tasks/groups/0/lines/0/title",
            "/inspection/tasks/0/title",
        ] {
            let title = after.pointer_mut(at).expect("a Task's title");
            assert_eq!(title, FAULT, "{name}: {at}");
            *title = was.pointer(at).expect("the old title").clone();
        }
        assert_eq!(after["pdf"], was["pdf"], "{name}: the rest of the PDF data");

        // json/inspection.json's provenance gains the same list; nothing else changes.
        let added = after["inspection"]["provenance"]
            .as_object_mut()
            .and_then(|p| p.remove("model_stages"));
        assert_eq!(added.as_ref(), Some(&list), "{name}: json/inspection.json");
        // #646 (the report version, #720): the provenance is the same cover, so it gains the
        // same two fields with the same values.
        let provenance = after["inspection"]["provenance"]
            .as_object_mut()
            .expect("the provenance");
        assert_eq!(
            provenance.remove("report_version"),
            Some(serde_json::json!(1)),
            "{name}: json/inspection.json's report version"
        );
        assert_eq!(
            provenance.remove("version_dated"),
            Some(serde_json::json!("<time>")),
            "{name}: json/inspection.json's version date"
        );
        // #855: json/inspection.json's coverage is the PDF's, with the same Rules applied line.
        let applied = after["inspection"]["coverage"]
            .as_object_mut()
            .and_then(|g| g.remove("rules_applied"));
        assert_eq!(
            applied.as_ref(),
            Some(&not_stated),
            "{name}: json/inspection.json's Rules applied"
        );
        assert_eq!(
            after["inspection"], was["inspection"],
            "{name}: the rest of json/inspection.json"
        );

        // #707: the Dependencies sheet gains "Dependency scope" and "Why the severity changed"
        // right after Severity, before Repo. The two header cells are the only change on that
        // sheet.
        let sheets = after["workbook"].as_array_mut().expect("sheets");
        let deps = sheets
            .iter_mut()
            .find(|s| s["name"] == DEPENDENCIES)
            .expect("a Dependencies sheet");
        let header = deps["rows"][0]
            .as_array_mut()
            .expect("the Dependencies header row");
        let before_header = was["workbook"]
            .as_array()
            .and_then(|sheets| sheets.iter().find(|s| s["name"] == DEPENDENCIES))
            .and_then(|s| s["rows"][0].as_array())
            .expect("the old Dependencies header row");
        let column_letter = |i: usize| -> String {
            let mut out = String::new();
            let mut n = i + 1;
            while n > 0 {
                let r = (n - 1) % 26;
                out.insert(0, (b'A' + r as u8) as char);
                n = (n - 1) / 26;
            }
            out
        };
        let mut want_header: Vec<Value> = Vec::new();
        for (i, cell) in before_header.iter().enumerate() {
            let text = cell[1].as_str().expect("a header text");
            if i == 3 {
                want_header.push(serde_json::json!(["D", "Dependency scope"]));
                want_header.push(serde_json::json!(["E", "Why the severity changed"]));
            }
            // #1691: "Decision so far" stands before the way back.
            if text == crate::xlsx_export::vocabulary::H_BACK_TO_START {
                want_header.push(serde_json::json!([column_letter(i + 2), "Decision so far"]));
            }
            let back_or_later = want_header.len() > i + 2;
            let at = if i >= 3 { i + 2 } else { i } + usize::from(back_or_later);
            want_header.push(serde_json::json!([column_letter(at), text]));
        }
        assert_eq!(
            header.as_slice(),
            want_header.as_slice(),
            "{name}: the Dependencies header"
        );
        *header = before_header.clone();

        // The same day: Not checked says above its table what no inspection covers.
        let not_checked = after["workbook"]
            .as_array_mut()
            .and_then(|sheets| {
                sheets
                    .iter_mut()
                    .find(|s| s["name"] == crate::xlsx_export::vocabulary::NOT_CHECKED)
            })
            .and_then(|s| s["rows"].as_array_mut())
            .expect("the Not checked rows");
        let above: Vec<Value> = not_checked.drain(..2).collect();
        assert_eq!(
            above,
            crate::report_export::OUTSIDE_THE_INSPECTION
                .map(|line| serde_json::json!([["A", line]])),
            "{name}: the lines above Not checked"
        );

        // The one Key terms row on the Glossary sheet: in its Key terms block and in the full
        // list, so the Glossary's row count on Start here grows by two.
        let sheets = after["workbook"].as_array_mut().expect("sheets");
        let glossary = sheets
            .iter_mut()
            .find(|s| s["name"] == GLOSSARY)
            .expect("a Glossary sheet");
        let rows = glossary["rows"].as_array_mut().expect("rows");
        // #743: the Key terms diagram heads the Glossary sheet: its heading row and every row
        // that names it in the last column.
        let diagram_len = rows.len();
        rows.retain(|r| {
            !r.as_array().is_some_and(|cells| {
                cells
                    .iter()
                    .any(|c| c[1] == KEY_TERMS_DIAGRAM && (c[0] == "A" || c[0] == "C"))
            })
        });
        let diagram_rows = diagram_len - rows.len();
        assert_eq!(
            diagram_rows,
            // The heading, one row for each box, then the lines on rules and on the shape.
            1 + crate::xlsx_export::vocabulary::key_terms_diagram()
                .flatten(0)
                .len()
                + 2,
            "{name}: the diagram's Glossary rows"
        );
        // #707: one new Glossary row for "Dependency scope", and the "Why the severity changed"
        // row now names the Dependencies sheet too.
        let expected_new = serde_json::json!([
            ["A", "Dependency scope"],
            ["B", "Whether a package ships to production (Production), is used only to build, test or lint (Development) or cannot be told (Unknown)."],
            ["C", "Dependencies"]
        ]);
        let added = rows
            .iter()
            .find(|r| r[0] == serde_json::json!(["A", "Dependency scope"]))
            .cloned();
        assert_eq!(added, Some(expected_new), "{name}: the new Glossary row");
        rows.retain(|r| r[0] != serde_json::json!(["A", "Dependency scope"]));
        let changed = rows
            .iter_mut()
            .find(|r| r[0] == serde_json::json!(["A", "Why the severity changed"]))
            .expect("the Why the severity changed Glossary row");
        assert_eq!(
            changed[2],
            serde_json::json!(["C", "All problems; Dependencies"]),
            "{name}: the changed Glossary row"
        );
        changed[2] = serde_json::json!(["C", "All problems"]);
        let before_len = rows.len();
        rows.retain(|r| r[0] != serde_json::json!(["A", MODEL_STAGES]));
        assert_eq!(before_len - rows.len(), 2, "{name}: two Glossary rows");
        // #333: one Glossary row for each of the two new Reviewer decisions columns.
        let before_reviewer = rows.len();
        rows.retain(|r| {
            r[0] != serde_json::json!(["A", H_RULING_SCOPE])
                && r[0] != serde_json::json!(["A", H_CARRIER])
        });
        assert_eq!(
            before_reviewer - rows.len(),
            2,
            "{name}: two Reviewer decisions Glossary rows"
        );
        // #1839: one Glossary row for the result that is neither found nor clean.
        let before_not_clean = rows.len();
        let not_clean = crate::xlsx_export::vocabulary::NOTHING_TO_REPORT_NOT_CLEAN;
        rows.retain(|r| r[0] != serde_json::json!(["A", not_clean]));
        assert_eq!(before_not_clean - rows.len(), 1, "{name}: its Glossary row");
        // One for a row the reviewer edited and did not decide.
        let before_edited = rows.len();
        let edited = crate::xlsx_export::vocabulary::EDITED_NOT_DECIDED;
        rows.retain(|r| r[0] != serde_json::json!(["A", edited]));
        assert_eq!(before_edited - rows.len(), 1, "{name}: {edited}");
        let start = sheets
            .iter_mut()
            .find(|s| s["name"] == START_HERE)
            .expect("a Start here sheet");
        let count = start["rows"]
            .as_array_mut()
            .expect("rows")
            .iter_mut()
            .find(|r| r[0] == serde_json::json!(["A", GLOSSARY]))
            .expect("the Glossary's row on Start here");
        let n: usize = count[2][1]
            .as_str()
            .expect("a count")
            .parse()
            .expect("a number");
        let before_count: usize = was["workbook"]
            .as_array()
            .and_then(|sheets| sheets.iter().find(|s| s["name"] == START_HERE))
            .and_then(|s| s["rows"].as_array())
            .and_then(|rows| {
                rows.iter()
                    .find(|r| r[0] == serde_json::json!(["A", GLOSSARY]))
            })
            .and_then(|r| r[2][1].as_str())
            .expect("the old Glossary count")
            .parse()
            .expect("a number");
        assert_eq!(
            n,
            before_count + 1 + 2 + 2 + 1 + 1 + diagram_rows,
            "{name}: the Glossary row count on Start here"
        );
        count[2][1] = Value::String((n - 1 - 2 - 2 - 1 - 1 - diagram_rows).to_string());

        // The workbook's Start here sheet gains the section's rows; every other row and sheet
        // is as it was.
        let sheets = after["workbook"].as_array_mut().expect("sheets");
        let start = sheets
            .iter_mut()
            .find(|s| s["name"] == START_HERE)
            .expect("a Start here sheet");
        let rows = start["rows"].as_array_mut().expect("rows");
        let at = rows
            .iter()
            .position(|r| r[0] == serde_json::json!(["A", P_MODELS_BY_STAGE]))
            .expect("the section heading");
        let want = section_rows(&stages);
        let removed: Vec<Value> = rows.drain(at..at + want.len()).collect();
        assert_eq!(removed, want, "{name}: the section's rows");
        // #855: Rules checked gains one Rules applied row per repo, after the rules, naming the
        // repo and its areas, and Start here's Rows count for the sheet rises by as many.
        let sheet = sheets
            .iter_mut()
            .find(|s| s["name"] == crate::xlsx_export::vocabulary::RULES_CHECKED)
            .expect("a Rules checked sheet");
        let rows = sheet["rows"].as_array_mut().expect("rows");
        let applied_area =
            serde_json::json!(["A", crate::xlsx_export::vocabulary::RULES_APPLIED_AREA]);
        let applied: Vec<Value> = rows
            .iter()
            .filter(|r| r[0] == applied_area)
            .cloned()
            .collect();
        rows.retain(|r| r[0] != applied_area);
        let want: Vec<Value> = not_stated
            .as_array()
            .expect("rules_applied is a list")
            .iter()
            .map(|n| {
                let areas = n["text"]
                    .as_str()
                    .and_then(|t| t.strip_prefix("Rules applied: "))
                    .expect("a Rules applied line");
                serde_json::json!([applied_area, ["B", n["repo"]], ["C", areas]])
            })
            .collect();
        assert_eq!(applied, want, "{name}: one Rules applied row per repo");
        let count = sheets
            .iter_mut()
            .find(|s| s["name"] == START_HERE)
            .and_then(|s| s["rows"].as_array_mut())
            .and_then(|rows| {
                rows.iter_mut().find(|r| {
                    r[0] == serde_json::json!(["A", crate::xlsx_export::vocabulary::RULES_CHECKED])
                })
            })
            .expect("the Rules checked row on Start here");
        let n: usize = count[2][1]
            .as_str()
            .expect("a count")
            .parse()
            .expect("a number");
        count[2][1] = Value::String((n - applied.len()).to_string());
        // #780 round 2: Start here's inspection date row is labelled "Inspection started" (it was
        // "Generated"), the label the PDF cover uses; its value is unchanged. Exactly one row.
        let renamed: Vec<&mut Value> = sheets
            .iter_mut()
            .filter_map(|s| s["rows"].as_array_mut())
            .flatten()
            .filter(|r| {
                r[0] == serde_json::json!(["A", crate::xlsx_export::vocabulary::P_GENERATED])
            })
            .collect();
        assert_eq!(renamed.len(), 1, "{name}: one Inspection started row");
        for row in renamed {
            row[0] = serde_json::json!(["A", "Generated"]);
        }
        // #333: the Reviewer decisions sheet gains Ruling scope after Revoked (and Carrier, when a
        // row has one), which moves the way back and the technical band one column right. Set
        // aside the new column and shift the rest back; every other cell is as it was.
        let sheet = sheets
            .iter_mut()
            .find(|s| s["name"] == REVIEWER_DECISIONS)
            .expect("a Reviewer decisions sheet");
        let rows = sheet["rows"].as_array_mut().expect("rows");
        let mut removed = Vec::new();
        for row in rows.iter_mut() {
            let cells = row.as_array_mut().expect("cells");
            let mut kept = Vec::with_capacity(cells.len());
            for cell in cells.drain(..) {
                let col = cell[0].as_str().expect("a column").to_string();
                assert_eq!(col.len(), 1, "{name}: a single-letter column");
                if col == "H" {
                    removed.push(cell);
                    continue;
                }
                let mut out = cell;
                if col.as_bytes()[0] >= b'I' {
                    out[0] = Value::String(((col.as_bytes()[0] - 1) as char).to_string());
                }
                kept.push(out);
            }
            *cells = kept;
        }
        assert_eq!(
            removed,
            vec![serde_json::json!(["H", H_RULING_SCOPE])],
            "{name}: the new Reviewer decisions header; no row has a Carrier, so it is left out"
        );
        // #1772: the same high problem says so in its "What to do" cells, which were left out.
        let mut said: Vec<String> = Vec::new();
        for sheet in after["workbook"].as_array_mut().expect("sheets") {
            let sheet_name = sheet["name"].as_str().unwrap_or_default().to_string();
            for row in sheet["rows"].as_array_mut().expect("rows") {
                let cells = row.as_array_mut().expect("cells");
                let before = cells.len();
                cells.retain(|c| c[1] != crate::xlsx_export::vocabulary::NO_FIX_WRITTEN);
                said.extend((cells.len()..before).map(|_| sheet_name.clone()));
            }
        }
        if name == "recorded_run" {
            assert_eq!(
                said,
                ["Tasks", "Fix plan", "All problems", "All source rows"],
                "{name}: the cells that say that no fix was written"
            );
        }
        // #1789: each area on Start here has the word the PDF prints for it, and the notes above
        // say that the scorecard counts the vulnerable packages under Security.
        let start = after["workbook"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .find(|s| s["name"] == START_HERE)
            .and_then(|s| s["rows"].as_array_mut())
            .expect("the rows of Start here");
        let mut words = Vec::new();
        for cells in start.iter_mut().filter_map(Value::as_array_mut) {
            words.extend(cells.iter().filter(|c| c[0] == "G").map(|c| c[1].clone()));
            cells.retain(|c| c[0] != "G");
            for cell in cells {
                let text = cell[1].as_str().unwrap_or_default();
                let new = "; known vulnerable packages are under Security.";
                cell[1] = text.replace(new, ".").into();
            }
        }
        let rows = after["pdf"]["scorecard"]["rows"].as_array().into_iter();
        let mut expected = vec![Value::from(crate::xlsx_export::vocabulary::H_AREA_STATUS)];
        expected.extend(rows.flatten().map(|r| r["status"].clone()));
        assert_eq!(words, expected, "{name}: the words of the areas");
        // #1801: the Glossary says whose places "Shares places with" counts.
        let glossary = after["workbook"].as_array_mut().into_iter().flatten();
        let mut glossary = glossary.filter(|s| s["name"] == GLOSSARY);
        let rows = glossary.next().and_then(|s| s["rows"].as_array_mut());
        let cells = rows.into_iter().flatten().filter_map(Value::as_array_mut);
        let mut reworded = 0;
        for cell in cells.flatten() {
            let text = cell[1].as_str().unwrap_or_default();
            let new = "with how many of this fix's own places to do each of them lists too. A \
                       whole file counts as one place.";
            if text.ends_with(new) {
                reworded += 1;
                let old = "with how many of the places to do they share.";
                cell[1] = text.replace(new, old).into();
            }
        }
        assert_eq!(reworded, 1, "{name}: the reworded Glossary row");
        // The Review level cells and their Glossary line say in words what they printed as the
        // engine's own names.
        let level_words = "How closely the problem was reviewed. The data files name the same \
                           levels for programs.";
        for sheet in after["workbook"].as_array_mut().expect("sheets") {
            // Only the cells of the rows: Engine verified is a term and a column's header too.
            let of_rows = ["All problems", "All source rows"]
                .contains(&sheet["name"].as_str().unwrap_or_default());
            let rows = sheet["rows"].as_array_mut().into_iter().flatten();
            for cell in rows.filter_map(Value::as_array_mut).flatten() {
                match cell[1].as_str() {
                    Some("Engine verified") if of_rows => cell[1] = "engine_verified".into(),
                    Some(text) if text == level_words => {
                        cell[1] =
                            "How closely the problem was reviewed, in the engine's own words."
                                .into();
                    }
                    _ => {}
                }
            }
        }
        // The columns no row has a value for are left out.
        let mut old = was["workbook"].clone();
        let left_out = leave_out_unused_columns(&mut old);
        assert_eq!(left_out, LEFT_OUT, "{name}: the columns left out");
        name_tasks_as_before(&mut after["workbook"], &old);
        assert_eq!(after["workbook"], old, "{name}: the rest of the workbook");
    }
}

#[path = "model_stages_before_after_undo.rs"]
mod undo;

#[path = "model_stages_before_after_package.rs"]
mod package_undo;
