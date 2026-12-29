//! What the assistant is told about the words on a row and the flags of its group.

use camerata_api_types::review::{EscalationCandidate, EscalationReason, OutlierReason};
use camerata_api_types::review_view::Marker;
use camerata_api_types::triage_words::{
    all_words, escalation_sentence, flag_sentence, marker_sentence, outlier_sentence, words_on_row,
    WordPlace,
};

use super::*;
use crate::review_view::test_support::{compose, row, sealed, Stores};

const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

/// The words part for the first row of a report of two rows in one group, after `mutate`.
fn section(mutate: impl FnOnce(&mut crate::onboard::ScanReport)) -> (SiteRow, String) {
    let sealed = sealed(
        vec![
            row(RULE, "src/a.rs", 10, "high"),
            row(RULE, "src/b.rs", 20, "high"),
        ],
        mutate,
    );
    let key = sealed
        .findings
        .iter()
        .find(|f| f.path == "src/a.rs")
        .expect("the row")
        .site_key
        .clone();
    let stores = Stores::default();
    let reviewed = crate::report_export::apply_overlay(
        &crate::report_export::re_mark_line(&sealed, &stores.settings, None),
        &[],
        &[],
        &[],
    );
    let (row, flags) = compose(&reviewed, &stores, |c| c.row_with_group_flags(&key))
        .expect("the row is in the report");
    let text = words_section(&row, &flags);
    (row, text)
}

fn rule_node(report: &mut crate::onboard::ScanReport) -> &mut crate::review_tree::TreeNode {
    report
        .tree
        .as_mut()
        .expect("a tree")
        .nodes
        .iter_mut()
        .find(|n| n.level == crate::review_tree::NodeLevel::Rule)
        .expect("the rule's group")
}

/// The assistant gets the flags of the row's group with their sentences. It had the summary and
/// the outliers and not the flags, so it could not say what a flag meant.
#[test]
fn a_flag_on_the_rows_group_reaches_the_assistant_with_its_sentence() {
    let (_, text) = section(|report| {
        let key = report.findings[1].site_key.clone();
        rule_node(report).flags = vec![
            format!("summary_omits_member:{key}"),
            "read_in_part:3".to_string(),
        ];
    });
    assert!(
        text.contains("The summary does not name a place that differs: src/b.rs"),
        "{text}"
    );
    for flag in ["summary_omits_member", "read_in_part"] {
        assert!(text.contains(flag_sentence(flag).unwrap()), "{text}");
        assert!(!text.contains(flag), "a stored name in the text: {text}");
    }
    assert!(!text.contains('\u{0}'), "a raw site key in the text");
}

/// Many flags are cut, and the one about the row itself is never the one left out.
#[test]
fn many_flags_are_cut_and_the_one_about_the_row_comes_first() {
    let (_, text) = section(|report| {
        let key = report.findings[0].site_key.clone();
        let mut flags: Vec<String> = (0..20)
            .map(|n| format!("summary_omits_member:acme/app\u{0}src/x{n}.rs\u{0}0\u{0}0"))
            .collect();
        flags.push(format!("summary_omits_member:{key}"));
        rule_node(report).flags = flags;
    });
    let first = text
        .lines()
        .skip_while(|l| !l.starts_with("Flags on"))
        .nth(1)
        .expect("a flag");
    assert!(first.contains("src/a.rs (this row)"), "{text}");
    assert!(text.contains("and 15 more"), "{text}");
    assert_eq!(text.matches("does not name a place").count(), MAX_FLAGS);
}

/// Only the words on this row: every one of them and none of the others.
#[test]
fn the_words_are_the_ones_on_the_row_and_no_others() {
    let (row, text) = section(|report| {
        let row = &mut report.findings[0];
        row.review.outlier_reason = Some(OutlierReason::DifferentObject);
        let candidate = EscalationCandidate {
            key: row.site_key.clone(),
            node_id: row.group_path[1].clone(),
            reason: EscalationReason::NeedsMoreCode,
            severity: row.severity.clone(),
            stage2_severity: None,
            stage2_rank: 1,
            global_rank: 1,
            slot: 0,
            escalated: false,
            over_budget_reason: None,
            why: "the helper is elsewhere".to_string(),
            held: false,
            lane: Default::default(),
        };
        report.tree.as_mut().expect("a tree").candidates = vec![candidate];
    });
    assert!(row.markers.contains(&Marker::Outlier), "{:?}", row.markers);
    for sentence in [
        escalation_sentence(EscalationReason::NeedsMoreCode),
        outlier_sentence(OutlierReason::DifferentObject),
        marker_sentence(Marker::Escalated),
        marker_sentence(Marker::Outlier),
    ] {
        assert!(text.contains(sentence), "{sentence} is not in {text}");
    }
    let on_row: Vec<&str> = words_on_row(&row).iter().map(|w| w.sentence).collect();
    for w in all_words() {
        assert_eq!(
            text.contains(w.sentence),
            on_row.contains(&w.sentence),
            "{:?} {}",
            w.place,
            w.word
        );
    }
    assert!(text.contains("Flags on the texts of the row's group: none."));
    // It rides with every question about the row.
    assert!(text.len() < 2_500, "{} characters", text.len());
}

/// The two rows the engine puts on the list of rows to look at without any reviewer: a severity a
/// floor raised after the review, and a quote that was not found. The assistant explains the words
/// with these sentences, so none of them may say that the second AI reviewer asked for a look.
#[test]
fn a_row_the_engine_put_on_the_list_is_not_said_to_come_from_a_reviewer() {
    let raised = |f: &mut crate::onboard::Finding| {
        f.captures.insert(
            crate::ai_audit::STAGE1_CAPTURE.to_string(),
            serde_json::json!({"real": "yes", "reason": "reachable", "severity": "medium"})
                .to_string(),
        );
    };
    let unfound = |f: &mut crate::onboard::Finding| {
        f.captures.insert(
            crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
            "true".to_string(),
        );
    };
    type Mark = fn(&mut crate::onboard::Finding);
    let cases: [(Mark, EscalationReason); 2] = [
        (raised, EscalationReason::ConflictingVerdicts),
        (unfound, EscalationReason::EvidenceUnverified),
    ];
    for (mark, reason) in cases {
        let (row, text) = section(|report| {
            mark(&mut report.findings[0]);
            let tree = report.tree.as_mut().expect("a tree");
            tree.candidates = crate::review_tree::rank_candidates(
                &tree.nodes,
                &report.findings,
                &Default::default(),
            )
            .candidates;
        });
        assert!(
            row.markers.contains(&Marker::Escalated),
            "{:?}",
            row.markers
        );
        assert!(text.contains(escalation_sentence(reason)), "{text}");
        for claim in ["second AI reviewer", "two AI reviewers", "asks you"] {
            assert!(!text.contains(claim), "{reason:?}: {claim:?} in {text}");
        }
    }
}

/// One explanation can leave out many names, and each is a flag on the row: six go along, with their
/// sentence once.
#[test]
fn many_flags_on_the_row_itself_are_cut_and_share_their_sentence() {
    let (row, _) = section(|_| {});
    let mut row = row;
    row.review_flags = (0..40)
        .map(|n| flag_words(&format!("unverified_name:some_long_name_{n}")))
        .collect();
    let text = words_section(&row, &[]);
    assert_eq!(text.matches("some_long_name_").count(), MAX_FLAGS, "{text}");
    assert_eq!(
        text.matches(flag_sentence("unverified_name").unwrap())
            .count(),
        1,
        "{text}"
    );
    assert!(text.contains("and 34 more flags on this row"), "{text}");
    assert!(text.len() < 2_500, "{} characters", text.len());
}

/// Every flag the server can put on a row or a group has a sentence of its own. The names of the
/// row flags are read from the source that declares them, so a new one fails here.
#[test]
fn every_flag_the_server_writes_has_a_sentence() {
    let declared: Vec<&str> = include_str!("../review_flags.rs")
        .lines()
        .filter_map(|l| l.strip_prefix("pub const "))
        .filter(|l| !l.starts_with("REVIEW_FLAGS_CAPTURE"))
        .filter_map(|l| l.split('"').nth(1))
        .collect();
    assert_eq!(declared.len(), 5, "{declared:?}");
    let mut flags: Vec<String> = declared.iter().map(|f| f.to_string()).collect();
    for flag in [
        crate::junk_finding::WordingFlag::PlaceholderLead,
        crate::junk_finding::WordingFlag::PlaceholderFinding,
    ] {
        flags.push(flag.flag().to_string());
    }
    // The names the group review and the prose checks push, read from their source the same way.
    for source in [
        include_str!("../ai_audit/group_review.rs"),
        include_str!("../report_export/prose_checks.rs"),
    ] {
        for line in source.lines().map(str::trim) {
            let Some((name, _)) = line
                .split_once('"')
                .and_then(|(_, rest)| rest.split_once(":{"))
            else {
                continue;
            };
            let is_name =
                name.contains('_') && name.chars().all(|c| c.is_ascii_lowercase() || c == '_');
            if is_name
                && (line.contains("flags.push(")
                    || line.contains("format!(")
                    || line.starts_with('"'))
            {
                flags.push(name.to_string());
            }
        }
    }
    for name in [
        "summary_count_mismatch",
        "summary_omits_member",
        "read_in_part",
    ] {
        assert!(
            flags.iter().any(|f| f == name),
            "{name} was not read: {flags:?}"
        );
    }
    let checks = |f: &str| flag_sentence(f).or_else(|| flag_sentence(&format!("summary:{f}")));
    for flag in &flags {
        assert!(checks(flag).is_some(), "the flag {flag} has no sentence");
    }
    assert!(all_words().iter().any(|w| w.place == WordPlace::Flag));
}
