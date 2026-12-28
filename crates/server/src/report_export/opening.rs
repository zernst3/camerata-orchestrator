//! The first words of the report (the client package's point 7): at most three plain sentences on
//! how serious it is and what is exposed, then one that says what the inspection did not do.
//!
//! They are written by fixed code from facts the package states elsewhere too. The numbers of the
//! Tasks come from the counts object and those of [`Exposure`] from the rows, by what the rows
//! record about who can use a problem ([`super::urgency::Audience`]). No model is asked.
//!
//! Two rules hold for every sentence. It never sounds harmless while something critical is open, a
//! question that waits for a decision included. And it never says that something was tested or
//! used: only code was read.

use serde::Serialize;
use std::collections::BTreeMap;

use super::counts_prose::{n, noun};
use super::urgency::Audience;
use super::ReportCounts;

/// How many open problems of critical and high severity can be used by whom, as the code reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Exposure {
    /// Nobody has to sign in.
    pub without_signing_in: usize,
    /// Any signed-in user, beyond their own account.
    pub any_signed_in_user: usize,
    /// A password, a key or another secret in the code itself.
    pub secrets_in_the_code: usize,
}

/// A place in the code: repo, path, line.
type Place<'a> = (&'a str, &'a str, usize);

impl Exposure {
    /// Of the open rows, each with its place, whether it is critical or high and who can use it.
    /// A place with several rows counts once, for the widest audience.
    pub(crate) fn of<'a>(rows: impl IntoIterator<Item = (Place<'a>, bool, Audience)>) -> Self {
        let mut widest: BTreeMap<Place, Audience> = BTreeMap::new();
        for (place, serious, audience) in rows {
            if serious {
                let known = widest.entry(place).or_insert(audience);
                *known = (*known).min(audience);
            }
        }
        let with = |wanted: Audience| widest.values().filter(|a| **a == wanted).count();
        Self {
            without_signing_in: with(Audience::Anyone),
            any_signed_in_user: with(Audience::SignedIn),
            secrets_in_the_code: with(Audience::HasTheCode),
        }
    }

    /// Every problem it counts.
    pub(crate) fn sum(self) -> usize {
        self.without_signing_in + self.any_signed_in_user + self.secrets_in_the_code
    }
}

/// What the inspection did, and so what nobody can know from it.
pub(crate) const CODE_ONLY: &str = "This inspection read the code and did not test the live app, \
                                    so it is unknown whether anybody has used any of this.";
/// The same when there is nothing to have been used.
pub(crate) const CODE_ONLY_NOTHING_FOUND: &str =
    "This inspection read the code and did not test the live app.";

/// The first paragraph of the summary.
pub(crate) fn opening(c: &ReportCounts, exposure: Exposure) -> String {
    let mut sentences = vec![how_serious(c)];
    let tasks = &c.tasks.by_severity;
    if tasks.critical + tasks.high > 0 {
        sentences.extend(who_can_use_it(exposure));
        sentences.extend(secrets(exposure));
    }
    sentences.push(last_sentence(c).to_string());
    sentences.join(" ")
}

/// [`CODE_ONLY`], or its short form when nothing was found.
pub(crate) fn last_sentence(c: &ReportCounts) -> &'static str {
    if c.problems.total + c.rows.dependency == 0 {
        CODE_ONLY_NOTHING_FOUND
    } else {
        CODE_ONLY
    }
}

fn how_serious(c: &ReportCounts) -> String {
    let tasks = &c.tasks.by_severity;
    let undecided = &c.problems.needs_decision_by_severity;
    let open = |count: usize, severity: &str| {
        let one = count == 1;
        format!(
            "{} {severity} {} {} open",
            n(count),
            if one { "task" } else { "tasks" },
            if one { "is" } else { "are" },
        )
    };
    let waiting = |count: usize, severity: &str| {
        let one = count == 1;
        format!(
            "{} {severity} {} for a decision",
            n(count),
            if one {
                "problem still waits"
            } else {
                "problems still wait"
            },
        )
    };
    if tasks.critical > 0 {
        return format!(
            "The code has critical problems: {} and should be done before anything else.",
            open(tasks.critical, "critical")
        );
    }
    if undecided.critical > 0 {
        return format!(
            "The code may have a critical problem: {}, so please settle that first.",
            waiting(undecided.critical, "critical")
        );
    }
    if tasks.high > 0 {
        return format!(
            "No critical problem is open, but the code has serious ones: {} and should be done \
             soon.",
            open(tasks.high, "high severity")
        );
    }
    if undecided.high > 0 {
        return format!(
            "No critical problem is open, but the code may have a serious one: {}.",
            waiting(undecided.high, "high severity")
        );
    }
    if tasks.sum() > 0 {
        return "No critical or high severity problem is open. The work that is left is of medium \
                and low severity."
            .to_string();
    }
    "This inspection left no work to do.".to_string()
}

fn who_can_use_it(e: Exposure) -> Option<String> {
    let of = "of the critical and high severity problems";
    match (e.without_signing_in, e.any_signed_in_user) {
        (0, 0) => None,
        (anyone, 0) => Some(format!(
            "As the code reads, nobody has to sign in to use {} {of}.",
            n(anyone)
        )),
        (0, signed_in) => Some(format!(
            "As the code reads, any signed-in user can use {} {of} beyond their own account.",
            n(signed_in)
        )),
        (anyone, signed_in) => Some(format!(
            "As the code reads, nobody has to sign in to use {} {of} and any signed-in user can \
             use {} more beyond their own account.",
            n(anyone),
            n(signed_in)
        )),
    }
}

fn secrets(e: Exposure) -> Option<String> {
    (e.secrets_in_the_code > 0).then(|| {
        format!(
            "{} with a password, a key or another secret in the code, open to whoever has a copy \
             of it.",
            match e.secrets_in_the_code {
                1 => "There is 1 place".to_string(),
                places => format!("There are {}", noun(places, "place", "places")),
            }
        )
    })
}

/// What page 2 says when a check did not run in full: how many notes there are and where they are.
/// The notes name tools and their settings, which is for the back of the report.
pub(crate) fn not_in_full_line(notes: usize) -> String {
    if notes == 0 {
        return String::new();
    }
    let one = notes == 1;
    format!(
        "Some of the checks were not done in full, so there may be problems this report does not \
         show. The {} {} under \"{}\" at the back.",
        if one {
            "note on this".to_string()
        } else {
            format!("{} notes on this", n(notes))
        },
        if one { "is" } else { "are" },
        crate::xlsx_export::vocabulary::PDF_SECTIONS[14],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(critical: usize, high: usize, medium: usize) -> ReportCounts {
        let mut c = ReportCounts::default();
        c.problems.total = critical + high + medium;
        c.tasks.by_severity.critical = critical;
        c.tasks.by_severity.high = high;
        c.tasks.by_severity.medium = medium;
        c
    }

    #[test]
    fn it_says_how_serious_it_is_and_what_is_exposed() {
        let exposure = Exposure {
            without_signing_in: 2,
            any_signed_in_user: 1,
            secrets_in_the_code: 1,
        };
        assert_eq!(
            opening(&counts(3, 9, 4), exposure),
            "The code has critical problems: 3 critical tasks are open and should be done before \
             anything else. As the code reads, nobody has to sign in to use 2 of the critical and \
             high severity problems and any signed-in user can use 1 more beyond their own \
             account. There is 1 place with a password, a key or another secret in the code, open \
             to whoever has a copy of it. This inspection read the code and did not test the live \
             app, so it is unknown whether anybody has used any of this."
        );
        assert_eq!(
            opening(&counts(0, 1, 0), Exposure::default()),
            format!(
                "No critical problem is open, but the code has serious ones: 1 high severity task \
                 is open and should be done soon. {CODE_ONLY}"
            )
        );
    }

    #[test]
    fn it_never_sounds_harmless_while_something_critical_is_open() {
        // A critical question that nobody has decided is no Task.
        let mut c = counts(0, 0, 3);
        c.problems.needs_decision_by_severity.critical = 1;
        let text = opening(&c, Exposure::default());
        assert!(text.starts_with("The code may have a critical problem: 1 critical problem"));
        for tasks in [counts(1, 0, 0), counts(1, 5, 5)] {
            let text = opening(&tasks, Exposure::default());
            assert!(text.starts_with("The code has critical problems"), "{text}");
        }
        let mild = opening(&counts(0, 0, 3), Exposure::default());
        assert!(mild.starts_with("No critical or high severity problem is open."));
        let none = opening(&ReportCounts::default(), Exposure::default());
        assert_eq!(
            none,
            format!("This inspection left no work to do. {CODE_ONLY_NOTHING_FOUND}")
        );
    }

    #[test]
    fn at_most_three_sentences_stand_before_what_was_not_tested() {
        for critical in 0..3 {
            for high in 0..3 {
                for places in 0..3 {
                    let e = Exposure {
                        without_signing_in: places,
                        any_signed_in_user: places,
                        secrets_in_the_code: places,
                    };
                    let text = opening(&counts(critical, high, 1), e);
                    let (before, _) = text.split_once("This inspection read").unwrap();
                    assert!(before.matches(". ").count() <= 3, "{text}");
                }
            }
        }
    }

    #[test]
    fn a_place_counts_once_for_the_widest_audience() {
        let at = |line| ("acme/shop", "src/a.ts", line);
        let e = Exposure::of([
            (at(1), true, Audience::NotRecorded),
            (at(1), true, Audience::Anyone),
            (at(1), true, Audience::HasTheCode),
            (at(2), false, Audience::Anyone),
            (at(3), true, Audience::HasTheCode),
        ]);
        assert_eq!((e.without_signing_in, e.secrets_in_the_code), (1, 1));
        assert_eq!(e.sum(), 2);
    }
}
