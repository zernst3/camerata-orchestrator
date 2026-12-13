#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #877: one rule for every Run limits row in a project export. Each row travels or stays, an
//! import checks every travelling row against its bounds and never reads a staying one.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::*;
use crate::limits::LimitKey;

const STAYING: [LimitKey; 3] = [
    LimitKey::EngagementBudgetDollars,
    LimitKey::PerUnitBudgetDollars,
    LimitKey::ScheduledInspectionSpendDollars,
];

fn travelling() -> impl Iterator<Item = LimitKey> {
    LimitKey::ALL
        .into_iter()
        .filter(|k| k.travel() == Travel::WithProject)
}

fn file(entries: &[(LimitKey, Value)]) -> BTreeMap<String, Value> {
    entries
        .iter()
        .map(|(k, v)| (k.id().to_string(), v.clone()))
        .collect()
}

#[test]
fn only_the_money_rows_stay_and_every_other_row_travels() {
    for key in LimitKey::ALL {
        let expected = if STAYING.contains(&key) {
            Travel::StaysOnMachine
        } else {
            Travel::WithProject
        };
        assert_eq!(key.travel(), expected, "{}", key.spec().label);
    }
    assert_eq!(travelling().count(), LimitKey::ALL.len() - STAYING.len());
}

#[test]
fn every_travelling_row_out_of_its_bounds_is_refused_with_the_field_the_value_and_the_range() {
    for key in travelling() {
        let spec = key.spec();
        for bad in [0, spec.max + 1] {
            let why = check_import(&file(&[(key, json!(bad))]))
                .expect_err(&format!("{} at {bad} is refused", spec.label));
            assert_eq!(
                why,
                format!(
                    "The {} in this import is {bad}, which is outside {} to {}. Nothing was \
                     imported. Fix the value in the file and import again.",
                    spec.label, spec.min, spec.max
                )
            );
        }
        let why = check_import(&file(&[(key, json!(-3))])).unwrap_err();
        assert!(
            why.starts_with(&format!(
                "The {} in this import is -3, which is outside {} to {}.",
                spec.label, spec.min, spec.max
            )),
            "{why}"
        );
    }
}

#[test]
fn a_travelling_row_that_is_not_a_whole_number_is_refused_with_the_field_the_value_and_the_range() {
    let spec = LimitKey::AgentsAtOnce.spec();
    for (raw, shown) in [
        (json!("lots"), "\"lots\""),
        (json!(2.5), "2.5"),
        (Value::Null, "null"),
        (json!(true), "true"),
    ] {
        let why = check_import(&file(&[(LimitKey::AgentsAtOnce, raw)])).unwrap_err();
        assert_eq!(
            why,
            format!(
                "The Agents at once in this import is {shown}, which is not a whole number from \
                 {} to {}. Nothing was imported. Fix the value in the file and import again.",
                spec.min, spec.max
            )
        );
    }
}

#[test]
fn a_limit_this_version_does_not_know_is_refused_by_name() {
    let mut run = BTreeMap::new();
    run.insert("warp_factor".to_string(), json!(9));
    let why = check_import(&run).unwrap_err();
    assert_eq!(
        why,
        "This import has a limit \"warp_factor\" that this version of Camerata does not know. \
         Nothing was imported. Remove it from the file and import again."
    );
}

#[test]
fn a_staying_row_is_never_checked_or_brought_in_and_is_named_as_left_out() {
    let checked = check_import(&file(&[
        (LimitKey::ScheduledInspectionSpendDollars, json!(25)),
        (LimitKey::PerUnitBudgetDollars, json!(999_999_999)),
        (LimitKey::EngagementBudgetDollars, json!("plenty")),
        (LimitKey::AgentsAtOnce, json!(2)),
    ]))
    .expect("a staying row out of range does not refuse the import: it is not read");
    assert_eq!(
        checked.run,
        file(&[(LimitKey::AgentsAtOnce, json!(2))]),
        "only the travelling row is kept"
    );
    assert_eq!(
        checked.summary.left_out,
        vec![
            "Engagement budget".to_string(),
            "Per-unit budget".to_string(),
            "Scheduled inspection spend limit".to_string(),
        ],
        "in Settings order"
    );
}

#[test]
fn a_staying_row_set_to_nothing_is_not_named_as_left_out() {
    let checked = check_import(&file(&[(LimitKey::PerUnitBudgetDollars, Value::Null)])).unwrap();
    assert!(checked.summary.left_out.is_empty(), "{checked:?}");
}

#[test]
fn brought_in_lists_the_rows_away_from_their_defaults_in_settings_order() {
    let checked = check_import(&file(&[
        (LimitKey::UsageLinePercent, json!(80)),
        (LimitKey::LoopGuard, json!(1)),
        (LimitKey::AgentsAtOnce, json!(2)),
    ]))
    .unwrap();
    assert_eq!(
        checked.run.len(),
        3,
        "every travelling row in the file is kept"
    );
    let listed: Vec<(String, u64, String)> = checked
        .summary
        .brought_in
        .iter()
        .map(|b| (b.label.clone(), b.value, b.unit.clone()))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("Agents at once".to_string(), 2, "runs".to_string()),
            ("Usage line".to_string(), 80, "percent".to_string()),
        ]
    );
}

#[test]
fn the_summary_names_each_limit_brought_in_and_each_left_out() {
    let checked = check_import(&file(&[
        (LimitKey::AgentsAtOnce, json!(2)),
        (LimitKey::LoopGuard, json!(4)),
        (LimitKey::PerUnitBudgetDollars, json!(50)),
    ]))
    .unwrap();
    assert_eq!(
        checked.summary.summary(),
        "Limits brought in: Agents at once 2 runs, Loop guard 4 passes. Not imported, each \
         machine sets its own: Per-unit budget."
    );
    let none = check_import(&file(&[(LimitKey::LoopGuard, json!(1))])).unwrap();
    assert_eq!(
        none.summary.summary(),
        "No limits brought in: every limit is at its default."
    );
}

#[test]
fn an_export_carries_no_staying_row_and_no_effort_and_keeps_every_travelling_row() {
    let mut saved = SavedLimits::default();
    for key in LimitKey::ALL {
        saved.run.insert(key.id().to_string(), json!(5));
    }
    saved.automatic_effort = Some(json!(false));
    saved.tier_effort.insert("opus".to_string(), json!("max"));
    saved
        .stage_effort
        .insert("scan_pass".to_string(), json!("low"));
    let exported = saved.for_export();
    for key in LimitKey::ALL {
        assert_eq!(
            exported.run.contains_key(key.id()),
            key.travel() == Travel::WithProject,
            "{}",
            key.spec().label
        );
    }
    for key in LimitKey::ALL {
        if key.travel() == Travel::WithProject {
            assert_eq!(exported.run[key.id()], json!(5), "{}", key.spec().label);
        }
    }
    // #993 (PO ruling): no import reads effort, so an export does not write it.
    assert_eq!(exported.automatic_effort, None);
    assert!(
        exported.tier_effort.is_empty(),
        "{:?}",
        exported.tier_effort
    );
    assert!(
        exported.stage_effort.is_empty(),
        "{:?}",
        exported.stage_effort
    );
    assert!(!exported.carries_effort());
    assert!(saved.carries_effort(), "the saved set still has its effort");
}

#[test]
fn an_import_keeps_this_machines_staying_rows_and_effort_and_takes_the_files_travelling_rows() {
    let mut own = SavedLimits::default();
    own.run
        .insert(LimitKey::PerUnitBudgetDollars.id().to_string(), json!(40));
    own.run.insert(
        LimitKey::ScheduledInspectionSpendDollars.id().to_string(),
        json!(10),
    );
    own.run
        .insert(LimitKey::AgentsAtOnce.id().to_string(), json!(7));
    own.run
        .insert(LimitKey::ReviewRounds.id().to_string(), json!(9));
    own.automatic_effort = Some(json!(false));

    let imported = file(&[
        (LimitKey::AgentsAtOnce, json!(2)),
        (LimitKey::LoopGuard, json!(4)),
    ]);
    let merged = own.with_imported_run(&imported);
    assert_eq!(
        merged.run,
        file(&[
            (LimitKey::AgentsAtOnce, json!(2)),
            (LimitKey::PerUnitBudgetDollars, json!(40)),
            (LimitKey::ScheduledInspectionSpendDollars, json!(10)),
        ]),
        "the file's travelling rows replace this machine's (Review rounds the file did not \
         carry goes back to its default); the Loop guard is kept as the project's own field"
    );
    assert_eq!(merged.automatic_effort, own.automatic_effort);
}

#[test]
fn an_overwrite_names_every_limit_it_changed_on_this_machine() {
    // This machine had tightened Agents at once and the Usage line, and set the Loop guard to 3.
    let before = file(&[
        (LimitKey::AgentsAtOnce, json!(1)),
        (LimitKey::UsageLinePercent, json!(50)),
        (LimitKey::LoopGuard, json!(3)),
        (LimitKey::ReviewRounds, json!(4)),
        (LimitKey::PerUnitBudgetDollars, json!(40)),
    ]);
    // The file leaves Agents at once and the Usage line out (they go back to their defaults),
    // moves the Loop guard to 2 and keeps Review rounds at 4. An older export also left a
    // per-unit budget in.
    let checked = check_import(&file(&[
        (LimitKey::LoopGuard, json!(2)),
        (LimitKey::ReviewRounds, json!(4)),
        (LimitKey::PerUnitBudgetDollars, json!(9)),
    ]))
    .unwrap();
    assert_eq!(
        checked.overwrite_summary(&before).summary(),
        "Limits changed (3): Agents at once 3 runs (was 1), Loop guard 2 passes (was 3), Usage line \
         90 percent (was 50). Not imported, each machine sets its own: Per-unit budget."
    );
    // The same file over the same values changes nothing, and says so.
    let unchanged = check_import(&before).unwrap();
    let mut before_unchanged = before.clone();
    before_unchanged.remove(LimitKey::PerUnitBudgetDollars.id());
    let again = check_import(&before_unchanged).unwrap();
    assert_eq!(
        again.overwrite_summary(&before_unchanged).summary(),
        "No limits changed."
    );
    assert_eq!(
        unchanged.overwrite_summary(&before).summary(),
        "No limits changed. Not imported, each machine sets its own: Per-unit budget."
    );
}

#[test]
fn a_new_project_with_no_limits_in_the_file_says_every_limit_is_at_its_default() {
    let none = check_import(&BTreeMap::new()).unwrap();
    assert_eq!(
        none.summary.summary(),
        "No limits brought in: every limit is at its default."
    );
}
