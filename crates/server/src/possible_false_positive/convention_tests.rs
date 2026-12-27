//! The convention doubt reason is for a model-judged departure (#184, #983). A row a
//! deterministic checker wrote under a rule with options is one the checker is sure of:
//! `conventions::tag` counts it toward the departures and writes it as a `Deviation`, but it never
//! carries the reason. The convention engine's own departure rows (`CONVENTION_PLACE_CAPTURE`)
//! still do. Every row runs the real path: `conventions::resolve`, then `conventions::tag`.
//! Synthetic data only.

use camerata_api_types::audit::{
    CensusPlace, FindingKind, OptionCensus, PlaceStatus, RuleConvention, StandardSource,
    StandardState,
};
use camerata_api_types::decisions::{StandardChoice, StandardRuling};

use super::*;
use crate::conventions::CONVENTION_PLACE_CAPTURE;

const RULE: &str = "ARCH-PARALLEL-INDEPENDENT-1";
const REPO: &str = "acme/app";

fn option(id: &str, label: &str, count: usize, places: &[(&str, usize)]) -> OptionCensus {
    OptionCensus {
        option_id: id.into(),
        label: label.into(),
        violates: false,
        count: Some(count),
        places: places
            .iter()
            .map(|(p, l)| CensusPlace {
                path: (*p).into(),
                line: *l,
                text: format!("code at {p}:{l}"),
                checked: true,
                status: PlaceStatus::NoStandard,
            })
            .collect(),
    }
}

/// A rule with two options: "par" is the standard the reviewer accepted, and one recorded place
/// uses "seq".
fn convention() -> RuleConvention {
    RuleConvention {
        repo: REPO.into(),
        rule_id: RULE.into(),
        default_option_id: Some("par".into()),
        judged_option_id: Some("par".into()),
        observed_option_id: Some("par".into()),
        assessed_places: Some(5),
        places_recorded: true,
        options: vec![
            option("par", "Run in parallel", 4, &[("src/a.ts", 10)]),
            option("seq", "Sequential awaits", 1, &[("src/b.ts", 20)]),
        ],
        standard: StandardState {
            option_id: Some("par".into()),
            source: StandardSource::Observed,
            ..StandardState::default()
        },
        finder_rows: Vec::new(),
        note_only: false,
        wrong_way_severity: None,
    }
}

fn accept_par() -> StandardRuling {
    StandardRuling {
        id: "std-1".into(),
        repo: REPO.into(),
        rule_id: RULE.into(),
        choice: StandardChoice::Accept {
            option_id: "par".into(),
        },
        reason: String::new(),
        decided_by: "reviewer".into(),
        decided_at: "t".into(),
        run_id: "run".into(),
        engine_version: "1".into(),
        revoked_at: None,
    }
}

/// A row a deterministic checker wrote under the rule: no model capture, no confidence.
fn checker_row() -> Finding {
    let mut f = Finding {
        repo: REPO.into(),
        path: "src/c.ts".into(),
        line: 30,
        rule_id: RULE.into(),
        severity: "medium".into(),
        snippet: "await a(); await b();".into(),
        detail: "Two independent awaits run one after the other.".into(),
        kind: Some(FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.site_key = camerata_api_types::site_key::site_key(REPO, &f.path, RULE, &f.snippet, 0);
    f
}

/// The rows after the scan's path: resolve with the reviewer's ruling, then tag.
fn resolved_and_tagged() -> Vec<Finding> {
    let mut rows = vec![checker_row()];
    let mut conventions = vec![convention()];
    crate::conventions::resolve(&mut rows, &mut conventions, &[accept_par()]);
    crate::conventions::tag(&mut rows, &mut conventions);
    rows
}

fn has_convention_reason(f: &Finding) -> bool {
    reasons_of(f, false).contains(&FpReason::ConventionRuleAtMediumOrHigher)
}

#[test]
fn a_deterministic_row_under_a_rule_with_options_never_carries_the_convention_doubt() {
    let rows = resolved_and_tagged();
    let checker = rows
        .iter()
        .find(|f| f.path == "src/c.ts")
        .expect("the checker's row");
    // The engine counts it as a departure; that is not the reason's business.
    assert!(
        matches!(checker.kind, Some(FindingKind::Deviation(_))),
        "{:?}",
        checker.kind
    );
    assert!(
        !has_convention_reason(checker),
        "a deterministic checker's row carries the convention doubt: {:?}",
        reasons_of(checker, false)
    );
}

#[test]
fn an_engine_departure_row_still_carries_the_convention_doubt() {
    let rows = resolved_and_tagged();
    let mut engine = rows
        .iter()
        .find(|f| f.captures.contains_key(CONVENTION_PLACE_CAPTURE) && f.path == "src/b.ts")
        .expect("the engine's departure row")
        .clone();
    assert!(
        matches!(engine.kind, Some(FindingKind::Deviation(_))),
        "{:?}",
        engine.kind
    );
    // The engine writes it at low; at medium or higher the reason fires.
    engine.severity = "medium".into();
    assert!(
        has_convention_reason(&engine),
        "{:?}",
        reasons_of(&engine, false)
    );
}
