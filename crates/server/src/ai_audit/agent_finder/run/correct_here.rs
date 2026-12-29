//! Places that the agent listed under a way that is always wrong and that are no fault, as the agent says
//! (`correct_here` in its answer): the rule's own text calls the place correct, or what the way's label
//! names is not there. Such a place no longer counts for the
//! way, so the engine writes no finding there. Whenever something speaks against the statement, the
//! place is held for a person as if nothing had been said
//! (`docs/design/2026-12-29_places-under-an-always-wrong-way.md`).

use std::collections::HashSet;

use camerata_rules::Rule;

use super::super::checklist::{CorrectHere, Effective, OptionCount, Place};
use super::super::reply::Problem;
use super::{cited_rules, PieceReport};
use crate::onboard::Finding;

/// Rules whose fault deletes data, takes money twice or lets somebody outside take the server down (decided
/// on December 29, 2026). Nothing in a rule file says so, and its words don't tell it either: many rules only
/// mention a deletion, a payment or a slow page. A rule whose lowest severity is high needs no entry
/// ([`keeps_every_place`]).
pub(super) const GREAT_HARM: &[&str] = &[
    // Data is deleted, overwritten or lost at the next start.
    "ARCH-DESTRUCTIVE-MIGRATION-1",
    "ARCH-INSTANCE-STATE-1",
    "IAC-TERRAFORM-DELETION-PROTECTION-1",
    "PROC-CI-MIGRATION-HYGIENE-1",
    // Money, credit or an order goes out or is taken twice.
    "ARCH-ATOMIC-UPDATE-1",
    "ARCH-CANCEL-ABANDONED-WORK-1",
    "ARCH-EXTERNAL-EFFECT-RECORDED-1",
    "ARCH-IDEMPOTENCY-KEYS-1",
    "ARCH-JOB-SAFE-RERUN-1",
    "ARCH-WEBHOOK-EVENT-DEDUP-1",
    "UI-DOUBLE-SUBMIT-1",
    // Requests from outside use up the memory, the connections or the only thread, or end the process.
    "ARCH-BOUNDED-LIST-READS-1",
    "ARCH-BOUNDED-WORK-1",
    "ARCH-DB-CONNECTION-REUSE-1",
    "ARCH-NO-BLOCKING-IN-ASYNC-1",
    "ARCH-REQUEST-LIMITS-1",
    "ARCH-RESOURCE-LIFECYCLE-1",
    "GO-GRPC-STREAMING-CLEANUP-1",
    "GO-WEB-HANDLER-TIMEOUTS-1",
    "JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1",
    "PYTHON-NO-BLOCKING-IO-ASYNC-1",
    "RUST-AXUM-TIMEOUT-LIMITS-1",
    "RUST-TOKIO-BOUNDED-CHANNELS-1",
];

/// Whether every listed place of a wrong way of `rule` stays, whatever the agent says of it: the rule is
/// about security, a text of its ways speaks of an attacker, the engine's own row would start at
/// critical, each fault of the rule is at least high, or it is in [`GREAT_HARM`].
pub(super) fn keeps_every_place(rule: &Rule) -> bool {
    let speaks_of_an_attacker = |text: &str| text.to_lowercase().contains("attacker");
    rule.security
        || (rule.options.iter())
            .any(|o| speaks_of_an_attacker(&o.directive) || speaks_of_an_attacker(&o.why))
        || crate::rated_text::wrong_way_severity(rule).as_deref() == Some("critical")
        || (rule.min_severity.as_deref())
            .is_some_and(|s| matches!(s.trim().to_lowercase().as_str(), "high" | "critical"))
        || (GREAT_HARM.iter()).any(|id| id.eq_ignore_ascii_case(rule.id_str()))
}

/// The fewest letters and digits of a quote that proves something, as for a part of a shortened quote of a
/// finding.
const MIN_LETTERS: usize = 8;

/// Whether what `said` names can be found: every proof that it gives holds, and there is at least one. The
/// quote stands at the place, as the quote of a finding has to, and the way is an accepted one of `rule`.
/// The reason alone is only the agent's word.
fn is_proven(said: &CorrectHere, rule: &Rule, files: &[(String, String)]) -> bool {
    let is_there = said.code.as_deref().map(|code| {
        let path = said.place.path.trim_start_matches("./");
        let file = files
            .iter()
            .find(|(p, _)| p.trim_start_matches("./") == path);
        let line = said.place.line.unwrap_or(0);
        code.chars().filter(|c| c.is_alphanumeric()).count() >= MIN_LETTERS
            && file.is_some_and(|(_, text)| {
                crate::onboard::evidence_check::snippet_near_line(text, code, line)
            })
    });
    let is_accepted = said.way.as_deref().map(|way| {
        (rule.options.iter()).any(|o| {
            o.id.eq_ignore_ascii_case(way)
                && !crate::choice_rules::is_fault(rule.id_str(), &o.id, o.violates)
        })
    });
    let mut proofs = is_there.into_iter().chain(is_accepted).peekable();
    proofs.peek().is_some() && proofs.all(|holds| holds)
}

/// The lines that the problems of an inspection cover, each with a rule that the problem is cited to.
#[derive(Default)]
struct Problems {
    covered: Vec<(String, String, usize, usize)>,
    cited: HashSet<String>,
}

impl Problems {
    /// `findings` and `problems` are in the same order. The line that the agent wrote can be off by a few, and
    /// the engine moves the problem to its quote later on. So the lines of the quote are covered, too.
    fn add(&mut self, findings: &[Finding], problems: &[Problem], files: &[(String, String)]) {
        let mut at_the_quote = findings.to_vec();
        crate::ai_audit::resolve_finding_lines(&mut at_the_quote, files);
        for ((f, quoted), p) in findings.iter().zip(&at_the_quote).zip(problems) {
            for rule in cited_rules(f) {
                let lines_of = |f: &Finding| {
                    let (from, to) = crate::conventions::row_range(f);
                    (f.path.clone(), from, to)
                };
                let written = (p.path.clone(), p.line, p.end_line.unwrap_or(p.line));
                let further = (p.places.iter())
                    .map(|x| (x.path.clone(), x.line, x.end_line.unwrap_or(x.line)));
                let own = [lines_of(f), lines_of(quoted), written];
                for (path, from, to) in own.into_iter().chain(further) {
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
pub(super) fn counts(state: &Effective) -> bool {
    matches!(state, Effective::Problems(_) | Effective::Clean(_))
}

/// Take the places that the agent calls correct out of the ways that are always wrong, and write
/// every such statement into the operator's list. Afterwards `correct_here` holds only places that were
/// taken out, as many as the way's count fell by. `files` are the files as the agent saw them.
pub(super) fn take_out_correct_places(
    reports: &mut [PieceReport],
    joints: (&[Finding], &[Problem]),
    files: &[(String, String)],
    corpus: &camerata_rules::RuleSet,
) {
    let mut problems = Problems::default();
    for r in reports.iter() {
        problems.add(&r.findings, &r.problems, files);
    }
    problems.add(joints.0, joints.1, files);

    set_aside_unproven(reports, files, corpus);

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
        let part = name_of(r);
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
                    let held = if gone.contains(&s.place) {
                        ""
                    } else {
                        " The place is still listed under that way."
                    };
                    r.not_a_problem_lines
                        .push(note(&part, &a.rule, &o.id, s, held));
                }
                let before = o.count;
                o.count = count_without(o, &gone);
                o.places.retain(|p| !gone.contains(p));
                o.correct_here.retain(|s| gone.contains(&s.place));
                // The total that the two thirds are taken of stays the same
                // (`checklist::combine_for_unit`).
                o.correct_here.truncate(before - o.count);
            }
        }
    }
}

/// Take out the statements that prove nothing ([`is_proven`]), and write each into the operator's list.
fn set_aside_unproven(
    reports: &mut [PieceReport],
    files: &[(String, String)],
    corpus: &camerata_rules::RuleSet,
) {
    for r in reports.iter_mut() {
        let part = name_of(r);
        for a in r.effective.iter_mut().filter(|a| counts(&a.state)) {
            let Some(known) = corpus.get_by_id(&a.rule.to_ascii_uppercase()) else {
                continue;
            };
            for o in &mut a.options {
                let said = std::mem::take(&mut o.correct_here);
                let holds = |s: &CorrectHere| is_proven(s, known, files);
                let (proven, unproven): (Vec<_>, Vec<_>) = said.into_iter().partition(holds);
                o.correct_here = proven;
                let held = " It names no code that stands there and no accepted way, so the place is still \
                            listed under that way.";
                let notes = unproven
                    .iter()
                    .map(|s| note(&part, &a.rule, &o.id, s, held));
                r.not_a_problem_lines.extend(notes);
            }
        }
    }
}

/// The name of a part in the operator's list.
fn name_of(r: &PieceReport) -> String {
    let key = r.coverage.as_ref().map(|c| c.piece_key.clone());
    key.unwrap_or_else(|| format!("part {}", r.index + 1))
}

/// The line on a statement in the operator's list. `held` says why the place stays, if it does.
fn note(part: &str, rule: &str, way: &str, said: &CorrectHere, held: &str) -> String {
    let (path, line) = (&said.place.path, said.place.line.unwrap_or(0));
    let reason = &said.reason;
    format!("{part}: {rule} at {path}:{line}, listed under \"{way}\", is no fault, as the agent says: {reason}{held}")
}

/// The count of `o` without the places `gone`. The agent can count fewer places than it lists. Then the
/// places that stay keep the count from falling below their number: at 0 the engine would pass over them.
fn count_without(o: &OptionCount, gone: &[Place]) -> usize {
    let stay = o.places.iter().filter(|p| !gone.contains(p)).count();
    let fewer = o.count.saturating_sub(o.places.len() - stay);
    fewer.max(stay.min(o.count))
}

/// Whether the wrong way `way` of `rule` stays in use without the places that are called correct, and
/// stays what the app does when it is that. What a problem at a place that no way lists is about is worked
/// out from both (`conventions::tag`, `conventions::option_of_row`): a fault, or only a difference in style,
/// whose severity is capped.
fn leaves_the_rank_of(way: &str, rule: &str, reports: &[PieceReport], problems: &Problems) -> bool {
    let (mut of_all, mut of_the_way, mut stays) = (0, 0, 0);
    let answers = (reports.iter().flat_map(|r| &r.effective))
        .filter(|a| counts(&a.state) && a.rule.eq_ignore_ascii_case(rule));
    for o in answers.flat_map(|a| &a.options) {
        of_all += o.count;
        if o.id == way {
            of_the_way += o.count;
            stays += count_without(o, &taken_out(o, rule, problems));
        }
    }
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
