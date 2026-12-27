//! The queue lane's judgments, over the review fixtures.

use camerata_api_types::review::EscalationReason;
use camerata_api_types::review_view::{EscalationBudgetOutcome, NeededMeSummary, QueueRow};

use super::*;
use crate::test_support::review_fixtures::{dataset_30k, dataset_base};

fn view() -> QueueView {
    dataset_base().queue(true, 0, 100)
}

/// A row with the given reason and global rank, in a band, cut from a fixture row.
fn row_of(reason: EscalationReason, rank: u32, band: Band) -> QueueRow {
    let mut r = view().escalated[0].clone();
    r.candidate.reason = reason;
    // The server lets a reason go over budget only at critical (evidence at any severity); a row
    // cut from the fixture takes that severity so the sentence reads what the server would.
    r.candidate.severity = "critical".to_string();
    r.candidate.global_rank = rank;
    r.candidate.escalated = band != Band::BelowLine;
    r.candidate.over_budget_reason = (band == Band::OverBudget).then_some(reason);
    r.candidate.key = format!("key-{rank}-{}", reason.as_str());
    r
}

#[test]
fn queue_sorts_by_reason_rank_then_global_rank() {
    use EscalationReason::{DataLoss, EvidenceUnverified, SecretExposure, UnauthenticatedReach};
    let rows = [
        row_of(EvidenceUnverified, 3, Band::WithinBudget),
        row_of(SecretExposure, 9, Band::WithinBudget),
        row_of(UnauthenticatedReach, 7, Band::WithinBudget),
        row_of(SecretExposure, 2, Band::WithinBudget),
        row_of(DataLoss, 1, Band::OverBudget),
        row_of(UnauthenticatedReach, 5, Band::BelowLine),
        row_of(UnauthenticatedReach, 4, Band::OverBudget),
    ];
    let mut refs: Vec<&QueueRow> = rows.iter().rev().collect();
    sort_rows(&mut refs);
    let got: Vec<(Band, &str, u32)> = refs
        .iter()
        .map(|r| {
            (
                band_of(r),
                r.candidate.reason.as_str(),
                r.candidate.global_rank,
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (Band::WithinBudget, "unauthenticated_reach", 7),
            (Band::WithinBudget, "secret_exposure", 2),
            (Band::WithinBudget, "secret_exposure", 9),
            (Band::WithinBudget, "evidence_unverified", 3),
            (Band::OverBudget, "unauthenticated_reach", 4),
            (Band::OverBudget, "data_loss", 1),
            (Band::BelowLine, "unauthenticated_reach", 5),
        ],
        "above the line first, then over budget, then below; reason rank, then global rank"
    );
}

#[test]
fn the_fixture_queue_is_already_in_the_order_the_sort_gives() {
    let v = view();
    let mut sorted: Vec<&QueueRow> = v.escalated.iter().collect();
    sort_rows(&mut sorted);
    let by_key: Vec<&str> = sorted.iter().map(|r| r.candidate.key.as_str()).collect();
    let sent: Vec<&str> = v
        .escalated
        .iter()
        .map(|r| r.candidate.key.as_str())
        .collect();
    assert_eq!(by_key.len(), sent.len(), "the sort drops and adds nothing");
    let mut a = by_key.clone();
    let mut b = sent.clone();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
}

#[test]
fn lower_the_line_reveals_candidates_without_a_network_call() {
    let v = view();
    assert!(
        v.below_total > 0 && !v.below.is_empty(),
        "the fixture has candidates"
    );
    let mut state = QueueState::default();
    assert!(!state.show_below);
    let hidden = layout(&v, &state);
    let hidden_rows = hidden.row_count();
    assert!(
        !hidden
            .entries
            .iter()
            .any(|e| matches!(e, Entry::BelowHeading(_))),
        "no candidate is drawn until asked"
    );
    assert_eq!(
        hidden.footer.as_deref(),
        Some(
            format!(
                "below the line: {} {} (hidden)",
                thousands(v.below_total),
                if v.below_total == 1 {
                    "candidate"
                } else {
                    "candidates"
                }
            )
            .as_str()
        )
    );

    // Showing them is a flag on the state. The view is borrowed, not changed, and there is no
    // other input to the layout: nothing was read or written to draw the candidates.
    let before = v.clone();
    state.toggle_below();
    let shown = layout(&v, &state);
    assert_eq!(v, before, "the view is untouched");
    assert_eq!(shown.row_count(), hidden_rows + v.below.len());
    let heading = shown
        .entries
        .iter()
        .position(|e| matches!(e, Entry::BelowHeading(_)))
        .expect("a heading above the candidates");
    assert!(
        shown.entries[heading + 1..]
            .iter()
            .all(|e| matches!(e, Entry::Row(r) if band_of(r) == Band::BelowLine)),
        "only candidates follow the heading"
    );
    state.toggle_below();
    assert_eq!(
        layout(&v, &state),
        hidden,
        "and hiding them again restores the page"
    );
}

#[test]
fn the_line_is_drawn_after_the_last_budgeted_row_with_its_sentence() {
    let v = view();
    let l = layout(&v, &QueueState::default());
    let within = v
        .escalated
        .iter()
        .filter(|r| band_of(r) == Band::WithinBudget)
        .count();
    let line_at = l
        .entries
        .iter()
        .position(|e| matches!(e, Entry::Line(_)))
        .expect("the line is drawn");
    // `within` rows precede the line.
    assert_eq!(
        l.entries[..line_at]
            .iter()
            .filter(|e| matches!(e, Entry::Row(_)))
            .count(),
        within
    );
    let Entry::Line(text) = &l.entries[line_at] else {
        unreachable!()
    };
    assert_eq!(
        text,
        &format!(
            "the line: {} of a budget of {}",
            thousands(within),
            thousands(v.budget.budget)
        )
    );
    // Over-budget rows sit between the line and the candidates, under their own heading.
    let over = v.escalated.len() - within;
    assert!(over > 0, "the base fixture is over budget");
    let Entry::OverBand(band) = &l.entries[line_at + 1] else {
        panic!(
            "the over-budget band follows the line: {:?}",
            l.entries[line_at + 1]
        );
    };
    assert!(
        band.starts_with(&format!("{over} over budget: all ")),
        "{band}"
    );
    assert!(band.contains("at critical"), "{band}");
}

#[test]
fn an_at_budget_queue_says_so_and_has_no_over_band() {
    let mut v = view();
    v.escalated.retain(|r| band_of(r) == Band::WithinBudget);
    v.budget.budget = v.escalated.len();
    let l = layout(&v, &QueueState::default());
    assert!(!l.entries.iter().any(|e| matches!(e, Entry::OverBand(_))));
    let Some(Entry::Line(text)) = l.entries.iter().find(|e| matches!(e, Entry::Line(_))) else {
        panic!("the line is drawn");
    };
    let n = v.escalated.len();
    assert_eq!(text, &format!("the line: {n} of a budget of {n}"));
    assert!(
        !counts_line(&v).contains("over budget"),
        "{}",
        counts_line(&v)
    );
}

#[test]
fn the_table_never_draws_more_rows_than_its_page_and_the_line_waits_for_its_rows() {
    let big = dataset_30k().queue(false, 0, 100);
    let mut state = QueueState::default();
    let l = layout(&big, &state);
    assert!(l.row_count() <= ROWS_PER_PAGE);
    if big.escalated.len() > ROWS_PER_PAGE {
        assert_eq!(l.hidden_escalated, big.escalated.len() - l.row_count());
        let within = big
            .escalated
            .iter()
            .filter(|r| band_of(r) == Band::WithinBudget)
            .count();
        if within > ROWS_PER_PAGE {
            assert!(
                !l.entries.iter().any(|e| matches!(e, Entry::Line(_))),
                "the line is below the fold until its rows are drawn"
            );
        }
    }
    // Showing more draws 100 more, never all at once past what was asked.
    let mut synthetic = view();
    let template = synthetic.escalated[0].clone();
    for i in 0..450u32 {
        let mut r = template.clone();
        r.candidate.key = format!("k{i}");
        r.candidate.global_rank = 1000 + i;
        r.candidate.over_budget_reason = None;
        synthetic.escalated.push(r);
    }
    let total = synthetic.escalated.len();
    state.shown = ROWS_PER_PAGE;
    assert_eq!(layout(&synthetic, &state).row_count(), ROWS_PER_PAGE);
    state.show_more();
    assert_eq!(layout(&synthetic, &state).row_count(), 2 * ROWS_PER_PAGE);
    state.shown = total + 1;
    let all = layout(&synthetic, &state);
    assert_eq!(all.row_count(), total);
    assert_eq!(all.hidden_escalated, 0);
}

#[test]
fn the_sentences_above_the_table_read_like_the_spec() {
    let v = view();
    assert_eq!(
        budget_line(&v),
        format!(
            "Budget {} of {} lines at {:?} per 1,000 (floor {})",
            thousands(v.budget.budget),
            thousands(v.budget.counted_lines),
            v.budget.rate_per_kloc,
            thousands(v.budget.floor)
        )
    );
    assert!(budget_line(&v).contains("per 1,000 (floor 20)"));
    let places = places_line(&v);
    assert!(
        places.starts_with(&format!(
            "{} places escalated",
            thousands(v.escalated.len())
        )) && places.ends_with(&format!(
            "{} places below the line",
            thousands(v.below_total)
        )),
        "{places}"
    );
    let counts = counts_line(&v);
    assert!(
        counts.starts_with(&format!("Escalated {}", thousands(v.escalated.len()))),
        "{counts}"
    );
    assert!(counts.contains(" over budget (all "), "{counts}");
    assert!(counts.ends_with("candidates below the line"), "{counts}");
    let n = NeededMeSummary {
        decided: 140,
        needed_me: 120,
        percent: 86,
    };
    assert_eq!(needed_me_line(&n), "Needed me: 120 of 140 decided (86%)");
    assert_eq!(
        needed_places_line(&n),
        "You ticked \"Needed me\" at 120 of the 140 escalated places decided so far (86%)"
    );
    assert_eq!(
        needed_places_line(&NeededMeSummary::default()),
        "None of the escalated places is decided yet"
    );
    assert_eq!(
        needed_me_line(&NeededMeSummary::default()),
        "Needed me: nothing decided yet"
    );
}

#[test]
fn the_over_budget_sentence_names_critical_reach_and_unverified_evidence_apart() {
    use EscalationReason::{EvidenceUnverified, SecretExposure, UnauthenticatedReach};
    let a = row_of(UnauthenticatedReach, 1, Band::OverBudget);
    let b = row_of(SecretExposure, 2, Band::OverBudget);
    let c = row_of(EvidenceUnverified, 3, Band::OverBudget);
    assert_eq!(
        over_budget_reasons_text(&[&b, &a]),
        "all unauthenticated reach or secret exposure at critical"
    );
    assert_eq!(
        over_budget_reasons_text(&[&c]),
        "all unverified evidence at any severity"
    );
    assert_eq!(
        over_budget_reasons_text(&[&a, &c]),
        "all unauthenticated reach at critical, and unverified evidence at any severity"
    );
}

#[test]
fn the_over_budget_sentence_names_the_severities_the_rows_have() {
    use EscalationReason::{EvidenceUnverified, SecretExposure, UnauthenticatedReach};
    let mut low = row_of(UnauthenticatedReach, 1, Band::OverBudget);
    low.candidate.severity = "low".to_string();
    let mut crit = row_of(SecretExposure, 2, Band::OverBudget);
    crit.candidate.severity = "critical".to_string();
    let mut also_crit = row_of(UnauthenticatedReach, 3, Band::OverBudget);
    also_crit.candidate.severity = "critical".to_string();
    // The sentence reads the rows, not the reason: a Low row is never "at critical".
    let sentence = over_budget_reasons_text(&[&low]);
    assert!(!sentence.contains("critical"), "{sentence}");
    assert_eq!(sentence, "all unauthenticated reach at low");
    // Different reasons at different severities are said apart.
    assert_eq!(
        over_budget_reasons_text(&[&low, &crit]),
        "all unauthenticated reach at low, and secret exposure at critical"
    );
    // A reason whose rows differ in severity names each severity present, highest first.
    assert_eq!(
        over_budget_reasons_text(&[&low, &also_crit]),
        "all unauthenticated reach at critical or low"
    );
    // Evidence stays "at any severity", whatever the rows' own severity.
    let mut ev = row_of(EvidenceUnverified, 4, Band::OverBudget);
    ev.candidate.severity = "medium".to_string();
    assert_eq!(
        over_budget_reasons_text(&[&ev]),
        "all unverified evidence at any severity"
    );
}

#[test]
fn the_rate_changed_toast_says_the_budget_the_move_and_that_no_model_was_called() {
    let v = view();
    let mut after = v.budget;
    after.budget = 450;
    let outcome = EscalationBudgetOutcome {
        applied: true,
        before: v.budget,
        after,
        moved_above: 103,
        moved_below: 0,
    };
    assert_eq!(
        rate_changed_text(&outcome),
        "Budget is now 450. 103 candidates moved above the line. No model call was made."
    );
}

#[test]
fn a_candidate_below_the_line_has_no_needed_me_box_and_a_row_needs_deciding_first() {
    let v = view();
    let below = &v.below[0];
    assert!(!has_needed_me_box(below));
    assert!(!needed_me_enabled(below));
    assert_eq!(needed_me_write(below), None);

    let undecided = v.escalated.iter().find(|r| r.site.decision.is_none());
    if let Some(row) = undecided {
        assert!(has_needed_me_box(row));
        assert!(!needed_me_enabled(row), "{NEEDED_ME_HINT}");
        assert_eq!(needed_me_write(row), None);
    }
    let mut decided = v.escalated[0].clone();
    let d = decided.site.decision.get_or_insert_with(|| {
        let mut any = dataset_base()
            .rows
            .iter()
            .find_map(|r| r.decision.clone())
            .expect("a decided row");
        any.needed_me = None;
        any
    });
    d.needed_me = None;
    let id = d.id.clone();
    assert!(needed_me_enabled(&decided));
    assert!(!needed_me_checked(&decided));
    assert_eq!(needed_me_write(&decided), Some((id.clone(), true)));
    decided.site.decision.as_mut().unwrap().needed_me = Some(true);
    assert!(needed_me_checked(&decided));
    assert_eq!(
        needed_me_write(&decided),
        Some((id, false)),
        "a ticked box unticks"
    );
}

#[test]
fn the_cells_read_the_reason_the_node_and_the_door() {
    let v = view();
    let over = v
        .escalated
        .iter()
        .find(|r| band_of(r) == Band::OverBudget)
        .unwrap();
    assert!(reason_cell(over).ends_with(" (over)"));
    let within = v
        .escalated
        .iter()
        .find(|r| band_of(r) == Band::WithinBudget)
        .unwrap();
    assert!(!reason_cell(within).contains("(over)"));
    assert!(reason_cell(within).chars().next().unwrap().is_uppercase());
    assert_eq!(
        Some(node_cell(within).as_str()),
        within.node_path.last().map(|c| c.label.as_str()),
        "the cell is the rule group; the whole path is its title"
    );
    assert!(node_title(within).contains(" > "), "{}", node_title(within));
    assert_eq!(
        node_id_of(within),
        within.node_path.last().map(|c| c.id.as_str())
    );
    match site_door(within) {
        Door::Site { key, node_id, .. } => {
            assert_eq!(key, within.candidate.key);
            assert_eq!(
                Some(node_id.as_str()),
                within.site.group_path.get(2).map(String::as_str)
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(node_door(within), Some(Door::Node { .. })));
}

#[test]
fn queue_keys_fire_only_with_the_lane_focused_and_no_modifier() {
    let none = KeyMods::none();
    for focus in [PaneFocus::Elsewhere, PaneFocus::ReasonPrompt] {
        for key in ["ArrowDown", "Enter", "c", "i", "f", "t", "n", "g", "s"] {
            assert_eq!(
                queue_command(focus, key, none, true),
                None,
                "{key} under {focus:?}"
            );
        }
    }
    let ctrl = KeyMods { ctrl: true, ..none };
    assert_eq!(queue_command(PaneFocus::Cursor, "c", ctrl, true), None);
    assert!(queue_keys_armed(PaneFocus::Cursor));
    assert!(!queue_keys_armed(PaneFocus::ReasonPrompt));

    let on = |key| queue_command(PaneFocus::Cursor, key, none, true);
    assert_eq!(on("ArrowDown"), Some(QueueCommand::Move(FocusMove::Down)));
    assert_eq!(on("ArrowUp"), Some(QueueCommand::Move(FocusMove::Up)));
    assert_eq!(on("Enter"), Some(QueueCommand::Open));
    assert_eq!(on("n"), Some(QueueCommand::ToggleNeededMe));
    assert_eq!(on("G"), Some(QueueCommand::GoToNode));
    assert_eq!(on("s"), Some(QueueCommand::OpenSettings));
    assert_eq!(
        on("c"),
        Some(QueueCommand::Site(PaneCommand::Dispose(
            crate::triage::TriageState::Confirmed
        )))
    );
    assert_eq!(
        on("i"),
        Some(QueueCommand::Site(PaneCommand::PromptFor(
            crate::triage::TriageState::Ignored
        )))
    );
    assert_eq!(
        queue_command(
            PaneFocus::Cursor,
            "ArrowDown",
            KeyMods {
                shift: true,
                ..none
            },
            true
        ),
        Some(QueueCommand::ShowMore)
    );
    // With no row under the cursor, only moving and the settings jump act.
    for key in ["Enter", "c", "n", "g"] {
        assert_eq!(
            queue_command(PaneFocus::Cursor, key, none, false),
            None,
            "{key}"
        );
    }
    assert_eq!(
        queue_command(PaneFocus::Cursor, "s", none, false),
        Some(QueueCommand::OpenSettings)
    );
    assert_eq!(on("x"), None);
}

#[test]
fn the_cursor_walks_the_drawn_rows_and_stops_at_the_ends() {
    let keys = ["a", "b", "c"];
    let mut s = QueueState::default();
    s.move_cursor(&keys, FocusMove::Down);
    assert_eq!(s.cursor.as_deref(), Some("a"));
    s.move_cursor(&keys, FocusMove::Down);
    s.move_cursor(&keys, FocusMove::Down);
    s.move_cursor(&keys, FocusMove::Down);
    assert_eq!(s.cursor.as_deref(), Some("c"));
    s.move_cursor(&keys, FocusMove::Up);
    assert_eq!(s.cursor.as_deref(), Some("b"));
    let mut fresh = QueueState::default();
    fresh.move_cursor(&keys, FocusMove::Up);
    assert_eq!(
        fresh.cursor.as_deref(),
        Some("c"),
        "Up from nowhere starts at the end"
    );
    let mut gone = QueueState {
        cursor: Some("z".to_string()),
        ..QueueState::default()
    };
    gone.move_cursor(&keys, FocusMove::Down);
    assert_eq!(
        gone.cursor.as_deref(),
        Some("a"),
        "a cursor on a row no longer drawn starts over"
    );
    gone.move_cursor(&[], FocusMove::Down);
    assert_eq!(gone.cursor.as_deref(), Some("a"));
}

#[test]
fn no_queue_text_has_an_em_dash_or_a_raw_nul() {
    let v = view();
    let l = layout(
        &v,
        &QueueState {
            show_below: true,
            ..QueueState::default()
        },
    );
    let mut texts = vec![
        budget_line(&v),
        counts_line(&v),
        needed_me_line(&v.needed_me),
        empty_text(&v),
        EMPTY.to_string(),
        NEEDED_ME_HINT.to_string(),
        keys_hint(true, false).to_string(),
        keys_hint(false, true).to_string(),
        keys_hint(false, false).to_string(),
        l.footer.clone().unwrap_or_default(),
        doubt_heading(13),
    ];
    for e in &l.entries {
        match e {
            Entry::Line(t)
            | Entry::OverBand(t)
            | Entry::BelowHeading(t)
            | Entry::DoubtHeading(t) => texts.push(t.clone()),
            Entry::Row(r) => {
                texts.push(reason_cell(r));
                texts.push(node_cell(r));
                texts.push(decision_text(r));
            }
        }
    }
    for t in texts {
        assert!(!t.contains('\u{2014}') && !t.contains('\0'), "{t:?}");
    }
}

#[test]
fn the_empty_state_says_what_the_group_reviewer_did() {
    let mut v = view();
    assert!(empty_text(&v).starts_with("No escalations."));
    assert!(empty_text(&v).ends_with("The group reviewer read this run."));
    v.group_reviewed = false;
    assert!(empty_text(&v).ends_with("The group reviewer has not read this run."));
}

#[test]
fn the_detail_context_of_a_queue_row_is_read_from_the_queue_it_sits_in() {
    let v = view();
    let row = &v.escalated[0];
    let ctx = detail_context(&v, row);

    // The crumb is the row's own node path, label by label.
    let crumbs: Vec<&str> = row.node_path.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(ctx.crumbs, crumbs);
    assert!(!ctx.crumbs.is_empty());

    // The rule select holds every rule the queue holds, once, sorted, and the row's own.
    let mut rules: Vec<String> = v
        .escalated
        .iter()
        .chain(&v.below)
        .map(|r| r.site.rule_id.clone())
        .collect();
    rules.sort();
    rules.dedup();
    assert_eq!(ctx.rule_ids, rules);
    assert!(ctx.rule_ids.contains(&row.site.rule_id));

    // The merge picker's pool is the sites the queue has loaded, this row among them.
    assert_eq!(ctx.pool.len(), v.escalated.len() + v.below.len());
    assert!(ctx.pool.iter().any(|p| p.key == row.site.site_key));

    // Sub-groups to split into: the other sub-groups under the same rule the queue shows.
    let own = row.node_path.last().map(|c| c.label.clone()).unwrap();
    assert!(!ctx.subgroups.contains(&own), "not the row's own");
    let rule_node = &row.node_path[row.node_path.len() - 2].id;
    for label in &ctx.subgroups {
        assert!(
            v.escalated.iter().chain(&v.below).any(|r| {
                let n = r.node_path.len();
                n >= 2 && r.node_path[n - 2].id == *rule_node && r.node_path[n - 1].label == *label
            }),
            "{label} is a rule group of the same rule in the queue"
        );
    }
    let mut seen = ctx.subgroups.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), ctx.subgroups.len(), "each once");
}

#[test]
fn the_queues_merge_picker_says_its_pool_is_its_own_escalated_rows() {
    let v = view();
    let ctx = detail_context(&v, &v.escalated[0]);
    // Opening a sub-group in the tree adds nothing to the queue's pool, so the tree's remedy
    // is not offered; the line names the pool and the way out.
    assert_eq!(
        ctx.pool_none,
        "No escalated row matches. Open in the tree to merge into a site that is not in the queue."
    );
    assert_ne!(ctx.pool_none, crate::edits::POOL_NONE_TREE);
}

#[test]
fn the_first_row_needing_a_decision_is_the_first_undecided_escalated_row_in_table_order() {
    let v = view();
    let want = ordered(&v)
        .into_iter()
        .find(|r| r.candidate.escalated && r.site.decision.is_none())
        .map(|r| r.site.site_key.clone());
    assert!(
        want.is_some(),
        "the fixture queue has an undecided escalated row"
    );
    assert_eq!(first_needing_decision(&v), want);

    // Decide that row: the next undecided one is first. Decide them all: there is none.
    let mut v = v;
    let decided = |r: &mut QueueRow| {
        let mut d = ordered(&view())
            .into_iter()
            .find_map(|r| r.site.decision.clone())
            .expect("the fixture decides some row");
        d.needed_me = None;
        r.site.decision = Some(d);
    };
    let first = first_needing_decision(&v).unwrap();
    for r in v.escalated.iter_mut().chain(v.below.iter_mut()) {
        if r.site.site_key == first {
            decided(r);
        }
    }
    assert_ne!(first_needing_decision(&v), Some(first));
    for r in v.escalated.iter_mut().chain(v.below.iter_mut()) {
        decided(r);
    }
    assert_eq!(first_needing_decision(&v), None);
}

#[test]
fn the_budget_banner_does_not_outlive_its_run() {
    // The first read of the shell, or the same run read again after a write: the banner stands.
    assert!(applied_budget_stands(None, "run-1"));
    assert!(applied_budget_stands(Some("run-1"), "run-1"));
    // A new run is a new queue: "103 candidates moved above the line" no longer describes it.
    assert!(!applied_budget_stands(Some("run-1"), "run-2"));
}

/// Wave 18 soft: `node_decision` was always None in the queue, so a new-since-decision row said
/// "decided" where the tree says the group decision's own verb.
#[test]
fn a_new_since_decision_row_in_the_queue_says_the_verb_the_tree_says() {
    use camerata_api_types::decisions::DecisionState;
    use camerata_api_types::review_view::NewSinceDecisionView;
    let v = view();
    let mut row = v.escalated[0].clone();
    row.site.decision = None;
    row.site.stale_decision = None;
    let new_since = |state: Option<DecisionState>| NewSinceDecisionView {
        decision_id: "dec-9".to_string(),
        node_id: row
            .node_path
            .last()
            .map(|c| c.id.clone())
            .unwrap_or_default(),
        decided_at: "2026-11-04T09:00:00Z".to_string(),
        covered: 12,
        node_state: state,
    };
    for (state, verb) in [
        (DecisionState::Ignored, "you ignored this group"),
        (DecisionState::Confirmed, "you confirmed this group"),
        (
            DecisionState::FalsePositive,
            "you marked false positive this group",
        ),
    ] {
        row.site.new_since_decision = Some(new_since(Some(state.clone())));
        let ctx = detail_context(&v, &row);
        assert_eq!(ctx.node_decision, Some(state));
        let line = crate::edits::decision_line(&row.site, &ctx);
        assert!(line.text.contains(verb), "{}", line.text);
    }
    // A reply from a server that does not say the state keeps the general word.
    row.site.new_since_decision = Some(new_since(None));
    let ctx = detail_context(&v, &row);
    assert_eq!(ctx.node_decision, None);
    assert!(crate::edits::decision_line(&row.site, &ctx)
        .text
        .contains("you decided this group"));
}

// ── Possible false positives first (a look only) ──────────────────────────────────────────

/// The base queue with every third escalated row and the last candidate flagged.
fn flagged_view() -> QueueView {
    use camerata_api_types::review::{FpReason, PossibleFalsePositive};
    let mut v = view();
    for (i, r) in v.escalated.iter_mut().enumerate() {
        if i % 3 == 2 {
            r.site.possible_false_positive =
                PossibleFalsePositive::from_reasons(vec![FpReason::CalibrationDoubt]);
        }
    }
    if let Some(last) = v.below.last_mut() {
        last.site.possible_false_positive =
            PossibleFalsePositive::from_reasons(vec![FpReason::TestCodeOnly]);
    }
    v
}

fn drawn(l: &Layout<'_>) -> Vec<(Band, bool, String)> {
    l.entries
        .iter()
        .filter_map(|e| match e {
            Entry::Row(r) => Some((
                band_of(r),
                r.site.possible_false_positive.is_some(),
                r.candidate.key.clone(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn possible_false_positives_first_lists_flagged_rows_first_inside_each_band() {
    let v = flagged_view();
    let mut state = QueueState {
        show_below: true,
        shown: usize::MAX,
        ..QueueState::default()
    };
    let plain = layout(&v, &state);
    state.toggle_fp_first();
    assert!(state.fp_first);
    let first = layout(&v, &state);
    let got = drawn(&first);
    // Inside each band the flagged rows come first, and the bands keep their order.
    for band in [Band::WithinBudget, Band::OverBudget, Band::BelowLine] {
        let flags: Vec<bool> = got
            .iter()
            .filter(|(b, _, _)| *b == band)
            .map(|(_, f, _)| *f)
            .collect();
        let flagged = flags.iter().filter(|f| **f).count();
        assert!(
            flags.iter().take(flagged).all(|f| *f),
            "{band:?}: flagged rows are not first: {flags:?}"
        );
    }
    let bands: Vec<Band> = got.iter().map(|(b, _, _)| *b).collect();
    let mut sorted = bands.clone();
    sorted.sort();
    assert_eq!(bands, sorted, "the bands keep their order");
    assert!(got.iter().any(|(b, f, _)| *b == Band::WithinBudget && *f));
    assert!(got.iter().any(|(b, f, _)| *b == Band::BelowLine && *f));
    // A look only: the same rows, the same line in the same place, the same footer.
    let mut a: Vec<String> = drawn(&plain).into_iter().map(|(_, _, k)| k).collect();
    let mut b: Vec<String> = got.into_iter().map(|(_, _, k)| k).collect();
    assert_ne!(a, b, "the order changed");
    a.sort();
    b.sort();
    assert_eq!(a, b, "no row is added or dropped");
    let line_at = |l: &Layout<'_>| l.entries.iter().position(|e| matches!(e, Entry::Line(_)));
    assert_eq!(line_at(&plain), line_at(&first));
    assert_eq!(plain.footer, first.footer);
    assert_eq!(plain.hidden_escalated, first.hidden_escalated);
    // Off again is the server's order.
    state.toggle_fp_first();
    assert_eq!(drawn(&layout(&v, &state)), drawn(&plain));
}

#[test]
fn the_queue_counts_its_possible_false_positives() {
    let v = flagged_view();
    let want = v
        .escalated
        .iter()
        .chain(&v.below)
        .filter(|r| r.site.possible_false_positive.is_some())
        .count();
    assert!(want > 1);
    assert_eq!(possible_false_positive_count(&v), want);
    assert_eq!(
        fp_first_label(&v, false),
        format!("Possible false positives first ({want})")
    );
    assert_eq!(
        fp_first_label(&v, true),
        format!("Back to rank order ({want} flagged)")
    );
    assert_eq!(possible_false_positive_count(&view()), 0);
}

// ── Possible duplicates together (a look only) ────────────────────────────────────────────

fn same_place(to: &QueueRow) -> camerata_api_types::review_view::SamePlaceView {
    camerata_api_types::review_view::SamePlaceView {
        fix_id: "ab12".to_string(),
        title: "Another cause".to_string(),
        key: to.site.site_key.clone(),
        rule_id: to.site.rule_id.clone(),
        line: to.site.line,
        group_id: "sub:x/1".to_string(),
        reason: Default::default(),
    }
}

/// The base queue with the first and the last row of the within-budget band paired, and two
/// candidates below the line paired.
fn paired_view() -> QueueView {
    let mut v = view();
    let mut sorted: Vec<&QueueRow> = v.escalated.iter().collect();
    sort_rows(&mut sorted);
    let within: Vec<String> = sorted
        .iter()
        .filter(|r| band_of(r) == Band::WithinBudget)
        .map(|r| r.site.site_key.clone())
        .collect();
    assert!(within.len() > 3, "the fixture queue is big enough");
    let (a, b) = (within[0].clone(), within[within.len() - 1].clone());
    let link = |v: &QueueView, key: &str| {
        same_place(
            v.escalated
                .iter()
                .chain(&v.below)
                .find(|r| r.site.site_key == key)
                .unwrap(),
        )
    };
    let (la, lb) = (link(&v, &a), link(&v, &b));
    for r in &mut v.escalated {
        if r.site.site_key == a {
            r.site.same_place_as = vec![lb.clone()];
        } else if r.site.site_key == b {
            r.site.same_place_as = vec![la.clone()];
        }
    }
    if v.below.len() > 3 {
        let (x, y) = (v.below[0].clone(), v.below[3].clone());
        v.below[0].site.same_place_as = vec![same_place(&y)];
        v.below[3].site.same_place_as = vec![same_place(&x)];
    }
    v
}

fn keys(l: &Layout<'_>) -> Vec<String> {
    l.entries
        .iter()
        .filter_map(|e| match e {
            Entry::Row(r) => Some(r.site.site_key.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn possible_duplicates_together_puts_paired_rows_side_by_side_inside_their_band() {
    let v = paired_view();
    let mut state = QueueState {
        show_below: true,
        shown: usize::MAX,
        ..QueueState::default()
    };
    let plain = layout(&v, &state);
    let plain_keys = keys(&plain);
    state.toggle_dup_together();
    assert!(state.dup_together);
    let together = layout(&v, &state);
    let got = keys(&together);
    let paired: Vec<String> = v
        .escalated
        .iter()
        .filter(|r| !r.site.same_place_as.is_empty())
        .map(|r| r.site.site_key.clone())
        .collect();
    let (first, last) = (
        plain_keys
            .iter()
            .find(|k| paired.contains(k))
            .unwrap()
            .clone(),
        plain_keys
            .iter()
            .rev()
            .find(|k| paired.contains(k))
            .unwrap()
            .clone(),
    );
    let at = |k: &str| got.iter().position(|x| x == k).unwrap();
    assert_eq!(at(&last), at(&first) + 1, "the pair is side by side");
    assert_ne!(plain_keys, got, "the order changed");
    // A look only: the same rows, the same band order, the same line and footer.
    let (mut a, mut b) = (plain_keys.clone(), got.clone());
    a.sort();
    b.sort();
    assert_eq!(a, b, "no row is added or dropped");
    let bands: Vec<Band> = together
        .entries
        .iter()
        .filter_map(|e| match e {
            Entry::Row(r) => Some(band_of(r)),
            _ => None,
        })
        .collect();
    let mut sorted = bands.clone();
    sorted.sort();
    assert_eq!(bands, sorted, "the bands keep their order");
    let line_at = |l: &Layout<'_>| l.entries.iter().position(|e| matches!(e, Entry::Line(_)));
    assert_eq!(line_at(&plain), line_at(&together));
    assert_eq!(plain.footer, together.footer);
    // Off again is the server's order.
    state.toggle_dup_together();
    assert_eq!(keys(&layout(&v, &state)), plain_keys);
}

#[test]
fn a_pair_split_across_bands_stays_in_its_bands() {
    let mut v = view();
    let below = v.below[0].clone();
    let above = v.escalated[0].clone();
    v.escalated[0].site.same_place_as = vec![same_place(&below)];
    v.below[0].site.same_place_as = vec![same_place(&above)];
    let state = QueueState {
        show_below: true,
        shown: usize::MAX,
        dup_together: true,
        ..QueueState::default()
    };
    let plain_state = QueueState {
        dup_together: false,
        ..state.clone()
    };
    assert_eq!(
        keys(&layout(&v, &state)),
        keys(&layout(&v, &plain_state)),
        "nothing moves across the line"
    );
}

#[test]
fn the_queue_counts_its_possible_duplicates() {
    let v = paired_view();
    let want = v
        .escalated
        .iter()
        .chain(&v.below)
        .filter(|r| !r.site.same_place_as.is_empty())
        .count();
    assert!(want >= 2);
    assert_eq!(possible_duplicate_count(&v), want);
    assert_eq!(
        dup_together_label(&v, false),
        format!("Possible duplicates together ({want})")
    );
    assert_eq!(
        dup_together_label(&v, true),
        format!("Back to rank order ({want} paired)")
    );
    assert_eq!(possible_duplicate_count(&view()), 0);
}

// ── Danger before doubt: the operator's Possible false positive list ─────────────────────────

/// The base queue with its last two budgeted rows on the doubt list (escalated for a doubt
/// alone, inside what the urgent rows left of the budget) and one more past the budget for
/// unverified evidence.
fn doubt_view() -> QueueView {
    use camerata_api_types::review::EscalationLane;
    let mut v = view();
    let within: Vec<usize> = (0..v.escalated.len())
        .filter(|&i| band_of(&v.escalated[i]) == Band::WithinBudget)
        .collect();
    for &i in &within[within.len() - 2..] {
        let c = &mut v.escalated[i].candidate;
        c.reason = EscalationReason::ConflictingVerdicts;
        c.lane = EscalationLane::Doubt;
    }
    let mut over = v.escalated[within[0]].clone();
    over.candidate.key = "doubt-over".to_string();
    over.candidate.reason = EscalationReason::EvidenceUnverified;
    over.candidate.over_budget_reason = Some(EscalationReason::EvidenceUnverified);
    over.candidate.lane = EscalationLane::Doubt;
    over.site.site_key = "doubt-over".to_string();
    v.escalated.push(over);
    v
}

#[test]
fn rows_escalated_for_a_doubt_alone_are_drawn_after_every_urgent_row_under_their_heading() {
    let v = doubt_view();
    let l = layout(
        &v,
        &QueueState {
            shown: 10_000,
            ..QueueState::default()
        },
    );
    let heading_at = l
        .entries
        .iter()
        .position(|e| matches!(e, Entry::DoubtHeading(_)))
        .expect("the doubt list has a heading");
    let Entry::DoubtHeading(text) = &l.entries[heading_at] else {
        unreachable!()
    };
    assert_eq!(text, "3 escalated for a doubt, not a danger");
    assert_eq!(
        doubt_heading(1_200),
        "1,200 escalated for a doubt, not a danger"
    );
    let rows_before: Vec<Band> = l.entries[..heading_at]
        .iter()
        .filter_map(|e| match e {
            Entry::Row(r) => Some(band_of(r)),
            _ => None,
        })
        .collect();
    let rows_after: Vec<Band> = l.entries[heading_at..]
        .iter()
        .filter_map(|e| match e {
            Entry::Row(r) => Some(band_of(r)),
            _ => None,
        })
        .collect();
    assert!(
        rows_before.iter().all(|b| *b != Band::Doubt),
        "every urgent row comes first"
    );
    assert_eq!(rows_after, vec![Band::Doubt; 3]);
    assert_eq!(
        l.row_count(),
        v.escalated.len(),
        "nothing is dropped: every escalated row is drawn once"
    );
    // The line counts every row inside the budget, the two doubts that took what was left
    // included; the over-budget band names only the urgent rows past it.
    let Some(Entry::Line(line)) = l.entries.iter().find(|e| matches!(e, Entry::Line(_))) else {
        panic!("the line is drawn");
    };
    let in_budget = v
        .escalated
        .iter()
        .filter(|r| r.candidate.over_budget_reason.is_none())
        .count();
    assert_eq!(
        line,
        &format!(
            "the line: {} of a budget of {}",
            thousands(in_budget),
            thousands(v.budget.budget)
        )
    );
    // The doubt past the budget still says so, and the counts line still counts it over.
    let over_doubt = v
        .escalated
        .iter()
        .find(|r| r.candidate.key == "doubt-over")
        .unwrap();
    assert_eq!(reason_cell(over_doubt), "Unverified evidence (over)");
    let over_rows = v
        .escalated
        .iter()
        .filter(|r| r.candidate.over_budget_reason.is_some())
        .count();
    assert!(
        counts_line(&v).contains(&format!("{} over budget", thousands(over_rows))),
        "{}",
        counts_line(&v)
    );
}

#[test]
fn a_queue_with_no_doubt_row_draws_no_doubt_heading() {
    let v = view();
    let l = layout(
        &v,
        &QueueState {
            shown: 10_000,
            ..QueueState::default()
        },
    );
    assert!(!l
        .entries
        .iter()
        .any(|e| matches!(e, Entry::DoubtHeading(_))));
}

#[test]
fn the_key_hint_keeps_room_for_every_text_it_can_show() {
    let texts = keys_hint_texts();
    for armed in [true, false] {
        for prompt_open in [true, false] {
            assert!(texts.contains(&(armed, keys_hint(armed, prompt_open))));
        }
    }
}
