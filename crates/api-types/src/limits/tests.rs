#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The registry of limits (#673): every limit has a name, a default, help and bounds; saved
//! values are checked and refused by name, never silently replaced by the default.

use super::*;
use serde_json::json;

#[test]
fn every_limit_has_a_name_help_a_unit_and_bounds_that_hold_its_default() {
    for key in LimitKey::ALL {
        let s = key.spec();
        assert_eq!(s.key, key);
        assert!(!s.label.trim().is_empty(), "{key:?} has no name");
        assert!(
            s.help.ends_with('.'),
            "{key:?} help is not one sentence: {}",
            s.help
        );
        assert!(!s.unit.trim().is_empty(), "{key:?} has no unit");
        assert!(s.min >= 1, "{key:?} allows zero");
        assert!(s.min <= s.max, "{key:?} bounds are reversed");
        if let Some(d) = s.default {
            assert!(
                (s.min..=s.max).contains(&d),
                "{key:?} default {d} is outside its own bounds"
            );
        }
        assert_eq!(LimitKey::from_id(key.id()), Some(key));
        // The id is the serde name, so what Settings sends is what a project saves.
        assert_eq!(json!(key), json!(key.id()));
    }
}

#[test]
fn only_the_budgets_are_not_set_by_default() {
    let optional: Vec<LimitKey> = LimitKey::ALL
        .into_iter()
        .filter(|k| k.spec().optional())
        .collect();
    assert_eq!(
        optional,
        vec![
            LimitKey::EngagementBudgetDollars,
            LimitKey::PerUnitBudgetDollars,
            LimitKey::ScheduledInspectionSpendDollars,
        ]
    );
}

/// The PO reconciliation (#271, 2026-12-05): the scheduled inspection spend limit is the one
/// limit with no default amount, on purpose, and Settings says so beside it. A schedule cannot be
/// saved while it is not set (#491).
#[test]
fn the_scheduled_inspection_spend_limit_has_no_default_and_says_why() {
    let s = LimitKey::ScheduledInspectionSpendDollars.spec();
    assert_eq!(s.label, "Scheduled inspection spend limit");
    assert_eq!(s.key.id(), "scheduled_inspection_spend_dollars");
    assert_eq!(s.default, None);
    assert_eq!(s.unit, "US dollars");
    assert_eq!(s.default_text(), "Default: not set");
    assert!(s.help.contains("no default"), "{}", s.help);
    assert!(s.help.contains("scheduled"), "{}", s.help);
    // It is a spend figure, read by the schedule facts a save is judged on (#491); the spend
    // guard (#496) reads the amount later.
    assert_eq!(
        s.read_by,
        ReadBy::Code(&["crates/server/src/schedule_facts.rs"])
    );
    // Nothing saved: not set. Saved: read back.
    assert_eq!(registry_limits().scheduled_inspection_spend_dollars(), None);
    let mut req = SaveLimitsReq::defaults();
    req.run
        .insert(LimitKey::ScheduledInspectionSpendDollars, Some(250));
    assert_eq!(
        req.resolve().unwrap().scheduled_inspection_spend_dollars(),
        Some(250)
    );
    let saved = SavedLimits {
        run: [("scheduled_inspection_spend_dollars".to_string(), json!(40))]
            .into_iter()
            .collect(),
        ..SavedLimits::default()
    };
    assert_eq!(
        saved
            .resolve_for_project(None, 1)
            .unwrap()
            .scheduled_inspection_spend_dollars(),
        Some(40)
    );
}

#[test]
fn the_owner_defaults_are_the_registry_defaults() {
    // Owner rule 2026-11-30 and the PO flow: agents at once 3, review rounds 3, messages per
    // agent 10, open questions 1.
    let d = |k: LimitKey| k.spec().default;
    assert_eq!(d(LimitKey::AgentsAtOnce), Some(3));
    assert_eq!(d(LimitKey::ReviewRounds), Some(3));
    assert_eq!(d(LimitKey::MessagesPerAgent), Some(10));
    assert_eq!(d(LimitKey::OpenQuestions), Some(1));
    // The constant the agent turns limit replaced was 40; the default keeps today's behavior.
    assert_eq!(d(LimitKey::AgentTurns), Some(40));
    assert_eq!(registry_limits().agents_at_once(), 3);
    // git's own default for `git diff` (PO ruling on #427: a setting with a default).
    assert_eq!(d(LimitKey::RenameLimit), Some(1_000));
    assert_eq!(registry_limits().rename_limit(), 1_000);
    // #791: the most extra files a re-inspection reads because they import a changed file.
    assert_eq!(d(LimitKey::ImporterFiles), Some(50));
    assert_eq!(registry_limits().importer_files(), 50);
}

/// #791: the Importer files row says what it bounds and what happens past it, and the rescan
/// reads it.
#[test]
fn the_importer_files_limit_says_what_it_bounds_and_is_read_by_the_rescan() {
    let s = LimitKey::ImporterFiles.spec();
    assert_eq!(s.label, "Importer files");
    assert_eq!(s.key.id(), "importer_files");
    assert_eq!(s.unit, "files");
    assert_eq!(
        s.help,
        "The most files that did not change a re-inspection also reads because they import a \
         changed file, when Also read files that import a changed file is ticked. Past it the \
         re-inspection refuses: raise the limit or untick the box."
    );
    assert_eq!(
        s.read_by,
        ReadBy::Code(&["crates/server/src/client_source/rescan.rs"])
    );
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(LimitKey::ImporterFiles, Some(7));
    assert_eq!(req.resolve().unwrap().importer_files(), 7);
}

/// #1023 (PO ruling): batch inspections get their own highlight budget, a setting with a
/// default of 5 seconds, read when an inspection starts; the code viewer keeps 250 ms.
#[test]
fn the_batch_highlight_budget_is_a_setting_of_five_seconds_read_at_the_inspection_start() {
    let key = LimitKey::from_id("batch_highlight_budget_seconds").expect("a registered limit");
    let s = key.spec();
    assert_eq!(s.label, "Batch highlight budget per file");
    assert_eq!(s.unit, "seconds");
    assert_eq!(s.default, Some(5));
    assert_eq!((s.min, s.max), (1, 600));
    assert_eq!(
        s.help,
        "How long a batch inspection may spend reading one file's code. A file that takes longer \
         is listed as Not assessed in Coverage with this budget named, never skipped silently. \
         The code viewer keeps its own quarter second."
    );
    assert_eq!(
        s.read_by,
        ReadBy::Code(&["crates/server/src/routes/scan_jobs.rs"])
    );
    let budget = registry_limits().batch_highlight_budget();
    assert_eq!(budget.seconds(), 5);
    assert_eq!(budget.per_file(), std::time::Duration::from_secs(5));
    assert_eq!(BatchHighlightBudget::default(), budget);
    // A saved value is what the run reads, and it is shown on the Limits screen.
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(key, Some(12));
    let saved = req.to_saved();
    assert_eq!(
        saved.run.get("batch_highlight_budget_seconds"),
        Some(&serde_json::json!(12))
    );
    let limits = saved.resolve().unwrap();
    assert_eq!(limits.batch_highlight_budget().seconds(), 12);
    let row = limits
        .view()
        .rows
        .into_iter()
        .find(|r| r.key == key)
        .expect("a row on the Limits screen");
    assert_eq!(row.value, Some(12));
    assert_eq!(row.default, Some(5));
    assert_eq!(row.takes_effect, None, "read at the next inspection start");
    // It needs a number: blank and zero are refused.
    assert!(s.check_typed("").is_err());
    assert!(s.check_typed("0").is_err());
    assert!(s.check_typed("601").is_err());
}

#[test]
fn the_settings_rows_follow_the_po_flow_order() {
    let labels: Vec<&str> = LimitKey::ALL.iter().map(|k| k.spec().label).collect();
    assert_eq!(
        labels,
        vec![
            "Agents at once",
            "Compiling agents",
            "Review rounds",
            "Loop guard",
            "Messages per agent",
            "Open questions",
            "Agent turns",
            "CLI turns",
            "CLI time",
            "CLI daily tokens",
            "Escalation steps",
            "Engagement budget",
            "Per-unit budget",
            "Scheduled inspection spend limit",
            "Container timeout",
            "Work in progress",
            "Usage line",
            "Rename limit",
            "Importer files",
            "Batch highlight budget per file",
        ]
    );
}

#[test]
fn a_typed_zero_or_word_asks_for_a_whole_number_above_zero() {
    let s = LimitKey::AgentsAtOnce.spec();
    assert_eq!(s.check_typed("0"), Err(WHOLE_NUMBER_MESSAGE.to_string()));
    assert_eq!(s.check_typed("two"), Err(WHOLE_NUMBER_MESSAGE.to_string()));
    assert_eq!(s.check_typed("-1"), Err(WHOLE_NUMBER_MESSAGE.to_string()));
    assert_eq!(s.check_typed("2.5"), Err(WHOLE_NUMBER_MESSAGE.to_string()));
    assert_eq!(s.check_typed(""), Err(WHOLE_NUMBER_MESSAGE.to_string()));
    assert_eq!(s.check_typed(" 2 "), Ok(Some(2)));
    assert_eq!(
        s.check_typed("33"),
        Err("Type a whole number from 1 to 32.".to_string())
    );
    assert_eq!(
        s.check_typed("99999999999999999999999"),
        Err("Type a whole number from 1 to 32.".to_string())
    );
    // A budget may be blank: no budget.
    let b = LimitKey::EngagementBudgetDollars.spec();
    assert_eq!(b.check_typed(""), Ok(None));
    assert_eq!(b.check_typed("0"), Err(WHOLE_NUMBER_MESSAGE.to_string()));
}

#[test]
fn nothing_saved_resolves_to_every_default() {
    let limits = SavedLimits::default().resolve().unwrap();
    assert_eq!(limits, registry_limits());
    for key in LimitKey::ALL {
        assert_eq!(limits.get(key), key.spec().default, "{key:?}");
    }
    assert!(limits.automatic_effort());
    for stage in InspectionStage::ALL {
        assert_eq!(limits.stage_effort(stage), stage.default_effort());
    }
}

#[test]
fn a_saved_value_is_read_back() {
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(LimitKey::AgentsAtOnce, Some(2));
    req.run.insert(LimitKey::EngagementBudgetDollars, Some(400));
    req.automatic_effort = false;
    req.tier_effort.insert("opus".into(), "max".into());
    req.stage_effort.insert("scan_pass".into(), "medium".into());
    let saved = req.to_saved();
    // Through the project's JSON and back, as a restart reads it.
    let text = serde_json::to_string(&saved).unwrap();
    let back: SavedLimits = serde_json::from_str(&text).unwrap();
    let limits = back.resolve().unwrap();
    assert_eq!(limits.agents_at_once(), 2);
    assert_eq!(limits.get(LimitKey::EngagementBudgetDollars), Some(400));
    assert!(!limits.automatic_effort());
    assert_eq!(limits.tier_effort(ModelTier::Opus), "max");
    assert_eq!(limits.stage_effort(InspectionStage::ScanPass), "medium");
    assert_eq!(SaveLimitsReq::from_limits(&limits), req);
}

#[test]
fn an_out_of_range_saved_value_is_refused_by_name_and_never_falls_back() {
    let mut saved = SavedLimits::default();
    saved.run.insert("agents_at_once".into(), json!(0));
    let err = saved.resolve().unwrap_err();
    assert_eq!(err.setting, "Agents at once");
    assert_eq!(
        err.sentence,
        "The saved Agents at once setting is 0, which is outside 1 to 32. Nothing was started. \
         Set it again in Settings, This project, Limits."
    );

    saved.run.insert("agents_at_once".into(), json!(33));
    assert!(saved.resolve().unwrap_err().sentence.contains("is 33"));
}

#[test]
fn an_unreadable_saved_value_is_refused_by_name() {
    for (raw, shows) in [
        (json!("three"), "\"three\""),
        (json!(2.5), "2.5"),
        (json!(-1), "-1"),
        (json!(true), "true"),
    ] {
        let mut saved = SavedLimits::default();
        saved.run.insert("review_rounds".into(), raw);
        let err = saved.resolve().unwrap_err();
        assert_eq!(err.setting, "Review rounds");
        assert!(
            err.sentence
                .contains(&format!("is {shows}, which is not a whole number")),
            "{}",
            err.sentence
        );
    }
    let mut saved = SavedLimits::default();
    saved.run.insert("review_rounds".into(), Value::Null);
    assert!(saved
        .resolve()
        .unwrap_err()
        .sentence
        .contains("Review rounds setting is blank"));
}

#[test]
fn an_unknown_key_or_effort_is_refused_by_name() {
    let mut saved = SavedLimits::default();
    saved.run.insert("agent_count".into(), json!(3));
    assert!(saved
        .resolve()
        .unwrap_err()
        .sentence
        .starts_with("The saved \"agent_count\" setting is not a limit"));

    let mut saved = SavedLimits::default();
    saved
        .stage_effort
        .insert("scan_pass".into(), json!("extreme"));
    let err = saved.resolve().unwrap_err();
    assert_eq!(err.setting, "Scan passes effort");
    assert!(err
        .sentence
        .contains("not one of low, medium, high, xhigh, max"));

    let saved = SavedLimits {
        automatic_effort: Some(json!("yes")),
        ..SavedLimits::default()
    };
    assert_eq!(saved.resolve().unwrap_err().setting, "Automatic effort");
}

#[test]
fn the_per_unit_budget_is_the_projects_development_run_spend_limit() {
    let saved = SavedLimits::default();
    assert_eq!(
        saved
            .resolve_for_project(None, 1)
            .unwrap()
            .per_unit_budget_dollars(),
        None
    );
    assert_eq!(
        saved
            .resolve_for_project(Some(500), 1)
            .unwrap()
            .per_unit_budget_dollars(),
        Some(5)
    );
    let err = saved.resolve_for_project(Some(250), 1).unwrap_err();
    assert_eq!(err.setting, "Per-unit budget");
    assert!(err.sentence.contains("2.50 dollars"), "{}", err.sentence);
    // Zero cents has always meant not set.
    assert_eq!(
        saved
            .resolve_for_project(Some(0), 1)
            .unwrap()
            .per_unit_budget_dollars(),
        None
    );
    assert!(saved.resolve_for_project(Some(100_000_100), 1).is_err());
}

#[test]
fn a_project_saved_before_limits_existed_loads_with_every_default() {
    let saved: SavedLimits = serde_json::from_str("{}").unwrap();
    assert_eq!(saved, SavedLimits::default());
    // And writes nothing back while nothing is set.
    assert_eq!(serde_json::to_string(&saved).unwrap(), "{}");
}

#[test]
fn the_view_lists_every_limit_with_its_default_and_saved_value() {
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(LimitKey::ReviewRounds, Some(5));
    let view = req.resolve().unwrap().view();
    assert_eq!(view.rows.len(), LimitKey::ALL.len());
    let rounds = view
        .rows
        .iter()
        .find(|r| r.key == LimitKey::ReviewRounds)
        .unwrap();
    assert_eq!(rounds.default, Some(3));
    assert_eq!(rounds.value, Some(5));
    assert_eq!(view.tiers.len(), ModelTier::ALL.len());
    assert_eq!(view.stages.len(), InspectionStage::ALL.len());
    assert_eq!(view.efforts, EFFORT_LEVELS.to_vec());
    assert_eq!(view.refused, None);
}

#[test]
fn reset_sends_every_default() {
    let req = SaveLimitsReq::defaults();
    assert_eq!(req.run.len(), LimitKey::ALL.len());
    assert_eq!(req.run[&LimitKey::AgentsAtOnce], Some(3));
    assert_eq!(req.run[&LimitKey::PerUnitBudgetDollars], None);
    assert!(req.automatic_effort);
    let wire = serde_json::to_value(&req).unwrap();
    assert_eq!(wire["run"]["agents_at_once"], json!(3));
    assert_eq!(wire["run"]["per_unit_budget_dollars"], Value::Null);
}

/// The registry's limits, as a project with nothing saved and work with no project see them.
#[allow(clippy::disallowed_methods)] // Reviewed: the test of the defaults themselves (#673).
fn registry_limits() -> Limits {
    Limits::defaults()
}

/// Round 4 nit 1: the Loop guard is the project's `max_iterations`, so a stray `loop_guard` in
/// the saved map (the save never writes one) is dropped before the rest is checked, whatever it
/// holds, and the project's own value decides.
#[test]
fn a_stray_loop_guard_in_the_map_is_dropped_and_the_projects_value_decides() {
    let mut saved = SavedLimits::default();
    saved
        .run
        .insert("loop_guard".to_string(), serde_json::json!("abc"));
    let limits = saved.resolve_for_project(None, 4).unwrap();
    assert_eq!(limits.loop_guard(), 4);
    assert!(saved.resolve_for_project(None, 21).is_err());
}
