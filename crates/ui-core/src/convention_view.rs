//! The convention model as the review screens show it (design 2026-11-20, section 8): what the
//! engine found for one rule with options, where the standard came from, the places by status and
//! the controls that rule on it. Pure, so SSR renders every state and the words are tested here.
//! Words used: place, option, observed convention, standard, proposal, departure.

use camerata_api_types::audit::{
    OptionBasis, PlaceStatus, ProposalBasis, RuleConvention, StandardSource,
};

/// The effect text of "Accept" and of choosing another option.
pub const ACCEPT_EFFECT: &str = "Sets this option as the convention for this inspection. Places that use another option go to the Queue as departures.";
/// The same for a rule that never reports a fault: nothing becomes a departure.
pub const ACCEPT_EFFECT_NOTE_ONLY: &str = "Sets this option as the convention for this inspection. This rule only notes how the app does it, so places that use another option are not reported.";
/// The label of the leave-it-to-the-client control.
pub const LEAVE_LABEL: &str = "No recommendation, leave it to the client";
/// What leaving it to the client does.
pub const LEAVE_EFFECT: &str =
    "The report lists the options and the places that follow each, with none suggested.";
/// Printed when the scan did not record places (a report saved before the model).
pub const PLACES_NOT_RECORDED: &str = "The places were not recorded for this scan.";

/// What an untouched split reads: nothing has been decided, and the gate says so too.
pub const NO_CHOICE_YET: &str = "No choice yet";
/// Why an untouched split matters, in the words of the export gate and the export dialog.
pub const NEEDS_DECISION: &str =
    "This rule needs a decision before a client package can be exported.";

/// Where a split rule stands, read from its record.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SplitState {
    /// No ruling: the gate holds the export.
    NoChoiceYet,
    /// The reviewer left it to the client.
    LeftToClient,
    /// The reviewer accepted this option (its label).
    Accepted(String),
}

impl SplitState {
    /// The words the panel prints.
    pub fn text(&self) -> String {
        match self {
            Self::NoChoiceYet => NO_CHOICE_YET.to_string(),
            Self::LeftToClient => "Left to the client".to_string(),
            Self::Accepted(label) => format!("Accepted: {label}"),
        }
    }

    /// Whether a ruling has been made.
    pub fn is_decided(&self) -> bool {
        !matches!(self, Self::NoChoiceYet)
    }
}

/// The state of a rule's record: a split with no ruling is "No choice yet", never a claim that
/// something was recorded.
pub fn split_state(c: &RuleConvention) -> SplitState {
    if c.standard.left_to_client {
        return SplitState::LeftToClient;
    }
    match (&c.standard.option_id, c.standard.source) {
        (Some(id), StandardSource::Reviewer) => SplitState::Accepted(label(c, id).to_string()),
        _ => SplitState::NoChoiceYet,
    }
}

/// One place in a list: where it is and what is known about it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PlaceLine {
    pub repo: String,
    pub path: String,
    pub line: usize,
    /// The line of code, or the finder's note.
    pub note: String,
}

/// A titled list of places.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PlaceGroup {
    pub title: String,
    pub places: Vec<PlaceLine>,
}

/// One control that rules on the standard.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RulingControl {
    pub label: String,
    pub effect: &'static str,
    /// The option the ruling sets; `None` for leaving it to the client.
    pub option_id: Option<String>,
}

/// Everything the strip and the Rule alternatives row print for one rule with options.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConventionView {
    /// "Observed: N of M places follow ..." or "Split: ...".
    pub engine_line: String,
    /// Where the standard or proposal came from.
    pub origin: String,
    pub differs_line: Option<String>,
    pub groups: Vec<PlaceGroup>,
    /// Set when the scan did not record places.
    pub not_recorded: Option<&'static str>,
    /// "Accept: X" for the observed convention or the proposal.
    pub accept: Option<RulingControl>,
    /// The other options, each with the same effect.
    pub others: Vec<RulingControl>,
    pub leave: RulingControl,
    /// The live ruling to withdraw.
    pub withdraw: Option<String>,
}

fn label<'a>(c: &'a RuleConvention, id: &'a str) -> &'a str {
    c.options
        .iter()
        .find(|o| o.option_id == id)
        .map_or(id, |o| o.label.as_str())
}

/// What accepting an option of this rule does.
pub fn accept_effect(c: &RuleConvention) -> &'static str {
    if c.note_only {
        ACCEPT_EFFECT_NOTE_ONLY
    } else {
        ACCEPT_EFFECT
    }
}

/// Where the standard or proposal came from, in words ("AI recommended" is never one of them).
pub fn origin_label(c: &RuleConvention) -> String {
    if c.standard.left_to_client {
        return "left to the client".to_string();
    }
    match (
        &c.standard.option_id,
        c.standard.source,
        &c.standard.proposal,
    ) {
        (Some(_), StandardSource::Reviewer, _) => "set by you".to_string(),
        (Some(_), StandardSource::RuleDefault, _) => "the rule's default".to_string(),
        (Some(_), StandardSource::EarlierChoice, _) => "your project's earlier choice".to_string(),
        (Some(_), StandardSource::MostCommon, _) => "the option most places follow".to_string(),
        (Some(_), _, _) => "observed in the code".to_string(),
        (None, _, Some(p)) => match p.basis {
            ProposalBasis::RuleDefault => "proposal: the rule's default".to_string(),
            ProposalBasis::EarlierChoice => "proposal: your earlier choice".to_string(),
        },
        (None, _, None) => "no proposal".to_string(),
    }
}

/// The one plain line of what the engine found.
pub fn engine_line(c: &RuleConvention) -> String {
    let total = c.assessed_places;
    match &c.observed_option_id {
        // Files changed since these places were counted, and not all of them are listed.
        Some(o) if c.counted_earlier => format!(
            "Observed in the earlier inspection: most places followed \"{}\"",
            label(c, o)
        ),
        Some(o) => {
            let n = c
                .options
                .iter()
                .find(|x| &x.option_id == o)
                .and_then(|x| x.count);
            match (n, total) {
                (Some(n), Some(m)) => {
                    format!("Observed: {n} of {m} places follow \"{}\"", label(c, o))
                }
                _ => format!("Observed: most places follow \"{}\"", label(c, o)),
            }
        }
        None => {
            let parts: Vec<String> = c
                .options
                .iter()
                .filter(|o| o.count.unwrap_or(0) > 0)
                .map(|o| {
                    let n = o.count.unwrap_or(0);
                    let verb = if n == 1 { "follows" } else { "follow" };
                    format!("{n} {verb} \"{}\"", o.label)
                })
                .collect();
            let most = c.options.iter().filter_map(|o| o.count).max().unwrap_or(0);
            let all: usize = c.options.iter().filter_map(|o| o.count).sum();
            // "No single way" stays after a rescan, also when most places follow one now.
            let why = if c.counted_earlier {
                "Some were counted in the earlier inspection only."
            } else if all > 0 && most * 3 >= all * 2 {
                "The earlier inspection found no single way. A full inspection decides."
            } else {
                "No option holds two thirds."
            };
            format!("Split: {}. {why}", parts.join(", "))
        }
    }
}

fn status_title(s: PlaceStatus) -> &'static str {
    match s {
        PlaceStatus::Conforms => "Follows the standard",
        PlaceStatus::Departs => "Departs from the standard",
        PlaceStatus::FollowsRuleDefault => "Follows the rule's default",
        PlaceStatus::NoStandard => "Places by option",
    }
}

/// The lists of places by status: follows the standard, departs, follows the rule's default and
/// reported by the finder with its note. A finder row appears under its status with the finder's
/// own note; one whose option was not recorded is listed under "Reported by the finder".
pub fn place_groups(c: &RuleConvention) -> Vec<PlaceGroup> {
    let mut groups: Vec<PlaceGroup> = Vec::new();
    // A place is listed once in a group: a finder row at a place the scan also recorded is the
    // same place (the recorded one, listed first, wins).
    let mut add =
        |title: String, place: PlaceLine| match groups.iter_mut().find(|g| g.title == title) {
            Some(g) => {
                if !g
                    .places
                    .iter()
                    .any(|p| (&p.path, p.line) == (&place.path, place.line))
                {
                    g.places.push(place);
                }
            }
            None => groups.push(PlaceGroup {
                title,
                places: vec![place],
            }),
        };
    let mut order: Vec<PlaceStatus> = vec![
        PlaceStatus::Conforms,
        PlaceStatus::Departs,
        PlaceStatus::FollowsRuleDefault,
        PlaceStatus::NoStandard,
    ];
    order.dedup();
    let has_standard = c.standard.option_id.is_some() && !c.note_only;
    for status in order {
        for o in &c.options {
            for p in o.places.iter().filter(|p| p.status == status) {
                let title = if has_standard {
                    status_title(status).to_string()
                } else {
                    format!("Follows \"{}\"", o.label)
                };
                add(
                    title,
                    PlaceLine {
                        repo: c.repo.clone(),
                        path: p.path.clone(),
                        line: p.line,
                        note: p.text.clone(),
                    },
                );
            }
        }
        for r in c.finder_rows.iter().filter(|r| r.status == status) {
            if status == PlaceStatus::NoStandard
                && r.option_basis != OptionBasis::Unknown
                && has_standard
            {
                continue;
            }
            let title = if r.option_basis == OptionBasis::Unknown {
                "Reported by the finder".to_string()
            } else if has_standard {
                status_title(status).to_string()
            } else {
                "Reported by the finder".to_string()
            };
            let note = if r.option_basis == OptionBasis::Unknown {
                let against = c
                    .judged_option_id
                    .as_deref()
                    .map_or(String::new(), |j| format!(" against \"{}\"", label(c, j)));
                format!("{} (reported{against}, option not recorded)", r.note)
            } else {
                r.note.clone()
            };
            add(
                title,
                PlaceLine {
                    repo: c.repo.clone(),
                    path: r.path.clone(),
                    line: r.line,
                    note,
                },
            );
        }
    }
    groups
}

/// The view of one rule's convention record.
pub fn convention_view(c: &RuleConvention) -> ConventionView {
    let accept_id = c
        .standard
        .option_id
        .clone()
        .or_else(|| c.standard.proposal.as_ref().map(|p| p.option_id.clone()))
        .filter(|id| c.options.iter().any(|o| &o.option_id == id && !o.violates));
    let reviewer = c.standard.source == StandardSource::Reviewer;
    let accept = accept_id
        .as_ref()
        .filter(|_| !reviewer)
        .map(|id| RulingControl {
            label: format!("Accept: {}", label(c, id)),
            effect: accept_effect(c),
            option_id: Some(id.clone()),
        });
    let others = c
        .options
        .iter()
        .filter(|o| !o.violates && Some(&o.option_id) != accept_id.as_ref())
        .map(|o| RulingControl {
            label: o.label.clone(),
            effect: accept_effect(c),
            option_id: Some(o.option_id.clone()),
        })
        .collect();
    ConventionView {
        engine_line: engine_line(c),
        origin: origin_label(c),
        differs_line: c
            .standard
            .differs_from_default
            .as_ref()
            .map(|d| format!("Differs from the rule's default: {d}")),
        groups: place_groups(c),
        not_recorded: (!c.places_recorded).then_some(PLACES_NOT_RECORDED),
        accept,
        others,
        leave: RulingControl {
            label: LEAVE_LABEL.to_string(),
            effect: LEAVE_EFFECT,
            option_id: None,
        },
        withdraw: c.standard.ruling_id.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_api_types::audit::{
        CensusPlace, FinderRowRef, OptionCensus, Proposal, StandardState,
    };

    fn opt(id: &str, label: &str, count: usize, places: Vec<CensusPlace>) -> OptionCensus {
        OptionCensus {
            option_id: id.into(),
            label: label.into(),
            violates: false,
            count: Some(count),
            places,
        }
    }

    fn place(path: &str, line: usize, status: PlaceStatus) -> CensusPlace {
        CensusPlace {
            path: path.into(),
            line,
            text: format!("code {path}:{line}"),
            checked: true,
            status,
        }
    }

    /// After a rescan: a count that can be too high is no "n of m", and a rule that stays split
    /// until a full inspection says why.
    #[test]
    fn a_rescan_states_no_old_count_as_todays() {
        let mut c = observed();
        c.counted_earlier = true;
        let line = engine_line(&c);
        assert!(
            line.starts_with("Observed in the earlier inspection: most places followed"),
            "{line}"
        );
        assert!(!line.contains(" of "), "{line}");

        let mut split = RuleConvention {
            options: vec![opt("a", "A", 4, vec![]), opt("b", "B", 1, vec![])],
            ..RuleConvention::default()
        };
        let line = engine_line(&split);
        assert!(line.ends_with("A full inspection decides."), "{line}");
        split.options[1].count = Some(3);
        assert!(engine_line(&split).ends_with("No option holds two thirds."));
        split.counted_earlier = true;
        assert!(engine_line(&split).contains("earlier inspection only"));
    }

    fn observed() -> RuleConvention {
        RuleConvention {
            repo: "r".into(),
            rule_id: "RULE-1".into(),
            default_option_id: Some("par".into()),
            judged_option_id: Some("par".into()),
            observed_option_id: Some("seq".into()),
            assessed_places: Some(5),
            places_recorded: true,
            options: vec![
                opt(
                    "par",
                    "Run in parallel",
                    1,
                    vec![place("a.ts", 1, PlaceStatus::FollowsRuleDefault)],
                ),
                opt(
                    "seq",
                    "Sequential",
                    4,
                    vec![place("b.ts", 2, PlaceStatus::Conforms)],
                ),
            ],
            standard: StandardState {
                option_id: Some("seq".into()),
                source: StandardSource::Observed,
                differs_from_default: Some("Run in parallel".into()),
                ..StandardState::default()
            },
            finder_rows: vec![FinderRowRef {
                path: "c.ts".into(),
                line: 9,
                note: "N+1 queries".into(),
                option_id: None,
                option_basis: OptionBasis::Unknown,
                status: PlaceStatus::NoStandard,
                ..FinderRowRef::default()
            }],
            ..RuleConvention::default()
        }
    }

    /// Test 22 (pure part): the places are listed by status, each with its path and line so the
    /// screen can open the viewer on it, and the finder's note is kept.
    #[test]
    fn the_places_are_listed_by_status_with_path_line_and_the_finders_note() {
        let v = convention_view(&observed());
        let titles: Vec<&str> = v.groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Follows the standard",
                "Follows the rule's default",
                "Reported by the finder"
            ]
        );
        assert_eq!(
            (
                v.groups[0].places[0].path.as_str(),
                v.groups[0].places[0].line
            ),
            ("b.ts", 2)
        );
        assert!(v.groups[2].places[0].note.contains("N+1 queries"));
        assert!(v.groups[2].places[0].note.contains("option not recorded"));
        assert_eq!(
            v.engine_line,
            "Observed: 4 of 5 places follow \"Sequential\""
        );
        assert_eq!(
            v.differs_line.as_deref(),
            Some("Differs from the rule's default: Run in parallel")
        );
    }

    /// Test 25: the origin never reads "AI recommended".
    #[test]
    fn the_origin_is_observed_set_by_you_or_a_labelled_proposal_never_ai_recommended() {
        let mut c = observed();
        assert_eq!(origin_label(&c), "observed in the code");
        c.standard.source = StandardSource::Reviewer;
        assert_eq!(origin_label(&c), "set by you");
        c.standard = StandardState {
            proposal: Some(Proposal {
                option_id: "par".into(),
                basis: ProposalBasis::RuleDefault,
            }),
            ..StandardState::default()
        };
        assert_eq!(origin_label(&c), "proposal: the rule's default");
        c.standard.proposal = Some(Proposal {
            option_id: "par".into(),
            basis: ProposalBasis::EarlierChoice,
        });
        assert_eq!(origin_label(&c), "proposal: your earlier choice");
        c.standard = StandardState {
            left_to_client: true,
            ..StandardState::default()
        };
        assert_eq!(origin_label(&c), "left to the client");
        for s in [
            origin_label(&c),
            engine_line(&c),
            convention_view(&c).engine_line,
        ] {
            assert!(!s.contains("AI recommended"), "{s}");
        }
    }

    /// Test 28: a report with no recorded places says so.
    #[test]
    fn an_old_report_says_the_places_were_not_recorded() {
        let mut c = observed();
        c.places_recorded = false;
        assert_eq!(
            convention_view(&c).not_recorded,
            Some("The places were not recorded for this scan.")
        );
        assert_eq!(convention_view(&observed()).not_recorded, None);
    }

    /// Tests 23 and 24 (the view side): "Accept: X" is the proposal or the observed convention, the
    /// other options follow, "No recommendation, leave it to the client" has its effect text, and
    /// a live ruling offers Withdraw.
    #[test]
    fn the_three_controls_and_withdraw() {
        let v = convention_view(&observed());
        assert_eq!(v.accept.as_ref().unwrap().label, "Accept: Sequential");
        assert_eq!(v.others.len(), 1);
        assert_eq!(v.others[0].option_id.as_deref(), Some("par"));
        assert_eq!(v.leave.label, "No recommendation, leave it to the client");
        assert_eq!(
            v.leave.effect,
            "The report lists the options and the places that follow each, with none suggested."
        );
        assert!(v.withdraw.is_none());
        let mut c = observed();
        c.standard.source = StandardSource::Reviewer;
        c.standard.ruling_id = Some("std-1".into());
        let v = convention_view(&c);
        assert!(v.accept.is_none(), "already set by the reviewer");
        assert_eq!(v.withdraw.as_deref(), Some("std-1"));
        // A split with a proposal offers it pre-selected.
        let mut split = observed();
        split.observed_option_id = None;
        split.standard = StandardState {
            proposal: Some(Proposal {
                option_id: "par".into(),
                basis: ProposalBasis::RuleDefault,
            }),
            ..StandardState::default()
        };
        let v = convention_view(&split);
        assert_eq!(v.accept.unwrap().label, "Accept: Run in parallel");
        assert!(v.engine_line.starts_with("Split: "), "{}", v.engine_line);
    }

    /// Review item 11: one word, singular and plural, in the engine line of a split.
    #[test]
    fn the_split_line_says_follows_for_one_place_and_follow_for_several() {
        let mut split = observed();
        split.observed_option_id = None;
        split.standard = StandardState::default();
        split.options[0].count = Some(1);
        split.options[1].count = Some(2);
        let line = engine_line(&split);
        assert!(
            line.contains("1 follows \"") && line.contains("2 follow \""),
            "{line}"
        );
    }

    /// A rule that only notes: every place stands under its own option, none under "Departs", and
    /// accepting an option promises no departures.
    #[test]
    fn a_note_only_rule_lists_its_places_by_option_and_promises_no_departures() {
        let mut c = observed();
        c.note_only = true;
        c.options[0].places[0].status = PlaceStatus::NoStandard;
        c.finder_rows.clear();
        let v = convention_view(&c);
        let titles: Vec<&str> = v.groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Follows \"Sequential\"", "Follows \"Run in parallel\""]
        );
        assert_eq!(v.others[0].effect, ACCEPT_EFFECT_NOTE_ONLY);
        assert!(!v.accept.unwrap().effect.contains("departures"));
    }

    /// Review item 14: a finder row at a place the scan also recorded is listed once.
    #[test]
    fn a_finder_row_at_a_recorded_place_is_listed_once() {
        let mut c = observed();
        c.options[1].places = vec![CensusPlace {
            path: "a.ts".into(),
            line: 5,
            text: "code".into(),
            checked: true,
            status: PlaceStatus::Conforms,
        }];
        c.finder_rows = vec![FinderRowRef {
            path: "a.ts".into(),
            line: 5,
            note: "problem".into(),
            option_id: Some(c.options[1].option_id.clone()),
            option_basis: OptionBasis::Listed,
            status: PlaceStatus::Conforms,
            ..FinderRowRef::default()
        }];
        let groups = place_groups(&c);
        let at_the_place = groups
            .iter()
            .flat_map(|g| g.places.iter())
            .filter(|p| (p.path.as_str(), p.line) == ("a.ts", 5))
            .count();
        assert_eq!(at_the_place, 1, "{groups:?}");
    }

    /// Review item 4: an untouched split reads "No choice yet"; a ruling reads as what it is.
    #[test]
    fn a_split_reads_no_choice_yet_until_a_ruling_is_made() {
        let mut split = observed();
        split.observed_option_id = None;
        split.standard = StandardState::default();
        assert_eq!(split_state(&split), SplitState::NoChoiceYet);
        assert_eq!(split_state(&split).text(), "No choice yet");
        assert!(!split_state(&split).is_decided());
        split.standard.left_to_client = true;
        assert_eq!(split_state(&split).text(), "Left to the client");
        split.standard = StandardState {
            option_id: Some("seq".into()),
            source: StandardSource::Reviewer,
            ..StandardState::default()
        };
        assert_eq!(split_state(&split).text(), "Accepted: Sequential");
        // An observed standard is not a ruling.
        split.standard.source = StandardSource::Observed;
        assert_eq!(split_state(&split), SplitState::NoChoiceYet);
    }
}
