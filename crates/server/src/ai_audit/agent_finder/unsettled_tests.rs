use super::*;
use crate::ai_audit::{finding_headline, title_and_explanation};

fn row(detail: &str) -> Finding {
    Finding {
        rule_id: "AI-OPEN-QUESTION".to_string(),
        path: "src/a.rs".to_string(),
        line: 3,
        snippet: "run(3);".to_string(),
        detail: detail.to_string(),
        needs_review: true,
        ..Finding::default()
    }
}

#[test]
fn the_headline_says_what_the_problem_is_and_the_text_says_it_is_open() {
    let f = row(&detail_of(
        "Orders can be read by any user. The query has no owner filter.",
    ));
    assert_eq!(finding_headline(&f), "Orders can be read by any user");
    let (_, text) = title_and_explanation(&f);
    assert!(
        text.starts_with("The query has no owner filter. "),
        "{text}"
    );
    assert!(text.ends_with("so it needs a decision."), "{text}");
}

#[test]
fn one_sentence_is_the_headline_and_is_not_said_twice() {
    let f = row(&detail_of("The key is written to the log."));
    let (title, text) = title_and_explanation(&f);
    assert_eq!(title, "The key is written to the log");
    assert_eq!(text, NOT_SETTLED);
}

#[test]
fn a_long_sentence_is_cut_in_the_headline_and_whole_beside_it() {
    let long = format!("The handler {}ends here", "reads a row and ".repeat(20));
    let f = row(&detail_of(&long));
    let (title, text) = title_and_explanation(&f);
    assert!(
        title.chars().count() <= 163 && title.ends_with("..."),
        "{title}"
    );
    assert!(text.starts_with(&long), "{text}");
}

#[test]
fn a_place_with_no_reason_says_so() {
    let f = row(&detail_of("  "));
    assert_eq!(finding_headline(&f), NOTED_ONLY);
}

#[test]
fn a_dash_in_the_problem_never_splits_the_headline() {
    let f = row(&detail_of(&format!(
        "One thing{HEADLINE_SEP}and another. More."
    )));
    assert_eq!(title_and_explanation(&f).0, "One thing, and another");
}

#[test]
fn a_saved_row_gets_its_own_headline_and_keeps_its_place_and_code() {
    let mut f = row(
        "A problem seen outside its part was not settled \u{2014} Orders can be read by any user. \
         The query has no owner filter. No later step settled it, so it needs a decision.",
    );
    let before = f.clone();
    in_todays_words(&mut f);
    // The whole old text stays beside the headline, its first sentence too: a headline the
    // reviewer writes takes only the headline's place.
    assert_eq!(
        f.detail,
        format!(
            "Orders can be read by any user{HEADLINE_SEP}Orders can be read by any user. \
             The query has no owner filter. {NOT_SETTLED}"
        )
    );
    f.detail.clone_from(&before.detail);
    assert_eq!(f, before, "nothing but the text changes");
}

#[test]
fn a_saved_row_whose_text_was_written_anew_reads_the_same_way() {
    let mut f = row(
        "A problem seen outside its part was not settled \u{2014} Any user can read every order. \
         Filter by the owner.",
    );
    in_todays_words(&mut f);
    assert_eq!(finding_headline(&f), "Any user can read every order");
    let (_, text) = title_and_explanation(&f);
    assert_eq!(
        text,
        format!("Any user can read every order. Filter by the owner. {NOT_SETTLED}")
    );
    let once = f.detail.clone();
    in_todays_words(&mut f);
    assert_eq!(f.detail, once, "a second reading changes nothing");
}

#[test]
fn a_saved_place_with_no_reason_and_every_other_row_are_handled() {
    let mut f = row(
        "A problem seen outside its part was not settled \u{2014} A reviewer noted this place \
         while reading another part. No later step settled it, so it needs a decision.",
    );
    in_todays_words(&mut f);
    assert_eq!(f.detail, detail_of(""));
    let mut other = row("A place could not be checked \u{2014} It needs a decision.");
    let before = other.clone();
    in_todays_words(&mut other);
    assert_eq!(other, before);
}

#[test]
fn a_text_written_anew_still_says_that_nobody_settled_it() {
    let before = detail_of("The key is written to the log.");
    let after = still_said(
        &before,
        "The key is written to the log. Remove it.".to_string(),
    );
    assert!(after.ends_with(NOT_SETTLED), "{after}");
    assert_eq!(still_said(&before, after.clone()), after);
    assert_eq!(still_said("Another text.", "New.".to_string()), "New.");
}

#[test]
fn an_abbreviation_does_not_end_the_headline() {
    for (what, headline) in [
        (
            "The admin routes (e.g. `/admin/users`) have no check of the role.",
            "The admin routes (e.g. `/admin/users`) have no check of the role",
        ),
        (
            "Routes, e.g. AdminController, skip the check. More.",
            "Routes, e.g. AdminController, skip the check",
        ),
        (
            "The owner, i.e. Account, is not read. More.",
            "The owner, i.e. Account, is not read",
        ),
        (
            "The timeout is 5 s vs. 30 s in the client, so requests pile up.",
            "The timeout is 5 s vs. 30 s in the client, so requests pile up",
        ),
        (
            "Names, mails, etc. (All of them) reach the log. More.",
            "Names, mails, etc. (All of them) reach the log",
        ),
        (
            "The limit is wrong, Cf. RFC 9110. More.",
            "The limit is wrong, Cf. RFC 9110",
        ),
        (
            "It holds approx. 40 keys. More.",
            "It holds approx. 40 keys",
        ),
        (
            "Rule no. 4 is not applied. More.",
            "Rule no. 4 is not applied",
        ),
    ] {
        let f = row(&detail_of(what));
        assert_eq!(finding_headline(&f), headline, "{what}");
        assert!(!title_and_explanation(&f).1.is_empty());
    }
    // A word that only ends like one of them is the end of a sentence.
    let f = row(&detail_of("The route reads the casino. Nobody checks it."));
    assert_eq!(finding_headline(&f), "The route reads the casino");
    // One at the very end is where the text ends.
    let f = row(&detail_of("The log holds names, mails, etc."));
    assert_eq!(title_and_explanation(&f).1, NOT_SETTLED);
}
