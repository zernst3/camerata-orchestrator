use super::*;

fn answer(text: &str, result: CheckResult) -> CheckAnswer {
    CheckAnswer {
        text: text.to_string(),
        result,
    }
}

fn payload() -> CheckQuestion {
    CheckQuestion {
        what: "Can the logged payload hold a working link?".to_string(),
        how: "Look at every place that queues this job".to_string(),
        answers: vec![
            answer("Yes, it can hold a working link", CheckResult::High),
            answer(
                "No, only harmless values today. Anything added later is logged too",
                CheckResult::Medium,
            ),
        ],
    }
}

/// The approved sentences f, g, i and k, word for word.
#[test]
fn the_paragraph_says_the_approved_sentences() {
    assert_eq!(
        payload().paragraph("high"),
        "Check this first: Can the logged payload hold a working link? Look at every place that \
         queues this job. If yes, it can hold a working link: high. If no, only harmless values \
         today: medium. Anything added later is logged too. Until this is checked, we rate it high."
    );
    assert_eq!(SEVERITY_DEPENDS, "The severity depends on a check.");
}

#[test]
fn an_answer_that_is_no_problem_says_so() {
    assert_eq!(
        answer("Yes.", CheckResult::NoProblem).line(),
        "If yes: no problem."
    );
}

#[test]
fn an_answer_keeps_a_name_in_capitals_and_a_stop_inside_a_name() {
    assert_eq!(
        answer("API keys", CheckResult::High).line(),
        "If API keys: high."
    );
    assert_eq!(
        answer("Only config.ts sets it", CheckResult::Low).line(),
        "If only config.ts sets it: low."
    );
}

#[test]
fn the_worst_severity_counts_and_no_problem_is_none() {
    let mut check = payload();
    assert_eq!(check.highest(), Some(CheckResult::High));
    check.answers = vec![
        answer("Yes", CheckResult::NoProblem),
        answer("No", CheckResult::Low),
    ];
    assert_eq!(check.highest(), Some(CheckResult::Low));
    assert_eq!(check.problem(), None);
    assert_eq!(CheckResult::Low.one_below(), None);
    assert_eq!(CheckResult::NoProblem.severity(), None);
}

#[test]
fn a_check_with_a_missing_part_or_nothing_that_depends_on_it_is_refused() {
    assert_eq!(payload().problem(), None);
    let refused = |change: fn(&mut CheckQuestion), says: &str| {
        let mut check = payload();
        change(&mut check);
        let why = check.problem().expect("refused");
        assert!(why.contains(says), "{why}");
    };
    refused(|c| c.what = "  ".into(), "what to check");
    refused(|c| c.how.clear(), "how to check");
    refused(|c| c.answers.truncate(1), "two or three");
    refused(
        |c| {
            let again = c.answers[0].clone();
            c.answers.extend([again.clone(), again]);
        },
        "two or three",
    );
    refused(|c| c.answers[1].text = " . ".into(), "a few words");
    refused(
        |c| c.answers[1].text = "yes, it can hold a working link.".into(),
        "the same",
    );
    refused(
        |c| c.answers[1].result = CheckResult::High,
        "the same result",
    );
    refused(|c| c.what = "Is it compliant?".into(), "compliant");
    refused(
        |c| c.answers[0].text = "Yes. It is certified".into(),
        "certified",
    );
}

#[test]
fn every_severity_a_row_can_be_set_to_is_a_result() {
    for r in CheckResult::ALL {
        match r.severity() {
            Some(s) => assert_eq!(CheckResult::of_severity(s), Some(r)),
            None => assert_eq!(r, CheckResult::NoProblem),
        }
    }
    assert_eq!(CheckResult::of_severity("info"), None);
}
