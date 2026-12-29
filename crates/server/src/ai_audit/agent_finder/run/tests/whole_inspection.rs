//! What a full inspection makes of counted places, without an agent: the engine's steps of
//! `find_repo` after the reply, in the same order. For tests that compare something with it.

use std::collections::HashMap;

use camerata_api_types::audit::RuleConvention;
use camerata_rules::RuleSet;

use super::super::super::checklist::{Effective, EffectiveAnswer, OptionCount, Place};
use super::super::conventions::{
    conventions_from_answers, departure_and_held_rows, mixes_of_accepted_ways,
};
use crate::ai_audit::{no_convention_findings, RuleRecommendation};
use crate::conventions;
use crate::onboard::Finding;
use crate::scan_routing::AuditRule;

/// A place that the agent listed: the file, the line and the way it uses.
pub(crate) type Listed = (String, usize, String);

pub(crate) struct Inspected {
    pub records: Vec<RuleConvention>,
    pub rows: Vec<Finding>,
    pub recommendations: Vec<RuleRecommendation>,
}

/// The inspection of `files`, whose places of `rule` are `places`. `chosen` is the project's choice.
pub(crate) fn inspected(
    repo: &str,
    corpus: &RuleSet,
    rule: &str,
    chosen: Option<&str>,
    files: &[(String, String)],
    places: &[Listed],
) -> Inspected {
    let chosen: HashMap<String, String> = chosen
        .map(|id| (rule.to_string(), id.to_string()))
        .into_iter()
        .collect();
    let alternatives =
        crate::onboard::build_rule_alternatives(corpus, std::iter::once(rule), &chosen);
    let options = &alternatives[0].options;
    let counts = options.iter().map(|o| {
        let of_the_way = places.iter().filter(|(_, _, way)| *way == o.id);
        let places: Vec<Place> = of_the_way
            .map(|(path, line, _)| Place {
                path: path.clone(),
                line: Some(*line),
            })
            .collect();
        OptionCount {
            id: o.id.clone(),
            count: places.len(),
            places,
            correct_here: Vec::new(),
        }
    });
    let answer = EffectiveAnswer {
        rule: rule.to_string(),
        state: Effective::Clean(Vec::new()),
        options: counts.collect(),
    };
    let selected = [AuditRule::new(rule, "")];
    let answers = [vec![answer]];
    let conv = conventions_from_answers(repo, &alternatives, &answers, files, &selected, corpus);

    let (mut rows, held, _) = departure_and_held_rows(&conv.records, &[], corpus);
    rows.extend(held);
    crate::ai_audit::dedup_findings_keep_max_severity(&mut rows);
    rows = crate::ai_audit::apply_severity_ceiling_rules(
        crate::ai_audit::apply_severity_calibration_rules(rows),
    );
    let recs = conv.recommendations;
    let record = |rule: &str| conv.records.iter().find(|c| c.rule_id == rule);
    let for_the_app: Vec<Finding> = (conv.violates.into_iter())
        .filter_map(|f| match record(&f.rule_id) {
            Some(c) => conventions::row_for_the_app(f, c, &rows),
            None => Some(f),
        })
        .collect();
    rows.extend(for_the_app);
    for rec in recs.iter().filter(|r| !r.no_convention) {
        for f in rows.iter_mut().filter(|f| f.rule_id == rec.rule_id) {
            f.evaluated_option_id = Some(rec.recommended_option_id.clone());
        }
    }
    let mut records = conv.records;
    conventions::tag(&mut rows, &mut records);
    let mut observed =
        crate::ai_audit::conventions_observed_findings(repo, &rows, &recs, &alternatives);
    conventions::complete_observed_rows(&mut observed, &records);
    let mixes = mixes_of_accepted_ways(&records, &rows, corpus);
    observed.retain(|f| !mixes.iter().any(|m| m.rule_id == f.rule_id));
    rows.extend(observed);
    rows.extend(no_convention_findings(repo, &recs));
    rows.extend(no_convention_findings(repo, &mixes));
    Inspected {
        records,
        rows,
        recommendations: recs,
    }
}
