use super::*;
use camerata_api_types::model_lock::{
    InspectionModelLock, InspectionRole, LockingInspectionId, ModelChange, RowOrigin,
};
use camerata_api_types::project::{ReviewSettings, StepModels};

fn values(finder: ProjectFinder) -> InspectionValues {
    let review = ReviewSettings {
        finder,
        ..ReviewSettings::for_new_project()
    };
    InspectionValues::of_project(&review, &StepModels::default(), ProjectBackend::Api, true)
}

fn order(rows: &[RowSpec]) -> Vec<&'static str> {
    rows.iter().map(|r| r.stage.label()).collect()
}

#[test]
fn the_agent_finder_shows_its_rows_in_the_designed_order_and_hides_scan_and_calibration() {
    let shown = rows(&values(ProjectFinder::Agent), false);
    assert_eq!(
        order(&shown),
        [
            "Finder",
            "Finder model",
            "Rule index",
            "Group review model",
            "Fix model",
            "Rule fit model",
            "Duplicate check model",
            "Clone judge model",
            "Chat model"
        ]
    );
}

#[test]
fn the_engine_finder_shows_scan_and_calibration_and_hides_the_finder_model() {
    let shown = rows(&values(ProjectFinder::Engine), false);
    assert_eq!(
        order(&shown),
        [
            "Finder",
            "Scan model",
            "Calibration model",
            "Group review model",
            "Fix model",
            "Rule fit model",
            "Duplicate check model",
            "Clone judge model",
            "Chat model"
        ]
    );
}

#[test]
fn the_reveal_button_counts_the_hidden_rows_and_the_revealed_rows_are_marked() {
    assert_eq!(
        unused_rows_button(ProjectFinder::Agent, false).as_deref(),
        Some("Show the 2 rows the Engine finder uses")
    );
    assert_eq!(
        unused_rows_button(ProjectFinder::Engine, false).as_deref(),
        Some("Show the 2 rows the Agent finder uses")
    );
    assert_eq!(unused_rows_button(ProjectFinder::Agent, true), None);
    let all = rows(&values(ProjectFinder::Agent), true);
    assert_eq!(all.len(), 11);
    let unused: Vec<_> = all.iter().filter(|r| r.unused_note.is_some()).collect();
    assert_eq!(order(&all)[3..5], ["Scan model", "Calibration model"]);
    assert_eq!(unused.len(), 2);
    assert_eq!(
        unused[0].unused_note.as_deref(),
        Some("not used by the Agent finder")
    );
    let engine = rows(&values(ProjectFinder::Engine), true);
    assert_eq!(
        engine
            .iter()
            .find(|r| r.unused_note.is_some())
            .and_then(|r| r.unused_note.as_deref()),
        Some("not used by the Engine finder")
    );
}

#[test]
fn every_unset_row_names_the_built_in_default_from_the_constant_the_engine_resolves() {
    for (stage, constant) in [
        (Stage::FinderModel, FINDER_DEFAULT_MODEL),
        (Stage::GroupReview, STAGE2_DEFAULT_MODEL),
        (Stage::Fix, FIX_STAGE_HAIKU_MODEL),
        (Stage::RuleFit, RULE_FIT_DEFAULT_MODEL),
        (Stage::DuplicateCheck, DUP_CHECK_DEFAULT_MODEL),
        (Stage::CloneJudge, CLONE_JUDGE_DEFAULT_MODEL),
    ] {
        assert_eq!(
            stage.unset_option(),
            Some(format!("(not set: {})", model_display_name(constant))),
            "{stage:?}"
        );
    }
    assert_eq!(
        Stage::Fix.unset_option().as_deref(),
        Some("(not set: Claude Haiku 5.5)")
    );
    assert_eq!(
        Stage::CloneJudge.unset_option().as_deref(),
        Some("(not set: Claude Haiku 5.5)")
    );
}

#[test]
fn scan_and_calibration_stay_always_stored_and_name_their_default_in_the_hint() {
    assert_eq!(Stage::Scan.unset_option(), None);
    assert_eq!(Stage::Calibration.unset_option(), None);
    assert_eq!(Stage::Finder.unset_option(), None);
    assert!(Stage::Scan
        .hint()
        .ends_with("Built-in default: Claude Sonnet 5.5."));
    assert!(Stage::Calibration
        .hint()
        .ends_with("Built-in default: Claude Opus 5.5."));
}

#[test]
fn each_row_names_the_step_the_route_takes_and_reads_its_own_saved_value() {
    let keys: Vec<&str> = Stage::ALL.iter().map(|s| s.step_key()).collect();
    assert_eq!(
        keys,
        [
            "finder",
            "finder_model",
            "finder_rule_index",
            "audit",
            "calibration",
            "group_review",
            "fix",
            "rule_fit",
            "duplicate_check",
            "clone_judge",
            "chat"
        ]
    );
    let v = InspectionValues {
        finder: ProjectFinder::Engine,
        finder_model: "a".into(),
        rule_index: false,
        scan: "b".into(),
        calibration: "c".into(),
        group_review: "d".into(),
        fix: String::new(),
        rule_fit: String::new(),
        duplicate_check: "e".into(),
        clone_judge: String::new(),
        chat: "f".into(),
        backend: ProjectBackend::Cli,
        client_engagement: false,
        lock: None,
    };
    let current: Vec<&str> = Stage::ALL.iter().map(|s| v.current(*s)).collect();
    assert_eq!(
        current,
        ["engine", "a", "off", "b", "c", "d", "", "", "e", "", "f"]
    );
}

#[test]
fn the_conflict_line_appears_only_for_cli_with_client_engagement_on() {
    assert!(conflict_line(ProjectBackend::Cli, true).is_some());
    assert!(conflict_line(ProjectBackend::Cli, false).is_none());
    assert!(conflict_line(ProjectBackend::Api, true).is_none());
    assert!(conflict_line(ProjectBackend::Api, false).is_none());
    assert_eq!(
        conflict_line(ProjectBackend::Cli, true),
        Some(
            "A client engagement runs on the API only. Choose API, or turn Client engagement off \
             for an internal run."
        )
    );
}

#[test]
fn the_summary_line_for_the_recipe_reads_as_the_design_says() {
    let mut v = values(ProjectFinder::Agent);
    v.backend = ProjectBackend::Cli;
    v.client_engagement = false;
    assert_eq!(
        summary_line(&v),
        "Agent finder, Claude Opus 5.5, group review Claude Opus 5.5, CLI, internal"
    );
    let engine = values(ProjectFinder::Engine);
    assert_eq!(
        summary_line(&engine),
        "Engine finder, scan Claude Sonnet 5.5, calibration Claude Opus 5.5, group review \
         Claude Opus 5.5, API, client engagement"
    );
}

#[test]
fn the_each_run_lines_follow_the_finder_and_quote_the_stored_numbers() {
    let review = ReviewSettings::for_new_project();
    let agent = each_run_lines(ProjectFinder::Agent, &review);
    assert!(agent[0].contains("Always. The Agent finder inspects every file."));
    let engine = each_run_lines(ProjectFinder::Engine, &review);
    assert!(engine[0].contains("Chosen per run on the Inspection screen."));
    assert!(agent[2].contains("floor 20, sample 50"), "{}", agent[2]);
}

#[test]
fn no_text_of_the_component_has_a_dash_or_names_the_environment_outside_its_one_sentence() {
    let mut all = vec![
        MODELS_NOTE.to_string(),
        RUN_IN_FLIGHT_NOTE.to_string(),
        conflict_line(ProjectBackend::Cli, true)
            .unwrap()
            .to_string(),
    ];
    for stage in Stage::ALL {
        all.push(stage.hint());
        all.push(stage.label().to_string());
        all.extend(stage.unset_option());
    }
    all.extend(each_run_lines(
        ProjectFinder::Agent,
        &ReviewSettings::for_new_project(),
    ));
    for text in all {
        assert!(
            !text.contains('\u{2014}') && !text.contains('\u{2013}'),
            "{text}"
        );
        let rest = text.replace("never the environment", "").to_lowercase();
        assert!(!rest.contains("environment"), "{text}");
    }
}

fn ids(groups: &[(String, Vec<ModelOption>)]) -> Vec<String> {
    groups
        .iter()
        .flat_map(|(_, o)| o.iter().map(|m| m.id.clone()))
        .collect()
}

#[test]
fn a_select_always_offers_the_model_it_currently_holds() {
    let registry = Some(ModelsResp {
        models: vec![
            ModelOption {
                label: "Opus".into(),
                id: "claude-opus-5-5".into(),
                provider: "claude".into(),
            },
            ModelOption {
                label: "Fable".into(),
                id: "claude-fable-5-1".into(),
                provider: "claude".into(),
            },
        ],
        default: String::new(),
        backend: String::new(),
    });
    assert_eq!(
        ids(&model_groups(&registry, "claude-fable-5-1", false)),
        ["claude-opus-5-5", "claude-fable-5-1"]
    );
    assert_eq!(
        ids(&model_groups(&registry, "my-own-model", false)),
        ["claude-opus-5-5", "claude-fable-5-1", "my-own-model"],
        "a model the registry does not list is still shown"
    );
    assert_eq!(
        ids(&model_groups(&registry, "", false)),
        ["claude-opus-5-5", "claude-fable-5-1"],
        "an unset row adds nothing"
    );
    assert_eq!(
        ids(&model_groups(&None, "claude-opus-5-5", false)),
        ["claude-opus-5-5"],
        "no registry: the current model alone, never an empty select"
    );
}

#[test]
fn the_fix_hint_is_true_with_the_haiku_switch_on_and_off() {
    let hint = Stage::Fix.hint();
    assert!(hint.contains("Not set: Claude Haiku 5.5"), "{hint}");
    assert!(
        hint.contains("or the calibration model when the Haiku fix switch is off"),
        "{hint}"
    );
}

#[test]
fn a_non_anthropic_model_on_a_client_engagement_is_named_and_only_then() {
    let mut v = values(ProjectFinder::Agent);
    v.client_engagement = true;
    assert!(
        engagement_model_conflicts(&v).is_empty(),
        "unset rows are Anthropic defaults"
    );
    v.group_review = "meta/llama-3:free".into();
    v.scan = "vendor/other".into();
    assert_eq!(
        engagement_model_conflicts(&v),
        ["This project is a client engagement: only Anthropic models may run. Group review model \
          is set to meta/llama-3:free."],
        "Scan model is not used by the Agent finder, so it is not checked"
    );
    v.client_engagement = false;
    assert!(engagement_model_conflicts(&v).is_empty());
    v.client_engagement = true;
    v.finder = ProjectFinder::Engine;
    assert_eq!(engagement_model_conflicts(&v).len(), 2);
}

#[test]
fn a_refused_write_reads_as_one_operator_sentence() {
    assert_eq!(
        save_error_line(Stage::GroupReview, "model must not be empty"),
        "Not saved. Group review model: a model must be chosen. The previous value was kept."
    );
    assert_eq!(
        save_error_line(Stage::Finder, "The finder must be agent or engine."),
        "Not saved. Finder: the finder must be Agent or Engine. The previous value was kept."
    );
    assert_eq!(
        save_error_line(Stage::Fix, ""),
        "Not saved. Fix model: the server refused the change. The previous value was kept."
    );
}

#[test]
fn the_placeholder_says_loading_only_while_loading_and_missing_once_it_is() {
    let labels = |loading: bool| -> Vec<String> {
        model_groups(&None, "", loading)
            .iter()
            .flat_map(|(_, o)| o.iter().map(|m| m.label.clone()))
            .collect()
    };
    assert_eq!(labels(true), ["Loading models\u{2026}"]);
    assert_eq!(labels(false), ["No model list available"]);
}

#[test]
fn a_refusal_never_shows_the_servers_string() {
    for raw in [
        "unknown step",
        "no such project",
        "something odd (http://x/y)",
    ] {
        let line = save_error_line(Stage::Fix, raw);
        assert!(line.starts_with("Not saved. Fix model: "), "{line}");
        assert!(line.ends_with("The previous value was kept."), "{line}");
        assert!(!line.contains(raw), "{line}");
    }
    assert_eq!(
        save_error_line(Stage::Fix, "something odd (http://x/y)"),
        "Not saved. Fix model: the server refused the change. The previous value was kept."
    );
    assert!(save_error_line(Stage::Fix, "no such project").contains("the project was not found"));
}

#[test]
fn an_unconfirmed_or_unreadable_write_does_not_claim_the_value_was_kept() {
    let un = save_failure_line(Stage::Fix, &SaveFailure::Unconfirmed);
    assert!(un.contains("may or may not have been saved"), "{un}");
    assert!(un.contains("Reload"), "{un}");
    assert!(
        !un.contains("Not saved") && !un.contains("previous value was kept"),
        "{un}"
    );
    let saved = save_failure_line(Stage::Fix, &SaveFailure::SavedUnreadable);
    assert!(saved.contains("saved, but"), "{saved}");
    assert!(saved.contains("Reload"), "{saved}");
    assert!(
        !saved.contains("Not saved") && !saved.contains("kept"),
        "{saved}"
    );
    assert_eq!(
        save_failure_line(Stage::Fix, &SaveFailure::Refused("unknown step".into())),
        save_error_line(Stage::Fix, "unknown step")
    );
}

/// #565: the note shows only while the project carries the moved flag, and it is the shared line.
#[test]
fn the_finder_moved_note_follows_the_flag() {
    use camerata_api_types::project::FINDER_MOVED_NOTE;
    let moved = ReviewSettings {
        finder_moved_to_agent: true,
        ..ReviewSettings::for_new_project()
    };
    assert_eq!(finder_moved_note(&moved), Some(FINDER_MOVED_NOTE));
    assert_eq!(finder_moved_note(&ReviewSettings::for_new_project()), None);
    assert_eq!(
        finder_moved_note(&ReviewSettings::legacy()),
        Some(FINDER_MOVED_NOTE)
    );
}

/// #787: the rule index row sits under the finder model, is the Agent finder's only, offers off
/// and on (off first, the default), reads the project's switch, is never checked as a model, and
/// a refusal of a bad word reads as one plain sentence.
#[test]
fn the_rule_index_row_is_an_agent_switch_that_is_off_by_default() {
    let off = values(ProjectFinder::Agent);
    assert!(!off.rule_index, "a new project has the rule index off");
    assert_eq!(off.current(Stage::RuleIndex), "off");
    assert_eq!(Stage::RuleIndex.step_key(), "finder_rule_index");
    assert_eq!(Stage::RuleIndex.only_for(), Some(ProjectFinder::Agent));
    assert_eq!(Stage::RuleIndex.unset_option(), None);
    assert!(!Stage::RuleIndex.is_model() && !Stage::Finder.is_model());
    assert!(Stage::FinderModel.is_model());
    let choices = Stage::RuleIndex.choices().expect("a switch has choices");
    assert_eq!(choices[0].0, "off");
    assert_eq!(choices[1].0, "on");
    let hint = Stage::RuleIndex.hint();
    assert!(
        hint.contains("Experimental") && hint.contains("off by default"),
        "{hint}"
    );
    let on = InspectionValues::of_project(
        &ReviewSettings {
            finder_rule_index: true,
            ..ReviewSettings::for_new_project()
        },
        &StepModels::default(),
        ProjectBackend::Api,
        true,
    );
    assert_eq!(on.current(Stage::RuleIndex), "on");
    // `on` is not a model id: a client engagement never warns about it.
    assert!(engagement_model_conflicts(&on).is_empty());
    assert_eq!(
        save_error_line(Stage::RuleIndex, "The rule index must be on or off."),
        "Not saved. Rule index: the rule index must be On or Off. The previous value was kept."
    );
}

// ── The model lock (#1612) ──────────────────────────────────────────────────────────────

fn lock() -> InspectionModelLock {
    InspectionModelLock {
        set_by: LockingInspectionId("run-1".to_string()),
        set_on: "2026-12-20".to_string(),
        ..InspectionModelLock::default()
    }
}

#[test]
fn a_locked_row_says_who_set_it_and_then_when_it_changed() {
    let mut lock = lock();
    assert_eq!(lock_line(None, InspectionRole::Fix), None);
    assert_eq!(
        lock_line(Some(&lock), InspectionRole::Fix).as_deref(),
        Some("Set by the first inspection on 2026-12-20.")
    );
    lock.changes.push(ModelChange {
        role: InspectionRole::Fix,
        old_model: "claude-sonnet-5-5".to_string(),
        new_model: "claude-opus-5-5".to_string(),
        // Two changes with no inspection between them: the line names what inspections used.
        inspections_used: "claude-haiku-5-5".to_string(),
        changed_on: "2026-12-22".to_string(),
    });
    assert_eq!(
        lock_line(Some(&lock), InspectionRole::Fix).as_deref(),
        Some("Changed on 2026-12-22. Earlier inspections used Claude Haiku 5.5.")
    );
    assert_eq!(
        lock_line(Some(&lock), InspectionRole::Finder).as_deref(),
        Some("Set by the first inspection on 2026-12-20.")
    );
}

#[test]
fn a_row_the_first_inspection_did_not_set_never_says_it_did() {
    let mut lock = lock();
    for (origin, said) in [
        (
            RowOrigin::Inspection {
                on: "2026-12-21".to_string(),
            },
            "Taken from the inspection of 2026-12-21.",
        ),
        (
            RowOrigin::Settings,
            "The latest inspection recorded no model here. The project's own pick was kept.",
        ),
        (
            RowOrigin::Calibration,
            "The latest inspection recorded no model here. It is the calibration model.",
        ),
        (
            RowOrigin::BuiltInDefault,
            "The latest inspection recorded no model here. It is the built-in default.",
        ),
    ] {
        lock.origins.insert(InspectionRole::Fix, origin);
        assert_eq!(
            lock_line(Some(&lock), InspectionRole::Fix).as_deref(),
            Some(said)
        );
    }
    // The clean twin: a row with no origin of its own, and a change by hand wins over one.
    assert_eq!(
        lock_line(Some(&lock), InspectionRole::Finder).as_deref(),
        Some("Set by the first inspection on 2026-12-20.")
    );
    lock.origins.remove(&InspectionRole::Fix);
    lock.changes.push(ModelChange {
        role: InspectionRole::Fix,
        old_model: "claude-haiku-5-5".to_string(),
        new_model: "claude-opus-5-5".to_string(),
        inspections_used: "claude-haiku-5-5".to_string(),
        changed_on: "2026-12-22".to_string(),
    });
    assert_eq!(
        lock_line(Some(&lock), InspectionRole::Fix).as_deref(),
        Some("Changed on 2026-12-22. Earlier inspections used Claude Haiku 5.5.")
    );
    // No inspection is known to have used a model on a row none recorded.
    lock.origins
        .insert(InspectionRole::Fix, RowOrigin::BuiltInDefault);
    assert_eq!(
        lock_line(Some(&lock), InspectionRole::Fix).as_deref(),
        Some("Changed on 2026-12-22. It was Claude Haiku 5.5 before.")
    );
}

#[test]
fn a_change_that_was_taken_back_is_passed_over_by_the_line() {
    let change = |old: &str, new: &str, used: &str, on: &str| ModelChange {
        role: InspectionRole::Fix,
        old_model: old.to_string(),
        new_model: new.to_string(),
        inspections_used: used.to_string(),
        changed_on: on.to_string(),
    };
    let line = |changes: Vec<ModelChange>| {
        let mut lock = lock();
        lock.changes = changes;
        lock_line(Some(&lock), InspectionRole::Fix)
    };
    let haiku = "claude-haiku-5-5";
    let opus = "claude-opus-5-5";
    let sonnet = "claude-sonnet-5-5";
    let away = change(haiku, opus, haiku, "2026-12-21");
    let further = change(opus, sonnet, haiku, "2026-12-21");
    let back = change(sonnet, haiku, haiku, "2026-12-22");
    assert_eq!(
        line(vec![away.clone(), further, back.clone()]).as_deref(),
        Some("Set by the first inspection on 2026-12-20.")
    );
    // An earlier change, an inspection on it, then a change and its undoing: the earlier stands.
    let taken = change(opus, sonnet, opus, "2026-12-22");
    let undone = change(sonnet, opus, opus, "2026-12-22");
    assert_eq!(
        line(vec![away.clone(), taken, undone]).as_deref(),
        Some("Changed on 2026-12-21. Earlier inspections used Claude Haiku 5.5.")
    );
    // The clean twin: an inspection ran in between, so going back is a change.
    let after_a_run = change(opus, haiku, opus, "2026-12-22");
    assert_eq!(
        line(vec![away, after_a_run]).as_deref(),
        Some("Changed on 2026-12-22. Earlier inspections used Claude Opus 5.5.")
    );
}

#[test]
fn only_inspection_rows_carry_a_lock_line_and_a_locked_row_offers_no_unset_choice() {
    let mut v = values(ProjectFinder::Agent).with_lock(Some(lock()));
    v.finder_model = "claude-opus-5-5".to_string();
    for row in rows(&v, true) {
        assert_eq!(
            row.lock_line.is_some(),
            row.stage.role().is_some(),
            "{}",
            row.label
        );
        if row.stage == Stage::FinderModel {
            assert_eq!(row.unset_option, None);
        }
        if row.stage == Stage::Chat {
            assert!(row.unset_option.is_some());
        }
    }
    assert!(rows(&values(ProjectFinder::Agent), true)
        .iter()
        .all(|r| r.lock_line.is_none()));
}

#[test]
fn the_question_before_a_change_names_both_models() {
    assert_eq!(CHANGE_MODEL_TITLE, "Change the model for this project?");
    assert_eq!(
        change_model_body("claude-opus-5-5", "vendor/model-x"),
        "This project's inspections used Claude Opus 5.5. The next inspection will use \
         vendor/model-x, so its results may differ from earlier ones."
    );
    assert_eq!(confirm_needed(&serde_json::json!({ "ok": true })), None);
}
