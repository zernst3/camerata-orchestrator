//! Places that the agent listed under a way that is always wrong and that the rule's own text calls
//! correct, as the agent says (`correct_here` in its answer). Such a place no longer counts for the
//! way, so the engine writes no finding there. Whenever something speaks against the statement, the
//! place is held for a person as if nothing had been said
//! (`docs/design/2026-12-29_places-under-an-always-wrong-way.md`).

use std::collections::HashSet;

use camerata_rules::Rule;

use super::super::checklist::{Effective, OptionCount, Place};
use super::super::reply::Problem;
use super::{cited_rules, PieceReport};
use crate::onboard::Finding;

/// Whether every listed place of a wrong way of `rule` stays, whatever the agent says of it: the rule is
/// about security, a text of its ways speaks of an attacker, or the engine's own row would start at
/// critical.
pub(super) fn keeps_every_place(rule: &Rule) -> bool {
    let speaks_of_an_attacker = |text: &str| text.to_lowercase().contains("attacker");
    rule.security
        || (rule.options.iter())
            .any(|o| speaks_of_an_attacker(&o.directive) || speaks_of_an_attacker(&o.why))
        || crate::rated_text::wrong_way_severity(rule).as_deref() == Some("critical")
}

/// The lines that the problems of an inspection cover, each with a rule that the problem is cited to.
#[derive(Default)]
struct Problems {
    covered: Vec<(String, String, usize, usize)>,
    cited: HashSet<String>,
}

impl Problems {
    /// `findings` and `problems` are in the same order.
    fn add(&mut self, findings: &[Finding], problems: &[Problem]) {
        for (f, p) in findings.iter().zip(problems) {
            for rule in cited_rules(f) {
                let (from, to) = crate::conventions::row_range(f);
                let main = (f.path.clone(), from, to);
                let written = (p.path.clone(), p.line, p.end_line.unwrap_or(p.line));
                let further = (p.places.iter())
                    .map(|x| (x.path.clone(), x.line, x.end_line.unwrap_or(x.line)));
                for (path, from, to) in [main, written].into_iter().chain(further) {
                    let path = path.trim_start_matches("./").to_string();
                    self.covered.push((rule.clone(), path, from, to));
                }
                self.cited.insert(rule);
            }
        }
    }

    fn cover(&self, rule: &str, place: &Place) -> bool {
        let path = place.path.trim_start_matches("./");
        (self.covered.iter()).any(|(r, p, from, to)| {
            r == rule && p == path && place.line.is_some_and(|l| (*from..=*to).contains(&l))
        })
    }
}

/// Whether the ways of the answer count for the conventions.
fn counts(state: &Effective) -> bool {
    matches!(state, Effective::Problems(_) | Effective::Clean(_))
}

/// Take the places that the rule's text calls correct out of the ways that are always wrong, and write
/// every such statement into the operator's list. Afterwards `correct_here` holds only the places that
/// were taken out.
pub(super) fn take_out_correct_places(
    reports: &mut [PieceReport],
    joints: (&[Finding], &[Problem]),
    corpus: &camerata_rules::RuleSet,
) {
    let mut problems = Problems::default();
    for r in reports.iter() {
        problems.add(&r.findings, &r.problems);
    }
    problems.add(joints.0, joints.1);

    let mut may_go: HashSet<(String, String)> = HashSet::new();
    for (rule, way) in named_ways(reports) {
        let Some(known) = corpus.get_by_id(&rule) else {
            continue;
        };
        let is_wrong = (known.options.iter()).any(|o| {
            o.id == way && crate::choice_rules::is_fault(known.id_str(), &o.id, o.violates)
        });
        if !is_wrong || keeps_every_place(known) {
            continue;
        }
        if !problems.cited.contains(&rule) || leaves_the_rank_of(&way, &rule, reports, &problems) {
            may_go.insert((rule, way));
        }
    }

    for r in reports.iter_mut() {
        let part = r.coverage.as_ref().map(|c| c.piece_key.clone());
        let part = part.unwrap_or_else(|| format!("part {}", r.index + 1));
        for a in &mut r.effective {
            let rule = a.rule.to_ascii_uppercase();
            for o in &mut a.options {
                let said = std::mem::take(&mut o.correct_here);
                if !counts(&a.state) || said.is_empty() {
                    continue;
                }
                o.correct_here = said.clone();
                let mut gone = taken_out(o, &rule, &problems);
                if !may_go.contains(&(rule.clone(), o.id.clone())) {
                    gone.clear();
                }
                for s in &said {
                    let line = s.place.line.unwrap_or(0);
                    let held = if gone.contains(&s.place) {
                        ""
                    } else {
                        " The place is still listed under that way."
                    };
                    r.not_a_problem_lines.push(format!(
                        "{part}: {} at {}:{line}, listed under \"{}\", is correct by the text of the rule: {}{held}",
                        a.rule, s.place.path, o.id, s.reason
                    ));
                }
                let listed = o.places.len();
                o.places.retain(|p| !gone.contains(p));
                o.count = o.count.saturating_sub(listed - o.places.len());
                o.correct_here.retain(|s| gone.contains(&s.place));
            }
        }
    }
}

/// Whether the wrong way `way` of `rule` stays in use without the places that are called correct, and
/// stays what the app does when it is that. What a problem at a place that no way lists is about is worked
/// out from both (`conventions::tag`, `conventions::option_of_row`): a fault, or only a difference in style,
/// whose severity is capped.
fn leaves_the_rank_of(way: &str, rule: &str, reports: &[PieceReport], problems: &Problems) -> bool {
    let (mut of_all, mut of_the_way, mut taken) = (0, 0, 0);
    let answers = (reports.iter().flat_map(|r| &r.effective))
        .filter(|a| counts(&a.state) && a.rule.eq_ignore_ascii_case(rule));
    for o in answers.flat_map(|a| &a.options) {
        of_all += o.count;
        if o.id == way {
            of_the_way += o.count;
            taken += taken_out(o, rule, problems).len();
        }
    }
    let stays = of_the_way.saturating_sub(taken);
    let is_what_the_app_does = |n: usize| super::super::checklist::is_convention(n, of_all);
    stays > 0 && (is_what_the_app_does(stays) || !is_what_the_app_does(of_the_way))
}

/// Each rule and way that a statement names, once.
fn named_ways(reports: &[PieceReport]) -> HashSet<(String, String)> {
    (reports.iter().flat_map(|r| &r.effective))
        .flat_map(|a| a.options.iter().map(move |o| (a, o)))
        .filter(|(_, o)| !o.correct_here.is_empty())
        .map(|(a, o)| (a.rule.to_ascii_uppercase(), o.id.clone()))
        .collect()
}

/// The listed places of `o` that the agent calls correct and that no problem cited to `rule` covers.
fn taken_out(o: &OptionCount, rule: &str, problems: &Problems) -> Vec<Place> {
    (o.correct_here.iter())
        .map(|s| &s.place)
        .filter(|p| o.places.contains(p) && !problems.cover(rule, p))
        .cloned()
        .collect()
}
