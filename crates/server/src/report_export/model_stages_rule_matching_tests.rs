//! #584 and #616: every pipeline stage that calls a model is on the client list. The rule fit
//! judge (the stage that decides whether a problem the finder named itself matches a library
//! rule) reads "Rule matching" (PO ruling, 2026-12-01).

use super::super::tests::{finding, report_with};
use super::tests::{call, lines, pdf_data, workbook, workbook_stage_rows};
use super::*;
use crate::stage_models::RecordedStageModels;
use crate::stage_telemetry::{Stage, StageMeter};

/// Every pipeline stage is part of exactly one client stage, so a stage added to the pipeline
/// cannot drop off the client list unnoticed.
#[test]
fn every_pipeline_stage_is_part_of_exactly_one_client_stage() {
    for stage in Stage::ALL {
        let owners: Vec<&str> = ClientStage::ALL
            .iter()
            .filter(|c| c.stages().contains(&stage))
            .map(|c| c.key())
            .collect();
        assert_eq!(
            owners.len(),
            1,
            "pipeline stage {stage:?} is part of {owners:?}, not of exactly one client stage"
        );
    }
}

/// A run whose rule fit judge made a call, recorded the way the judge records it.
fn run_with_rule_matching() -> crate::onboard::ScanReport {
    let meter = StageMeter::default();
    meter.record(Stage::ScanPass, &call("claude-opus-5-5", "api"));
    meter.record(Stage::RuleFit, &call("claude-sonnet-5-5", "api"));
    meter.record(Stage::RuleFit, &call("claude-sonnet-5-5", "api"));
    meter.record(Stage::GroupReview, &call("claude-opus-5-5", "api"));
    let mut report = report_with(
        vec![finding("SEC-1", "src/db.rs", 3, "high")],
        vec!["SEC-1"],
    );
    report
        .ledger
        .record_model_stages(RecordedStageModels::from_telemetry(&meter.snapshot(400)));
    report
}

#[test]
fn the_rule_fit_judge_reads_rule_matching_after_the_finder_in_the_pdf_data() {
    let data = pdf_data(&run_with_rule_matching());
    assert_eq!(
        lines(&data.cover.model_stages),
        vec![
            "Finder: claude-opus-5-5, high reasoning effort, live.",
            "Rule matching: claude-sonnet-5-5, medium reasoning effort, live.",
            "Group review: claude-opus-5-5, medium reasoning effort, live.",
        ]
    );
    let entry = &data.cover.model_stages.stages[1];
    assert_eq!(
        (entry.stage, entry.label.as_str()),
        ("rule_matching", "Rule matching")
    );
}

#[test]
fn the_rule_fit_judge_reads_rule_matching_in_the_workbook() {
    let rows = workbook_stage_rows(&workbook(&run_with_rule_matching()));
    assert!(
        rows.contains(&(
            "Rule matching".to_string(),
            "claude-sonnet-5-5, medium reasoning effort, live".to_string()
        )),
        "{rows:?}"
    );
}

/// PO ruling on #584 (2026-12-01): one Key terms row, "Model stages", that points to the list,
/// within the Key terms caps. Its Glossary entry names every stage the list can print, "Rule
/// matching" among them, so the docs glossary carries the same words.
#[test]
fn model_stages_is_the_last_key_term_and_its_entry_names_every_stage() {
    use crate::xlsx_export::vocabulary as v;
    let keys = v::key_terms();
    let (term, plain) = keys.last().copied().expect("key terms");
    assert_eq!(term, v::MODEL_STAGES);
    assert!(keys.len() <= v::KEY_TERMS_MAX);
    assert!(plain.split_whitespace().count() <= v::KEY_TERM_MAX_WORDS);
    assert!(plain.contains(v::P_HOW_THIS_WAS_DONE), "{plain}");
    let entry = v::GLOSSARY_ENTRIES
        .iter()
        .find(|e| e.term == v::MODEL_STAGES)
        .expect("a Glossary entry");
    for stage in ClientStage::ALL {
        for multi_repo in [false, true] {
            assert!(
                entry.meaning.contains(stage.label(multi_repo)),
                "{}",
                stage.label(multi_repo)
            );
        }
    }
    for words in ["reasoning effort", "effort not recorded", "batch", "live"] {
        assert!(entry.meaning.contains(words), "{words}");
    }
}

/// #690's one meaning per word holds for every string the list prints: the stage labels, the
/// notes under it and the fix text's fallback count use no retired word ("finding" is "problem"
/// in the client's words).
#[test]
fn the_list_uses_no_retired_word() {
    use crate::xlsx_export::vocabulary::banned_synonym_in;
    let mut texts: Vec<String> = vec![
        OLDER_RUN_NOTE.to_string(),
        CARRIED_ALL_NOTE.to_string(),
        CARRIED_SOME_NOTE.to_string(),
        NO_MODEL_NOTE.to_string(),
    ];
    for stage in ClientStage::ALL {
        texts.push(stage.label(false).to_string());
        texts.push(stage.label(true).to_string());
    }
    for fallbacks in [1, 2] {
        texts.push(
            used(
                ClientStage::FixText,
                false,
                vec!["acme-fix-model".to_string()],
                vec!["low".to_string()],
                Some("batch"),
                Some(fallbacks),
            )
            .line,
        );
    }
    texts.push(not_recorded(ClientStage::Finder, false).line);
    for text in &texts {
        assert_eq!(banned_synonym_in(text), None, "{text}");
    }
}

/// "Called", one verb for one thing, in every note that says no model ran.
#[test]
fn the_notes_say_called_not_used() {
    for note in [NO_MODEL_NOTE, CARRIED_ALL_NOTE, CARRIED_SOME_NOTE] {
        assert!(!note.contains(" used"), "{note}");
    }
    assert!(NO_MODEL_NOTE.contains("called"), "{NO_MODEL_NOTE}");
}
