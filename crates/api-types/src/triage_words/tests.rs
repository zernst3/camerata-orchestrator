use std::collections::BTreeSet;

use super::*;

/// The style every sentence follows: one sentence that says what the word means and what to do,
/// short enough for a hover, with no dash and no comma before the last "and" of a list.
fn assert_plain(word: &str, sentence: &str) {
    assert!(!sentence.trim().is_empty(), "{word} has no sentence");
    assert!(sentence.ends_with('.'), "{word}: {sentence}");
    assert_eq!(
        sentence.matches(". ").count(),
        0,
        "{word} has more than one sentence: {sentence}"
    );
    assert!(sentence.len() <= 170, "{word} is too long: {sentence}");
    for bad in ["\u{2014}", "\u{2013}", ", and ", ", or ", ";", "  "] {
        assert!(!sentence.contains(bad), "{word} has {bad:?}: {sentence}");
    }
}

#[test]
fn every_word_has_one_plain_sentence() {
    let all = all_words();
    for w in &all {
        assert!(!w.word.trim().is_empty(), "{w:?}");
        assert_plain(&w.word, w.sentence);
    }
    for place in WordPlace::ALL {
        assert!(all.iter().any(|w| w.place == place), "{place:?} is empty");
    }
}

/// The list holds every member of every closed list: a new reason, marker or hold is on it, or
/// this fails.
#[test]
fn every_closed_list_is_on_the_list() {
    let all = all_words();
    let count = |p: WordPlace| all.iter().filter(|w| w.place == p).count();
    assert_eq!(count(WordPlace::Escalation), EscalationReason::ALL.len());
    assert_eq!(count(WordPlace::Outlier), OutlierReason::ALL.len());
    // The empty cell, and the one of a row the second reviewer rated one step off.
    assert_eq!(count(WordPlace::Stage2Empty), 2);
    // Two more: "also match" and "added", which are chips and no markers.
    assert_eq!(count(WordPlace::Marker), Marker::PRECEDENCE.len() + 2);
    assert_eq!(count(WordPlace::Hold), HoldReason::ALL.len());
    assert_eq!(count(WordPlace::Stage1), Stage1Answer::ALL.len());
    assert_eq!(count(WordPlace::Effort), EFFORTS.len());
    assert_eq!(count(WordPlace::Confidence), CONFIDENCES.len());
    assert_eq!(count(WordPlace::Kind), KINDS.len());
}

/// Two words of one part never share a sentence: a person who cannot tell them apart by name must
/// be able to by the hover.
#[test]
fn no_two_words_of_one_part_read_the_same() {
    for place in WordPlace::ALL {
        let mut words = BTreeSet::new();
        let mut sentences = BTreeSet::new();
        for w in all_words().into_iter().filter(|w| w.place == place) {
            assert!(words.insert(w.word.clone()), "{place:?}: {}", w.word);
            assert!(sentences.insert(w.sentence), "{place:?}: {}", w.sentence);
        }
    }
    // The outlier is a Stage 2 word twice, with a different thing to do each time.
    assert_ne!(
        escalation_sentence(EscalationReason::OutlierInGroup),
        outlier_sentence(OutlierReason::Stage2Outlier)
    );
}

/// The engine puts rows on the list of rows to look at itself (`rank_candidates` in the server): a
/// severity a floor raised, a quote that was not found and a row whose problem another rule covers.
/// It sets the markers of that list, and most others, too. A sentence that names a reviewer there is
/// untrue for such a row.
#[test]
fn a_word_the_engine_sets_names_no_reviewer() {
    let mut sentences: Vec<(String, &str)> = Marker::PRECEDENCE
        .iter()
        .map(|m| (format!("{m:?}"), marker_sentence(*m)))
        .collect();
    for reason in [
        EscalationReason::ConflictingVerdicts,
        EscalationReason::EvidenceUnverified,
        EscalationReason::RuleMisfit,
    ] {
        sentences.push((format!("{reason:?}"), escalation_sentence(reason)));
    }
    for (word, sentence) in sentences {
        assert!(!sentence.contains("reviewer"), "{word}: {sentence}");
    }
    // The part and the head say it of every row under them.
    assert!(!WordPlace::Escalation.title().contains("asks"));
    assert!(ColumnWord::Stage2.sentence().contains("or the engine"));
    // Every row of a place is over the budget for the reason of one of them.
    assert!(!marker_sentence(Marker::OverBudget).contains("reason"));
}

/// An empty cell is no clean result: the second reviewer may never have read the row.
#[test]
fn an_empty_stage_2_cell_is_no_clean_result() {
    assert!(
        STAGE2_EMPTY.contains("did not read the row"),
        "{STAGE2_EMPTY}"
    );
    for word in ["nothing", "with its group"] {
        assert!(!STAGE2_EMPTY.contains(word), "{STAGE2_EMPTY}");
    }
}

/// The kinds say no more than the engine knows. A standard can be the reviewer's ruling, the rule's
/// default or an earlier choice (`StandardSource`), so a deviation says nothing about the most of
/// the codebase; places that do it another way or were not checked can stand beside an observed
/// convention (`other_places`, `open_places`); a rule left to the client has no standard whatever
/// the places do (`left_to_client`); and a row that reports a fault can be a false alarm.
#[test]
fn no_kind_claims_more_than_the_engine_knows() {
    let mut sentences: Vec<&str> = KINDS.iter().map(|k| kind_word(k).1).collect();
    sentences.push(ColumnWord::Kind.sentence());
    for sentence in sentences {
        for claim in [
            "Most of",
            "most of",
            "whole codebase",
            "same way",
            "rest of the codebase",
            "consistently",
            "no exceptions",
            "none is the usual",
            "This is a fault",
        ] {
            assert!(!sentence.contains(claim), "{claim:?} in {sentence}");
        }
    }
    assert!(kind_word("deviation").1.contains("standard"));
}

/// A row in test code is held as unsure whatever the first reviewer said, a floor can give a row the
/// very severity the second reviewer gave, and checks of the engine set the confidence too.
#[test]
fn unsure_another_severity_and_confidence_are_true_for_every_row() {
    let held = hold_sentence(HoldReason::UnsureWithoutDecision);
    assert!(held.contains("test code"), "{held}");
    assert!(!held.contains("not sure"), "{held}");
    assert!(
        STAGE2_OTHER_SEVERITY.contains("than the first AI reviewer"),
        "{STAGE2_OTHER_SEVERITY}"
    );
    let confidence = ColumnWord::Confidence.sentence();
    assert!(confidence.contains("or the engine"), "{confidence}");
}

/// A tick does not put a high, critical or unsure outlier into a group decision, so no text on the
/// row may promise that it does.
#[test]
fn an_outlier_is_not_promised_to_a_group_decision() {
    for word in all_words() {
        assert!(!word.sentence.contains("tick"), "{word:?}");
    }
    assert!(marker_sentence(Marker::Outlier).contains("on its own"));
}

/// "? low" was read as a low severity: each effort says that it is the work and not the severity.
#[test]
fn an_effort_says_it_is_not_the_severity() {
    for effort in EFFORTS {
        let sentence = effort_sentence(effort).expect(effort);
        assert!(sentence.contains("not the severity"), "{sentence}");
    }
    assert_eq!(effort_sentence("enormous"), None);
    assert_eq!(confidence_sentence(""), None);
}

/// Each name the flag vocabulary has a phrase for has a sentence too. The names are read from the
/// source of [`crate::flag_words`], so a flag added there without a sentence here fails.
#[test]
fn every_flag_with_words_has_a_sentence() {
    let source = include_str!("../flag_words.rs");
    let source = source.split("#[cfg(test)]").next().unwrap_or_default();
    let names: Vec<&str> = source
        .lines()
        .filter_map(|l| l.trim().strip_prefix('"')?.split_once("\" =>"))
        .map(|(name, _)| name)
        .filter(|name| name.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
        .collect();
    assert!(names.len() >= 15, "read too few names: {names:?}");
    for name in names {
        let known = flag_sentence(name).is_some()
            || FIELDS.contains(&name)
            || FIELD_CHECKS.iter().any(|(check, _)| *check == name);
        assert!(known, "the flag {name} has no sentence");
    }
    assert_eq!(flag_sentence("some_new_check"), None);
}

/// The screen gets a flag in words: the sentence found from the words is the one of the flag's
/// name, with and without an argument.
#[test]
fn a_flag_in_words_finds_its_own_sentence() {
    let mut flags: Vec<String> = Vec::new();
    for (name, _) in FLAGS {
        flags.push(name.to_string());
        flags.push(format!("{name}:src/a.rs"));
    }
    for field in FIELDS {
        for (check, _) in FIELD_CHECKS {
            flags.push(format!("{field}:{check}"));
            flags.push(format!("{field}:{check}:the scanner"));
        }
    }
    flags.push("summary_count_mismatch:12 sites (the report has 14 sites)".into());
    flags.push("summary_omits_member:acme/app\u{0}src/a.rs\u{0}0123\u{0}0".into());
    flags.push("read_in_part:3:src/a.rs:14, src/b.rs".into());
    for flag in flags {
        assert_eq!(
            Some(flag_sentence_of_words(&flag_words(&flag))),
            flag_sentence(&flag),
            "{flag}"
        );
    }
    assert_eq!(flag_sentence_of_words("Some new check"), UNKNOWN_FLAG);
    assert_plain("an unknown flag", UNKNOWN_FLAG);
}

#[test]
fn a_flag_hover_says_the_sentence_and_then_the_flag() {
    let words = flag_words("summary_omits_member:src/a.rs");
    let hover = flag_hover(&words);
    assert!(hover.starts_with("The place named here differs"), "{hover}");
    assert!(hover.ends_with(&words), "{hover}");
}

/// The heading of the guide's table and the head of the table itself.
const GUIDE_HEADING: &str = "### Every word of the table";
const GUIDE_HEAD: &str = "| Where | Word | What it means and what to do |\n|---|---|---|\n";

fn guide_table() -> String {
    all_words()
        .iter()
        .map(|w| format!("| {} | `{}` | {} |\n", w.place.title(), w.word, w.sentence))
        .fold(GUIDE_HEAD.to_string(), |table, line| table + &line)
}

/// The guide's table is this list, word for word. When it fails, paste the table it prints under
/// the heading.
#[test]
fn the_guide_lists_every_word_with_the_same_sentence() {
    let guide = include_str!("../../../../docs/USER_GUIDE.md");
    let (_, section) = guide
        .split_once(&format!("\n{GUIDE_HEADING}\n"))
        .expect("the guide has the section");
    let table: String = section
        .lines()
        .skip_while(|l| !l.starts_with('|'))
        .take_while(|l| l.starts_with('|'))
        .map(|l| format!("{l}\n"))
        .collect();
    let expected = guide_table();
    assert!(
        table == expected,
        "the guide's table is not the list; it must be:\n{expected}"
    );
}

/// A person who looks a word up in the glossary is sent to the table.
#[test]
fn the_glossary_points_to_the_table() {
    let guide = include_str!("../../../../docs/USER_GUIDE.md");
    let glossary = guide
        .split_once("Glossary of on-screen terms\n")
        .expect("the guide has a glossary")
        .1;
    for term in [
        "**Kind**",
        "**Confidence**",
        "**Stage 1**",
        "**Outlier**",
        "**Escalation**",
    ] {
        let entry = glossary
            .split("\n- ")
            .find(|e| e.starts_with(term))
            .unwrap_or_else(|| panic!("no entry for {term}"));
        assert!(
            entry.contains("#every-word-of-the-table"),
            "{term}: {entry}"
        );
    }
}
