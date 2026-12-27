//! The wording rule of #394 and #444, pinned. A change of a sentence here is a decision of the
//! owner, not of a developer.

use super::*;
use crate::reinspection::after_fixes::facts::{SeverityCounts, StatusCounts};

const AT: &str = "commit 2b2b2b2b2b2b";

/// Eleven critical and high problems, all fixed, and nothing against the second half.
fn all_fixed() -> Facts {
    Facts {
        original: SeverityCounts {
            critical: 3,
            high: 8,
            medium: 4,
            low: 2,
        },
        major: StatusCounts {
            fixed: 11,
            ..StatusCounts::default()
        },
        changed_files: 9,
        same_rules: true,
        ..Facts::default()
    }
}

fn say(facts: &Facts) -> String {
    claim(facts, AT).join(" ")
}

#[test]
fn the_ruled_sentence_is_word_for_word() {
    assert_eq!(
        claim(&all_fixed(), AT),
        [
            "At commit 2b2b2b2b2b2b, every critical and high problem in the original report is \
          fixed, and the changed code shows no new ones."
        ]
    );
}

#[test]
fn the_banned_list_is_this_one() {
    assert_eq!(
        BANNED,
        [
            "no critical problem",
            "no high problem",
            "no serious problem",
            "no critical or high problem",
            "free of",
            "secure",
            "certif",
            "guarantee",
            "complian",
            "passed",
            "safe",
            "signed",
            "signature",
            "vulnerabilit",
        ]
    );
    assert_eq!(
        banned_in("GDPR compliance. No vulnerabilities."),
        ["complian", "vulnerabilit"]
    );
    assert_eq!(
        banned_in("The code has NO\n  Critical problems"),
        ["no critical problem"]
    );
    assert_eq!(banned_in("Certified and signed."), ["certif", "signed"]);
    assert!(banned_in("The original report listed 0 critical and high problems.").is_empty());
}

#[test]
fn one_problem_that_is_not_fixed_takes_the_first_half_away() {
    let one_open = |major: StatusCounts| {
        say(&Facts {
            major,
            ..all_fixed()
        })
    };
    let ten = StatusCounts {
        fixed: 10,
        ..StatusCounts::default()
    };
    for (major, words) in [
        (
            StatusCounts {
                still_open: 1,
                ..ten
            },
            "1 is still open.",
        ),
        (
            StatusCounts { moved: 1, ..ten },
            "1 is still open in another file than before.",
        ),
        (
            StatusCounts {
                regressed: 1,
                ..ten
            },
            "1 is in the code again after a fix.",
        ),
        (
            StatusCounts {
                not_confirmed: 1,
                ..ten
            },
            "1 is not confirmed.",
        ),
    ] {
        assert_eq!(
            one_open(major),
            format!(
                "At {AT}, 10 of the 11 critical and high problems in the original report are \
                 fixed. Of the others, {words} Every changed file was read in full and 0 new \
                 critical and high problems were found."
            )
        );
    }
    // Statuses that do not add up to the original count never carry it either.
    assert!(!one_open(ten).contains(ALL_FIXED));
}

#[test]
fn several_statuses_are_counted_in_one_sentence() {
    let text = say(&Facts {
        major: StatusCounts {
            fixed: 1,
            still_open: 5,
            moved: 2,
            regressed: 1,
            not_confirmed: 2,
        },
        ..all_fixed()
    });
    assert!(
        text.starts_with(
            "At commit 2b2b2b2b2b2b, 1 of the 11 critical and high problems in the original \
             report is fixed. Of the others, 5 are still open, 2 are still open in another file \
             than before, 1 is in the code again after a fix and 2 are not confirmed."
        ),
        "{text}"
    );
}

#[test]
fn each_condition_of_the_second_half_takes_it_away() {
    let new = |critical, high| SeverityCounts {
        critical,
        high,
        ..SeverityCounts::default()
    };
    for (facts, says) in [
        (
            Facts {
                new: new(1, 0),
                ..all_fixed()
            },
            "The inspection found 1 new critical or high problem. It is listed below.",
        ),
        (
            Facts {
                new: new(0, 2),
                // Where they are makes no difference.
                new_major_elsewhere: 2,
                ..all_fixed()
            },
            "The inspection found 2 new critical or high problems. They are listed below.",
        ),
        (
            Facts {
                changed_not_read: 1,
                ..all_fixed()
            },
            "1 of the 9 changed files was not read in full, so this report does not say whether \
             the changed code has new problems.",
        ),
        (
            Facts {
                same_rules: false,
                ..all_fixed()
            },
            "This inspection did not use the rules of the original inspection, so its result for \
             the changed code is not about the same rules.",
        ),
        (
            Facts {
                same_rules: false,
                rules_changed: 1,
                ..all_fixed()
            },
            "1 rule of the original inspection was not used as before, so the result for the \
             changed code is not about the same rules.",
        ),
        (
            Facts {
                rules_not_completed: 2,
                ..all_fixed()
            },
            "2 rules could not be completed, so this report does not say whether the changed \
             code has new problems of those rules.",
        ),
    ] {
        assert_eq!(
            claim(&facts, AT),
            [format!("At {AT}, {ALL_FIXED}."), says.to_string()]
        );
    }
    // New medium and low problems are counted elsewhere on the page.
    let minor = Facts {
        new: SeverityCounts {
            medium: 3,
            low: 1,
            ..SeverityCounts::default()
        },
        ..all_fixed()
    };
    assert_eq!(claim(&minor, AT), claim(&all_fixed(), AT));
}

#[test]
fn an_original_report_with_none_or_one_reads_well() {
    let none = Facts {
        original: SeverityCounts::default(),
        major: StatusCounts::default(),
        ..all_fixed()
    };
    let text = say(&none);
    assert!(
        text.starts_with("The original report listed 0 critical and high problems."),
        "{text}"
    );
    assert!(!text.contains(ALL_FIXED), "{text}");
    let one = Facts {
        original: SeverityCounts {
            critical: 1,
            ..SeverityCounts::default()
        },
        major: StatusCounts {
            still_open: 1,
            ..StatusCounts::default()
        },
        ..all_fixed()
    };
    assert!(
        say(&one).starts_with(
            "At commit 2b2b2b2b2b2b, the one critical or high problem in the original report is \
             not fixed. It is still open."
        ),
        "{}",
        say(&one)
    );
}

/// The package counts advisories apart, so their number stands apart. An open one takes the ruled
/// sentence away all the same: nobody who reads only that sentence knows about the other list.
#[test]
fn a_dependency_advisory_that_is_not_fixed_takes_the_ruled_sentence_away() {
    let with = |major_advisories: StatusCounts| Facts {
        major_advisories,
        ..all_fixed()
    };
    let two = StatusCounts {
        fixed: 2,
        ..StatusCounts::default()
    };
    assert_eq!(claim(&with(two), AT), claim(&all_fixed(), AT));
    let one_open = with(StatusCounts {
        fixed: 1,
        still_open: 1,
        ..StatusCounts::default()
    });
    assert_eq!(
        claim(&one_open, AT),
        [
            "At commit 2b2b2b2b2b2b, 11 of the 11 critical and high problems in the original \
             report are fixed.",
            "1 of the 2 critical and high dependency advisories in the original report is fixed.",
            "Of the others, 1 is still open.",
            "Every changed file was read in full and 0 new critical and high problems were found.",
        ]
    );
    // One of each, and an original report with advisories only.
    let mut single = with(StatusCounts {
        not_confirmed: 1,
        ..StatusCounts::default()
    });
    single.original = SeverityCounts {
        high: 1,
        ..SeverityCounts::default()
    };
    single.major.fixed = 1;
    assert!(
        say(&single).starts_with(
            "At commit 2b2b2b2b2b2b, the one critical or high problem in the original report is \
             fixed. The one critical or high dependency advisory in the original report is not \
             fixed. It is not confirmed."
        ),
        "{}",
        say(&single)
    );
    let mut only = with(two);
    only.original = SeverityCounts::default();
    only.major = StatusCounts::default();
    assert!(
        say(&only).starts_with(
            "The original report listed 0 critical and high problems. 2 of the 2 critical and \
             high dependency advisories in the original report are fixed."
        ),
        "{}",
        say(&only)
    );
}

/// Every combination of small counts: no banned phrase, no dash, no serial comma, and each half
/// of the ruled sentence exactly when its facts carry it.
#[test]
fn no_combination_of_facts_says_too_much() {
    let mut checked = 0;
    for bits in 0..3_usize.pow(8) * 2 {
        let digit = |i: u32| bits / 3_usize.pow(i) % 3;
        let major = StatusCounts {
            fixed: digit(0),
            still_open: digit(1),
            moved: digit(2),
            regressed: digit(3),
            not_confirmed: digit(4),
        };
        let facts = Facts {
            original: SeverityCounts {
                critical: major.total() / 2,
                high: major.total() - major.total() / 2,
                ..SeverityCounts::default()
            },
            major,
            new: SeverityCounts {
                critical: digit(5) / 2,
                high: digit(5) % 2,
                ..SeverityCounts::default()
            },
            changed_files: 2,
            changed_not_read: digit(6),
            // The last digit has three meanings: other rules, some of them, the same ones.
            same_rules: digit(7) == 2,
            rules_changed: usize::from(digit(7) == 1),
            rules_not_completed: digit(8),
            ..Facts::default()
        };
        let text = say(&facts);
        assert!(banned_in(&text).is_empty(), "{text}");
        assert!(!text.contains(['\u{2013}', '\u{2014}']), "{text}");
        let ruled = text.replace(&format!("{ALL_FIXED}, and {NO_NEW}"), "");
        assert!(
            !ruled.contains(", and ") && !ruled.contains("scan"),
            "{text}"
        );
        let open = major.total() - major.fixed;
        assert_eq!(
            text.contains(ALL_FIXED),
            major.fixed > 0 && open == 0,
            "{text}"
        );
        assert_eq!(
            text.contains(NO_NEW),
            major.fixed > 0
                && open == 0
                && digit(5) == 0
                && digit(6) == 0
                && digit(7) == 2
                && digit(8) == 0,
            "{text}"
        );
        checked += 1;
    }
    assert_eq!(checked, 13122);
}
