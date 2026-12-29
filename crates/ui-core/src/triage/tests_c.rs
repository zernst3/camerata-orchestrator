use super::*;

use super::tests_a::finding;

// ── req_pass2_11: KEYSTROKE SCOPING (owner's Q5 ruling, design §13) ────────────────
//
// > `C` / `I` / `T` / `F` on the focused row, **scoped so the keys only fire while the
// > detail pane holds focus**, plus a **five-second undo toast**.
//
// The scoping is the requirement, not the keystroke. Every one of these asks whether a
// press PRODUCES A COMMAND, because that is the only question the live handler asks.

/// req_pass2_11: with the pane's row cursor focused, each of the four keys produces its
/// disposition command. Case-insensitive: a capital C from a held shift is still C.
#[test]
fn req_pass2_11_the_four_keys_fire_while_the_pane_cursor_holds_focus() {
    let m = KeyMods::none();
    for (key, want) in [
        ("c", PaneCommand::Dispose(TriageState::Confirmed)),
        ("C", PaneCommand::Dispose(TriageState::Confirmed)),
        ("t", PaneCommand::Dispose(TriageState::TechDebt)),
        ("T", PaneCommand::Dispose(TriageState::TechDebt)),
        ("i", PaneCommand::PromptFor(TriageState::Ignored)),
        ("f", PaneCommand::PromptFor(TriageState::FalsePositive)),
    ] {
        assert_eq!(
            pane_command(PaneFocus::Cursor, key, m),
            Some(want),
            "{key} must fire while the pane cursor holds focus"
        );
    }
    assert_eq!(
        pane_command(PaneFocus::Cursor, "ArrowDown", m),
        Some(PaneCommand::MoveFocus(FocusMove::Down))
    );
    assert_eq!(
        pane_command(PaneFocus::Cursor, "ArrowUp", m),
        Some(PaneCommand::MoveFocus(FocusMove::Up))
    );
}

/// req_pass2_11 — **THE SCOPING TEST.** A `c` typed into the reason prompt is the letter
/// c. It is not a Confirm, and it is not any other command either.
///
/// This is the clause's whole reason for existing: the prompt sits inches from the row it
/// describes, `I` and `F` are the keys that OPEN it, and the very next thing the curator
/// does is type a sentence into it. An unscoped handler would dispose a row on the first
/// `c` of "cannot reproduce" — a reasonless Confirm over the Ignore the curator was
/// mid-way through writing.
#[test]
fn req_pass2_11_a_key_typed_into_the_reason_prompt_is_text_not_a_disposition() {
    let m = KeyMods::none();
    for key in [
        "c",
        "C",
        "i",
        "I",
        "t",
        "T",
        "f",
        "F",
        "ArrowDown",
        "ArrowUp",
    ] {
        assert_eq!(
            pane_command(PaneFocus::ReasonPrompt, key, m),
            None,
            "{key} must be TEXT while the reason prompt holds focus, never a command"
        );
    }
    // Every letter of a real reason, start to finish, writes nothing.
    for ch in "cannot reproduce; the fixture is test-only".chars() {
        assert_eq!(
            pane_command(PaneFocus::ReasonPrompt, &ch.to_string(), m),
            None,
            "typing {ch:?} into a reason must not dispose anything"
        );
    }
}

/// req_pass2_11: focus anywhere else on the page — the table's own filter boxes, the
/// ignore textarea in the toolbar, the rescan bar — fires nothing either. "Only while the
/// detail pane holds focus" is a whitelist, not a blacklist of known-bad inputs.
#[test]
fn req_pass2_11_keys_do_nothing_while_focus_is_outside_the_pane() {
    let m = KeyMods::none();
    for key in ["c", "i", "t", "f", "ArrowDown", "ArrowUp"] {
        assert_eq!(
            pane_command(PaneFocus::Elsewhere, key, m),
            None,
            "{key} outside the pane"
        );
    }
}

/// req_pass2_11: a MODIFIED press is never a disposition. Cmd-C is copy, Ctrl-C is
/// interrupt, and both are things a curator does over a snippet he is reading in the
/// pane. Shift is not a modifier for this purpose — it is how a capital letter is typed.
#[test]
fn req_pass2_11_modified_presses_are_never_dispositions() {
    for m in [
        KeyMods {
            ctrl: true,
            ..KeyMods::none()
        },
        KeyMods {
            alt: true,
            ..KeyMods::none()
        },
        KeyMods {
            meta: true,
            ..KeyMods::none()
        },
    ] {
        for key in ["c", "i", "t", "f"] {
            assert_eq!(
                pane_command(PaneFocus::Cursor, key, m),
                None,
                "a modified {key} is a shortcut, not a disposition"
            );
        }
    }
    assert_eq!(
        pane_command(
            PaneFocus::Cursor,
            "c",
            KeyMods {
                shift: true,
                ..KeyMods::none()
            }
        ),
        Some(PaneCommand::Dispose(TriageState::Confirmed)),
        "shift is how a capital C is typed, not a modifier that cancels it"
    );
}

/// Closing the code viewer refocuses the pane; with the pane's reason prompt still open that
/// must not re-arm the keys.
#[test]
fn an_open_reason_prompt_keeps_the_pane_focus_state_whatever_the_dom_reports() {
    assert_eq!(
        next_pane_focus(PaneFocus::Cursor, true),
        Some(PaneFocus::ReasonPrompt)
    );
    assert_eq!(
        next_pane_focus(PaneFocus::ReasonPrompt, true),
        Some(PaneFocus::ReasonPrompt)
    );
    assert_eq!(next_pane_focus(PaneFocus::Elsewhere, true), None);
    for f in [
        PaneFocus::Cursor,
        PaneFocus::ReasonPrompt,
        PaneFocus::Elsewhere,
    ] {
        assert_eq!(
            next_pane_focus(f, false),
            Some(f),
            "no prompt: the DOM is believed"
        );
    }
    // And the keys stay off in the state it keeps.
    let kept = next_pane_focus(PaneFocus::Cursor, true).unwrap();
    assert!(!pane_keys_armed(kept));
}

/// A blank reason is refused even when the row is already in that state, so a caller
/// cannot infer "it landed" from the disposition map alone.
#[test]
fn a_blank_reason_is_refused_even_for_a_row_already_in_that_state() {
    let f: FindingView = serde_json::from_value(serde_json::json!({
        "repo": "o/r", "path": "a.rs", "line": 1, "rule_id": "R", "severity": "high",
        "snippet": "s", "detail": "d"
    }))
    .unwrap();
    let mut model = TriageModel::new();
    assert!(model
        .dispose_with_undo(
            std::slice::from_ref(&f),
            TriageState::Ignored,
            "test fixture",
            0
        )
        .is_some());
    assert_eq!(finding_state(&model.dispositions, &f), TriageState::Ignored);
    // Already Ignored; a blank reason is still a refusal.
    assert!(model
        .dispose_with_undo(std::slice::from_ref(&f), TriageState::Ignored, "  ", 1)
        .is_none());
    assert_eq!(finding_state(&model.dispositions, &f), TriageState::Ignored);
}

/// Code viewer A.1: `O` opens the viewer, scoped exactly like the disposition keys. Held
/// with a modifier, or typed while a reason prompt or anything outside the pane has focus,
/// it is nothing (a stray `o` in a reason is text).
#[test]
fn o_opens_the_code_viewer_under_the_same_scope_as_the_disposition_keys() {
    let m = KeyMods::none();
    for key in ["o", "O"] {
        assert_eq!(
            pane_command(PaneFocus::Cursor, key, m),
            Some(PaneCommand::OpenCode)
        );
    }
    for focus in [PaneFocus::ReasonPrompt, PaneFocus::Elsewhere] {
        assert_eq!(pane_command(focus, "o", m), None, "{focus:?}");
    }
    for mods in [
        KeyMods {
            ctrl: true,
            ..KeyMods::none()
        },
        KeyMods {
            alt: true,
            ..KeyMods::none()
        },
        KeyMods {
            meta: true,
            ..KeyMods::none()
        },
    ] {
        assert_eq!(pane_command(PaneFocus::Cursor, "o", mods), None);
    }
    // It is not a disposition: no state has `o` for a hotkey.
    assert!(TriageState::all()
        .into_iter()
        .all(|s| state_hotkey(s) != Some("o")));
}

/// Code viewer B.2: `B` opens the stacked group view, scoped exactly like `O`: only while the
/// pane's cursor holds focus, never with a modifier, and never as a disposition.
#[test]
fn b_opens_the_stacked_view_under_the_same_scope_as_the_disposition_keys() {
    let m = KeyMods::none();
    for key in ["b", "B"] {
        assert_eq!(
            pane_command(PaneFocus::Cursor, key, m),
            Some(PaneCommand::OpenStack)
        );
    }
    for focus in [PaneFocus::ReasonPrompt, PaneFocus::Elsewhere] {
        assert_eq!(pane_command(focus, "b", m), None, "{focus:?}");
    }
    for mods in [
        KeyMods {
            ctrl: true,
            ..KeyMods::none()
        },
        KeyMods {
            alt: true,
            ..KeyMods::none()
        },
        KeyMods {
            meta: true,
            ..KeyMods::none()
        },
    ] {
        assert_eq!(pane_command(PaneFocus::Cursor, "b", mods), None);
    }
    assert!(TriageState::all()
        .into_iter()
        .all(|s| state_hotkey(s) != Some("b")));
}

/// req_pass2_11: the keys the pane does not claim stay unclaimed, so Tab, Escape, Enter
/// and ordinary typing keep their browser meaning.
#[test]
fn req_pass2_11_unclaimed_keys_produce_no_command() {
    let m = KeyMods::none();
    for key in [
        "a",
        "x",
        "Tab",
        "Escape",
        "Enter",
        " ",
        "ArrowLeft",
        "ArrowRight",
        "1",
    ] {
        assert_eq!(
            pane_command(PaneFocus::Cursor, key, m),
            None,
            "{key} is not ours"
        );
    }
}

/// req_pass2_11: the pane's own armed/off indicator is DEFINED as "would a key fire",
/// not as a second reading of the focus enum — so the thing the curator sees and the
/// thing the handler does cannot drift apart.
#[test]
fn req_pass2_11_the_armed_indicator_is_the_handlers_own_gate() {
    assert!(pane_keys_armed(PaneFocus::Cursor));
    assert!(!pane_keys_armed(PaneFocus::ReasonPrompt));
    assert!(!pane_keys_armed(PaneFocus::Elsewhere));
    for focus in [
        PaneFocus::Cursor,
        PaneFocus::ReasonPrompt,
        PaneFocus::Elsewhere,
    ] {
        assert_eq!(
            pane_keys_armed(focus),
            pane_command(focus, "c", KeyMods::none()).is_some(),
            "the indicator must be the gate itself"
        );
    }
}

/// req_pass2_11: `I` and `F` PROMPT; they never dispose. The two reason-carrying
/// dispositions keep their require-reason invariant under the keyboard exactly as they do
/// under the buttons — the export reads those reasons, and a keystroke is not a licence
/// to drop them.
#[test]
fn req_pass2_11_reason_carrying_keys_prompt_rather_than_dispose() {
    let m = KeyMods::none();
    assert_eq!(
        pane_command(PaneFocus::Cursor, "i", m),
        Some(PaneCommand::PromptFor(TriageState::Ignored))
    );
    assert_eq!(
        pane_command(PaneFocus::Cursor, "f", m),
        Some(PaneCommand::PromptFor(TriageState::FalsePositive))
    );
    // And the split is driven by the state's own answer, not by a second list of keys.
    for state in TriageState::all() {
        let prompts = matches!(
            pane_command(PaneFocus::Cursor, state_hotkey(state).unwrap_or("x"), m),
            Some(PaneCommand::PromptFor(_))
        );
        if state_hotkey(state).is_some() {
            assert_eq!(
                prompts,
                state.requires_reason(),
                "{} must prompt iff it requires a reason",
                state.label()
            );
        }
    }
}

/// req_pass2_11: `Unresolved` has no hotkey. It is the state rows START in, not a
/// decision, and a key that un-decides a row is not something to hand a curator at 1am.
#[test]
fn req_pass2_11_unresolved_has_no_hotkey() {
    assert_eq!(state_hotkey(TriageState::Unresolved), None);
    for s in TriageState::all() {
        assert_eq!(
            state_hotkey(s).is_some(),
            s.is_decided(),
            "{} — exactly the decisions get keys",
            s.label()
        );
    }
}

// ── req_pass2_11: THE FIVE-SECOND UNDO (owner's Q5 ruling, design §13) ────────────
//
// > plus a **five-second undo toast**. … the toast removes the 1am risk.
//
// An undo that is rendered and does nothing would be the ships-inert shape again, so
// every one of these asserts the DISPOSITION MAP, never the toast's presence.

fn row(path: &str) -> FindingView {
    finding(serde_json::json!({
        "repo": "me/api", "path": path, "line": 1, "rule_id": "SQL-INJECTION-1",
        "severity": "critical", "snippet": "s", "detail": "", "kind": "defect"
    }))
}

fn medium_row(path: &str) -> FindingView {
    let mut r = row(path);
    r.severity = "medium".to_string();
    r
}

/// req_pass2_11: the window is five seconds, because the ruling says five seconds.
#[test]
fn req_pass2_11_the_undo_window_is_five_seconds() {
    assert_eq!(UNDO_WINDOW_MS, 5_000);
}

/// req_pass2_11: WITHIN the window, undo puts the row back exactly as it was.
#[test]
fn req_pass2_11_undo_within_the_window_reverts_the_disposition() {
    let f = row("src/a.rs");
    let mut m = TriageModel::new();
    let mut entry = m
        .dispose_with_undo(std::slice::from_ref(&f), TriageState::Confirmed, "", 1_000)
        .expect("Confirm needs no reason, so it is never refused");
    assert_eq!(
        m.state_of(&f),
        TriageState::Confirmed,
        "applied immediately"
    );

    assert_eq!(m.undo(&mut entry, 1_000 + 4_999), UndoOutcome::Reverted(1));
    assert_eq!(m.state_of(&f), TriageState::Unresolved, "and put back");
}

/// req_pass2_11 — **THE OTHER HALF.** AFTER the window, undo changes nothing and SAYS it
/// changed nothing. A button that silently no-ops is worse than no button.
#[test]
fn req_pass2_11_undo_after_the_window_closes_changes_nothing() {
    let f = row("src/a.rs");
    let mut m = TriageModel::new();
    let mut entry = m
        .dispose_with_undo(std::slice::from_ref(&f), TriageState::Confirmed, "", 1_000)
        .expect("applied");

    assert_eq!(
        m.undo(&mut entry, 1_000 + UNDO_WINDOW_MS),
        UndoOutcome::WindowClosed,
        "five seconds exactly is already closed"
    );
    assert_eq!(
        m.state_of(&f),
        TriageState::Confirmed,
        "the decision stands"
    );
    assert_eq!(
        m.undo(&mut entry, 1_000 + 60_000),
        UndoOutcome::WindowClosed
    );
    assert_eq!(m.state_of(&f), TriageState::Confirmed);
}

/// req_pass2_11: the live window is readable, so the toast can count down and can
/// dismiss itself the moment the undo stops working rather than a frame later.
#[test]
fn req_pass2_11_the_toast_can_tell_whether_its_own_undo_still_works() {
    let f = row("src/a.rs");
    let mut m = TriageModel::new();
    let entry = m
        .dispose_with_undo(&[f], TriageState::Confirmed, "", 1_000)
        .expect("applied");
    assert!(entry.is_live(1_000));
    assert!(entry.is_live(5_999));
    assert!(
        !entry.is_live(6_000),
        "the window closes exactly at +5000ms"
    );
    assert_eq!(entry.remaining_ms(1_000), 5_000);
    assert_eq!(entry.remaining_ms(3_500), 2_500);
    assert_eq!(entry.remaining_ms(99_999), 0);
}

/// req_pass2_11: undo restores the row's PRIOR disposition, not merely "Unresolved". A
/// row that was Ignored with a recorded reason, re-confirmed by a stray keypress, comes
/// back Ignored WITH its reason — the reason is the baseline audit trail and losing it
/// quietly is the failure this test exists for.
#[test]
fn req_pass2_11_undo_restores_the_prior_state_and_its_reason() {
    let f = row("src/a.rs");
    let mut m = TriageModel::new();
    m.ignore(std::slice::from_ref(&f), "accepted: fixture-only path");
    m.set_bucket(std::slice::from_ref(&f), TechDebtBucket::Now);

    let mut entry = m
        .dispose_with_undo(std::slice::from_ref(&f), TriageState::Confirmed, "", 10_000)
        .expect("applied");
    assert_eq!(m.state_of(&f), TriageState::Confirmed);

    assert_eq!(m.undo(&mut entry, 11_000), UndoOutcome::Reverted(1));
    let d = m.dispositions.get(&finding_key(&f)).expect("still present");
    assert_eq!(d.state, TriageState::Ignored);
    assert_eq!(
        d.reason, "accepted: fixture-only path",
        "the audit trail comes back"
    );
    assert_eq!(d.bucket, TechDebtBucket::Now, "and so does the bucket");
}

/// req_pass2_11: undoing a row that had NO disposition removes the entry entirely rather
/// than leaving an explicit `Unresolved` record behind. The draft is persisted, and an
/// undone action that leaves a trace has not fully undone anything.
#[test]
fn req_pass2_11_undo_restores_absence_not_an_explicit_unresolved() {
    let f = row("src/a.rs");
    let mut m = TriageModel::new();
    let mut entry = m
        .dispose_with_undo(std::slice::from_ref(&f), TriageState::TechDebt, "", 0)
        .expect("applied");
    assert_eq!(m.dispositions.len(), 1);
    assert_eq!(m.undo(&mut entry, 1), UndoOutcome::Reverted(1));
    assert!(
        m.dispositions.is_empty(),
        "the map must be byte-identical to before the action, not merely equivalent"
    );
}

/// req_pass2_11: an undo is SINGLE USE. Undoing twice must not re-apply the revert over
/// a decision the curator has made since.
#[test]
fn req_pass2_11_an_undo_is_single_use() {
    let f = row("src/a.rs");
    let mut m = TriageModel::new();
    let mut entry = m
        .dispose_with_undo(std::slice::from_ref(&f), TriageState::Confirmed, "", 0)
        .expect("applied");
    assert_eq!(m.undo(&mut entry, 100), UndoOutcome::Reverted(1));
    // The curator then deliberately marks it tech debt.
    m.move_to(std::slice::from_ref(&f), TriageState::TechDebt);
    assert_eq!(m.undo(&mut entry, 200), UndoOutcome::AlreadyUndone);
    assert_eq!(
        m.state_of(&f),
        TriageState::TechDebt,
        "a second undo must not reach back over a newer decision"
    );
}

/// req_pass2_11: the keyboard path honours the require-reason invariant. A blank reason
/// is REFUSED and nothing is written — no disposition, and no undo entry claiming one.
#[test]
fn req_pass2_11_dispose_with_undo_refuses_a_reason_carrying_state_with_no_reason() {
    for state in [TriageState::Ignored, TriageState::FalsePositive] {
        let f = row("src/a.rs");
        let mut m = TriageModel::new();
        assert!(
            m.dispose_with_undo(std::slice::from_ref(&f), state, "   ", 0)
                .is_none(),
            "{} with a blank reason must be refused",
            state.label()
        );
        assert!(m.dispositions.is_empty(), "and must write nothing");
        assert_eq!(m.state_of(&f), TriageState::Unresolved);
    }
}

/// req_pass2_11: with a reason, the reason-carrying states go through the SAME write
/// paths the buttons use, so the keyboard cannot become a second, divergent one.
#[test]
fn req_pass2_11_dispose_with_undo_is_the_same_write_the_buttons_make() {
    let f = row("src/a.rs");
    for (state, reason) in [
        (TriageState::Confirmed, ""),
        (TriageState::TechDebt, ""),
        (TriageState::Ignored, "accepted risk"),
        (TriageState::FalsePositive, "the tool mis-parsed the macro"),
    ] {
        let mut via_pane = TriageModel::new();
        via_pane
            .dispose_with_undo(std::slice::from_ref(&f), state, reason, 0)
            .unwrap_or_else(|| panic!("{} must apply", state.label()));

        let mut via_button = TriageModel::new();
        match state {
            TriageState::Confirmed => via_button.confirm(std::slice::from_ref(&f)),
            TriageState::Ignored => via_button.ignore(std::slice::from_ref(&f), reason),
            TriageState::FalsePositive => {
                via_button.mark_false_positive(std::slice::from_ref(&f), reason)
            }
            other => via_button.move_to(std::slice::from_ref(&f), other),
        }
        assert!(
            via_pane.dispositions == via_button.dispositions,
            "{} via the pane must leave EXACTLY the state the button leaves",
            state.label()
        );
    }
}

/// req_pass2_11: the toast says what it will undo, naming the disposition and the count,
/// so "Undo" is never an offer to reverse something unnamed.
#[test]
fn req_pass2_11_the_undo_entry_names_what_it_would_reverse() {
    let mut m = TriageModel::new();
    let one = m
        .dispose_with_undo(&[row("src/a.rs")], TriageState::Confirmed, "", 0)
        .expect("applied");
    assert_eq!(one.message(), "Confirmed 1 finding.");
    let mut m = TriageModel::new();
    let many = m
        .dispose_with_undo(
            // Medium rows: a bulk action leaves major rows (critical or high) for a decision of
            // their own (#615, #1133).
            &[
                medium_row("src/a.rs"),
                medium_row("src/b.rs"),
                medium_row("src/c.rs"),
            ],
            TriageState::FalsePositive,
            "mis-parsed",
            0,
        )
        .expect("applied");
    assert_eq!(many.message(), "Marked 3 findings as False positive.");
}

/// req_pass2_11: an action over NO rows produces no entry, so the toast never offers to
/// undo something that never happened.
#[test]
fn req_pass2_11_disposing_nothing_arms_no_undo() {
    let mut m = TriageModel::new();
    assert!(m
        .dispose_with_undo(&[], TriageState::Confirmed, "", 0)
        .is_none());
    assert!(m.dispositions.is_empty());
}

// ── req_pass2_12: THE RULE HUB (design §8) ───────────────────────────────
//
// "Rule -> everything about that rule. This is THE join, and it gets the investment."
// These tests pin the DERIVATION: what the hub knows about one rule in one scan, and —
// just as load-bearing — what it refuses to claim.

fn hub_row(repo: &str, rule_id: &str, path: &str, kind: &serde_json::Value) -> FindingView {
    let mut v = serde_json::json!({
        "repo": repo, "path": path, "line": 3, "rule_id": rule_id,
        "severity": "medium", "snippet": "x", "detail": "d"
    });
    if let Some(obj) = kind.as_object() {
        for (k, val) in obj {
            v[k] = val.clone();
        }
    }
    finding(v)
}

/// req_pass2_12: the hub states the rule's kind OUTCOME for this scan, its counts, and the
/// surface it lives on — the four things §8 names, derived rather than re-stated.
#[test]
fn req_pass2_12_hub_states_the_kind_outcome_and_counts_for_a_deviation() {
    let rows = vec![
        hub_row(
            "o/r",
            "API-VERSIONING-1",
            "src/routes.rs",
            &serde_json::json!({
                "kind": "deviation", "deviating_sites": 2, "assessed_sites": 47,
                "convention_label": "URI-versioned endpoints",
                "evaluated_option_id": "uri-versioned"
            }),
        ),
        hub_row(
            "o/r",
            "API-VERSIONING-1",
            "src/other.rs",
            &serde_json::json!({
                "kind": "deviation", "deviating_sites": 2, "assessed_sites": 47,
                "convention_label": "URI-versioned endpoints",
                "evaluated_option_id": "uri-versioned"
            }),
        ),
    ];
    let hub = rule_hub(&rows, "o/r", "API-VERSIONING-1").expect("the rule is in this scan");
    assert_eq!(hub.surface, KindSurface::Queue);
    assert_eq!(hub.kind_tag, "deviation");
    assert_eq!(hub.row_count, 2);
    assert_eq!(hub.site_count, 2);
    assert_eq!(
        hub.convention_label.as_deref(),
        Some("URI-versioned endpoints")
    );
    assert_eq!(hub.evaluated_option_id.as_deref(), Some("uri-versioned"));
    assert!(
        hub.outcome.contains("2 of 47"),
        "the outcome must be the structured deviation sentence, got {:?}",
        hub.outcome
    );
}

/// req_pass2_12: THE HONESTY CONSTRAINT, stated in §8. Conforming sites are not in the
/// data — only counts. The hub may state the count; it must expose no handle that implies
/// the 45 conforming endpoints can be listed.
#[test]
fn req_pass2_12_hub_counts_conforming_sites_but_offers_no_way_to_list_them() {
    let rows = vec![hub_row(
        "o/r",
        "API-VERSIONING-1",
        "src/routes.rs",
        &serde_json::json!({
            "kind": "deviation", "deviating_sites": 2, "assessed_sites": 47,
            "convention_label": "URI-versioned endpoints"
        }),
    )];
    let hub = rule_hub(&rows, "o/r", "API-VERSIONING-1").expect("present");
    let c = hub.conforming.expect("a known denominator yields a count");
    assert_eq!((c.conforming, c.assessed), (45, 47));
    // The ONE jump the hub offers is its own surface. There is no second target, and in
    // particular no conforming-sites target, because that data does not exist.
    assert_eq!(hub.jump, KindSurface::Queue);
}

/// req_pass2_12: an unknown denominator yields NO conforming count. The producer could not
/// count honestly, so neither can the hub.
#[test]
fn req_pass2_12_hub_claims_no_conforming_count_without_a_denominator() {
    let rows = vec![hub_row(
        "o/r",
        "API-VERSIONING-1",
        "src/routes.rs",
        &serde_json::json!({
            "kind": "deviation", "deviating_sites": 2, "assessed_sites": null,
            "convention_label": "URI-versioned endpoints"
        }),
    )];
    let hub = rule_hub(&rows, "o/r", "API-VERSIONING-1").expect("present");
    assert!(hub.conforming.is_none());
    assert!(
        !hub.outcome.contains("of "),
        "no fabricated denominator in the sentence: {:?}",
        hub.outcome
    );
}

/// req_pass2_12: the hub reaches the informational surfaces too — §8 says it is reachable
/// from every surface showing a rule id, which means it must have something to say about
/// a rule whose only row is a compliment.
#[test]
fn req_pass2_12_hub_describes_each_informational_surface() {
    let conv = vec![hub_row(
        "o/r",
        "SQL-STYLE-1",
        "-",
        &serde_json::json!({
            "kind": "convention_observed", "convention_option_id": "opt-a",
            "convention_label": "Parameterized queries"
        }),
    )];
    let h = rule_hub(&conv, "o/r", "SQL-STYLE-1").expect("present");
    assert_eq!(h.surface, KindSurface::Conventions);
    assert_eq!(h.convention_label.as_deref(), Some("Parameterized queries"));
    assert!(
        h.outcome.contains("Parameterized queries"),
        "{:?}",
        h.outcome
    );

    let none = vec![hub_row(
        "o/r",
        "SPLIT-1",
        "-",
        &serde_json::json!({
            "kind": "no_convention",
            "observed_options": [
                {"option_id": "a", "label": "A", "sites": 3},
                {"option_id": "b", "label": "B", "sites": null}
            ]
        }),
    )];
    let h = rule_hub(&none, "o/r", "SPLIT-1").expect("present");
    assert_eq!(h.surface, KindSurface::NoConvention);
    assert!(h.conforming.is_none());

    let na = vec![hub_row(
        "o/r",
        "NA-1",
        "-",
        &serde_json::json!({
            "kind": "not_assessed", "reason": "tool_failed",
            "reason_detail": "eslint exited 2"
        }),
    )];
    let h = rule_hub(&na, "o/r", "NA-1").expect("present");
    assert_eq!(h.surface, KindSurface::NotAssessed);
    assert!(h.outcome.contains("tool_failed"), "{:?}", h.outcome);
}

/// The hub's outcome line for the model's honest "unsure" reads "Not settled", never the wire
/// string "model_declined".
#[test]
fn the_hub_outcome_for_an_unsure_answer_reads_not_settled() {
    let rows = vec![hub_row(
        "o/r",
        "CLONE-1",
        "-",
        &serde_json::json!({
            "kind": "not_assessed", "reason": "model_declined",
            "reason_detail": "the model was unsure about 1 of 3 candidates; 2 judged"
        }),
    )];
    let h = rule_hub(&rows, "o/r", "CLONE-1").expect("present");
    assert!(h.outcome.contains("Not settled"), "{:?}", h.outcome);
    assert!(!h.outcome.contains("model_declined"), "{:?}", h.outcome);
    assert!(h.outcome.contains("unsure about 1 of 3"), "{:?}", h.outcome);
}

/// req_pass2_12: the hub SURFACES the one-rule-one-surface invariant rather than
/// re-deriving it. The conflict list it carries is exactly what
/// [`rules_on_multiple_surfaces`] reports for that `(repo, rule)`.
#[test]
fn req_pass2_12_hub_surfaces_the_cross_surface_conflict_it_does_not_redecide_it() {
    let rows = vec![
        hub_row(
            "o/r",
            "DUP-1",
            "src/a.rs",
            &serde_json::json!({"kind": "defect"}),
        ),
        hub_row(
            "o/r",
            "DUP-1",
            "-",
            &serde_json::json!({
                "kind": "convention_observed", "convention_option_id": "o",
                "convention_label": "L"
            }),
        ),
    ];
    let hub = rule_hub(&rows, "o/r", "DUP-1").expect("present");
    let expected: Vec<KindSurface> = rules_on_multiple_surfaces(&rows)
        .into_iter()
        .find(|((repo, rid), _)| repo == "o/r" && rid == "DUP-1")
        .expect("the invariant fires")
        .1;
    assert_eq!(hub.conflict_surfaces, expected);
    // Healthy rules say nothing.
    let clean = vec![hub_row(
        "o/r",
        "OK-1",
        "src/a.rs",
        &serde_json::json!({"kind": "defect"}),
    )];
    assert!(rule_hub(&clean, "o/r", "OK-1")
        .expect("present")
        .conflict_surfaces
        .is_empty());
}

/// req_pass2_12: the hub is scoped per `(repo, rule)`, the same key the invariant uses. A
/// second repo's rows for the same rule are a different assessment and must not be counted
/// into this one.
#[test]
fn req_pass2_12_hub_is_scoped_per_repo_like_the_invariant() {
    let rows = vec![
        hub_row(
            "o/a",
            "R-1",
            "src/a.rs",
            &serde_json::json!({"kind": "defect"}),
        ),
        hub_row(
            "o/b",
            "R-1",
            "src/b.rs",
            &serde_json::json!({"kind": "defect"}),
        ),
        hub_row(
            "o/b",
            "R-1",
            "src/c.rs",
            &serde_json::json!({"kind": "defect"}),
        ),
    ];
    assert_eq!(rule_hub(&rows, "o/a", "R-1").expect("present").row_count, 1);
    assert_eq!(rule_hub(&rows, "o/b", "R-1").expect("present").row_count, 2);
    assert!(rule_hub(&rows, "o/c", "R-1").is_none());
}

/// req_pass2_12: a merged row's absorbed sites are counted as SITES, never as extra rows —
/// the same conservation discipline §6 imposed on the detail pane.
#[test]
fn req_pass2_12_hub_counts_absorbed_sites_without_doubling_rows() {
    let mut f = hub_row(
        "o/r",
        "R-1",
        "src/a.rs",
        &serde_json::json!({"kind": "defect"}),
    );
    f.also_locations = vec![
        MergedSiteView {
            repo: "o/r".to_string(),
            path: "src/b.rs".to_string(),
            line: 9,
            rule_id: "R-1".to_string(),
            snippet: String::new(),
            consequence: false,
        },
        MergedSiteView {
            repo: "o/r".to_string(),
            path: "src/c.rs".to_string(),
            line: 11,
            rule_id: "R-1".to_string(),
            snippet: String::new(),
            consequence: true,
        },
    ];
    let hub = rule_hub(&[f], "o/r", "R-1").expect("present");
    assert_eq!(hub.row_count, 1);
    assert_eq!(hub.site_count, 3);
}

// ── req_pass2_13: the REMOVALS sweep (design §9) ─────────────────────────
//
// Each of these proves the REPLACEMENT reaches the information the removed affordance
// carried. A removal whose replacement falls short is a capability loss dressed as
// cleanup, which is the specific risk of a sweep like this.

fn conf_row(json: &serde_json::Value) -> FindingView {
    let mut v = serde_json::json!({
        "repo": "o/r", "path": "src/a.rs", "line": 1, "rule_id": "R-1",
        "severity": "medium", "snippet": "s", "detail": "d"
    });
    for (k, val) in json.as_object().expect("object") {
        v[k] = val.clone();
    }
    finding(v)
}

/// req_pass2_13 (§9.3): the structured Confidence chip reads the STRUCTURED fields and
/// reports every state the "Needs review" column reported — test scope, hedged, confident
/// — plus one the old column could not say at all: "calibration never looked".
#[test]
fn req_pass2_13_confidence_reads_structured_fields_and_keeps_every_old_state() {
    assert_eq!(
        confidence_tag(&conf_row(&serde_json::json!({"in_test": true}))),
        "test"
    );
    assert_eq!(
        confidence_tag(&conf_row(&serde_json::json!({"needs_review": true}))),
        "needs-review"
    );
    assert_eq!(
        confidence_tag(&conf_row(
            &serde_json::json!({"confidence": "needs-review"})
        )),
        "needs-review"
    );
    assert_eq!(
        confidence_tag(&conf_row(&serde_json::json!({"confidence": "high"}))),
        "high"
    );
    // The deterministic floor: calibration never saw it. Distinct from "high" on purpose.
    assert_eq!(confidence_tag(&conf_row(&serde_json::json!({}))), "unrated");
}

/// req_pass2_13 (§9.3): the chip never parses prose. A row whose `detail` carries the
/// legacy `[needs review: …]` marker but whose STRUCTURED verdict is `high` reads `high`.
///
/// This is the removal's whole point, so it is asserted in the direction that would hurt:
/// if the regex were still in the path, this row would be chipped "needs review" on the
/// authority of a sentence the calibration pass itself has since contradicted.
#[test]
fn req_pass2_13_confidence_never_parses_the_prose_marker() {
    let contradicted = conf_row(&serde_json::json!({
        "detail": "Debatable on a small app. [needs review: premature for a mini app]",
        "confidence": "high",
        "needs_review": false
    }));
    assert_eq!(confidence_tag(&contradicted), "high");
    // A row carrying BOTH, as the current pipeline emits them, reads the same either way
    // — the regex was reading a shadow of the field beside it.
    let agreeing = conf_row(&serde_json::json!({
        "detail": "Hedged. [needs review: premature for a mini app]",
        "confidence": "needs-review",
        "needs_review": true
    }));
    assert_eq!(confidence_tag(&agreeing), "needs-review");
    // The legacy shape: prose only, no structured verdict. It reads `unrated` rather than
    // `needs-review`, and the hedge still reaches the curator through the detail pane's
    // own `split_needs_review` rendering of the body — §9.3's "the reason text lives in
    // the detail pane".
    let legacy = conf_row(&serde_json::json!({
        "detail": "Old report. [needs review: no structured verdict here]"
    }));
    assert_eq!(confidence_tag(&legacy), "unrated");
    assert!(
        crate::rules::split_needs_review(&legacy.detail).1.is_some(),
        "the pane must still be able to surface a legacy row's hedge"
    );
}

/// req_pass2_13 (anti-drift): the Confidence filter vocabulary is exactly the set the
/// accessor can emit. A stale option list filters every row out and reads as "no
/// findings", which is a worse failure than a wrong order.
#[test]
fn req_pass2_13_confidence_filter_vocabulary_matches_the_cell_it_filters() {
    let rows = [
        conf_row(&serde_json::json!({"in_test": true})),
        conf_row(&serde_json::json!({"needs_review": true})),
        conf_row(&serde_json::json!({"confidence": "high"})),
        conf_row(&serde_json::json!({})),
    ];
    let vocab = confidence_tags();
    for r in &rows {
        assert!(
            vocab.contains(&confidence_tag(r).to_string()),
            "{} is emitted but not filterable",
            confidence_tag(r)
        );
    }
    assert_eq!(
        vocab.len(),
        4,
        "and nothing filterable that is never emitted"
    );
}

/// req_pass2_13 (§9.2): the on-demand reason prompt NAMES the disposition and the count.
/// The two always-visible textareas it replaces named neither — a textarea beside a
/// selection cannot say how many rows the button next to it will move, and a bulk
/// disposition is exactly where that gap is expensive.
#[test]
fn req_pass2_13_the_reason_prompt_names_the_disposition_and_the_count() {
    let one = bulk_reason_heading(TriageState::Ignored, 1);
    assert!(one.contains("Ignored"), "{one}");
    assert!(one.contains("1 finding"), "{one}");
    assert!(!one.contains("1 findings"), "singular agreement; {one}");
    let many = bulk_reason_heading(TriageState::FalsePositive, 7);
    assert!(many.contains("False positive"), "{many}");
    assert!(many.contains("7 findings"), "{many}");
    for h in [&one, &many] {
        assert!(
            h.contains("required"),
            "the invariant is stated up front; {h}"
        );
        assert!(!h.contains('\u{2014}'), "no em-dash in user text; {h}");
    }
}

/// req_pass2_12: a kind-less row keeps its ALARM identity inside the hub too — it is not
/// quietly described as a defect.
#[test]
fn req_pass2_12_hub_keeps_the_unspecified_alarm_an_alarm() {
    let rows = vec![hub_row("o/r", "R-1", "src/a.rs", &serde_json::json!({}))];
    let hub = rule_hub(&rows, "o/r", "R-1").expect("present");
    assert_eq!(hub.kind_tag, "unspecified");
    assert_eq!(hub.surface, KindSurface::Queue);
    assert!(
        !hub.outcome.to_lowercase().contains("defect"),
        "an unmapped emission path must never be described as a defect: {:?}",
        hub.outcome
    );
}

/// M4: the flags of a row are the sorted, repeat-free list in its `review_flags` capture.
#[test]
fn review_flags_of_reads_the_capture_and_ignores_anything_unreadable() {
    let mut f: FindingView = serde_json::from_value(serde_json::json!({
        "path": "a.rs", "line": 1, "rule_id": "R-1", "severity": "low",
        "snippet": "x", "detail": "d"
    }))
    .unwrap();
    assert!(review_flags_of(&f).is_empty());
    f.captures.insert(
        REVIEW_FLAGS_CAPTURE.to_string(),
        r#"["unverified_name:b.rs","fix_ungrounded","fix_ungrounded"]"#.to_string(),
    );
    assert_eq!(
        review_flags_of(&f),
        vec![
            "fix_ungrounded".to_string(),
            "unverified_name:b.rs".to_string()
        ]
    );
    f.captures
        .insert(REVIEW_FLAGS_CAPTURE.to_string(), "not json".to_string());
    assert!(review_flags_of(&f).is_empty());
}

#[test]
fn a_held_row_given_its_own_answer_again_is_told_how_to_be_decided() {
    assert_eq!(
        held_same_answer_message(TriageState::Confirmed, 1),
        "This finding was already Confirmed when it was held, so the same answer records nothing \
         and the hold stands. Move it to Unresolved, then decide it again. Nothing was decided."
    );
    assert!(held_same_answer_message(TriageState::FalsePositive, 3)
        .starts_with("3 of these findings were already False positive when they were held"));
}

/// A form asks for a reason on a group exactly where the server does, and says who reads it.
#[test]
fn a_group_needs_a_reason_for_everything_but_a_confirm_and_the_field_says_who_reads_it() {
    for (state, own_record) in [
        (TriageState::Confirmed, true),
        (TriageState::TechDebt, true),
        (TriageState::Ignored, false),
        (TriageState::FalsePositive, false),
    ] {
        let sent = crate::tree::batch::decision_state_for(state).unwrap();
        assert_eq!(state.group_requires_reason(), sent.group_needs_reason());
        let words = reason_placeholder(state);
        assert_eq!(words.contains("your own record"), own_record, "{words}");
        assert_eq!(words.contains("the client reads this"), !own_record);
        let optional = state == TriageState::Confirmed;
        assert_eq!(words.contains("optional"), optional, "{words}");
        let heading = group_reason_heading(state, "this place");
        assert_eq!(heading.ends_with("(optional)"), optional, "{heading}");
        assert_eq!(heading.ends_with("(required)"), !optional, "{heading}");
    }
}
