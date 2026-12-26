use super::*;

#[test]
fn the_lenient_wire_names_are_exactly_what_serde_writes() {
    use crate::lenient::WireEnum;
    for state in TriageState::all() {
        let written = serde_json::to_string(&state).unwrap();
        assert_eq!(written, format!("\"{}\"", state.wire_name()));
        assert_eq!(TriageState::from_wire(state.wire_name()), Some(state));
    }
    assert_eq!(TriageState::from_wire("Archived"), None);
}

fn rows(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| (*k).to_string()).collect()
}

/// M1: the focused key is the RESOLVED one. A stored key that has left the table (the row was
/// decided) answers whatever now sits at its place, and a never-set cursor answers the first
/// row, not nothing.
#[test]
fn focused_key_resolves_a_gone_or_unset_cursor_against_the_rows_on_screen() {
    let on_screen = rows(&["a", "b", "c"]);
    assert_eq!(
        focused_key(&RowCursor::focused_on("b"), &on_screen),
        Some("b".into())
    );
    // "b" was decided and left; the cursor was last resolved at index 1.
    let at_b = RowCursor::focused_on("b").resolve(&on_screen);
    let after = rows(&["a", "c"]);
    assert_eq!(focused_key(&at_b, &after), Some("c".into()));
    assert_eq!(at_b.key(), Some("b"), "the STORED key is the stale one");
    // Never set.
    assert_eq!(focused_key(&RowCursor::new(), &on_screen), Some("a".into()));
    // Nothing on screen (every group collapsed): nothing focused.
    assert_eq!(focused_key(&RowCursor::focused_on("b"), &[]), None);
}

pub(super) fn finding(json: serde_json::Value) -> FindingView {
    let row: FindingView = serde_json::from_value(json).expect("valid FindingView fixture");
    if row.site_key.is_empty() {
        row.keyed_by_line()
    } else {
        row
    }
}

// ── moved from the scan adapter (path prefix changed only) ────────────────

#[test]
fn finding_key_is_the_site_key_and_ignores_the_line() {
    let row = |line: usize, snippet: &str| -> FindingView {
        serde_json::from_value(serde_json::json!({
            "repo": "owner/repo", "path": "src/a.rs", "line": line,
            "rule_id": "RULE-X", "severity": "high", "snippet": snippet, "detail": ""
        }))
        .unwrap()
    };
    let key = finding_key(&row(7, "snip"));
    assert_eq!(
        key,
        camerata_api_types::site_key::site_key("owner/repo", "src/a.rs", "RULE-X", "snip", 0)
    );
    // The line moving does not rename the site; the code changing does.
    assert_eq!(key, finding_key(&row(70, "snip")));
    assert_ne!(key, finding_key(&row(7, "other")));
}

#[test]
fn a_row_carrying_the_servers_site_key_is_keyed_by_it() {
    let f = finding(serde_json::json!({
        "repo": "o/r", "path": "Cargo.lock", "line": 0,
        "rule_id": "DEP-AUDIT-1", "severity": "high",
        "snippet": "time@0.1.45", "detail": "", "site_key": "the-servers-key"
    }));
    assert_eq!(finding_key(&f), "the-servers-key");
}

#[test]
fn two_advisories_on_one_package_version_do_not_share_a_key() {
    // The server tells them apart with the ordinal it puts in the key (advisory-id order),
    // and the UI reads that key off the row.
    let dep = |advisory: &str, site_key: &str| {
        finding(serde_json::json!({
            "repo": "o/r", "path": "Cargo.lock", "line": 0,
            "rule_id": "DEP-AUDIT-1", "severity": "high",
            "snippet": "time@0.1.45", "detail": "", "site_key": site_key,
            "captures": { "advisory": advisory }
        }))
    };
    let key = |ordinal| {
        camerata_api_types::site_key::site_key(
            "o/r",
            "Cargo.lock",
            "DEP-AUDIT-1",
            "time@0.1.45",
            ordinal,
        )
    };
    let (a, b) = (
        dep("RUSTSEC-2020-0071", &key(0)),
        dep("RUSTSEC-2021-0001", &key(1)),
    );
    assert_ne!(finding_key(&a), finding_key(&b));
    assert_eq!(finding_key(&a), key(0));
    // Any other row is keyed the same way (ordinal 0 when the server numbered no repeat),
    // even with an "advisory" capture of its own: the capture is not part of the key.
    let unkeyed: FindingView = serde_json::from_value(serde_json::json!({
        "repo": "o/r", "path": "a.rs", "line": 1, "rule_id": "RULE-X",
        "severity": "low", "snippet": "s", "detail": "",
        "captures": { "advisory": "X" }
    }))
    .unwrap();
    let expected = camerata_api_types::site_key::site_key("o/r", "a.rs", "RULE-X", "s", 0);
    assert_eq!(finding_key(&unkeyed), expected);
}

#[test]
fn finding_state_defaults_to_unresolved_when_absent() {
    let f = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1,
        "rule_id": "R", "severity": "low", "snippet": "s", "detail": ""
    }));
    let map = HashMap::new();
    assert_eq!(finding_state(&map, &f), TriageState::Unresolved);
}

#[test]
fn finding_state_reads_disposition_when_present() {
    let f = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1,
        "rule_id": "R", "severity": "low", "snippet": "s", "detail": ""
    }));
    let mut map = HashMap::new();
    map.insert(
        finding_key(&f),
        Disposition {
            state: TriageState::Ignored,
            reason: "noise".to_string(),
            bucket: TechDebtBucket::Later,
        },
    );
    assert_eq!(finding_state(&map, &f), TriageState::Ignored);
}

#[test]
fn default_finding_status_is_active() {
    assert_eq!(default_finding_status(), "active");
}

// ── M10: the same path in two repos ────────────────────────────────────────────────────

fn in_repo(repo: &str, path: &str, line: usize) -> FindingView {
    finding(serde_json::json!({
        "repo": repo, "path": path, "line": line,
        "rule_id": "R-1", "severity": "high", "snippet": format!("s{line}"), "detail": ""
    }))
}

#[test]
fn the_file_group_names_the_repo_only_when_there_are_several() {
    let a = in_repo("acme/a", "src/index.ts", 1);
    let b = in_repo("acme/b", "src/index.ts", 1);
    assert_eq!(file_group_label(&a, false), "src/index.ts");
    assert_eq!(file_group_label(&a, true), "acme/a: src/index.ts");
    assert_ne!(file_group_label(&a, true), file_group_label(&b, true));
    let mut orphan = a;
    orphan.repo.clear();
    assert_eq!(file_group_label(&orphan, true), "src/index.ts");
}

#[test]
fn the_location_label_leads_with_the_repo() {
    let a = in_repo("acme/a", "src/index.ts", 12);
    assert_eq!(finding_location_label(&a), "acme/a: src/index.ts:12");
    let mut orphan = a;
    orphan.repo.clear();
    assert_eq!(finding_location_label(&orphan), "src/index.ts:12");
}

#[test]
fn the_default_order_does_not_interleave_two_repos_with_the_same_path() {
    let mut rows = [
        in_repo("acme/b", "src/index.ts", 1),
        in_repo("acme/a", "src/index.ts", 1),
        in_repo("acme/b", "src/index.ts", 1),
        in_repo("acme/a", "src/index.ts", 1),
    ];
    rows.sort_by_key(queue_sort_key);
    let repos: Vec<&str> = rows.iter().map(|f| f.repo.as_str()).collect();
    assert_eq!(repos, ["acme/a", "acme/a", "acme/b", "acme/b"]);
}

#[test]
fn a_repos_line_says_what_is_left_to_review() {
    let counts = TriageCounts {
        unresolved: 3,
        confirmed: 4,
        ignored: 5,
        ..TriageCounts::default()
    };
    assert_eq!(
        repo_counts_line("acme/a", counts),
        "acme/a: 3 to review of 12"
    );
}

#[test]
fn counts_by_repo_split_the_same_path_and_sum_to_the_total() {
    let a1 = in_repo("acme/a", "src/index.ts", 1);
    let a2 = in_repo("acme/a", "src/index.ts", 2);
    let b1 = in_repo("acme/b", "src/index.ts", 1);
    let all = vec![a1.clone(), a2, b1.clone()];
    let mut m = TriageModel::default();
    m.mark_false_positive(std::slice::from_ref(&b1), "fixture");
    let by_repo = m.counts_by_repo(&all);
    assert_eq!(by_repo.len(), 2);
    assert_eq!(by_repo[0].0, "acme/a");
    assert_eq!(by_repo[0].1.unresolved, 2);
    assert_eq!(by_repo[1].0, "acme/b");
    assert_eq!(by_repo[1].1.false_positive, 1);
    assert_eq!(by_repo[1].1.outstanding(), 0);
    let summed: usize = by_repo.iter().map(|(_, c)| c.total()).sum();
    assert_eq!(summed, m.counts(&all).total());
    // A decision on repo B's src/index.ts:1 does not touch repo A's.
    assert_eq!(m.state_of(&a1), TriageState::Unresolved);
}

// ── evaluated_option_id (audit-integrated alternative recommendation) ──────────────────

#[test]
fn evaluated_option_id_round_trips_when_present() {
    let f = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1,
        "rule_id": "R", "severity": "low", "snippet": "s", "detail": "",
        "evaluated_option_id": "option-b"
    }));
    assert_eq!(f.evaluated_option_id.as_deref(), Some("option-b"));
}

#[test]
fn evaluated_option_id_defaults_to_none_when_absent() {
    // Back-compat: a finding from before this field existed (or a single-option rule's
    // finding, which the server never tags) must still deserialize.
    let f = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1,
        "rule_id": "R", "severity": "low", "snippet": "s", "detail": ""
    }));
    assert_eq!(f.evaluated_option_id, None);
}

#[test]
fn triage_state_defaults_to_unresolved() {
    assert_eq!(TriageState::default(), TriageState::Unresolved);
}

// ── new: the TriageModel state machine ────────────────────────────────────

fn f(repo: &str, line: usize, severity: &str, status: &str) -> FindingView {
    finding(serde_json::json!({
        "repo": repo, "path": "p", "line": line,
        "rule_id": "R", "severity": severity, "snippet": "s", "detail": "", "status": status
    }))
}

#[test]
fn disposition_default_is_unresolved_empty_later() {
    let d = Disposition::default();
    assert_eq!(d.state, TriageState::Unresolved);
    assert_eq!(d.reason, "");
    // TechDebtBucket derives no Debug (kept identical to the pre-extraction type), so compare
    // via PartialEq rather than assert_eq!'s Debug formatting.
    assert!(d.bucket == TechDebtBucket::Later);
}

// ── a bulk action must not decide rows the reviewer never saw (#615) ──────────────────────
//
// The release gate reads a site record with no group behind it as decided in person. A bulk
// action that writes one for a critical or an unsure row would satisfy the gate for a row
// that was never opened, so the bulk path leaves those rows out, as the server leaves them
// out of a group decision, and the reviewer decides each on its own or with its Fix.

fn unsure(line: usize) -> FindingView {
    finding(serde_json::json!({
        "repo": "r", "path": "p", "line": line, "rule_id": "R", "severity": "medium",
        "snippet": "s", "detail": "", "needs_review": true
    }))
}

#[test]
fn a_bulk_action_leaves_critical_and_unsure_rows_for_a_decision_of_their_own() {
    let mut m = TriageModel::new();
    let plain = f("r", 1, "medium", "active");
    let critical = f("r", 2, "critical", "active");
    let unsure = unsure(3);
    let rows = [plain.clone(), critical.clone(), unsure.clone()];
    let undo = m
        .dispose_with_undo(&rows, TriageState::Confirmed, "", 0)
        .expect("the plain row is decided");
    assert_eq!(m.state_of(&plain), TriageState::Confirmed);
    assert_eq!(m.state_of(&critical), TriageState::Unresolved);
    assert_eq!(m.state_of(&unsure), TriageState::Unresolved);
    assert_eq!(
        undo.message(),
        "Confirmed 1 finding. 2 major or unsure findings were left for a decision of their own."
    );
}

#[test]
fn a_bulk_action_on_only_critical_and_unsure_rows_writes_nothing() {
    let mut m = TriageModel::new();
    let rows = [f("r", 2, "critical", "active"), unsure(3)];
    assert!(m
        .dispose_with_undo(&rows, TriageState::Confirmed, "", 0)
        .is_none());
    assert!(m.dispositions.is_empty());
}

/// A group action over one critical row writes nothing, and a group of rows that all need their
/// own decision answers `None`; the single focused row is still decided as asked.
#[test]
fn a_group_action_keeps_the_same_rows_out_whatever_the_count() {
    let mut m = TriageModel::new();
    let critical = f("r", 2, "critical", "active");
    assert!(m
        .dispose_group_with_undo(
            std::slice::from_ref(&critical),
            TriageState::Confirmed,
            "",
            0,
            &HashSet::new()
        )
        .is_none());
    assert!(m.dispositions.is_empty());
    let plain = f("r", 1, "medium", "active");
    let undo = m
        .dispose_group_with_undo(
            std::slice::from_ref(&plain),
            TriageState::Confirmed,
            "",
            0,
            &HashSet::new(),
        )
        .expect("a plain row is decided");
    assert_eq!(
        undo.decided_keys().collect::<Vec<_>>(),
        vec![finding_key(&plain)]
    );
}

/// One row at a time is the reviewer looking at the row: it is decided as asked.
#[test]
fn a_single_critical_row_is_still_decided_as_asked() {
    let mut m = TriageModel::new();
    let critical = f("r", 2, "critical", "active");
    assert!(m
        .dispose_with_undo(
            std::slice::from_ref(&critical),
            TriageState::Confirmed,
            "",
            0
        )
        .is_some());
    assert_eq!(m.state_of(&critical), TriageState::Confirmed);
}

/// A row the gate holds as critical only at export carries a stored medium: the screen learns
/// it from the gate's own list, and a bulk action leaves it (#615).
#[test]
fn a_bulk_action_leaves_a_row_the_gate_holds_for_its_own_decision() {
    let mut m = TriageModel::new();
    let plain = f("r", 1, "medium", "active");
    let raised_at_export = f("r", 2, "medium", "active");
    let held = HashSet::from([finding_key(&raised_at_export)]);
    let undo = m
        .dispose_with_undo_excluding(
            &[plain.clone(), raised_at_export.clone()],
            TriageState::Confirmed,
            "",
            0,
            &held,
            true,
        )
        .expect("the plain row is decided");
    assert_eq!(m.state_of(&plain), TriageState::Confirmed);
    assert_eq!(m.state_of(&raised_at_export), TriageState::Unresolved);
    assert!(undo
        .message()
        .contains("1 major or unsure finding was left"));
}

#[test]
fn move_to_round_trips_state() {
    let mut m = TriageModel::new();
    let item = f("r", 1, "low", "active");
    assert_eq!(m.state_of(&item), TriageState::Unresolved);
    m.move_to(std::slice::from_ref(&item), TriageState::TechDebt);
    assert_eq!(m.state_of(&item), TriageState::TechDebt);
    m.move_to(std::slice::from_ref(&item), TriageState::Unresolved);
    assert_eq!(m.state_of(&item), TriageState::Unresolved);
}

// ── WO8: MergedInto ───────────────────────────────────────────────────────

/// A merge is a decision (the Process gate does not wait on it), claims two rows are one
/// problem (so it needs a reason), and no key reaches it: it needs a second site.
#[test]
fn a_merge_is_decided_needs_a_reason_and_has_no_hotkey() {
    let merged = TriageState::MergedInto;
    assert!(merged.is_decided());
    assert!(merged.requires_reason());
    assert_eq!(state_hotkey(merged), None);
    assert_eq!(merged.label(), "Merged");
    // The keyboard cannot reach it, in any case.
    for key in ["m", "M"] {
        assert_eq!(pane_command(PaneFocus::Cursor, key, KeyMods::none()), None);
    }
    // It is not a table a row is filed into by a gesture on the row.
    assert!(!TriageState::all().contains(&merged));
}

#[test]
fn merging_records_the_reason_with_the_state_and_undo_puts_the_row_back() {
    let mut m = TriageModel::new();
    let item = f("r", 1, "low", "active");
    // No reason: refused, nothing written, no undo offered.
    assert!(m
        .dispose_with_undo(
            std::slice::from_ref(&item),
            TriageState::MergedInto,
            "  ",
            0
        )
        .is_none());
    assert_eq!(m.state_of(&item), TriageState::Unresolved);

    let mut undo = m
        .dispose_with_undo(
            std::slice::from_ref(&item),
            TriageState::MergedInto,
            "the same unsafe read as the row above",
            0,
        )
        .expect("a merge with a reason applies");
    assert_eq!(m.state_of(&item), TriageState::MergedInto);
    let d = m.dispositions.get(&finding_key(&item)).expect("recorded");
    assert_eq!(d.reason, "the same unsafe read as the row above");
    assert_eq!(undo.message, "Marked 1 finding as Merged.");
    assert_eq!(m.undo(&mut undo, 1_000), UndoOutcome::Reverted(1));
    assert_eq!(m.state_of(&item), TriageState::Unresolved);
}

#[test]
fn merged_rows_are_tallied_apart_and_are_never_outstanding() {
    let mut m = TriageModel::new();
    let a = f("r", 1, "low", "active");
    let b = f("r", 2, "low", "active");
    let c = f("r", 3, "low", "active");
    m.merge(std::slice::from_ref(&b), "same cause");
    m.confirm(std::slice::from_ref(&c));
    let counts = m.counts(&[a, b, c]);
    assert_eq!(counts.merged, 1);
    assert_eq!(counts.unresolved, 1);
    assert_eq!(counts.confirmed, 1);
    assert_eq!(counts.of(TriageState::MergedInto), 1);
    assert_eq!(counts.total(), 3, "every row is counted once");
    assert_eq!(counts.outstanding(), 1, "a merged row is decided");
}

#[test]
fn the_merged_state_round_trips_the_draft_and_the_lenient_reader() {
    use crate::lenient::WireEnum;
    let d = Disposition {
        state: TriageState::MergedInto,
        reason: "same cause".to_string(),
        bucket: TechDebtBucket::Later,
    };
    let json = serde_json::to_string(&d).unwrap();
    assert!(json.contains("\"MergedInto\""), "{json}");
    let back: Disposition = serde_json::from_str(&json).unwrap();
    assert_eq!(back, d);
    assert_eq!(
        TriageState::from_wire("MergedInto"),
        Some(TriageState::MergedInto)
    );
}

#[test]
fn ignore_sets_state_and_reason_together() {
    let mut m = TriageModel::new();
    let item = f("r", 1, "low", "active");
    m.ignore(std::slice::from_ref(&item), "noise");
    let d = m.dispositions.get(&finding_key(&item)).expect("recorded");
    assert_eq!(d.state, TriageState::Ignored);
    assert_eq!(d.reason, "noise");
}

#[test]
fn set_bucket_flips_later_and_now_via_or_default() {
    let mut m = TriageModel::new();
    let item = f("r", 1, "low", "active");
    // First set on an absent key goes through or_default (starts Later), then flips to Now.
    m.set_bucket(std::slice::from_ref(&item), TechDebtBucket::Now);
    assert!(m.dispositions.get(&finding_key(&item)).unwrap().bucket == TechDebtBucket::Now);
    m.set_bucket(std::slice::from_ref(&item), TechDebtBucket::Later);
    assert!(m.dispositions.get(&finding_key(&item)).unwrap().bucket == TechDebtBucket::Later);
}

#[test]
fn visible_filters_to_view_and_sorts() {
    let mut m = TriageModel::new();
    let unresolved_crit = f("r", 1, "critical", "active");
    let unresolved_low = f("r", 2, "low", "active");
    let unresolved_high_suppressed = f("r", 3, "high", "carried-baseline");
    let ignored = f("r", 4, "critical", "active");
    m.ignore(std::slice::from_ref(&ignored), "noise");

    let all = vec![
        unresolved_low,
        unresolved_high_suppressed,
        unresolved_crit,
        ignored.clone(),
    ];

    // Unresolved view: the ignored finding is filtered out.
    let vis = m.visible(&all);
    assert_eq!(vis.len(), 3);
    // active-before-suppressed, then critical > high > medium > low:
    // active/critical (line 1), active/low (line 2), suppressed/high (line 3).
    assert_eq!(vis[0].line, 1);
    assert_eq!(vis[1].line, 2);
    assert_eq!(vis[2].line, 3);

    // Ignored view shows only the ignored finding.
    m.triage_view = TriageState::Ignored;
    let vis = m.visible(&all);
    assert_eq!(vis.len(), 1);
    assert_eq!(vis[0].line, 4);
}

// EDITED for Pass 2 step 3 (exception (a): a fifth disposition legitimately touches count
// assertions). The tally gained a `confirmed` field and became a named struct; the
// one-of-each shape of the assertion is unchanged.
#[test]
fn counts_tallies_every_bucket() {
    let mut m = TriageModel::new();
    let a = f("r", 1, "low", "active");
    let b = f("r", 2, "low", "active");
    let c = f("r", 3, "low", "active");
    let d = f("r", 4, "low", "active");
    let e = f("r", 5, "low", "active");
    m.ignore(std::slice::from_ref(&b), "noise");
    m.move_to(std::slice::from_ref(&c), TriageState::TechDebt);
    m.mark_false_positive(
        std::slice::from_ref(&d),
        "not exploitable — mocked in test scope",
    );
    m.confirm(std::slice::from_ref(&e));
    let all = vec![a, b, c, d, e];
    assert_eq!(
        m.counts(&all),
        TriageCounts {
            unresolved: 1,
            confirmed: 1,
            ignored: 1,
            tech_debt: 1,
            false_positive: 1,
            merged: 0,
        }
    );
    assert_eq!(m.counts(&all).total(), 5);
}

// ── FalsePositive disposition (the explicit ask) ──────────────────────────

#[test]
fn false_positive_label_reads_false_positive() {
    assert_eq!(TriageState::FalsePositive.label(), "False positive");
}

#[test]
fn mark_false_positive_sets_state_and_reason_together() {
    let mut m = TriageModel::new();
    let item = f("r", 1, "low", "active");
    m.mark_false_positive(
        std::slice::from_ref(&item),
        "tool misfired on generated code",
    );
    let d = m.dispositions.get(&finding_key(&item)).expect("recorded");
    assert_eq!(d.state, TriageState::FalsePositive);
    assert_eq!(d.reason, "tool misfired on generated code");
}

#[test]
fn mark_false_positive_is_distinct_from_ignore() {
    // FalsePositive and Ignored must never collapse into the same state — a false
    // positive is "the tool was wrong" (excluded, no baseline entry), Ignored is
    // "real but accepted risk" (committed to the baseline). Mixing them up would be
    // dishonest in both directions.
    let mut m = TriageModel::new();
    let fp = f("r", 1, "low", "active");
    let ignored = f("r", 2, "low", "active");
    m.mark_false_positive(std::slice::from_ref(&fp), "false alarm");
    m.ignore(std::slice::from_ref(&ignored), "accepted for now");
    assert_eq!(m.state_of(&fp), TriageState::FalsePositive);
    assert_eq!(m.state_of(&ignored), TriageState::Ignored);
    assert_ne!(TriageState::FalsePositive, TriageState::Ignored);
}

#[test]
fn visible_filters_false_positive_into_its_own_view() {
    let mut m = TriageModel::new();
    let unresolved = f("r", 1, "high", "active");
    let fp = f("r", 2, "critical", "active");
    m.mark_false_positive(
        std::slice::from_ref(&fp),
        "generated fixture, not real code",
    );
    let all = vec![unresolved, fp.clone()];

    // Unresolved view excludes the false positive.
    let vis = m.visible(&all);
    assert_eq!(vis.len(), 1);
    assert_eq!(vis[0].line, 1);

    // FalsePositive view shows only the false positive.
    m.triage_view = TriageState::FalsePositive;
    let vis = m.visible(&all);
    assert_eq!(vis.len(), 1);
    assert_eq!(vis[0].line, 2);
}

// ── FindingView confidence/effort mirror (server `Finding` sync) ──────────

#[test]
fn finding_view_confidence_and_effort_default_to_none() {
    let f = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1,
        "rule_id": "R", "severity": "low", "snippet": "s", "detail": ""
    }));
    assert_eq!(f.confidence, None);
    assert_eq!(f.effort, None);
}

#[test]
fn finding_view_deserializes_confidence_and_effort_when_present() {
    let f = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1,
        "rule_id": "R", "severity": "high", "snippet": "s", "detail": "",
        "confidence": "needs-review", "effort": "high"
    }));
    assert_eq!(f.confidence.as_deref(), Some("needs-review"));
    assert_eq!(f.effort.as_deref(), Some("high"));
}

// ── Pass 2 step 1: the five-kind taxonomy reaches the curator UI ──────────
//
// RED BEFORE THE FIX. Both of these fail on `850cac4`:
//  1. `FindingView` drops the wire's flattened `kind` discriminator on the floor, so the
//     UI cannot tell a compliment from an accusation at all.
//  2. Consequently every informational row sits in the triage Queue next to real defects.

/// req_pass2_1: the wire's flattened `kind` discriminator and its payload survive the trip
/// into `FindingView` and back out — the same round-trip contract `confidence`/`effort`
/// already hold. A field the server sets and the UI silently drops is the whole defect.
#[test]
fn req_pass2_1_finding_view_mirrors_the_wire_kind_discriminator() {
    let f = finding(serde_json::json!({
        "repo": "r", "path": "p", "line": 1,
        "rule_id": "API-VERSIONING-1", "severity": "medium", "snippet": "s", "detail": "",
        "kind": "deviation", "deviating_sites": 2, "assessed_sites": 47,
        "convention_option_id": "versioned", "convention_label": "URI-versioned endpoints"
    }));
    let back = serde_json::to_value(&f).expect("FindingView serializes");
    assert_eq!(
        back["kind"], "deviation",
        "the kind discriminator must survive into the view model and back out"
    );
    assert_eq!(
        back["deviating_sites"], 2,
        "the deviation numerator must survive"
    );
    assert_eq!(
        back["assessed_sites"], 47,
        "the deviation denominator must survive"
    );
    assert_eq!(back["convention_label"], "URI-versioned endpoints");
}

/// req_pass2_2: an informational row (a convention the codebase already follows — a
/// COMPLIMENT) must never appear in the triage Queue, where it competes for attention with
/// an accusation and blocks the Process gate by sitting Unresolved forever.
#[test]
fn req_pass2_2_informational_rows_are_not_in_the_triage_queue() {
    let defect = finding(serde_json::json!({
        "repo": "r", "path": "src/a.rs", "line": 1, "rule_id": "SQL-INJECTION-1",
        "severity": "critical", "snippet": "s", "detail": "", "kind": "defect"
    }));
    let compliment = finding(serde_json::json!({
        "repo": "r", "path": "src/b.rs", "line": 2, "rule_id": "API-VERSIONING-1",
        "severity": "info", "snippet": "s", "detail": "", "kind": "convention_observed",
        "convention_option_id": "versioned", "convention_label": "URI-versioned endpoints"
    }));
    let m = TriageModel::new();
    let visible = m.visible(&[defect, compliment]);
    assert_eq!(
        visible.len(),
        1,
        "the Queue must hold only the accusing kinds; got {} rows: {:?}",
        visible.len(),
        visible
            .iter()
            .map(|f| f.rule_id.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(visible[0].rule_id, "SQL-INJECTION-1");
}

// ── Pass 2 step 1: kind routing, the sort, and the one-surface invariant ──

/// Build a finding with an explicit kind payload merged into the row (the wire shape).
pub(super) fn kinded(rule_id: &str, severity: &str, kind: &serde_json::Value) -> FindingView {
    let mut row = serde_json::json!({
        "repo": "r", "path": "src/x.rs", "line": 1, "rule_id": rule_id,
        "severity": severity, "snippet": "s", "detail": "", "status": "active"
    });
    for (k, v) in kind.as_object().expect("kind payload is an object") {
        row[k] = v.clone();
    }
    finding(row)
}

pub(super) fn defect(rule_id: &str, severity: &str) -> FindingView {
    kinded(rule_id, severity, &serde_json::json!({"kind": "defect"}))
}

fn deviation(rule_id: &str, severity: &str, num: usize, den: Option<usize>) -> FindingView {
    kinded(
        rule_id,
        severity,
        &serde_json::json!({
            "kind": "deviation", "deviating_sites": num, "assessed_sites": den,
            "convention_option_id": "opt", "convention_label": "A convention"
        }),
    )
}

pub(super) fn convention(rule_id: &str) -> FindingView {
    kinded(
        rule_id,
        "info",
        &serde_json::json!({
            "kind": "convention_observed", "convention_option_id": "opt",
            "convention_label": "A convention"
        }),
    )
}

pub(super) fn no_convention(rule_id: &str) -> FindingView {
    kinded(
        rule_id,
        "info",
        &serde_json::json!({"kind": "no_convention", "observed_options": []}),
    )
}

pub(super) fn not_assessed(rule_id: &str) -> FindingView {
    kinded(
        rule_id,
        "info",
        &serde_json::json!({
            "kind": "not_assessed", "reason": "tool_failed", "reason_detail": "eslint exited 2"
        }),
    )
}

fn unspecified(rule_id: &str, severity: &str) -> FindingView {
    kinded(rule_id, severity, &serde_json::json!({}))
}

/// req_pass2_1: a legacy row with no `kind` key still deserializes (back-compat) and lands
/// in the explicit `"unspecified"` alarm state — NEVER silently as a `Defect`.
#[test]
fn req_pass2_1_absent_kind_is_the_unspecified_alarm_never_a_defect() {
    let f = unspecified("LEGACY-1", "high");
    assert!(f.kind.is_none());
    assert!(is_unspecified_kind(&f));
    assert_eq!(kind_tag(&f), "unspecified");
    assert_ne!(kind_tag(&f), "defect");
    assert_eq!(unspecified_kind_count(&[f, defect("D", "high")]), 1);
}

/// req_pass2_1: every kind's tag reaches the badge verbatim from api-types, so the badge
/// text can never drift from the wire discriminator.
#[test]
fn req_pass2_1_kind_tag_matches_the_wire_discriminator_for_every_kind() {
    assert_eq!(kind_tag(&defect("D", "high")), "defect");
    assert_eq!(
        kind_tag(&deviation("V", "medium", 2, Some(47))),
        "deviation"
    );
    assert_eq!(kind_tag(&convention("C")), "convention_observed");
    assert_eq!(kind_tag(&no_convention("N")), "no_convention");
    assert_eq!(kind_tag(&not_assessed("A")), "not_assessed");
}

/// req_pass2_2: each of the five kinds routes to exactly one surface, and the three
/// informational kinds route OUT of the Queue.
#[test]
fn req_pass2_2_every_kind_routes_to_exactly_one_surface() {
    assert_eq!(kind_surface(&defect("D", "high")), KindSurface::Queue);
    assert_eq!(
        kind_surface(&deviation("V", "medium", 2, Some(47))),
        KindSurface::Queue
    );
    assert_eq!(kind_surface(&convention("C")), KindSurface::Conventions);
    assert_eq!(kind_surface(&no_convention("N")), KindSurface::NoConvention);
    assert_eq!(kind_surface(&not_assessed("A")), KindSurface::NotAssessed);
    // The alarm row stays where the curator is looking, flagged — not hidden in a list.
    assert_eq!(kind_surface(&unspecified("U", "high")), KindSurface::Queue);
}

/// req_pass2_2: the three informational panels each get their own rows and nothing else,
/// and the four surface counts partition the input exactly (no row lost, none duplicated).
#[test]
fn req_pass2_2_surfaces_partition_the_finding_set() {
    let all = vec![
        defect("D", "high"),
        deviation("V", "medium", 2, Some(47)),
        unspecified("U", "low"),
        convention("C1"),
        convention("C2"),
        no_convention("N"),
        not_assessed("A"),
    ];
    assert_eq!(findings_on_surface(&all, KindSurface::Queue).len(), 3);
    let conventions = findings_on_surface(&all, KindSurface::Conventions);
    assert_eq!(
        conventions
            .iter()
            .map(|f| f.rule_id.clone())
            .collect::<Vec<_>>(),
        vec!["C1", "C2"]
    );
    assert_eq!(
        findings_on_surface(&all, KindSurface::NoConvention).len(),
        1
    );
    assert_eq!(findings_on_surface(&all, KindSurface::NotAssessed).len(), 1);

    let counts = surface_counts(&all);
    assert_eq!(counts[0], (KindSurface::Queue, 3));
    assert_eq!(counts[1], (KindSurface::Conventions, 2));
    assert_eq!(counts[2], (KindSurface::NoConvention, 1));
    assert_eq!(counts[3], (KindSurface::NotAssessed, 1));
    assert_eq!(
        counts.iter().map(|(_, n)| n).sum::<usize>(),
        all.len(),
        "the four surfaces must partition the set — every row on exactly one"
    );
}

/// req_pass2_3: the curated default order — active before suppressed, then severity AS
/// CALIBRATED, then Defect before Deviation, then ascending deviation ratio.
#[test]
fn req_pass2_3_default_sort_is_status_then_severity_then_kind_then_ratio() {
    let crit_defect = defect("Z-DEFECT", "critical");
    let high_defect = defect("A-DEFECT", "high");
    let high_deviation = deviation("A-DEVIATION", "high", 2, Some(47));
    let mut suppressed = defect("SUPPRESSED", "critical");
    suppressed.status = "carried-baseline".to_string();

    let m = TriageModel::new();
    let out = m.visible(&[suppressed, high_deviation, high_defect, crit_defect]);
    assert_eq!(
        out.iter().map(|f| f.rule_id.clone()).collect::<Vec<_>>(),
        vec!["Z-DEFECT", "A-DEFECT", "A-DEVIATION", "SUPPRESSED"],
        "active critical, then active high defect, then the equal-severity deviation \
         (kind breaks the tie, not the rule id), then the suppressed row last"
    );
}

/// req_pass2_3: at equal status/severity/kind, deviations order by ASCENDING ratio — the
/// near-unanimous conventions (cheapest decisions) first — and an unknown denominator
/// sorts after every known one rather than fabricating a position.
#[test]
fn req_pass2_3_deviations_order_by_ascending_ratio_unknown_denominator_last() {
    let cheap = deviation("B-CHEAP", "medium", 2, Some(47)); // ~4%
    let costly = deviation("A-COSTLY", "medium", 19, Some(47)); // ~40%
    let unknown = deviation("A-UNKNOWN", "medium", 3, None);
    let m = TriageModel::new();
    let out = m.visible(&[unknown, costly, cheap]);
    assert_eq!(
        out.iter().map(|f| f.rule_id.clone()).collect::<Vec<_>>(),
        vec!["B-CHEAP", "A-COSTLY", "A-UNKNOWN"],
        "ascending ratio wins over the alphabetical rule-id tie-break; unknown last"
    );
}

/// req_pass2_3: the kind-less ALARM row sorts to the very top of its severity band, ahead
/// of a Defect. It must not be buried, and it must not share Defect's rank.
#[test]
fn req_pass2_3_unspecified_rows_rank_ahead_of_defects_not_as_defects() {
    let m = TriageModel::new();
    let out = m.visible(&[
        defect("A-DEFECT", "high"),
        unspecified("Z-UNMAPPED", "high"),
    ]);
    assert_eq!(
        out.iter().map(|f| f.rule_id.clone()).collect::<Vec<_>>(),
        vec!["Z-UNMAPPED", "A-DEFECT"]
    );
}

/// req_pass2_3: the UI never re-derives severity. A deviation whose rule authored a HIGH
/// ceiling ranks in the high band purely because the row says `high` — there is no
/// kind-based severity adjustment anywhere in the sort. If the UI discounted deviations,
/// this high deviation would sink below the medium defect; it must not.
#[test]
fn req_pass2_3_sort_never_re_derives_severity_from_kind() {
    let m = TriageModel::new();
    let out = m.visible(&[
        defect("A-MEDIUM-DEFECT", "medium"),
        deviation("Z-HIGH-DEVIATION", "high", 19, Some(20)),
    ]);
    assert_eq!(
        out[0].rule_id, "Z-HIGH-DEVIATION",
        "the authored severity ceiling/floor is the only calibration layer; a high \
         deviation outranks a medium defect"
    );
}

// ── req_pass2_8: the MANUAL severity cut (design §5, Zach 2026-10-12) ────
//
// "Keep sort with [unspecified] first, sure, as long as the table can be manually sorted
// by me as the user." The default order below is unchanged; these cover the cell value the
// Severity column hands chorale so a HEADER CLICK walks the calibrated ladder instead of
// the alphabet. The rank comes from `severity_rank`, the same function the default key
// uses, which is the whole point.

/// req_pass2_8: the manual severity cut orders the CALIBRATED ladder, not the alphabet.
/// Alphabetically `low` precedes `medium`; as sort values it must not.
#[test]
fn req_pass2_8_severity_sort_value_orders_the_calibrated_ladder_not_the_alphabet() {
    let v = |s: &str| severity_sort_value(s);
    assert!(v("critical") < v("high"), "critical above high");
    assert!(v("high") < v("medium"), "high above medium");
    assert!(
        v("medium") < v("low"),
        "medium above low — the whole reason the rank is in the cell value: the raw words \
         sort the other way round ({:?} < {:?})",
        "low",
        "medium"
    );
    // The bug being fixed, stated outright: the authored words alone are mis-ordered.
    assert!(
        "low" < "medium",
        "the raw authored words sort low above medium"
    );
}

/// req_pass2_8: ascending and descending are exact reverses of ONE ladder — a manual cut
/// cannot produce an order that is neither (which is what the alphabetical cut did).
#[test]
fn req_pass2_8_severity_sort_values_are_a_total_ladder_in_both_directions() {
    let mut asc = severity_sort_values();
    asc.sort();
    assert_eq!(
        asc,
        severity_sort_values(),
        "the option list is already in ascending sort order"
    );
    let mut desc = severity_sort_values();
    desc.sort();
    desc.reverse();
    let mut expected = severity_sort_values();
    expected.reverse();
    assert_eq!(desc, expected, "descending is the exact reverse");
}

/// req_pass2_8: the sort value carries the AUTHORED severity verbatim and adds only its
/// ladder position. Nothing is renamed, bucketed or dropped — including a severity outside
/// the calibrated vocabulary, which passes through rather than being silently normalised.
#[test]
fn req_pass2_8_severity_sort_value_carries_the_authored_word_verbatim() {
    for s in CALIBRATED_SEVERITIES {
        assert!(
            severity_sort_value(s).ends_with(s),
            "{s}: the authored word must survive into the cell value"
        );
    }
    assert!(
        severity_sort_value("blocker").ends_with("blocker"),
        "an off-vocabulary severity passes through rather than being renamed"
    );
}

/// req_pass2_8: the manual cut never re-derives severity from kind. A Deviation and a
/// Defect that authored the SAME severity produce byte-identical sort values, so no header
/// click can introduce the kind-based discount that
/// `req_pass2_3_sort_never_re_derives_severity_from_kind` forbids in the default order.
#[test]
fn req_pass2_8_severity_sort_value_never_re_derives_severity_from_kind() {
    let d = defect("A-DEFECT", "high");
    let dev = deviation("Z-DEVIATION", "high", 19, Some(20));
    assert_eq!(
        severity_sort_value(&d.severity),
        severity_sort_value(&dev.severity),
        "kind is not an input to the severity sort — a high deviation sorts in the high \
         band exactly like a high defect"
    );
}

/// req_pass2_8 (anti-drift): the manual cut and the default order read ONE rank table.
/// For every ordered pair of calibrated severities, the sort-value comparison and
/// `severity_rank` must agree — if someone re-tabulated the ladder in one place only, this
/// is what catches it.
#[test]
fn req_pass2_8_severity_sort_value_agrees_with_the_default_keys_rank() {
    for a in CALIBRATED_SEVERITIES {
        for b in CALIBRATED_SEVERITIES {
            assert_eq!(
                severity_sort_value(a).cmp(&severity_sort_value(b)),
                severity_rank(a).cmp(&severity_rank(b)),
                "{a} vs {b}: the manual cut must order exactly as the default key's \
                 severity term does"
            );
        }
    }
}

/// req_pass2_8: an off-vocabulary severity takes the SAME position in the manual cut that
/// it takes in the default key (`severity_rank`'s catch-all shares `low`'s rank), rather
/// than inventing a position for it. Same honesty as the unknown deviation denominator.
#[test]
fn req_pass2_8_off_vocabulary_severity_shares_lows_rank_in_both_orders() {
    assert_eq!(severity_rank("blocker"), severity_rank("low"));
    let (unknown, low) = (severity_sort_value("blocker"), severity_sort_value("low"));
    assert_eq!(
        unknown.split(' ').next(),
        low.split(' ').next(),
        "same ladder position as low, exactly as in the default key"
    );
    assert!(
        severity_sort_value("medium") < unknown,
        "and it still sits below every calibrated severity above low"
    );
}

/// req_pass2_4: the one-rule-one-surface invariant. A healthy scan reports nothing; a rule
/// that reaches two surfaces is reported verbatim so the UI can surface the PIPELINE bug
/// loudly instead of silently picking a winner.
#[test]
fn req_pass2_4_one_rule_one_surface_invariant_is_asserted_not_tolerated() {
    let healthy = vec![
        defect("D", "high"),
        deviation("V", "medium", 2, Some(47)),
        convention("C"),
        not_assessed("A"),
    ];
    assert!(
        rules_on_multiple_surfaces(&healthy).is_empty(),
        "a healthy scan must not ring the alarm"
    );

    // The same rule emitting BOTH a convention row and deviating sites: impossible by the
    // pipeline's own contract, therefore a bug the UI must name.
    let broken = vec![
        convention("API-VERSIONING-1"),
        deviation("API-VERSIONING-1", "medium", 2, Some(47)),
    ];
    let violations = rules_on_multiple_surfaces(&broken);
    assert_eq!(violations.len(), 1, "the conflicting rule must be reported");
    assert_eq!(violations[0].0 .1, "API-VERSIONING-1");
    assert_eq!(
        violations[0].1,
        vec![KindSurface::Queue, KindSurface::Conventions]
    );

    // What a person copies for a report: the rule with its tabs, once, and no repository.
    let two_repos = ["acme/api", "acme/web"].map(|repo| {
        let of_repo = (repo.to_string(), "API-VERSIONING-1".to_string());
        (of_repo, violations[0].1.clone())
    });
    let report = surface_conflict_report(&two_repos);
    assert_eq!(
        report,
        "Fault of Camerata: results of one rule are listed on more than one tab.\n\
         API-VERSIONING-1: Queue, Conventions"
    );
    for ((repo, _), _) in &two_repos {
        assert!(!report.contains(repo.as_str()), "{report}");
    }

    // What the screen says about the numbers is true: every row is counted on one tab.
    let on_tabs: usize = surface_counts(&broken).iter().map(|(_, n)| n).sum();
    assert_eq!(on_tabs, broken.len());
    assert!(SURFACE_CONFLICT_MEANING.contains("numbers of results are right"));
    assert!(SURFACE_CONFLICT_MEANING.contains("a fault of Camerata"));
    assert!(SURFACE_CONFLICT_MEANING.contains("worth reporting"));
}

/// req_pass2_4: the invariant is scoped per (repo, rule) ON PURPOSE. One repo following a
/// convention while another deviates from it is two honest assessments of two codebases,
/// not a conflict — a rule-id-only key would ring the alarm on every legitimate multi-repo
/// scan and train the curator to ignore it.
#[test]
fn req_pass2_4_invariant_is_scoped_per_repo_so_multi_repo_scans_do_not_false_alarm() {
    let mut clean_repo = convention("API-VERSIONING-1");
    clean_repo.repo = "me/api".to_string();
    let mut drifting_repo = deviation("API-VERSIONING-1", "medium", 2, Some(47));
    drifting_repo.repo = "me/worker".to_string();
    assert!(
        rules_on_multiple_surfaces(&[clean_repo, drifting_repo]).is_empty(),
        "same rule, different repos, different outcomes — that is not a pipeline bug"
    );
}

/// req_pass2_2: the disposition tally is taken over QUEUE rows only, so informational rows
/// can never park themselves as Unresolved and block the Process gate forever.
#[test]
fn req_pass2_2_informational_rows_cannot_block_the_process_gate() {
    let m = TriageModel::new();
    let all = vec![convention("C"), no_convention("N"), not_assessed("A")];
    let queue = findings_on_surface(&all, KindSurface::Queue);
    assert!(queue.is_empty());
    // EDITED for Pass 2 step 3 (exception (a)): `counts` returns `TriageCounts` rather
    // than a 4-tuple. The assertion is the same one, now stated through the gate's own
    // reading of the tally instead of a destructured position.
    assert_eq!(
        m.counts(&queue).outstanding(),
        0,
        "a scan whose only rows are informational is fully triaged on arrival"
    );
}

/// A linter's row holds the linter's message where other rows hold code: a screen shows the line
/// of code, or nothing for an inspection saved before that line was kept.
#[test]
fn a_linters_row_shows_its_line_of_code_and_never_the_message() {
    let row = |tool: serde_json::Value, captures: serde_json::Value| {
        finding(serde_json::json!({
            "repo": "acme/web", "path": "src/cart.ts", "line": 2, "rule_id": "no-explicit-any",
            "severity": "low", "snippet": "Unexpected any.", "detail": "",
            "preview": true, "preview_tool": tool, "captures": captures,
        }))
    };
    let code = serde_json::json!({ "code_line": "const total: any = load(cart);" });
    let none = serde_json::json!({});
    let linter = row("eslint".into(), code.clone());
    assert_eq!(linter.code_shown(), "const total: any = load(cart);");
    assert_eq!(row("eslint".into(), none.clone()).code_shown(), "");
    // Every other row shows its own snippet.
    assert_eq!(
        row(serde_json::Value::Null, none).code_shown(),
        "Unexpected any."
    );
}
