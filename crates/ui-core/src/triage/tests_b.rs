use super::*;

use super::tests_a::{convention, defect, finding, kinded, no_convention, not_assessed};

// ── Pass 2 step 2: the deviation sentence + rule-level bulk ──────────────

/// A deviation row with an explicit convention label (the `deviation` helper above fixes
/// the label at "A convention"; these cases need to vary it).
fn deviation_labelled(rule_id: &str, num: usize, den: Option<usize>, label: &str) -> FindingView {
    kinded(
        rule_id,
        "medium",
        &serde_json::json!({
            "kind": "deviation", "deviating_sites": num, "assessed_sites": den,
            "convention_option_id": "opt", "convention_label": label
        }),
    )
}

/// req_pass2_9: the sentence is assembled from the three STRUCTURED fields.
///
/// The canonical form the owner asked for, verbatim: numerator, denominator, and the
/// convention named from `convention_label` rather than recovered from `detail`.
#[test]
fn req_pass2_9_deviation_sentence_is_built_from_structured_fields() {
    let f = deviation_labelled("API-VERSIONING-1", 2, Some(47), "URI-versioned endpoints");
    let h = deviation_headline(&f).expect("a deviation row has a headline");
    assert_eq!(h.deviating_sites, 2);
    assert_eq!(h.assessed_sites, Some(47));
    assert_eq!(h.convention_label, "URI-versioned endpoints");
    assert_eq!(
        h.sentence(),
        "2 of 47 sites deviate from \"URI-versioned endpoints\""
    );
    assert_eq!(
        rule_group_label(&f),
        "API-VERSIONING-1 \u{b7} 2 of 47 sites deviate from \"URI-versioned endpoints\"",
        "the group header line is the rule id plus its own claim"
    );
}

/// req_pass2_9 (THE HONESTY CASE): `assessed_sites: None` renders the NUMERATOR ALONE.
///
/// `None` is the producer saying it could not count the total honestly. The two ways to
/// get this wrong are both silent: fabricate a denominator, or let `unwrap_or(0)` print
/// "3 of 0". Neither may ever appear, so both are asserted against explicitly.
#[test]
fn req_pass2_9_absent_denominator_renders_the_numerator_alone() {
    let f = deviation_labelled("DRIFT-1", 3, None, "snake_case table names");
    let h = deviation_headline(&f).expect("a deviation row has a headline");
    assert_eq!(h.assessed_sites, None);
    assert_eq!(
        h.sentence(),
        "3 sites deviate from \"snake_case table names\"",
        "numerator alone — no denominator was established"
    );
    let s = h.sentence();
    assert!(!s.contains(" of "), "no fabricated denominator in `{s}`");
    assert!(!s.contains('0'), "and no printed zero in `{s}`");
}

/// req_pass2_9: a ZERO denominator is treated exactly like an absent one.
///
/// `Some(0)` with deviating sites is a producer contradiction; "2 of 0 sites deviate" is
/// not a sentence to put in front of a curator, and the brief forbids printing the zero.
/// This is the same rule `deviation_ratio_ppm` already applies when it refuses to place
/// such a row in the cheapness ordering — asserted together so the two cannot drift.
#[test]
fn req_pass2_9_zero_denominator_is_treated_as_absent() {
    let f = deviation_labelled("DRIFT-2", 2, Some(0), "a convention");
    let s = deviation_headline(&f).expect("headline").sentence();
    assert_eq!(s, "2 sites deviate from \"a convention\"");
    assert!(!s.contains(" of "), "no `of 0` clause in `{s}`");
    assert_eq!(
        deviation_ratio_ppm(&f),
        u64::MAX,
        "and the default sort declines to place it, by the same rule"
    );
}

/// req_pass2_9: an UNNAMED convention is stated generically, never as `from ""`.
#[test]
fn req_pass2_9_unnamed_convention_is_not_rendered_as_empty_quotes() {
    let f = deviation_labelled("DRIFT-3", 2, Some(9), "");
    let s = deviation_headline(&f).expect("headline").sentence();
    assert_eq!(s, "2 of 9 sites deviate from the observed convention");
    assert!(!s.contains("\"\""), "no empty quotes in `{s}`");
}

/// req_pass2_9: the verb agrees with a single deviating site, in both denominator cases.
#[test]
fn req_pass2_9_single_deviating_site_reads_as_one() {
    assert_eq!(
        deviation_headline(&deviation_labelled("R", 1, Some(47), "L"))
            .expect("headline")
            .sentence(),
        "1 of 47 sites deviates from \"L\""
    );
    assert_eq!(
        deviation_headline(&deviation_labelled("R", 1, None, "L"))
            .expect("headline")
            .sentence(),
        "1 site deviates from \"L\""
    );
}

/// req_pass2_9: a DEFECT (or kind-less) row has no headline and keeps a bare group label.
///
/// This is what keeps defect group headers plain, and it is also the guard that the
/// sentence can never be synthesized for a row that does not carry the numbers.
#[test]
fn req_pass2_9_non_deviation_rows_have_no_sentence() {
    for f in [
        defect("SQL-INJECTION-1", "critical"),
        kinded("LEGACY-1", "high", &serde_json::json!({})),
        convention("ALREADY-GOOD-1"),
    ] {
        assert!(
            deviation_headline(&f).is_none(),
            "{} has no headline",
            f.rule_id
        );
        assert_eq!(
            rule_group_label(&f),
            f.rule_id,
            "{}'s group header is the bare rule id",
            f.rule_id
        );
    }
}

/// req_pass2_9: deviation groups partition on exactly the key chorale groups on, in view
/// order, and carry every row a bulk action would touch.
#[test]
fn req_pass2_9_deviation_groups_match_the_group_header_partition() {
    let mut a1 = deviation_labelled("API-VERSIONING-1", 2, Some(47), "URI-versioned");
    a1.path = "src/routes.rs".into();
    a1.line = 12;
    a1 = a1.keyed_by_line();
    let mut a2 = a1.clone();
    a2.line = 40;
    a2 = a2.keyed_by_line();
    let b = deviation_labelled("NAMING-1", 5, None, "snake_case");
    let groups = deviation_groups(&[a1.clone(), defect("D", "high"), a2, b.clone()]);

    assert_eq!(
        groups.len(),
        2,
        "one group per deviation rule; the defect is not one"
    );
    assert_eq!(groups[0].rule_id, "API-VERSIONING-1");
    assert_eq!(groups[0].row_count(), 2);
    assert_eq!(groups[0].label, rule_group_label(&a1));
    assert_eq!(
        groups[0].rows.iter().map(|f| f.line).collect::<Vec<_>>(),
        vec![12, 40],
        "rows in view order"
    );
    assert_eq!(groups[1].rule_id, "NAMING-1");
    assert_eq!(groups[1].label, rule_group_label(&b));

    // The button's count is the ROW count, which is allowed to differ from the site count
    // in the sentence — merged sites and already-dispositioned rows are both real reasons.
    assert_eq!(groups[1].row_count(), 1);
    assert_eq!(groups[1].headline.deviating_sites, 5);
}

/// req_pass2_9 (THE BULK EQUIVALENCE): `FP all N` on a group leaves EXACTLY the state that
/// marking its N rows one at a time leaves.
///
/// This is the whole claim of a bulk action. If it ever stopped holding — a row skipped, a
/// reason not recorded on every row, a key computed differently in the bulk path — the
/// curator would have a one-click gesture that quietly means something other than the N
/// gestures it replaces, and the first evidence would be a report with a hole in it.
#[test]
fn req_pass2_9_bulk_false_positive_equals_marking_each_row_individually() {
    let mut a1 = deviation_labelled("API-VERSIONING-1", 3, Some(47), "URI-versioned");
    a1.path = "src/routes.rs".into();
    a1.line = 12;
    a1 = a1.keyed_by_line();
    let mut a2 = a1.clone();
    a2.line = 40;
    a2 = a2.keyed_by_line();
    let mut a3 = a1.clone();
    a3.path = "src/admin.rs".into();
    a3 = a3.keyed_by_line();
    let other = defect("SQL-INJECTION-1", "critical");
    let all = vec![a1, a2, a3, other];
    let group = deviation_groups(&all).remove(0);
    assert_eq!(
        group.row_count(),
        3,
        "three distinct rows, no key collision"
    );

    // One act on the group — through the SHIPPED entry point every bulk door uses, not a
    // hand-rolled loop, so this proves the product's own path rather than a stand-in.
    let mut bulk = TriageModel::new();
    let entry = bulk
        .dispose_with_undo(
            &group.rows,
            TriageState::FalsePositive,
            "the linter mis-parsed the router macro",
            0,
        )
        .expect("a reason was given");
    assert_eq!(
        entry.row_count(),
        3,
        "the call reports exactly the rows it moved"
    );

    // The same thing, one row at a time.
    let mut by_row = TriageModel::new();
    for row in &group.rows {
        by_row.mark_false_positive(
            std::slice::from_ref(row),
            "the linter mis-parsed the router macro",
        );
    }

    assert_eq!(
        bulk.dispositions.len(),
        by_row.dispositions.len(),
        "same number of dispositions written"
    );
    for (key, d) in &by_row.dispositions {
        let other = bulk.dispositions.get(key).expect("bulk wrote the same key");
        assert_eq!(other.state, d.state);
        assert_eq!(other.reason, d.reason);
        // `TechDebtBucket` is deliberately not `Debug` (it is a two-state flag on a serde
        // DTO), so this is an `assert!` rather than an `assert_eq!`.
        assert!(other.bucket == d.bucket, "bucket differs for {key}");
    }
    // And nothing outside the group moved.
    for f in &all {
        let expected = if group.rows.iter().any(|r| finding_key(r) == finding_key(f)) {
            TriageState::FalsePositive
        } else {
            TriageState::Unresolved
        };
        assert_eq!(bulk.state_of(f), expected, "{} moved correctly", f.rule_id);
    }
}

/// req_pass2_9: the bulk action REFUSES a blank reason and writes nothing.
///
/// Same invariant as the per-row false positive, enforced at the same point. The failure
/// this guards against is not a wrong reason but an absent one on N rows at once: the
/// report's methodology section counts false positives, and a silent reasonless bulk
/// would leave N exclusions with no audit trail behind them.
#[test]
fn req_pass2_9_bulk_false_positive_refuses_a_blank_reason() {
    let f = deviation_labelled("API-VERSIONING-1", 2, Some(47), "URI-versioned");
    let group = deviation_groups(std::slice::from_ref(&f)).remove(0);
    let mut m = TriageModel::new();
    for blank in ["", "   ", "\n\t "] {
        assert!(
            m.dispose_with_undo(&group.rows, TriageState::FalsePositive, blank, 0)
                .is_none(),
            "refused: {blank:?}"
        );
        assert!(m.dispositions.is_empty(), "and nothing was written");
        assert_eq!(m.state_of(&f), TriageState::Unresolved);
    }
    assert!(m
        .dispose_with_undo(&group.rows, TriageState::FalsePositive, "tool mis-parse", 0)
        .is_some());
    assert_eq!(m.state_of(&f), TriageState::FalsePositive);
}

/// req_pass2_9: a bulk call over an EMPTY group moves nothing and says so.
#[test]
fn req_pass2_9_bulk_false_positive_on_an_empty_group_is_a_no_op() {
    let mut m = TriageModel::new();
    let empty = DeviationGroup {
        label: "R".to_string(),
        rule_id: "R".to_string(),
        headline: DeviationHeadline {
            deviating_sites: 0,
            assessed_sites: None,
            convention_label: "L".to_string(),
        },
        rows: Vec::new(),
    };
    assert!(m
        .dispose_with_undo(&empty.rows, TriageState::FalsePositive, "a real reason", 0)
        .is_none());
    assert!(m.dispositions.is_empty());
}

// ── Pass 2 step 3: the `Confirmed` disposition ──────────────────────────
//
// RED BEFORE THE FIX, on `1a61a7c`: none of this compiled, because neither
// `TriageState::Confirmed` nor `TriageModel::confirm` existed. The defect those absences
// ARE is stated in `req_pass2_10_confirmed_is_the_only_affirmative_disposition` below.
// The export half of the same defect — a `Confirmed` row arriving at the exporter and
// being indistinguishable from an unopened one — is red as a genuine assertion failure,
// recorded in
// `camerata_server::report_export::tests::req_pass2_10_a_confirmed_finding_is_distinguishable_from_an_unopened_one_in_the_export`.

/// req_pass2_10 (THE DEFECT): `Confirmed` is the ONE disposition that both decides a row
/// AND leaves it shipping as a live finding.
///
/// Every other exit from `Unresolved` is a way of NOT shipping:
///
/// * `Ignored` — real, but accepted as risk. Baselined; out of the action tiers.
/// * `TechDebt` — real, but deferred. Leaves as a ticket.
/// * `FalsePositive` — not real. Excluded from the report entirely.
///
/// So before this variant the only way to keep a finding LIVE was to leave it
/// `Unresolved` — i.e. to not decide it — which made `Unresolved` mean both "never opened"
/// and "read, confirmed, shipping" at the same time. That is the whole defect, and it is
/// why the sign-off promise ("one person reads every finding and signs") had no data
/// behind it.
#[test]
fn req_pass2_10_confirmed_is_the_only_affirmative_disposition() {
    // The whole vocabulary, and which members are a DECISION.
    assert_eq!(TriageState::all().len(), 5);
    assert!(!TriageState::Unresolved.is_decided());
    for decided in [
        TriageState::Confirmed,
        TriageState::Ignored,
        TriageState::TechDebt,
        TriageState::FalsePositive,
    ] {
        assert!(decided.is_decided(), "{} is a decision", decided.label());
    }
    // And `Confirmed` is its own state, never an alias for one of the four that preceded
    // it — which is exactly what would have happened had this shipped as "just leave it
    // Unresolved" or "Ignore it, we know what we mean".
    for other in [
        TriageState::Unresolved,
        TriageState::Ignored,
        TriageState::TechDebt,
        TriageState::FalsePositive,
    ] {
        assert_ne!(TriageState::Confirmed, other);
    }
    assert_eq!(TriageState::Confirmed.label(), "Confirmed");
}

/// req_pass2_10: a finding the curator READ AND CONFIRMED is distinguishable from one he
/// never opened — the single sentence the whole step exists to make true.
#[test]
fn req_pass2_10_a_reviewed_and_real_finding_is_distinguishable_from_an_unopened_one() {
    let never_opened = defect("NEVER-OPENED-1", "critical");
    let read_and_real = defect("READ-AND-REAL-1", "critical");

    let mut m = TriageModel::new();
    m.confirm(std::slice::from_ref(&read_and_real));

    assert_eq!(m.state_of(&read_and_real), TriageState::Confirmed);
    assert_eq!(m.state_of(&never_opened), TriageState::Unresolved);
    assert_ne!(
        m.state_of(&read_and_real),
        m.state_of(&never_opened),
        "a finding that was read and judged real must not record the same state as one \
         nobody opened"
    );

    let counts = m.counts(&[never_opened, read_and_real]);
    assert_eq!(counts.confirmed, 1);
    assert_eq!(counts.unresolved, 1);
}

/// req_pass2_10: confirming requires NO reason, and the model's own API says so — there is
/// no parameter to pass one through. The contrast with `ignore` / `mark_false_positive`
/// is deliberate (see [`TriageModel::confirm`]'s doc comment); this pins it so a later
/// "consistency" refactor cannot quietly tax the majority gesture of every audit.
#[test]
fn req_pass2_10_confirming_needs_no_reason_and_records_none() {
    let mut m = TriageModel::new();
    let item = defect("SQL-INJECTION-1", "critical");
    m.confirm(std::slice::from_ref(&item));
    let d = m.dispositions.get(&finding_key(&item)).expect("recorded");
    assert_eq!(d.state, TriageState::Confirmed);
    assert_eq!(
        d.reason, "",
        "no reason was asked for and none was invented"
    );
}

/// req_pass2_10: `Confirmed` gets its own triage table, exactly like the other four.
#[test]
fn req_pass2_10_visible_filters_confirmed_into_its_own_view() {
    let mut m = TriageModel::new();
    let unresolved = defect("A-OPEN-1", "high");
    let confirmed = defect("Z-REAL-1", "critical");
    m.confirm(std::slice::from_ref(&confirmed));
    let all = vec![unresolved, confirmed.clone()];

    let vis = m.visible(&all);
    assert_eq!(
        vis.iter().map(|f| f.rule_id.clone()).collect::<Vec<_>>(),
        vec!["A-OPEN-1"],
        "the Unresolved table no longer holds the confirmed row"
    );

    m.triage_view = TriageState::Confirmed;
    let vis = m.visible(&all);
    assert_eq!(
        vis.iter().map(|f| f.rule_id.clone()).collect::<Vec<_>>(),
        vec!["Z-REAL-1"]
    );
}

/// req_pass2_10 (THE PROCESS GATE): a confirmed finding is DECIDED, so it does not block
/// Process — and confirming commits nothing, so it does not unblock it either.
///
/// Both halves matter. The first is the step's requirement. The second is the trap next to
/// it: `Confirmed` is client-local (owner's Q2), so a queue made entirely of confirmed
/// rows is fully triaged AND has nothing for Process to commit. Enabling the button there
/// would be a button that does nothing, which is the dead-affordance shape this product
/// forbids.
#[test]
fn req_pass2_10_confirmed_rows_do_not_block_the_process_gate_and_do_not_unblock_it() {
    let a = defect("SQL-INJECTION-1", "critical");
    let b = defect("NO-RAW-SQL-1", "high");
    let all = vec![a.clone(), b.clone()];

    // Nothing touched: outstanding, and nothing to commit.
    let m = TriageModel::new();
    assert_eq!(m.counts(&all).outstanding(), 2);
    assert!(!m.counts(&all).can_process());

    // Both confirmed: NOTHING outstanding (the requirement) ...
    let mut m = TriageModel::new();
    m.confirm(&all);
    let counts = m.counts(&all);
    assert_eq!(
        counts.outstanding(),
        0,
        "a confirmed finding is decided, not outstanding — the gate must not block on it"
    );
    // ... but still nothing to Process, because Confirmed commits nothing server-side.
    assert!(!counts.has_committable_work());
    assert!(!counts.can_process());

    // One confirmed, one ignored: still nothing outstanding, and now there IS something
    // to commit, so the gate opens.
    let mut m = TriageModel::new();
    m.confirm(std::slice::from_ref(&a));
    m.ignore(std::slice::from_ref(&b), "defense in depth elsewhere");
    let counts = m.counts(&all);
    assert_eq!(counts.outstanding(), 0);
    assert!(counts.can_process());

    // One left unresolved: blocked again, by that row alone.
    let mut m = TriageModel::new();
    m.ignore(std::slice::from_ref(&b), "defense in depth elsewhere");
    let counts = m.counts(&all);
    assert_eq!(counts.outstanding(), 1);
    assert!(!counts.can_process());
}

/// req_pass2_10 (REGRESSION GUARD for step 1's live bug): informational rows still cannot
/// block the gate, now read through the gate's own `outstanding()` and with a `Confirmed`
/// row in the mix.
///
/// Step 1 fixed a shipped bug where a row saying "your codebase does this correctly" sat
/// `Unresolved` forever and disabled Process permanently. Adding a fifth disposition
/// rewrote the tally, which is exactly the kind of edit that silently reinstates it.
#[test]
fn req_pass2_10_informational_rows_still_cannot_block_the_gate_after_the_fifth_disposition() {
    let real = defect("SQL-INJECTION-1", "critical");
    let all = vec![
        real.clone(),
        convention("ALREADY-GOOD-1"),
        no_convention("SPLIT-1"),
        not_assessed("UNRUN-1"),
    ];
    let queue = findings_on_surface(&all, KindSurface::Queue);
    assert_eq!(queue.len(), 1, "only the defect is a Queue row");

    let mut m = TriageModel::new();
    m.confirm(std::slice::from_ref(&real));
    assert_eq!(
        m.counts(&queue).outstanding(),
        0,
        "every Queue row is decided, so nothing is outstanding"
    );
    // And the tally is taken over the QUEUE, never the raw set — the actual mechanism of
    // the original bug. Over the raw set the three informational rows would still read as
    // Unresolved, which is why the call site must never pass it.
    assert_eq!(
        m.counts(&all).outstanding(),
        3,
        "the raw set still contains three undisposable informational rows; the gate must \
         never be fed this"
    );
}

/// req_pass2_10 (THE BULK EQUIVALENCE): `Confirm all N` on a deviation group leaves
/// EXACTLY the state that confirming its N rows one at a time leaves.
///
/// The same claim step 2 proved for `False positive all N`, and for the same reason: a
/// one-click gesture that quietly means something other than the N gestures it replaces
/// would first show up as a report with a hole in it.
#[test]
fn req_pass2_10_bulk_confirm_equals_confirming_each_row_individually() {
    let mut a1 = deviation_labelled("API-VERSIONING-1", 3, Some(47), "URI-versioned");
    a1.path = "src/routes.rs".into();
    a1.line = 12;
    a1 = a1.keyed_by_line();
    let mut a2 = a1.clone();
    a2.line = 40;
    a2 = a2.keyed_by_line();
    let mut a3 = a1.clone();
    a3.path = "src/admin.rs".into();
    a3 = a3.keyed_by_line();
    let other = defect("SQL-INJECTION-1", "critical");
    let all = vec![a1, a2, a3, other];
    let group = deviation_groups(&all).remove(0);
    assert_eq!(
        group.row_count(),
        3,
        "three distinct rows, no key collision"
    );

    // One act on the group, through the SHIPPED entry point every bulk door uses.
    let mut bulk = TriageModel::new();
    let entry = bulk
        .dispose_with_undo(&group.rows, TriageState::Confirmed, "", 0)
        .expect("confirming needs no reason");
    assert_eq!(
        entry.row_count(),
        3,
        "the call reports exactly the rows it moved"
    );

    // The same thing, one row at a time.
    let mut by_row = TriageModel::new();
    for row in &group.rows {
        by_row.confirm(std::slice::from_ref(row));
    }

    assert_eq!(
        bulk.dispositions.len(),
        by_row.dispositions.len(),
        "same number of dispositions written"
    );
    for (key, d) in &by_row.dispositions {
        let got = bulk.dispositions.get(key).expect("bulk wrote the same key");
        assert_eq!(got.state, d.state);
        assert_eq!(got.reason, d.reason);
        // `TechDebtBucket` is deliberately not `Debug`, so this is `assert!`.
        assert!(got.bucket == d.bucket, "bucket differs for {key}");
    }
    // And nothing outside the group moved.
    for f in &all {
        let expected = if group.rows.iter().any(|r| finding_key(r) == finding_key(f)) {
            TriageState::Confirmed
        } else {
            TriageState::Unresolved
        };
        assert_eq!(bulk.state_of(f), expected, "{} moved correctly", f.rule_id);
    }
}

/// req_pass2_10: `Confirm all N` needs NO reason, where `False positive all N` refuses
/// without one. Asserted side by side so the asymmetry is visibly intentional.
#[test]
fn req_pass2_10_bulk_confirm_needs_no_reason_where_bulk_false_positive_demands_one() {
    let f = deviation_labelled("API-VERSIONING-1", 2, Some(47), "URI-versioned");
    let group = deviation_groups(std::slice::from_ref(&f)).remove(0);

    let mut confirming = TriageModel::new();
    assert!(confirming
        .dispose_with_undo(&group.rows, TriageState::Confirmed, "", 0)
        .is_some());
    assert_eq!(confirming.state_of(&f), TriageState::Confirmed);

    let mut fp = TriageModel::new();
    assert!(fp
        .dispose_with_undo(&group.rows, TriageState::FalsePositive, "   ", 0)
        .is_none());
    assert!(fp.dispositions.is_empty());
}

/// req_pass2_10: a bulk confirm over an EMPTY group moves nothing and says so.
#[test]
fn req_pass2_10_bulk_confirm_on_an_empty_group_is_a_no_op() {
    let mut m = TriageModel::new();
    let empty = DeviationGroup {
        label: "R".to_string(),
        rule_id: "R".to_string(),
        headline: DeviationHeadline {
            deviating_sites: 0,
            assessed_sites: None,
            convention_label: "L".to_string(),
        },
        rows: Vec::new(),
    };
    assert!(m
        .dispose_with_undo(&empty.rows, TriageState::Confirmed, "", 0)
        .is_none());
    assert!(m.dispositions.is_empty());
}

/// req_pass2_10: `Confirmed` round-trips on the wire as the literal `"Confirmed"` the
/// server's `classify` matches on.
///
/// This is the seam between the two crates — the UI writes this value into the
/// auto-saved draft's disposition map, the export reads it back out of the same map, and
/// they cannot share the type. A rename here with no rename there is exactly how a
/// disposition ships inert, so the literal is pinned on both sides.
#[test]
fn req_pass2_10_confirmed_serializes_as_the_wire_value_the_export_matches_on() {
    let d = Disposition {
        state: TriageState::Confirmed,
        reason: String::new(),
        bucket: TechDebtBucket::Later,
    };
    let v = serde_json::to_value(&d).expect("Disposition serializes");
    assert_eq!(
        v["state"], "Confirmed",
        "camerata_server::report_export::classify matches this string literally"
    );
    let back: Disposition = serde_json::from_value(v).expect("and deserializes");
    assert_eq!(back.state, TriageState::Confirmed);
}

/// req_pass2_10: a draft written BEFORE this step still loads. Old drafts contain only the
/// four prior states, and `Unresolved` remains the default for anything absent.
#[test]
fn req_pass2_10_pre_existing_drafts_still_deserialize() {
    for legacy in ["Unresolved", "Ignored", "TechDebt", "FalsePositive"] {
        let d: Disposition = serde_json::from_value(serde_json::json!({
            "state": legacy, "reason": "", "bucket": "Later"
        }))
        .unwrap_or_else(|e| panic!("legacy state {legacy} must still load: {e}"));
        assert_ne!(d.state, TriageState::Confirmed);
    }
    assert_eq!(TriageState::default(), TriageState::Unresolved);
}

// ── req_pass2_11: the docked detail pane (design §2/§4, §6; Q5 ruling §13) ──────────
//
// RED BEFORE THE FIX, all of them. The absorbed-sites group fails at RUNTIME on
// `d70d669` (`FindingView` silently drops `also_locations`, so a merged row's other
// sites reach the curator's detail surface nowhere); the cursor, scoping and undo
// groups fail to COMPILE, because none of that API exists yet.

/// req_pass2_11: a merged row's ABSORBED evidence sites survive the trip into the view
/// model. `camerata_server::onboard::Finding::also_locations` is the field W7 added to
/// close C5 ("an absorbed site reaching NO artifact"); the UI dropping it on the floor
/// re-opens exactly that hole on the one surface the curator actually reads.
#[test]
fn req_pass2_11_finding_view_mirrors_absorbed_sites_from_the_wire() {
    let f = finding(serde_json::json!({
        "repo": "me/api", "path": "src/handlers.rs", "line": 88,
        "rule_id": "SQL-INJECTION-1", "severity": "critical", "snippet": "query(fmt!(..))",
        "detail": "", "kind": "defect",
        "also_locations": [
            { "repo": "me/api", "path": "src/export.rs", "line": 31,
              "rule_id": "SQL-INJECTION-1", "snippet": "query(fmt!(..))",
              "consequence": false },
            { "repo": "me/api", "path": "docs/threat.md", "line": 4,
              "rule_id": "DATA-EXFIL-1", "snippet": "customer rows readable",
              "consequence": true }
        ]
    }));
    assert_eq!(
        f.also_locations.len(),
        2,
        "both absorbed sites must reach the view model"
    );
    assert_eq!(f.also_locations[0].path, "src/export.rs");
    assert_eq!(f.also_locations[0].line, 31);
    assert_eq!(f.also_locations[0].rule_id, "SQL-INJECTION-1");
    assert!(!f.also_locations[0].consequence, "a peer evidence site");
    assert!(
        f.also_locations[1].consequence,
        "a CONSEQUENCE site — the pane subordinates it under \"also affects\""
    );
    // And back out again, the same round-trip contract `kind`/`confidence`/`effort` hold.
    let back = serde_json::to_value(&f).expect("FindingView serializes");
    assert_eq!(back["also_locations"].as_array().map(Vec::len), Some(2));
    assert_eq!(back["also_locations"][1]["rule_id"], "DATA-EXFIL-1");
}

/// req_pass2_11: `site_count` is 1 + the absorbed sites, computed here rather than taken
/// from a new wire field — design §10 chose that deliberately ("one source of truth, no
/// new wire field").
#[test]
fn req_pass2_11_site_count_is_one_plus_the_absorbed_sites() {
    let plain = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1, "rule_id": "R",
        "severity": "high", "snippet": "s", "detail": ""
    }));
    assert_eq!(
        site_count(&plain),
        1,
        "an un-merged row is one site, never zero"
    );
    let merged = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1, "rule_id": "R",
        "severity": "high", "snippet": "s", "detail": "",
        "also_locations": [
            { "repo": "r", "path": "q", "line": 2, "rule_id": "R", "snippet": "s2",
              "consequence": false },
            { "repo": "r", "path": "t", "line": 3, "rule_id": "R", "snippet": "s3",
              "consequence": false }
        ]
    }));
    assert_eq!(site_count(&merged), 3);
}

/// req_pass2_11: a row from before the field existed still loads, with no sites absorbed.
#[test]
fn req_pass2_11_absent_also_locations_defaults_to_empty() {
    let f = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1, "rule_id": "R",
        "severity": "low", "snippet": "s", "detail": ""
    }));
    assert!(f.also_locations.is_empty());
}

// ── req_pass2_11: the ROW CURSOR (arrow-key focus; what survives a re-sort) ─────────
//
// The cursor walks the keys of the rows chorale is actually showing, in the order it is
// showing them, so these tests express every coexistence requirement as a change to that
// list: a re-sort PERMUTES it, a group collapse REMOVES a contiguous run, a disposition
// REMOVES one row, a filter REMOVES several.

fn keys(ks: &[&str]) -> Vec<String> {
    ks.iter().map(|s| (*s).to_string()).collect()
}

/// req_pass2_11: with nothing focused yet, the cursor lands on the FIRST row, so the pane
/// is never blank while the table has rows.
#[test]
fn req_pass2_11_focus_lands_on_the_first_row_when_nothing_is_focused() {
    let c = RowCursor::new().resolve(&keys(&["a", "b", "c"]));
    assert_eq!(c.key(), Some("a"));
    assert_eq!(c.index(), 0);
}

/// req_pass2_11 (THE RE-SORT CASE): focus is anchored to the row's IDENTITY, not to its
/// position. A manual column re-sort moves the focused row to a different index and the
/// SAME row stays focused — the pane does not silently start describing whatever row
/// happens to have landed under the cursor.
#[test]
fn req_pass2_11_focus_follows_the_row_itself_across_a_re_sort() {
    let before = keys(&["a", "b", "c", "d"]);
    let c = RowCursor::new()
        .resolve(&before)
        .moved(&before, FocusMove::Down);
    assert_eq!(c.key(), Some("b"), "cursor-down from the first row");
    assert_eq!(c.index(), 1);

    // The curator clicks a column header; chorale hands back the same rows reversed.
    let after = keys(&["d", "c", "b", "a"]);
    let c = c.resolve(&after);
    assert_eq!(c.key(), Some("b"), "the SAME finding is still focused");
    assert_eq!(c.index(), 2, "at its new position in the re-cut order");

    // And the next cursor-down moves to its new neighbour, not to its old one.
    assert_eq!(c.moved(&after, FocusMove::Down).key(), Some("a"));
}

/// req_pass2_11 (THE DISPOSITION CASE): when the focused row LEAVES the view — the usual
/// way, by being dispositioned out of this triage table — focus falls to whatever row
/// took its index. That is the burn-down gesture: decide the top row, and the next row is
/// already focused, with no mouse.
#[test]
fn req_pass2_11_focus_falls_to_the_row_that_took_its_place() {
    let before = keys(&["a", "b", "c"]);
    let c = RowCursor::new()
        .resolve(&before)
        .moved(&before, FocusMove::Down);
    assert_eq!(c.key(), Some("b"));
    // `b` is confirmed and drops out of the Unresolved table.
    let after = keys(&["a", "c"]);
    let c = c.resolve(&after);
    assert_eq!(c.key(), Some("c"), "the row that took index 1");
    assert_eq!(c.index(), 1);
}

/// req_pass2_11 (THE COLLAPSE CASE): collapsing the focused row's group removes a whole
/// run of rows at once. Focus does not stay on a row nobody can see and does not reset to
/// the top of the table — it clamps forward to the first row still on screen at or after
/// the vacated index, which for a collapsed trailing group is the group header's
/// successor, and for a collapsed tail is the last visible row.
#[test]
fn req_pass2_11_collapsing_the_focused_group_moves_focus_to_a_row_still_on_screen() {
    // Two rule groups: RULE-A has three rows, RULE-B has two.
    let expanded = keys(&["a1", "a2", "a3", "b1", "b2"]);
    let c = RowCursor::new()
        .resolve(&expanded)
        .moved(&expanded, FocusMove::Down)
        .moved(&expanded, FocusMove::Down);
    assert_eq!(c.key(), Some("a3"), "focused on the last row of RULE-A");

    // The curator collapses RULE-A. chorale's grouped view drops all three of its rows.
    let collapsed = keys(&["b1", "b2"]);
    let c = c.resolve(&collapsed);
    assert_eq!(
        c.key(),
        Some("b2"),
        "index 2 no longer exists, so focus clamps to the last visible row"
    );
    assert_eq!(c.index(), 1);
    assert!(
        collapsed.iter().any(|k| Some(k.as_str()) == c.key()),
        "focus is ALWAYS on a row that is actually on screen"
    );
}

/// req_pass2_11: collapsing every group empties the view, and focus goes to nothing
/// rather than to a stale key the pane would keep rendering.
#[test]
fn req_pass2_11_focus_clears_when_the_view_empties() {
    let before = keys(&["a", "b"]);
    let c = RowCursor::new().resolve(&before);
    assert_eq!(c.key(), Some("a"));
    let c = c.resolve(&[]);
    assert_eq!(c.key(), None, "nothing on screen means nothing focused");
}

/// req_pass2_11: and it comes back. Expanding the groups again re-focuses, so the pane
/// recovers rather than staying blank until the curator clicks a row.
#[test]
fn req_pass2_11_focus_recovers_when_rows_come_back() {
    let c = RowCursor::new().resolve(&keys(&["a", "b"])).resolve(&[]);
    assert_eq!(c.key(), None);
    assert_eq!(c.resolve(&keys(&["a", "b"])).key(), Some("a"));
}

/// req_pass2_11: the arrow keys walk the list and STOP at both ends. Wrapping would mean
/// a curator holding cursor-down silently restarts a 400-row queue from the top.
#[test]
fn req_pass2_11_arrow_movement_stops_at_both_ends() {
    let ks = keys(&["a", "b", "c"]);
    let top = RowCursor::new().resolve(&ks);
    assert_eq!(
        top.moved(&ks, FocusMove::Up).key(),
        Some("a"),
        "no wrap at the top"
    );
    let bottom = top
        .moved(&ks, FocusMove::Down)
        .moved(&ks, FocusMove::Down)
        .moved(&ks, FocusMove::Down);
    assert_eq!(bottom.key(), Some("c"), "no wrap at the bottom");
}

/// req_pass2_11: clicking a row focuses it, so the mouse and the keyboard drive one
/// cursor rather than two competing ones.
#[test]
fn req_pass2_11_clicking_a_row_moves_the_same_cursor() {
    let ks = keys(&["a", "b", "c"]);
    let c = RowCursor::focused_on("c").resolve(&ks);
    assert_eq!(c.key(), Some("c"));
    assert_eq!(c.index(), 2);
    assert_eq!(c.moved(&ks, FocusMove::Up).key(), Some("b"));
}

/// req_pass2_11: focusing a key that is not on screen (a stale click, a row filtered away
/// between the click and the resolve) degrades to the clamp rule rather than leaving the
/// pane pointed at nothing.
#[test]
fn req_pass2_11_focusing_an_off_screen_row_degrades_to_the_clamp() {
    let ks = keys(&["a", "b"]);
    let c = RowCursor::focused_on("zzz").resolve(&ks);
    assert_eq!(c.key(), Some("a"));
}

/// #1716: the Queue's rows are the rows that need a decision, by one rule in one place, and the
/// count of the whole inspection names the others apart.
#[test]
fn the_progress_count_names_the_rows_that_need_no_decision_apart() {
    let real = defect("SQL-INJECTION-1", "critical");
    let all = vec![
        real.clone(),
        defect("SQL-INJECTION-2", "high"),
        convention("ALREADY-GOOD-1"),
        no_convention("SPLIT-1"),
        not_assessed("UNRUN-1"),
    ];
    for f in &all {
        assert_eq!(
            kind_surface(f) == KindSurface::Queue,
            camerata_api_types::audit::FindingKind::needs_a_decision(f.kind.as_ref()),
            "{}",
            f.rule_id
        );
    }
    let mut m = TriageModel::new();
    m.confirm(std::slice::from_ref(&real));
    let counts = m.progress(&all);
    assert_eq!((counts.outstanding(), counts.total()), (1, 2));
    assert_eq!(counts.no_decision, 3);
    // Over the Queue's own rows the two ways of counting agree.
    let queue = findings_on_surface(&all, KindSurface::Queue);
    assert_eq!(m.counts(&queue), m.progress(&queue));
    assert_eq!(
        crate::progress::progress_text(counts),
        "Undecided 1 of 2 \u{b7} Confirmed 1 \u{b7} Ignored 0 \u{b7} FP 0 \u{b7} Tech debt 0 \
         \u{b7} 3 rows need no decision"
    );
}
