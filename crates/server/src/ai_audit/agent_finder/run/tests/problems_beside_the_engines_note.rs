//! The engine's own row about a departing place never takes in a problem that the finder wrote: a
//! ruling on the standard removes that row, and the problem would go with it.

use super::named_faults::{corpus_of, only_a_way, place, way, NAMES_A_FAULT, NAMES_NONE, RULE};
use super::*;
use crate::ai_audit::agent_finder::reply::FINDER_FIX_CAPTURE;
use crate::conventions::is_engine_departure;
use crate::onboard::Finding;
use camerata_api_types::audit::RuleConvention;
use camerata_api_types::decisions::{StandardChoice, StandardRuling};
use camerata_rules::severity_bounds::severity_rank;
use camerata_rules::{RuleKind, RuleSet};

const OTHER: &str = "SEC-TWO-1";
const KINDS: [RuleKind; 3] = [
    RuleKind::Decision,
    RuleKind::DecisionWithFloor,
    RuleKind::DefaultWithExceptions,
];

fn corpus_for(kind: RuleKind, text: &str) -> RuleSet {
    let mut set = RuleSet::default();
    for mut rule in corpus_of(text, None).iter().cloned() {
        if rule.id_str() == RULE {
            if kind == RuleKind::DecisionWithFloor {
                rule.options
                    .push(way("none", "Nobody makes requests.", true));
            }
            rule.kind = Some(kind);
        }
        set.push(rule);
    }
    set
}

/// The two ways and the lines each is seen at.
fn census(services: &[usize], components: &[usize]) -> Value {
    let way = |id: &str, lines: &[usize]| {
        let places: Vec<Value> = lines.iter().map(|&n| place(n)).collect();
        json!({"id": id, "count": lines.len(), "places": places})
    };
    json!([way("services", services), way("components", components)])
}

/// A problem on the lines `from` to `to`, quoted whole, with a title and a fix of its own.
fn told(n: u32, label: &str, severity: &str, (from, to): (usize, usize)) -> Value {
    let quote: Vec<String> = (from..=to)
        .map(|n| format!("fn item_{n}() {{ run({n}); }}"))
        .collect();
    let mut p = problem(n, "src/a.rs", from, severity, &quote.join("\n"));
    p["end_line"] = json!(to);
    p["label"] = json!(label);
    p["title"] = json!(title(n));
    p["fix"] = json!(format!("Do step {n}."));
    p
}

fn title(n: u32) -> String {
    format!("Fault number {n} of the orders page")
}

/// The rows of one review before the last merge of an inspection and after it, and the problems the
/// finder told, without those that only use another accepted way: these may go.
struct Reviewed {
    told: Vec<(u32, String)>,
    before: Vec<Finding>,
    after: Vec<Finding>,
    conventions: Vec<RuleConvention>,
}

async fn review(
    corpus: &RuleSet,
    seen: Value,
    problems: Vec<Value>,
    to_rule: &[u32],
    to_other: &[u32],
    chosen: Option<&str>,
) -> Reviewed {
    let answer = |rule: &str, cited: &[u32]| match cited {
        [] => answer_clean(rule, "src/a.rs", 1),
        _ => json!({"rule": rule, "answer": "problems", "problems": cited}),
    };
    let told = (problems.iter())
        .filter(|p| p["only_another_way"] != json!(true))
        .map(|p| {
            let n = p["n"].as_u64().unwrap() as u32;
            (n, p["severity"].as_str().unwrap().to_string())
        })
        .collect();
    let mut of_the_rule = answer(RULE, to_rule);
    of_the_rule["options"] = seen;
    let agent = ScriptedAgent::new(full_script(
        &[("src/a.rs", 6), ("src/b.rs", 4)],
        problems,
        vec![],
        vec![of_the_rule, answer(OTHER, to_other)],
    ));
    let mut opts = options();
    if let Some(way) = chosen {
        opts.chosen_options.insert(RULE.into(), way.into());
    }
    let rules = [
        AuditRule::new(RULE, "Requests stand in services."),
        AuditRule::new(OTHER, "Check the caller."),
    ];
    let r = run_with(&agent, &repo_files(), &rules, corpus, &opts).await;
    let after = crate::onboard::merged_as_in_an_inspection(r.0.clone(), &repo_files());
    Reviewed {
        told,
        before: r.0,
        after,
        conventions: r.5.conventions,
    }
}

/// The rows after a reviewer sets `way` as the standard.
fn ruled(r: &Reviewed, way: &str) -> Vec<Finding> {
    let ruling = StandardRuling {
        id: "r1".into(),
        repo: REPO.into(),
        rule_id: RULE.into(),
        choice: StandardChoice::Accept {
            option_id: way.into(),
        },
        reason: String::new(),
        decided_by: "a reviewer".into(),
        decided_at: "2026-01-02T03:04:05Z".into(),
        run_id: "run-1".into(),
        engine_version: "e1".into(),
        revoked_at: None,
    };
    let (mut rows, mut records) = (r.after.clone(), r.conventions.clone());
    crate::conventions::resolve(&mut rows, &mut records, &[ruling]);
    rows
}

/// Every problem that the finder told has one row with its own title and severity: after its own run,
/// after the last merge and when a reviewer then sets either way as the standard. The last merge
/// changes neither its rule nor its fix.
fn assert_all_kept(r: &Reviewed, at: &str) {
    let own = |rows: &[Finding], n: u32, when: &str| -> Finding {
        let title = title(n);
        let of_it = |f: &&Finding| f.detail.starts_with(&title) && !is_engine_departure(f);
        let rows: Vec<&Finding> = rows.iter().filter(of_it).collect();
        let [row] = rows.as_slice() else {
            panic!("{at}, {when}: {} rows of {title}", rows.len());
        };
        (*row).clone()
    };
    for (n, severity) in &r.told {
        let first = own(&r.before, *n, "after the finder's run");
        for (when, rows) in [
            ("after the finder's run", &r.before),
            ("after the merge", &r.after),
            ("services ruled", &ruled(r, "services")),
            ("components ruled", &ruled(r, "components")),
        ] {
            let row = own(rows, *n, when);
            assert!(
                severity_rank(&row.severity) >= severity_rank(severity),
                "{at}, {when}: problem {n} is {}",
                row.severity
            );
            let fix = |f: &Finding| f.captures.get(FINDER_FIX_CAPTURE).cloned();
            let is_as_before = row.rule_id == first.rule_id && fix(&row) == fix(&first);
            assert!(is_as_before, "{at}, {when}: problem {n}");
        }
    }
}

/// The first problem is cited to the rule alone, the second one to another rule too, so the engine
/// writes a row at the second one's place. The two rows stand on one line or on lines that touch.
#[tokio::test]
async fn a_problem_beside_the_engines_note_survives_a_ruling() {
    type Lines = (usize, usize);
    let inputs: [(Lines, Lines, &[usize], &[usize]); 5] = [
        ((3, 3), (2, 3), &[1, 4, 5], &[2, 4, 5]),
        ((4, 5), (3, 5), &[1, 3, 4, 6], &[1, 4, 5, 6]),
        ((3, 5), (4, 4), &[2, 5], &[1, 4, 5]),
        ((6, 6), (5, 6), &[1, 2, 4, 6], &[1, 3, 5]),
        // The line of the second one stands in no list.
        ((4, 5), (5, 5), &[1, 2, 3, 4], &[6]),
    ];
    let mut beside = 0;
    for kind in KINDS {
        for text in [NAMES_NONE, NAMES_A_FAULT] {
            let corpus = corpus_for(kind, text);
            for (first, second, services, components) in inputs {
                for label in [OTHER, "repeated request", RULE] {
                    let problems = vec![
                        told(1, label, "high", first),
                        told(2, OTHER, "medium", second),
                    ];
                    let seen = census(services, components);
                    let r = review(&corpus, seen, problems, &[1, 2], &[2], None).await;
                    assert_all_kept(&r, &format!("{kind:?}, {label}, {first:?}, {second:?}"));
                    let on_its_line = |f: &&Finding| is_engine_departure(f) && f.line == second.0;
                    beside += r.after.iter().filter(on_its_line).count();
                }
            }
        }
    }
    assert!(beside > 40, "the engine's row stands beside them: {beside}");
}

#[tokio::test]
async fn two_problems_at_a_departing_place_are_kept_under_every_kind_of_rule() {
    for kind in KINDS {
        let corpus = corpus_for(kind, NAMES_A_FAULT);
        for severity in ["critical", "high"] {
            for label in [RULE, "repeated request"] {
                for seen in [
                    census(&[1, 2, 3, 4, 5], &[6]),
                    census(&[1, 2, 4, 5, 6], &[3]),
                    census(&[1, 3, 4], &[2, 5, 6]),
                    census(&[1, 4, 6], &[2, 3, 5]),
                ] {
                    for chosen in [None, Some("services")] {
                        let at = format!("{kind:?}, {severity}, {label}, {seen}, {chosen:?}");
                        let r = review(
                            &corpus,
                            seen.clone(),
                            vec![
                                told(1, label, severity, (5, 6)),
                                told(2, OTHER, "medium", (6, 6)),
                            ],
                            &[1, 2],
                            &[2],
                            chosen,
                        )
                        .await;
                        assert_all_kept(&r, &at);
                    }
                }
            }
        }
    }
}

/// A small generator with a fixed start, so every run tests the same reviews.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }

    fn one_of<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

const REVIEWS: usize = 1_000;

/// One to three problems on up to three lines each, cited to one rule or to both, over any split of
/// the lines between the two ways, some lines in no list and some in both.
async fn random_review(dice: &mut Dice) -> (Reviewed, String) {
    let corpus = corpus_for(
        dice.one_of(&KINDS),
        dice.one_of(&[NAMES_NONE, NAMES_A_FAULT]),
    );
    let (mut services, mut components) = (vec![], vec![]);
    let mostly = dice.below(3);
    for line in 1..=6 {
        let to = match dice.below(6) {
            0 => 2,
            1 => 3,
            2 | 3 => mostly,
            n => n - 4,
        };
        if to == 0 || to == 3 {
            services.push(line);
        }
        if to == 1 || to == 3 {
            components.push(line);
        }
    }
    let (mut problems, mut to_rule, mut to_other) = (vec![], vec![], vec![]);
    for n in 1..=1 + dice.below(3) as u32 {
        let from = 1 + dice.below(6);
        let to = (from + dice.below(3)).min(6);
        let label = dice.one_of(&[RULE, OTHER, "repeated request", "long page"]);
        let severity = dice.one_of(&["critical", "high", "medium", "low"]);
        let mut p = told(n, label, severity, (from, to));
        if dice.below(5) == 0 {
            p = only_a_way(p);
        }
        problems.push(p);
        let cited = dice.below(4);
        if cited != 0 {
            to_rule.push(n);
        }
        if cited < 2 {
            to_other.push(n);
        }
    }
    let chosen = dice.one_of(&[None, None, Some("services"), Some("components")]);
    let seen = census(&services, &components);
    let at = format!("{problems:?} {to_rule:?} {to_other:?} {seen} {chosen:?}");
    let r = review(&corpus, seen, problems, &to_rule, &to_other, chosen).await;
    (r, at)
}

#[tokio::test]
async fn in_random_reviews_no_problem_goes_into_the_engines_row() {
    let mut dice = Dice(20_261_227);
    let mut beside = 0;
    for i in 0..REVIEWS {
        let (r, at) = random_review(&mut dice).await;
        assert_all_kept(&r, &format!("review {i}: {at}"));
        beside += usize::from(r.after.iter().any(is_engine_departure));
    }
    assert!(beside > REVIEWS / 10, "the engine writes rows: {beside}");
}
