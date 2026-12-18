//! The escalation formula (design 4.4 and 4.8): the ranking is deterministic, interleaves nodes
//! within one reason rank, escalates the first `budget` and the D5 reasons past it, and keeps
//! everything else below the line, sorted.

use camerata_api_types::review::{EscalationBudget, EscalationReason, EscalationState};

use super::*;
use crate::inspections::backfill_site_keys;
use crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE;
use crate::onboard::Finding;

fn row(rule: &str, n: usize, severity: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: format!("src/{rule}/{n}.rs"),
        line: n + 1,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("snippet {rule} {n}"),
        detail: "detail".to_string(),
        ..Finding::default()
    }
}

fn esc(f: &Finding, reason: EscalationReason, rank: u32) -> NodeEscalation {
    NodeEscalation {
        key: f.site_key.clone(),
        reason,
        rank,
        why: format!("why {rank}"),
    }
}

/// A tree of three rules with `per_rule` rows each, and the rows. Severity is set per row by
/// `severity`.
fn tree_of(
    per_rule: usize,
    severity: impl Fn(&str, usize) -> &'static str,
) -> (ReviewTree, Vec<Finding>) {
    let mut rows: Vec<Finding> = Vec::new();
    for rule in [
        "SEC-NO-RAW-SQL-CONCAT-1",
        "SEC-NO-HARDCODED-SECRETS-1",
        "SEC-RLS-ENABLED-1",
    ] {
        for n in 0..per_rule {
            rows.push(row(rule, n, severity(rule, n)));
        }
    }
    backfill_site_keys(&mut rows);
    let tree = build_tree(&mut rows, &mut [], None, &ToolMap::builtin(), "run-1");
    (tree, rows)
}

fn rule_node_of<'a>(tree: &'a mut ReviewTree, f: &Finding) -> &'a mut TreeNode {
    let id = f.group_path[1].clone();
    tree.nodes.iter_mut().find(|n| n.id == id).unwrap()
}

fn settings(floor: usize) -> RankSettings {
    RankSettings {
        floor,
        ..RankSettings::default()
    }
}

#[test]
fn ranking_is_deterministic_for_the_same_candidates() {
    let (mut tree, rows) = tree_of(4, |_, _| "high");
    for (i, f) in rows.iter().enumerate() {
        let reason = EscalationReason::ALL[i % 4 + 4];
        let node = rule_node_of(&mut tree, f);
        node.escalations.push(esc(f, reason, (i % 3) as u32 + 1));
    }
    let first = rank_candidates(&tree.nodes, &rows, &settings(5));
    assert!(!first.candidates.is_empty());
    let mut shuffled_nodes = tree.nodes.clone();
    shuffled_nodes.reverse();
    for n in &mut shuffled_nodes {
        n.escalations.reverse();
    }
    let mut shuffled_rows = rows.clone();
    shuffled_rows.reverse();
    let second = rank_candidates(&shuffled_nodes, &shuffled_rows, &settings(5));
    assert_eq!(
        first, second,
        "node and row order do not change the ranking"
    );
    let ranks: Vec<u32> = first.candidates.iter().map(|c| c.global_rank).collect();
    assert_eq!(ranks, (1..=ranks.len() as u32).collect::<Vec<_>>());
}

#[test]
fn ranking_interleaves_nodes_within_one_reason_rank() {
    // Three rules, four candidates each, all the same reason and severity: the list must go
    // rank 1 of every node, then rank 2 of every node, so one noisy rule cannot take the budget.
    let (mut tree, rows) = tree_of(4, |_, _| "high");
    for f in &rows {
        let rank = (f.line - 1) as u32 + 1; // 1..=4 within a rule
        let node = rule_node_of(&mut tree, f);
        node.escalations
            .push(esc(f, EscalationReason::OutlierInGroup, rank));
    }
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    assert_eq!(ranked.candidates.len(), 12);
    let stage2_ranks: Vec<u32> = ranked.candidates.iter().map(|c| c.stage2_rank).collect();
    assert_eq!(
        stage2_ranks,
        vec![1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4],
        "round-robin across the three nodes"
    );
    let first_round: std::collections::BTreeSet<&str> = ranked.candidates[..3]
        .iter()
        .map(|c| c.node_id.as_str())
        .collect();
    assert_eq!(
        first_round.len(),
        3,
        "the first round has one from each node"
    );
}

#[test]
fn a_higher_reason_rank_always_comes_before_a_lower_one_whatever_the_node() {
    let (mut tree, rows) = tree_of(2, |_, _| "high");
    let a = &rows[0];
    let b = &rows[2];
    let c = &rows[4];
    rule_node_of(&mut tree, c)
        .escalations
        .push(esc(c, EscalationReason::SecretExposure, 9));
    rule_node_of(&mut tree, a)
        .escalations
        .push(esc(a, EscalationReason::NeedsMoreCode, 1));
    rule_node_of(&mut tree, b)
        .escalations
        .push(esc(b, EscalationReason::ConflictingVerdicts, 1));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    let reasons: Vec<EscalationReason> = ranked.candidates.iter().map(|c| c.reason).collect();
    assert_eq!(
        reasons,
        vec![
            EscalationReason::SecretExposure,
            EscalationReason::ConflictingVerdicts,
            EscalationReason::NeedsMoreCode
        ]
    );
}

#[test]
fn over_budget_item_always_records_its_reason() {
    let (mut tree, rows) = tree_of(3, |_, n| if n == 0 { "critical" } else { "high" });
    // Nine candidates; a budget of 2. The critical secret exposure and the unverified one are
    // past the line but are escalated, and say why.
    for (i, f) in rows.iter().enumerate() {
        let reason = if f.line == 1 {
            EscalationReason::SecretExposure
        } else {
            EscalationReason::RuleMisfit
        };
        rule_node_of(&mut tree, f)
            .escalations
            .push(esc(f, reason, i as u32 + 1));
    }
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(2));
    assert_eq!(ranked.budget.budget, 2);
    let over: Vec<&EscalationCandidate> = ranked
        .candidates
        .iter()
        .filter(|c| c.escalated && c.over_budget_reason.is_some())
        .collect();
    assert_eq!(
        over.len(),
        1,
        "the third critical secret is over: {over:#?}"
    );
    assert_eq!(
        over[0].over_budget_reason,
        Some(EscalationReason::SecretExposure)
    );
    for c in &ranked.candidates {
        if c.escalated && c.global_rank > 2 {
            assert!(
                c.over_budget_reason.is_some(),
                "{c:?} is past the budget and escalated, so it records why"
            );
        }
        if !c.escalated {
            assert!(c.over_budget_reason.is_none());
        }
    }
    assert_eq!(ranked.budget.over_budget, 1);
    assert_eq!(ranked.budget.escalated, 3);
}

#[test]
fn candidates_below_the_line_are_kept_and_ordered() {
    let (mut tree, rows) = tree_of(3, |_, _| "high");
    for (i, f) in rows.iter().enumerate() {
        rule_node_of(&mut tree, f).escalations.push(esc(
            f,
            EscalationReason::RuleMisfit,
            i as u32 + 1,
        ));
    }
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(4));
    assert_eq!(ranked.candidates.len(), 9, "none is dropped");
    assert_eq!(ranked.budget.candidates, 9);
    let escalated: Vec<bool> = ranked.candidates.iter().map(|c| c.escalated).collect();
    assert_eq!(
        escalated,
        [vec![true; 4], vec![false; 5]].concat(),
        "the first four are above the line and the rest follow in order"
    );
    let below: Vec<u32> = ranked
        .candidates
        .iter()
        .filter(|c| !c.escalated)
        .map(|c| c.global_rank)
        .collect();
    assert_eq!(below, vec![5, 6, 7, 8, 9]);
}

#[test]
fn unverified_evidence_is_always_a_candidate_and_always_escalated() {
    let (mut tree, mut rows) = tree_of(2, |_, _| "low");
    rows[3].captures.insert(
        EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "the quoted code is not in the file".to_string(),
    );
    // The group reviewer cited three other sites and said nothing about the unverified one.
    for i in [0usize, 1, 2] {
        let f = rows[i].clone();
        rule_node_of(&mut tree, &f).escalations.push(esc(
            &f,
            EscalationReason::RuleMisfit,
            i as u32 + 1,
        ));
    }
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(1));
    let unverified = ranked
        .candidates
        .iter()
        .find(|c| c.key == rows[3].site_key)
        .expect("the unverified row is a candidate the engine added");
    assert_eq!(unverified.reason, EscalationReason::EvidenceUnverified);
    assert!(unverified.escalated, "{unverified:?}");
    assert_eq!(
        unverified.over_budget_reason,
        Some(EscalationReason::EvidenceUnverified)
    );
}

#[test]
fn an_escalation_for_a_site_that_is_not_in_the_report_is_ignored() {
    let (mut tree, rows) = tree_of(1, |_, _| "high");
    let ghost = NodeEscalation {
        key: "no such site".to_string(),
        reason: EscalationReason::DataLoss,
        rank: 1,
        why: "x".to_string(),
    };
    tree.nodes
        .iter_mut()
        .find(|n| n.level == NodeLevel::Rule)
        .unwrap()
        .escalations
        .push(ghost);
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(5));
    assert!(ranked.candidates.is_empty());
}

#[test]
fn changing_the_rate_after_a_run_re_marks_without_a_model_call() {
    let (mut tree, mut rows) = tree_of(3, |_, _| "high");
    for (i, f) in rows.clone().iter().enumerate() {
        rule_node_of(&mut tree, f).escalations.push(esc(
            f,
            EscalationReason::OutlierInGroup,
            i as u32 + 1,
        ));
    }
    let ranked = rank_candidates(
        &tree.nodes,
        &rows,
        &RankSettings {
            counted_lines: 2_000,
            ..settings(3)
        },
    );
    tree.budget = ranked.budget;
    tree.candidates = ranked.candidates;
    tree.sync_rows(&mut rows);
    assert_eq!(tree.budget.budget, 3);
    assert_eq!(
        rows.iter()
            .filter(|f| f.review.escalation_state == EscalationState::Escalated)
            .count(),
        3
    );

    // The architect lowers the line to 1 per 1,000 lines with a floor of 1 and then raises it:
    // no model is involved, only the stored candidates.
    tree.re_mark(
        &RankSettings {
            floor: 1,
            counted_lines: 4_000,
            ..RankSettings::default()
        },
        &mut rows,
    );
    assert_eq!(
        tree.budget.budget, 4,
        "ceil(4000 / 1000 * 1.0) beats the floor"
    );
    assert_eq!(tree.budget.escalated, 4);
    assert_eq!(
        rows.iter()
            .filter(|f| f.review.escalation_state == EscalationState::Escalated)
            .count(),
        4
    );
    assert_eq!(
        rows.iter()
            .filter(|f| f.review.escalation_state == EscalationState::BelowTheLine)
            .count(),
        5
    );
    tree.re_mark(
        &RankSettings {
            rate_per_kloc: 0.0,
            floor: 2,
            counted_lines: 4_000,
            ..RankSettings::default()
        },
        &mut rows,
    );
    assert_eq!(tree.budget.budget, 2);
    assert_eq!(tree.budget.escalated, 2);
    let want = EscalationBudget::compute(0.0, 2, 4_000).budget;
    assert_eq!(tree.budget.budget, want);
    assert_eq!(
        tree.candidates.len(),
        9,
        "re-marking never drops a candidate"
    );
}

#[test]
fn the_projects_over_budget_reason_set_decides_what_goes_past_the_line() {
    // One critical unauthenticated reach and one critical secret exposure, both past a budget of
    // zero. The project allows only secret exposure past the line.
    let (mut tree, mut rows) = tree_of(2, |_, _| "critical");
    let reach = rows[0].clone();
    let secret = rows[2].clone();
    rule_node_of(&mut tree, &reach).escalations.push(esc(
        &reach,
        EscalationReason::UnauthenticatedReach,
        1,
    ));
    rule_node_of(&mut tree, &secret).escalations.push(esc(
        &secret,
        EscalationReason::SecretExposure,
        1,
    ));
    let only_secrets = RankSettings {
        over_budget_reasons: vec![EscalationReason::SecretExposure],
        ..settings(0)
    };
    let ranked = rank_candidates(&tree.nodes, &rows, &only_secrets);
    let of = |key: &str| ranked.candidates.iter().find(|c| c.key == key).unwrap();
    assert!(of(&secret.site_key).escalated);
    assert_eq!(
        of(&secret.site_key).over_budget_reason,
        Some(EscalationReason::SecretExposure)
    );
    assert!(
        !of(&reach.site_key).escalated,
        "unauthenticated reach is not in this project's set"
    );
    assert_eq!(of(&reach.site_key).over_budget_reason, None);
    assert_eq!(ranked.budget.escalated, 1);
    assert_eq!(ranked.budget.over_budget, 1);
    // The same holds when the line is moved again over the stored candidates.
    tree.budget = ranked.budget;
    tree.candidates = ranked.candidates;
    tree.re_mark(&only_secrets, &mut rows);
    let state = |key: &str| {
        rows.iter()
            .find(|f| f.site_key == key)
            .unwrap()
            .review
            .escalation_state
    };
    assert_eq!(state(&secret.site_key), EscalationState::Escalated);
    assert_eq!(state(&reach.site_key), EscalationState::BelowTheLine);
}

#[test]
fn an_empty_over_budget_set_lets_only_unverified_evidence_past_the_budget() {
    let (mut tree, mut rows) = tree_of(2, |_, _| "critical");
    rows[4].captures.insert(
        EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "not found".to_string(),
    );
    let reach = rows[0].clone();
    let secret = rows[2].clone();
    rule_node_of(&mut tree, &reach).escalations.push(esc(
        &reach,
        EscalationReason::UnauthenticatedReach,
        1,
    ));
    rule_node_of(&mut tree, &secret).escalations.push(esc(
        &secret,
        EscalationReason::SecretExposure,
        1,
    ));
    let none_allowed = RankSettings {
        over_budget_reasons: Vec::new(),
        ..settings(0)
    };
    let ranked = rank_candidates(&tree.nodes, &rows, &none_allowed);
    assert_eq!(
        ranked.candidates.len(),
        3,
        "the unverified row is a candidate"
    );
    // The severe-reach reasons obey the stored set: none of them gets past the budget.
    assert!(
        ranked
            .candidates
            .iter()
            .filter(|c| c.reason != EscalationReason::EvidenceUnverified)
            .all(|c| !c.escalated && c.over_budget_reason.is_none()),
        "{:?}",
        ranked.candidates
    );
    // Unverified evidence always does, whatever a stored set says (the gate refuses the row
    // without a decision, and a project file from before the settings route refused an empty set
    // can still hold one).
    let unverified: Vec<_> = ranked
        .candidates
        .iter()
        .filter(|c| c.reason == EscalationReason::EvidenceUnverified)
        .collect();
    assert_eq!(unverified.len(), 1);
    assert!(unverified[0].escalated);
    assert_eq!(
        unverified[0].over_budget_reason,
        Some(EscalationReason::EvidenceUnverified)
    );
    assert_eq!(ranked.budget.escalated, 1);
    assert_eq!(ranked.budget.over_budget, 1);
}

// ---- R-1: a slot is a site, not a row ----------------------------------------------------

const RULE_A: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const RULE_B: &str = "SEC-NO-HARDCODED-SECRETS-1";
const RULE_C: &str = "SEC-RLS-ENABLED-1";

fn row_at(rule: &str, path: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("snippet {rule} {path}"),
        detail: "detail".to_string(),
        ..Finding::default()
    }
}

/// The tree and rows of `rows`, with every row keyed and placed.
fn tree_of_rows(mut rows: Vec<Finding>) -> (ReviewTree, Vec<Finding>) {
    backfill_site_keys(&mut rows);
    let tree = build_tree(&mut rows, &mut [], None, &ToolMap::builtin(), "run-1");
    (tree, rows)
}

fn row_of<'a>(rows: &'a [Finding], rule: &str, path: &str) -> &'a Finding {
    rows.iter()
        .find(|f| f.rule_id == rule && f.path == path)
        .unwrap_or_else(|| panic!("no row of {rule} at {path}"))
}

#[test]
fn rows_of_different_rules_at_one_site_take_one_slot() {
    // Lumen's shape: three sites each flagged by three rules (nine rows, nine slots under the
    // old arithmetic), and six more sites with one row each. A budget of six is three sites
    // plus three of the singles, not two sites.
    let mut rows = Vec::new();
    for s in 0..3 {
        for rule in [RULE_A, RULE_B, RULE_C] {
            rows.push(row_at(
                rule,
                &format!("app/api/site{s}/route.ts"),
                8,
                "high",
            ));
        }
    }
    for n in 0..6 {
        rows.push(row_at(RULE_A, &format!("src/solo{n}.rs"), 4, "high"));
    }
    let (mut tree, rows) = tree_of_rows(rows);
    for s in 0..3 {
        for (rule, node_rank) in [(RULE_A, s + 1), (RULE_B, s + 1), (RULE_C, s + 1)] {
            let f = row_of(&rows, rule, &format!("app/api/site{s}/route.ts")).clone();
            rule_node_of(&mut tree, &f).escalations.push(esc(
                &f,
                EscalationReason::UnauthenticatedReach,
                node_rank as u32,
            ));
        }
    }
    for n in 0..6 {
        let f = row_of(&rows, RULE_A, &format!("src/solo{n}.rs")).clone();
        rule_node_of(&mut tree, &f).escalations.push(esc(
            &f,
            EscalationReason::UnauthenticatedReach,
            n as u32 + 4,
        ));
    }
    // Unauthenticated reach out of the set: a high with it would go past the budget (#1133), and
    // the budget's own arithmetic is what this test is about.
    let ranked = rank_candidates(&tree.nodes, &rows, &held_settings(6));
    assert_eq!(ranked.candidates.len(), 15, "every row stays a candidate");
    let escalated_at = |path: &str| {
        ranked
            .candidates
            .iter()
            .filter(|c| {
                rows.iter()
                    .any(|f| f.site_key == c.key && f.path == path && c.escalated)
            })
            .count()
    };
    for s in 0..3 {
        assert_eq!(
            escalated_at(&format!("app/api/site{s}/route.ts")),
            3,
            "all three rows of site {s} share one slot and are escalated together"
        );
    }
    let solos_escalated = (0..6)
        .filter(|n| escalated_at(&format!("src/solo{n}.rs")) == 1)
        .count();
    assert_eq!(solos_escalated, 3, "the six freed slots go to other sites");
    assert_eq!(ranked.budget.budget, 6);
    assert_eq!(ranked.budget.escalated, 6, "the budget counts slots");
    assert_eq!(ranked.budget.over_budget, 0);
    assert_eq!(ranked.budget.candidates, 9, "nine sites in all");
}

#[test]
fn a_shared_site_takes_the_highest_severity_of_its_rows_and_shows_every_reason() {
    let rows = vec![
        row_at(RULE_A, "app/x.ts", 5, "low"),
        row_at(RULE_B, "app/x.ts", 5, "critical"),
        row_at(RULE_A, "app/y.ts", 9, "medium"),
    ];
    let (mut tree, rows) = tree_of_rows(rows);
    let a = row_of(&rows, RULE_A, "app/x.ts").clone();
    let b = row_of(&rows, RULE_B, "app/x.ts").clone();
    let y = row_of(&rows, RULE_A, "app/y.ts").clone();
    rule_node_of(&mut tree, &a).escalations.push(esc(
        &a,
        EscalationReason::UnauthenticatedReach,
        2,
    ));
    rule_node_of(&mut tree, &b)
        .escalations
        .push(esc(&b, EscalationReason::SecretExposure, 1));
    rule_node_of(&mut tree, &y)
        .escalations
        .push(esc(&y, EscalationReason::SecretExposure, 1));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(1));
    let of = |key: &str| ranked.candidates.iter().find(|c| c.key == key).unwrap();
    assert_eq!(
        of(&a.site_key).severity,
        "low",
        "each row keeps its own severity; the site is ordered by its highest"
    );
    assert_eq!(of(&b.site_key).severity, "critical");
    assert_eq!(
        of(&a.site_key).reason,
        EscalationReason::UnauthenticatedReach
    );
    assert_eq!(of(&b.site_key).reason, EscalationReason::SecretExposure);
    assert!(
        of(&a.site_key).escalated && of(&b.site_key).escalated,
        "the whole site is inside the one slot"
    );
    assert!(
        !of(&y.site_key).escalated,
        "the other site is past a budget of one"
    );
}

// ---- R-2: severity first, then reason rank, then the group reviewer's priority --------------

#[test]
fn a_medium_or_low_unauthenticated_reach_never_takes_a_slot_ahead_of_a_high_severe_row() {
    let mut rows = Vec::new();
    for n in 0..3 {
        rows.push(row_at(RULE_C, &format!("app/public{n}.ts"), 3, "medium"));
    }
    rows.push(row_at(RULE_C, "app/public3.ts", 3, "low"));
    rows.push(row_at(RULE_B, "lib/secret.ts", 4, "high"));
    rows.push(row_at(RULE_A, "lib/wipe.ts", 5, "high"));
    rows.push(row_at(RULE_A, "lib/tenant.ts", 6, "high"));
    let (mut tree, rows) = tree_of_rows(rows);
    for n in 0..4 {
        let f = row_of(&rows, RULE_C, &format!("app/public{n}.ts")).clone();
        rule_node_of(&mut tree, &f).escalations.push(esc(
            &f,
            EscalationReason::UnauthenticatedReach,
            n as u32 + 1,
        ));
    }
    for (rule, path, reason) in [
        (RULE_B, "lib/secret.ts", EscalationReason::SecretExposure),
        (RULE_A, "lib/wipe.ts", EscalationReason::DataLoss),
        (RULE_A, "lib/tenant.ts", EscalationReason::CrossTenant),
    ] {
        let f = row_of(&rows, rule, path).clone();
        rule_node_of(&mut tree, &f)
            .escalations
            .push(esc(&f, reason, 9));
    }
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(3));
    let path_of = |key: &str| {
        rows.iter()
            .find(|f| f.site_key == key)
            .unwrap()
            .path
            .clone()
    };
    let above: std::collections::BTreeSet<String> = ranked
        .candidates
        .iter()
        .filter(|c| c.escalated)
        .map(|c| path_of(&c.key))
        .collect();
    assert_eq!(
        above,
        ["lib/secret.ts", "lib/wipe.ts", "lib/tenant.ts"]
            .into_iter()
            .map(str::to_string)
            .collect(),
        "the three high severe rows fill the budget; the medium and low reach rows wait"
    );
    // Inside one severity the reason rank decides.
    let order: Vec<EscalationReason> = ranked.candidates.iter().take(3).map(|c| c.reason).collect();
    assert_eq!(
        order,
        vec![
            EscalationReason::SecretExposure,
            EscalationReason::DataLoss,
            EscalationReason::CrossTenant
        ]
    );
}

#[test]
fn severity_decides_before_reason_and_the_reviewers_priority_decides_last() {
    let rows = vec![
        row_at(RULE_A, "a.ts", 1, "high"),
        row_at(RULE_A, "b.ts", 1, "critical"),
        row_at(RULE_A, "c.ts", 1, "high"),
        row_at(RULE_A, "d.ts", 1, "high"),
    ];
    let (mut tree, rows) = tree_of_rows(rows);
    let put = |tree: &mut ReviewTree, path: &str, reason, rank| {
        let f = row_of(&rows, RULE_A, path).clone();
        rule_node_of(tree, &f)
            .escalations
            .push(esc(&f, reason, rank));
    };
    put(&mut tree, "a.ts", EscalationReason::UnauthenticatedReach, 1);
    put(&mut tree, "b.ts", EscalationReason::RuleMisfit, 4);
    put(&mut tree, "c.ts", EscalationReason::CrossTenant, 3);
    put(&mut tree, "d.ts", EscalationReason::CrossTenant, 2);
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    let paths: Vec<&str> = ranked
        .candidates
        .iter()
        .map(|c| {
            rows.iter()
                .find(|f| f.site_key == c.key)
                .unwrap()
                .path
                .as_str()
        })
        .collect();
    assert_eq!(
        paths,
        vec!["b.ts", "a.ts", "d.ts", "c.ts"],
        "critical first, then high by reason rank, then by the reviewer's own rank"
    );
}

// ---- R-3: authorization_bypass and injection join the severe set ---------------------------

#[test]
fn a_high_stored_xss_row_and_a_high_authorization_bypass_row_land_above_the_line() {
    let rows = vec![
        row_at(RULE_A, "components/CommentBody.tsx", 7, "high"),
        row_at(RULE_B, "app/instructor/actions.ts", 14, "high"),
        row_at(RULE_C, "lib/config.ts", 2, "medium"),
    ];
    let (mut tree, rows) = tree_of_rows(rows);
    for (rule, path, reason) in [
        (
            RULE_A,
            "components/CommentBody.tsx",
            EscalationReason::Injection,
        ),
        (
            RULE_B,
            "app/instructor/actions.ts",
            EscalationReason::AuthorizationBypass,
        ),
        (RULE_C, "lib/config.ts", EscalationReason::RuleMisfit),
    ] {
        let f = row_of(&rows, rule, path).clone();
        rule_node_of(&mut tree, &f)
            .escalations
            .push(esc(&f, reason, 1));
    }
    // A budget of zero: only the over-budget valve can put a row above the line.
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    assert_eq!(ranked.candidates.len(), 3, "every one is a candidate");
    let of = |path: &str| {
        ranked
            .candidates
            .iter()
            .find(|c| rows.iter().any(|f| f.site_key == c.key && f.path == path))
            .unwrap()
    };
    let xss = of("components/CommentBody.tsx");
    assert!(xss.escalated, "{xss:?}");
    assert_eq!(xss.over_budget_reason, Some(EscalationReason::Injection));
    let authz = of("app/instructor/actions.ts");
    assert!(authz.escalated, "{authz:?}");
    assert_eq!(
        authz.over_budget_reason,
        Some(EscalationReason::AuthorizationBypass)
    );
    assert!(!of("lib/config.ts").escalated, "a medium misfit waits");
}

#[test]
fn a_high_row_goes_over_budget_for_every_severe_reason_unauthenticated_reach_included() {
    let rows = vec![
        row_at(RULE_A, "a.sql", 1, "high"),
        row_at(RULE_A, "b.sql", 1, "high"),
        row_at(RULE_A, "c.sql", 1, "high"),
        row_at(RULE_A, "d.ts", 1, "high"),
    ];
    let (mut tree, rows) = tree_of_rows(rows);
    for (path, reason) in [
        ("a.sql", EscalationReason::SecretExposure),
        ("b.sql", EscalationReason::DataLoss),
        ("c.sql", EscalationReason::CrossTenant),
        ("d.ts", EscalationReason::UnauthenticatedReach),
    ] {
        let f = row_of(&rows, RULE_A, path).clone();
        rule_node_of(&mut tree, &f)
            .escalations
            .push(esc(&f, reason, 1));
    }
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    let escalated_reasons: Vec<EscalationReason> = ranked
        .candidates
        .iter()
        .filter(|c| c.escalated)
        .map(|c| c.reason)
        .collect();
    assert_eq!(
        escalated_reasons,
        vec![
            EscalationReason::UnauthenticatedReach,
            EscalationReason::SecretExposure,
            EscalationReason::DataLoss,
            EscalationReason::CrossTenant
        ],
        "#1133: a high goes past the budget the way a critical does, unauthenticated reach too"
    );
}

// ---- a convention rule's row never carries a security reason ------------------------------

#[test]
fn a_security_reason_on_a_convention_rules_row_is_read_as_a_rule_misfit_beside_a_security_row() {
    // The shape from lumen: the group reviewer gave a non-null-assertion row the secret
    // exposure of the hardcoded key at the same site, and at critical the row passed the
    // budget. The key is a row of its own rule at that site, so the style row is a misfit.
    let convention = "JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1";
    let rows = vec![
        row_at(convention, "scripts/backfill.ts", 5, "critical"),
        row_at(RULE_B, "scripts/backfill.ts", 5, "critical"),
    ];
    let (mut tree, rows) = tree_of_rows(rows);
    let style = row_of(&rows, convention, "scripts/backfill.ts").clone();
    let secret = row_of(&rows, RULE_B, "scripts/backfill.ts").clone();
    rule_node_of(&mut tree, &style).escalations.push(esc(
        &style,
        EscalationReason::SecretExposure,
        1,
    ));
    rule_node_of(&mut tree, &secret).escalations.push(esc(
        &secret,
        EscalationReason::SecretExposure,
        1,
    ));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    let of = |key: &str| ranked.candidates.iter().find(|c| c.key == key).unwrap();
    assert_eq!(
        of(&style.site_key).reason,
        EscalationReason::RuleMisfit,
        "a convention rule's row carries no security reason"
    );
    assert_eq!(
        of(&style.site_key).slot,
        of(&secret.site_key).slot,
        "the two rows share the site's one slot"
    );
    assert_eq!(
        of(&secret.site_key).reason,
        EscalationReason::SecretExposure,
        "the security rule's own row keeps it"
    );
    assert!(of(&secret.site_key).escalated);
}

/// The reviewer's security reason survives on a convention rule's row that is the only row at its
/// site: the security rule list is words, and nothing says a row of the defect's own rule exists.
#[test]
fn a_lone_convention_rule_row_keeps_the_reviewers_security_reason() {
    let convention = "ARCH-SERVER-COMPUTED-AMOUNT-1";
    let rows = vec![row_at(convention, "app/api/checkout/route.ts", 50, "high")];
    let (mut tree, rows) = tree_of_rows(rows);
    let only = rows[0].clone();
    rule_node_of(&mut tree, &only).escalations.push(esc(
        &only,
        EscalationReason::AuthorizationBypass,
        1,
    ));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    assert_eq!(ranked.candidates.len(), 1);
    let c = &ranked.candidates[0];
    assert_eq!(c.reason, EscalationReason::AuthorizationBypass);
    assert!(c.escalated, "a real flaw stays above the line: {c:?}");
    assert_eq!(
        c.over_budget_reason,
        Some(EscalationReason::AuthorizationBypass)
    );
}

// ---- R-4: the reviewer's higher severity orders a row; the row keeps its own ----------------

fn disagree_on_severity(f: &mut Finding, stage1: &str, mine: &str) {
    f.review
        .stage2_disagreement
        .push(camerata_api_types::review::Stage2Disagreement {
            field: camerata_api_types::review::DisagreementField::Severity,
            stage1: stage1.to_string(),
            mine: mine.to_string(),
            why: "the reviewer reads it higher".to_string(),
        });
}

/// Lumen's 0007_storage.sql:6 shape: stage 1 medium, the reviewer said high. Beside a medium row
/// of the same reason that the reviewer ranked first, it now goes first, and its own severity
/// is still medium.
#[test]
fn a_row_the_reviewer_rates_higher_is_ordered_by_that_and_keeps_its_own_severity() {
    let mut rows = vec![
        row_at(RULE_A, "supabase/migrations/0007_storage.sql", 6, "medium"),
        row_at(RULE_A, "app/other.ts", 3, "medium"),
    ];
    disagree_on_severity(&mut rows[0], "medium", "high");
    let (mut tree, rows) = tree_of_rows(rows);
    let storage = row_of(&rows, RULE_A, "supabase/migrations/0007_storage.sql").clone();
    let other = row_of(&rows, RULE_A, "app/other.ts").clone();
    rule_node_of(&mut tree, &storage).escalations.push(esc(
        &storage,
        EscalationReason::CrossTenant,
        2,
    ));
    rule_node_of(&mut tree, &other)
        .escalations
        .push(esc(&other, EscalationReason::CrossTenant, 1));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(1));
    let first = &ranked.candidates[0];
    assert_eq!(
        first.key, storage.site_key,
        "the reviewer's high goes first"
    );
    assert!(first.escalated);
    assert_eq!(first.severity, "medium", "the row keeps its own severity");
    assert_eq!(first.stage2_severity.as_deref(), Some("high"));
    assert!(!ranked.candidates[1].escalated);
    // And the stored candidates re-mark the same way: the reviewer's high is eligible to pass
    // the budget as cross-tenant access at high.
    let mut again = ranked.candidates.clone();
    let mut budget = ranked.budget;
    budget.floor = 0;
    camerata_api_types::review::re_mark(
        &mut again,
        &mut budget,
        &EscalationReason::default_over_budget_set(),
    );
    assert!(again[0].escalated, "{:?}", again[0]);
    assert_eq!(
        again[0].over_budget_reason,
        Some(EscalationReason::CrossTenant)
    );
    assert!(!again[1].escalated);
}

/// The reviewer's value for a convention rule's row cannot be critical: the same cap stage 1 has.
#[test]
fn the_reviewers_severity_for_a_convention_rules_row_is_capped_below_critical() {
    let convention = "ARCH-SERVER-COMPUTED-AMOUNT-1";
    let mut rows = vec![row_at(convention, "app/api/checkout/route.ts", 50, "low")];
    disagree_on_severity(&mut rows[0], "low", "critical");
    let (mut tree, rows) = tree_of_rows(rows);
    let only = rows[0].clone();
    rule_node_of(&mut tree, &only)
        .escalations
        .push(esc(&only, EscalationReason::RuleMisfit, 1));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    assert_eq!(
        ranked.candidates[0].stage2_severity.as_deref(),
        Some("high")
    );
    assert_eq!(ranked.candidates[0].severity, "low");
}

/// The candidate keeps its row's own severity, so a low row of a severe reason does not take
/// its site over budget on a sibling's high.
#[test]
fn a_low_row_does_not_borrow_its_siblings_severity_to_pass_the_budget() {
    let rows = vec![
        row_at(RULE_A, "supabase/functions/hook.ts", 46, "low"),
        row_at(RULE_B, "supabase/functions/hook.ts", 46, "high"),
    ];
    let (mut tree, rows) = tree_of_rows(rows);
    let low = row_of(&rows, RULE_A, "supabase/functions/hook.ts").clone();
    let high = row_of(&rows, RULE_B, "supabase/functions/hook.ts").clone();
    rule_node_of(&mut tree, &low)
        .escalations
        .push(esc(&low, EscalationReason::DataLoss, 1));
    rule_node_of(&mut tree, &high)
        .escalations
        .push(esc(&high, EscalationReason::RuleMisfit, 1));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(0));
    let of = |key: &str| ranked.candidates.iter().find(|c| c.key == key).unwrap();
    assert_eq!(of(&low.site_key).severity, "low");
    assert!(
        !of(&low.site_key).escalated,
        "a low data-loss row is not data loss at high: {:?}",
        ranked.candidates
    );
}

// ---- a rule minimum above both reviewers is a mechanical candidate (R-5) -----------------------

const RULE_FLOOR: &str = RULE_C;

/// A row of `RULE_FLOOR` shown at `shown`, whose stage 1 rated `rated` (`None`: a record saved
/// before the rating was kept) and answered `real`.
fn floored_row(path: &str, shown: &str, real: &str, rated: Option<&str>) -> Finding {
    let mut f = row_at(RULE_FLOOR, path, 8, shown);
    let mut record = serde_json::json!({"real": real, "reason": "a hardening gap"});
    if let Some(rated) = rated {
        record["severity"] = serde_json::Value::String(rated.to_string());
    }
    f.captures.insert(
        crate::ai_audit::STAGE1_CAPTURE.to_string(),
        record.to_string(),
    );
    f
}

/// `n` rows of another rule at `shown`; [`nominate`] then has stage 2 name them.
fn nominated(rows: &mut Vec<Finding>, tag: &str, n: usize, shown: &str) {
    for i in 0..n {
        rows.push(row_at(RULE_A, &format!("src/{tag}{i}.rs"), 4, shown));
    }
}

fn nominate(
    tree: &mut ReviewTree,
    rows: &[Finding],
    tag: &str,
    n: usize,
    reason: EscalationReason,
) {
    for i in 0..n {
        let f = row_of(rows, RULE_A, &format!("src/{tag}{i}.rs")).clone();
        rule_node_of(tree, &f)
            .escalations
            .push(esc(&f, reason, i as u32 + 1));
    }
}

fn candidate_of<'a>(
    ranked: &'a Ranked,
    rows: &[Finding],
    path: &str,
) -> Option<&'a EscalationCandidate> {
    let key = &row_of(rows, RULE_FLOOR, path).site_key;
    ranked.candidates.iter().find(|c| &c.key == key)
}

#[test]
fn a_rule_minimum_over_both_reviewers_lands_above_the_line_against_mediums() {
    let mut rows = vec![floored_row(
        "supabase/0006.sql",
        "high",
        "yes",
        Some("medium"),
    )];
    nominated(&mut rows, "med", 3, "medium");
    let (mut tree, rows) = tree_of_rows(rows);
    nominate(&mut tree, &rows, "med", 3, EscalationReason::RuleMisfit);
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(2));
    let found = candidate_of(&ranked, &rows, "supabase/0006.sql");
    assert!(found.is_some(), "the floor row is a candidate");
    let c = found.unwrap();
    assert_eq!(c.reason, EscalationReason::ConflictingVerdicts);
    assert!(c.escalated, "above the line: {c:?}");
    assert_eq!(c.slot, 1, "a high site sorts before every medium one");
    assert_eq!(
        ranked.candidates.iter().filter(|c| c.escalated).count(),
        2,
        "the budget of two slots is the floor row and the first medium"
    );
}

#[test]
fn a_row_stage_1_called_not_real_is_not_a_mechanical_candidate() {
    let rows = vec![floored_row("a.sql", "high", "no", Some("medium"))];
    let (tree, rows) = tree_of_rows(rows);
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(5));
    assert!(candidate_of(&ranked, &rows, "a.sql").is_none());
    assert!(ranked.candidates.is_empty());
}

#[test]
fn a_row_shown_at_the_severity_stage_1_rated_is_not_a_mechanical_candidate() {
    let rows = vec![
        floored_row("a.sql", "high", "yes", Some("high")),
        floored_row("b.sql", "critical", "yes", Some("critical")),
        floored_row("c.sql", "medium", "yes", Some("low")),
    ];
    let (tree, rows) = tree_of_rows(rows);
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(5));
    assert!(
        ranked.candidates.is_empty(),
        "equal severity, and a raise to medium, are not candidates: {:?}",
        ranked.candidates
    );
}

#[test]
fn a_saved_run_without_stage_1_severity_yields_no_mechanical_candidate() {
    let rows = vec![floored_row("old.sql", "high", "yes", None)];
    let (tree, rows) = tree_of_rows(rows);
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(5));
    assert!(
        ranked.candidates.is_empty(),
        "no guess from a missing rating"
    );
}

#[test]
fn a_mechanical_candidate_never_goes_over_budget_or_displaces_a_reasoned_high() {
    let mut rows = vec![floored_row(
        "supabase/0006.sql",
        "high",
        "yes",
        Some("medium"),
    )];
    nominated(&mut rows, "hi", 2, "high");
    let (mut tree, rows) = tree_of_rows(rows);
    // The weakest reasons in the list: the mechanical row still sorts after them.
    nominate(&mut tree, &rows, "hi", 2, EscalationReason::NeedsMoreCode);
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(2));
    let found = candidate_of(&ranked, &rows, "supabase/0006.sql");
    assert!(found.is_some(), "the floor row is a candidate");
    let c = found.unwrap();
    assert!(!c.escalated, "the budget is full of reasoned highs: {c:?}");
    assert_eq!(c.over_budget_reason, None);
    assert_eq!(c.slot, 3);
    assert_eq!(ranked.budget.escalated, 2);
    assert_eq!(ranked.budget.over_budget, 0);
}

#[test]
fn a_site_stage_2_nominated_is_not_added_again() {
    let rows = vec![floored_row("a.sql", "high", "yes", Some("medium"))];
    let (mut tree, rows) = tree_of_rows(rows);
    let f = rows[0].clone();
    rule_node_of(&mut tree, &f)
        .escalations
        .push(esc(&f, EscalationReason::OutlierInGroup, 1));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(5));
    assert_eq!(ranked.candidates.len(), 1);
    assert_eq!(
        ranked.candidates[0].reason,
        EscalationReason::OutlierInGroup
    );
}

#[test]
fn a_rule_minimum_row_joins_its_nominated_site_without_moving_it() {
    let build = || {
        let mut rows = vec![row_at(RULE_A, "x.sql", 8, "medium")];
        let mut floor = floored_row("x.sql", "high", "yes", Some("medium"));
        floor.line = 8;
        rows.push(floor);
        nominated(&mut rows, "hi", 2, "high");
        let (mut tree, rows) = tree_of_rows(rows);
        let f = row_of(&rows, RULE_A, "x.sql").clone();
        rule_node_of(&mut tree, &f)
            .escalations
            .push(esc(&f, EscalationReason::OutlierInGroup, 1));
        nominate(&mut tree, &rows, "hi", 2, EscalationReason::NeedsMoreCode);
        (tree, rows)
    };
    let (tree, rows) = build();
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(2));
    let floor = candidate_of(&ranked, &rows, "x.sql");
    assert!(floor.is_some(), "the floor row is a candidate at its site");
    let floor = floor.unwrap();
    assert_eq!(floor.reason, EscalationReason::ConflictingVerdicts);
    let own = ranked
        .candidates
        .iter()
        .find(|c| c.key == row_of(&rows, RULE_A, "x.sql").site_key)
        .expect("the nominated row");
    assert_eq!(own.slot, floor.slot, "one slot for the site");
    assert_eq!(floor.slot, 3, "the site keeps its reasoned place");
    assert!(!floor.escalated && !own.escalated);
    assert_eq!(ranked.budget.escalated, 2);
    assert_eq!(ranked.budget.over_budget, 0);
    assert_eq!(
        camerata_api_types::review::count_slots(ranked.candidates.iter()).0,
        3
    );

    let ranked = rank_candidates(&tree.nodes, &rows, &settings(3));
    let at_site: Vec<_> = ranked
        .candidates
        .iter()
        .filter(|c| {
            rows.iter()
                .any(|f| f.site_key == c.key && f.path == "x.sql")
        })
        .collect();
    assert_eq!(at_site.len(), 2);
    assert!(at_site.iter().all(|c| c.escalated));
}

#[test]
fn an_upper_cased_stage_1_rating_is_read_as_its_lower_case() {
    let rows = vec![floored_row("a.sql", "high", "yes", Some("HIGH"))];
    let (tree, rows) = tree_of_rows(rows);
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(5));
    assert!(ranked.candidates.is_empty(), "HIGH is not below high");
}

// ---- a serious held row always rises; danger before doubt -----------------------------------

/// The default reasons that may exceed the budget, less unauthenticated reach: the held fixture's
/// tests mark the line with this set, so only the hold can lift a row with that reason past the
/// budget. (In the set, an open high row with it goes past the budget as a critical does, #1133.)
fn without_unauthenticated_reach() -> Vec<EscalationReason> {
    EscalationReason::default_over_budget_set()
        .into_iter()
        .filter(|r| *r != EscalationReason::UnauthenticatedReach)
        .collect()
}

/// [`settings`] with [`without_unauthenticated_reach`].
fn held_settings(floor: usize) -> RankSettings {
    RankSettings {
        over_budget_reasons: without_unauthenticated_reach(),
        ..settings(floor)
    }
}

/// Two critical secret exposures fill a budget of two. Behind them sit a held high row with
/// unauthenticated reach (a whole profile row selected and passed to a client component), the
/// same reason on a high row that is not held, and a held high row with a reason that is not a
/// security reason. Mark the line with [`held_settings`].
fn held_fixture() -> (ReviewTree, Vec<Finding>) {
    let (mut tree, mut rows) = tree_of(3, |_, n| if n == 0 { "critical" } else { "high" });
    rows[1].needs_review = true;
    rows[1].detail =
        "The whole profile row is selected and passed to a client component.".to_string();
    rows[7].confidence = Some("needs-review".to_string());
    let nominated = [
        (0, EscalationReason::SecretExposure, 1),
        (3, EscalationReason::SecretExposure, 1),
        (1, EscalationReason::UnauthenticatedReach, 2),
        (4, EscalationReason::UnauthenticatedReach, 2),
        (7, EscalationReason::OutlierInGroup, 3),
    ];
    for (i, reason, rank) in nominated {
        let f = rows[i].clone();
        rule_node_of(&mut tree, &f)
            .escalations
            .push(esc(&f, reason, rank));
    }
    tree.sync_rows(&mut rows);
    (tree, rows)
}

fn escalated_keys(candidates: &[EscalationCandidate]) -> Vec<&str> {
    let mut keys: Vec<&str> = candidates
        .iter()
        .filter(|c| c.escalated)
        .map(|c| c.key.as_str())
        .collect();
    keys.sort_unstable();
    keys
}

#[test]
fn a_held_high_row_with_a_security_reason_rises_past_a_full_budget() {
    let (tree, rows) = held_fixture();
    assert!(crate::report_export::row_carries_a_hold(
        &rows[1],
        Default::default()
    ));
    assert!(crate::report_export::row_carries_a_hold(
        &rows[7],
        Default::default()
    ));
    let ranked = rank_candidates(&tree.nodes, &rows, &held_settings(2));
    assert_eq!(ranked.budget.budget, 2);
    assert_eq!(
        ranked.candidates.len(),
        5,
        "every nomination is a candidate"
    );
    let held = ranked
        .candidates
        .iter()
        .find(|c| c.key == rows[1].site_key)
        .unwrap();
    assert!(held.held, "the row's hold is on the candidate");
    assert!(
        held.escalated,
        "the held high row with unauthenticated reach rises"
    );
    assert_eq!(
        held.over_budget_reason,
        Some(EscalationReason::UnauthenticatedReach)
    );
    let mut want = vec![
        rows[0].site_key.as_str(),
        rows[3].site_key.as_str(),
        rows[1].site_key.as_str(),
    ];
    want.sort_unstable();
    assert_eq!(
        escalated_keys(&ranked.candidates),
        want,
        "the open high row with the same reason and the held row with no security reason stay \
         below the line"
    );
    assert_eq!((ranked.budget.escalated, ranked.budget.over_budget), (3, 1));
}

#[test]
fn a_held_high_row_with_a_reason_that_is_not_a_security_reason_does_not_rise() {
    let (tree, rows) = held_fixture();
    let ranked = rank_candidates(&tree.nodes, &rows, &held_settings(2));
    let held = ranked
        .candidates
        .iter()
        .find(|c| c.key == rows[7].site_key)
        .unwrap();
    assert!(held.held);
    assert!(!held.escalated, "a held outlier waits below the line");
    assert_eq!(held.over_budget_reason, None);
}

#[test]
fn a_saved_run_from_an_earlier_build_loads_and_its_held_rows_rise_when_the_line_is_marked() {
    // A run saved before candidates carried the hold or the list: its stored candidates name
    // neither, and the line it saved left the held row below. Loading it marks the line again
    // (`re_mark_line`, the path every review screen and export reads through).
    let (mut tree, mut rows) = held_fixture();
    let ranked = rank_candidates(&tree.nodes, &rows, &held_settings(2));
    tree.budget = ranked.budget;
    tree.candidates = ranked.candidates;
    tree.budget.counted_lines = 0;
    tree.sync_rows(&mut rows);
    let mut report = crate::release_gate::test_scan_report();
    report.code_lines = 0;
    report.findings = rows;
    report.tree = Some(tree);
    let mut saved = serde_json::to_value(&report).expect("serialises");
    for c in saved["tree"]["candidates"]
        .as_array_mut()
        .expect("stored candidates")
    {
        let c = c.as_object_mut().expect("a candidate");
        c.remove("held");
        c.remove("lane");
        c.insert("escalated".to_string(), serde_json::Value::Bool(false));
        c.insert("over_budget_reason".to_string(), serde_json::Value::Null);
    }
    let old: crate::onboard::ScanReport =
        serde_json::from_value(saved).expect("a run from an earlier build still loads");
    let held_key = old.findings[1].site_key.clone();
    let before = (
        old.findings.len(),
        old.tree.as_ref().map(|t| t.candidates.len()),
    );
    assert!(
        old.tree
            .as_ref()
            .unwrap()
            .candidates
            .iter()
            .all(|c| !c.held),
        "the stored candidates say nothing about the hold"
    );
    let loaded = crate::report_export::re_mark_line(
        &old.seal(),
        &camerata_api_types::project::ReviewSettings {
            escalation_floor: 2,
            over_budget_reasons: without_unauthenticated_reach(),
            ..Default::default()
        },
        None,
    );
    let report = loaded.as_scan_report();
    assert_eq!(
        (
            report.findings.len(),
            report.tree.as_ref().map(|t| t.candidates.len())
        ),
        before,
        "nothing is dropped"
    );
    let held = report
        .findings
        .iter()
        .find(|f| f.site_key == held_key)
        .unwrap();
    assert_eq!(held.review.escalation_state, EscalationState::Escalated);
    assert_eq!(
        held.review.over_budget_reason,
        Some(EscalationReason::UnauthenticatedReach)
    );
    assert_eq!(report.tree.as_ref().unwrap().budget.escalated, 3);
}

#[test]
fn urgent_sites_fill_the_review_budget_before_sites_of_doubts_alone() {
    // A critical row escalated for conflicting verdicts ranks first (severity decides first), a
    // medium SQL row escalated for injection behind it. A budget of one goes to the danger.
    let (mut tree, rows) = tree_of(1, |rule, _| {
        if rule == "SEC-RLS-ENABLED-1" {
            "critical"
        } else {
            "medium"
        }
    });
    let doubt = rows[2].clone();
    let danger = rows[0].clone();
    rule_node_of(&mut tree, &doubt).escalations.push(esc(
        &doubt,
        EscalationReason::ConflictingVerdicts,
        1,
    ));
    rule_node_of(&mut tree, &danger)
        .escalations
        .push(esc(&danger, EscalationReason::Injection, 1));
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(1));
    assert_eq!(
        ranked.candidates[0].key, doubt.site_key,
        "the doubt still ranks first: the list order is unchanged"
    );
    assert_eq!(
        escalated_keys(&ranked.candidates),
        vec![danger.site_key.as_str()],
        "the budget's one slot goes to the danger"
    );
    assert_eq!(
        ranked.candidates[0].lane,
        camerata_api_types::review::EscalationLane::Doubt
    );
    assert_eq!(
        ranked.candidates.len(),
        2,
        "the doubt stays, below the line"
    );
}

// ---- the line reads every source of the report's held bucket ---------------------------------

/// The rules a run was audited with, for the holds that need them: a rule with no fix text, which
/// makes an action row of it a row missing a fix.
fn corpus_of(rule_ids: &[&str]) -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    for id in rule_ids {
        set.push(camerata_rules::bare_rule(id, "security"));
    }
    set
}

/// [`held_fixture`]'s shape with a different hold on the row at index 1: two critical secret
/// exposures fill a budget of two, and the row at index 1 and the row at index 4 both hold a high
/// row with unauthenticated reach. Nothing in either row is held by itself. Mark the line with
/// [`held_settings`], as for [`held_fixture`].
fn plain_fixture() -> (ReviewTree, Vec<Finding>) {
    let (mut tree, mut rows) = tree_of(3, |_, n| if n == 0 { "critical" } else { "high" });
    let nominated = [
        (0, EscalationReason::SecretExposure, 1),
        (3, EscalationReason::SecretExposure, 1),
        (1, EscalationReason::UnauthenticatedReach, 2),
        (4, EscalationReason::UnauthenticatedReach, 2),
    ];
    for (i, reason, rank) in nominated {
        let f = rows[i].clone();
        rule_node_of(&mut tree, &f)
            .escalations
            .push(esc(&f, reason, rank));
    }
    tree.sync_rows(&mut rows);
    (tree, rows)
}

fn rises(ranked: &Ranked, row: &Finding) -> bool {
    ranked
        .candidates
        .iter()
        .find(|c| c.key == row.site_key)
        .unwrap_or_else(|| panic!("no candidate for {}", row.site_key))
        .escalated
}

#[test]
fn an_uncited_ai_finding_at_high_with_a_security_reason_rises_past_a_full_budget() {
    // The report's held bucket holds an AI finding no rule grounds at medium or higher. Row 1 is
    // one (a confidence, no rule of the corpus); row 4 is the same row without the confidence.
    let (tree, mut rows) = plain_fixture();
    rows[1].confidence = Some("high".to_string());
    let corpus = corpus_of(&[]);
    let hold = crate::report_export::HoldContext {
        corpus: Some(&corpus),
        test_file_count: 0,
    };
    assert!(crate::report_export::row_carries_a_hold(&rows[1], hold));
    assert!(!crate::report_export::row_carries_a_hold(&rows[4], hold));
    let ranked = rank_candidates_with(&tree.nodes, &rows, &held_settings(2), hold);
    assert!(
        rises(&ranked, &rows[1]),
        "the uncited AI row at high with unauthenticated reach rises"
    );
    assert!(
        !rises(&ranked, &rows[4]),
        "the same row with a citation is not held and stays below the line"
    );
    let held = ranked
        .candidates
        .iter()
        .find(|c| c.key == rows[1].site_key)
        .unwrap();
    assert!(held.held);
    assert_eq!(
        held.over_budget_reason,
        Some(EscalationReason::UnauthenticatedReach)
    );
}

#[test]
fn an_action_row_missing_a_fix_at_high_with_a_security_reason_rises_past_a_full_budget() {
    // The held bucket also holds an action row with no fix of any kind. The corpus knows the SQL
    // rule (row 1) and gives it no fix; it does not know the secrets rule (row 4), whose row the
    // report cannot call missing a fix.
    let (tree, rows) = plain_fixture();
    let corpus = corpus_of(&["SEC-NO-RAW-SQL-CONCAT-1"]);
    let hold = crate::report_export::HoldContext {
        corpus: Some(&corpus),
        test_file_count: 0,
    };
    assert!(crate::report_export::row_carries_a_hold(&rows[1], hold));
    assert!(!crate::report_export::row_carries_a_hold(&rows[4], hold));
    let ranked = rank_candidates_with(&tree.nodes, &rows, &held_settings(2), hold);
    assert!(
        rises(&ranked, &rows[1]),
        "the action row missing a fix, at high with unauthenticated reach, rises"
    );
    assert!(!rises(&ranked, &rows[4]));
}

#[test]
fn a_low_uncited_ai_finding_is_not_a_hold_and_without_rules_only_a_hold_of_its_own_is_read() {
    let (_, mut rows) = plain_fixture();
    let corpus = corpus_of(&[]);
    let hold = crate::report_export::HoldContext {
        corpus: Some(&corpus),
        test_file_count: 0,
    };
    // The bucket sends an uncited AI finding at low or info to the informational appendix.
    rows[1].confidence = Some("high".to_string());
    rows[1].severity = "low".to_string();
    assert!(!crate::report_export::row_carries_a_hold(&rows[1], hold));
    // With no rules there is nothing to cite against: an uncited AI row at high is not read as
    // held, a row with a hold of its own still is.
    rows[2].confidence = Some("high".to_string());
    assert!(!crate::report_export::row_carries_a_hold(
        &rows[2],
        Default::default()
    ));
    rows[2].needs_review = true;
    assert!(crate::report_export::row_carries_a_hold(
        &rows[2],
        Default::default()
    ));
}

#[test]
fn the_line_marked_again_from_the_runs_rules_lifts_an_uncited_ai_row_and_without_them_does_not() {
    let (mut tree, mut rows) = plain_fixture();
    rows[1].confidence = Some("high".to_string());
    let ranked = rank_candidates(&tree.nodes, &rows, &held_settings(2));
    tree.budget = ranked.budget;
    tree.candidates = ranked.candidates;
    tree.budget.counted_lines = 0;
    tree.sync_rows(&mut rows);
    let mut report = crate::release_gate::test_scan_report();
    report.code_lines = 0;
    report.findings = rows;
    report.tree = Some(tree);
    let key = report.findings[1].site_key.clone();
    let settings = camerata_api_types::project::ReviewSettings {
        escalation_floor: 2,
        over_budget_reasons: without_unauthenticated_reach(),
        ..Default::default()
    };
    let state_of = |rules: Option<&camerata_rules::RuleSet>| {
        let loaded = crate::report_export::re_mark_line(&report.clone().seal(), &settings, rules);
        loaded
            .as_scan_report()
            .findings
            .iter()
            .find(|f| f.site_key == key)
            .unwrap()
            .review
            .escalation_state
    };
    let corpus = corpus_of(&[]);
    assert_eq!(state_of(Some(&corpus)), EscalationState::Escalated);
    assert_ne!(state_of(None), EscalationState::Escalated);
}

/// A report whose row at index 1 is held (`needs_review`) with the candidates of
/// [`plain_fixture`] marked once, and a ledger block recorded at scan time under the default set.
fn held_report_with_a_recorded_ledger() -> crate::onboard::ScanReport {
    let (mut tree, mut rows) = plain_fixture();
    rows[1].needs_review = true;
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(2));
    tree.budget = ranked.budget;
    tree.candidates = ranked.candidates;
    tree.budget.counted_lines = 0;
    tree.sync_rows(&mut rows);
    let mut report = crate::release_gate::test_scan_report();
    report.code_lines = 0;
    report.findings = rows;
    report.tree = Some(tree);
    report
        .ledger
        .record_escalation(crate::scan_ledger::EscalationBlock {
            over_budget_reasons: EscalationReason::default_over_budget_set()
                .iter()
                .map(|r| r.as_str().to_string())
                .collect(),
            over_budget_set_recorded: true,
            ..Default::default()
        });
    report
}

#[test]
fn the_ledger_counts_rows_held_over_budget_under_the_set_the_line_is_marked_with() {
    // The scan recorded the default set. The project's set is narrower now (data loss only), so
    // the line is marked with that set; the ledger's block is worked out under it too, and the
    // held row (high, unauthenticated reach) is counted as risen on its hold alone.
    let report = held_report_with_a_recorded_ledger();
    let narrowed = camerata_api_types::project::ReviewSettings {
        escalation_floor: 2,
        over_budget_reasons: vec![EscalationReason::DataLoss],
        ..Default::default()
    };
    let loaded = crate::report_export::re_mark_line(&report.seal(), &narrowed, None);
    let block = loaded
        .as_scan_report()
        .ledger
        .escalation()
        .cloned()
        .unwrap();
    assert_eq!(
        block.over_budget_reasons,
        vec!["data_loss".to_string()],
        "the ledger records the set the line was marked with"
    );
    let reviewed = crate::report_export::apply_overlay(&loaded, &[], &[], &[]);
    let derived = reviewed
        .report()
        .as_scan_report()
        .ledger
        .escalation()
        .cloned()
        .unwrap();
    assert_eq!(
        derived.over_budget_held,
        std::collections::BTreeMap::from([("unauthenticated_reach".to_string(), 1)])
    );
}

#[test]
fn an_empty_over_budget_set_is_recorded_as_empty_and_not_read_as_the_default() {
    // Nothing may pass the budget for its reason: a held critical secret exposure past the full
    // budget rises on its hold alone. Read as the default set it would pass for its reason and
    // be counted as nothing.
    let (mut tree, mut rows) = plain_fixture();
    rows[0].needs_review = true;
    let ranked = rank_candidates(&tree.nodes, &rows, &settings(1));
    tree.budget = ranked.budget;
    tree.candidates = ranked.candidates;
    tree.budget.counted_lines = 0;
    tree.sync_rows(&mut rows);
    let mut report = crate::release_gate::test_scan_report();
    report.code_lines = 0;
    report.findings = rows;
    report.tree = Some(tree);
    report
        .ledger
        .record_escalation(crate::scan_ledger::EscalationBlock::default());
    let none_allowed = camerata_api_types::project::ReviewSettings {
        escalation_floor: 1,
        over_budget_reasons: Vec::new(),
        ..Default::default()
    };
    let loaded = crate::report_export::re_mark_line(&report.seal(), &none_allowed, None);
    let reviewed = crate::report_export::apply_overlay(&loaded, &[], &[], &[]);
    let derived = reviewed
        .report()
        .as_scan_report()
        .ledger
        .escalation()
        .cloned()
        .unwrap();
    assert_eq!(
        derived.over_budget_held,
        std::collections::BTreeMap::from([("secret_exposure".to_string(), 1)])
    );
}
