//! #1129: the router's notes and the clone advisory's notes say "inspection" now. Runs saved
//! before carry the old words ("this scan's file set", "did not run this scan"), and the ledger
//! and the integrity gate match these notes by their text. This is the expand half of an
//! expand-then-contract change: today's words and the saved words classify alike, so a saved
//! run reads as it did. The old words are dropped from the readers once no saved run carries
//! them.

use super::*;
use crate::integrity_gate::SkipClass;
use crate::scan_routing::Scope;

/// The router's three notes, in today's words, and as runs saved before #1129 carry them.
fn router_notes() -> [(String, &'static str); 3] {
    let declared = Scope::Declared {
        language: None,
        applies: camerata_rules::applies_to::AppliesTo::new(
            vec!["**/*.tf".to_string()],
            Vec::new(),
            Vec::new(),
        )
        .expect("a declared scope"),
        kinds: crate::scan_routing::TextKinds::NONE,
    };
    [
        (
            crate::ai_audit::no_files_note(&Scope::Language("rust")),
            "no rust files matched this scan's file set",
        ),
        (
            crate::ai_audit::no_files_note(&Scope::All),
            "no files matched this scan's file set",
        ),
        (
            crate::ai_audit::no_files_note(&declared),
            "no file in this scan's file set is one this rule applies to",
        ),
    ]
}

#[test]
fn the_routers_notes_say_inspection() {
    for (today, saved) in router_notes() {
        assert!(today.contains("this inspection's file set"), "{today}");
        assert_ne!(today, saved);
    }
}

#[test]
fn a_router_note_in_todays_words_or_a_saved_runs_is_an_out_of_scope_skip() {
    for (today, saved) in router_notes() {
        assert!(is_out_of_scope_skip(Some(&today)), "{today}");
        assert!(is_out_of_scope_skip(Some(saved)), "{saved}");
    }
}

#[test]
fn the_clone_advisory_notes_say_inspection_and_their_saved_words_still_read() {
    for today in [ADVISORY_UNAVAILABLE_NOTE, ADVISORY_PARTIAL_NOTE] {
        assert!(today.contains("in this inspection"), "{today}");
        assert!(is_advisory_note(today), "{today}");
    }
    for saved in [
        ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129,
        ADVISORY_PARTIAL_NOTE_BEFORE_1129,
    ] {
        assert!(saved.contains("this scan"), "{saved}");
        assert!(is_advisory_note(saved), "{saved}");
    }
    assert!(!is_advisory_note(CONFIG_GATED_NOTE));
}

#[test]
fn the_gate_scopes_out_an_unavailable_clone_judgment_in_todays_words_or_a_saved_runs() {
    for note in [
        ADVISORY_UNAVAILABLE_NOTE,
        ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129,
    ] {
        assert_eq!(
            SkipClass::classify(Some(note)),
            SkipClass::ScopedOut,
            "{note}"
        );
    }
}

#[test]
fn a_deselected_rule_is_scoped_out_in_todays_words_or_a_saved_runs() {
    assert!(!DETERMINISTIC_DESELECTED_REASON.contains("scan"));
    for reason in [
        DETERMINISTIC_DESELECTED_REASON,
        "deterministic scan deselected for this run",
    ] {
        assert_eq!(
            SkipClass::classify(Some(reason)),
            SkipClass::ScopedOut,
            "{reason}"
        );
    }
}

/// The settled-rule reset clears the advisory note a saved run wrote in the old words too.
#[test]
fn a_fully_settled_rule_drops_a_saved_runs_advisory_note() {
    for saved in [
        ADVISORY_PARTIAL_NOTE_BEFORE_1129,
        ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129,
    ] {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "acme/shop",
            "ARCH-SINGLE-SOURCE-LOGIC-1",
            RuleTier::Architectural,
            false,
            Some(saved.to_string()),
            0,
            0,
        );
        let key = (
            "ARCH-SINGLE-SOURCE-LOGIC-1".to_string(),
            "acme/shop".to_string(),
        );
        ledger.rules.get_mut(&key).expect("the entry").coverage_note = Some(saved.to_string());
        ledger.invalidate_merged();
        assert!(ledger.settle_clone_rule("acme/shop", "ARCH-SINGLE-SOURCE-LOGIC-1", true, None, 0));
        let entry = ledger.rule("ARCH-SINGLE-SOURCE-LOGIC-1").expect("the rule");
        assert_eq!(entry.coverage_note, None, "{saved}");
    }
}
