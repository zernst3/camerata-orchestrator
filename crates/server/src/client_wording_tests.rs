use std::collections::HashMap;

use camerata_api_types::edits::{Edit, EditField};

use super::*;
use crate::onboard::SealedReport;
use crate::report_export::{apply_overlay, summary_fingerprint};
use crate::review_tree::{
    build_tree, Outlier, OutlierBy, OutlierReason, ReviewTree, ToolMap, TreeNode,
};

const SEP: &str = crate::ai_audit::HEADLINE_SEP;

fn row(path: &str, line: usize, detail: &str) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: "ARCH-LAYERS-1".to_string(),
        severity: "medium".to_string(),
        snippet: format!("call({path}:{line})"),
        detail: detail.to_string(),
        ..Finding::default()
    }
}

/// A report whose one rule group and two rows hold the AI texts `change` puts in them.
pub(super) fn report(change: impl FnOnce(&mut Vec<Finding>, &mut ReviewTree)) -> SealedReport {
    let mut findings = vec![
        row(
            "src/a.ts",
            3,
            &format!("Two ways{SEP}Two files do it in two ways."),
        ),
        row(
            "src/b.ts",
            9,
            &format!("Two ways{SEP}The second file does it by hand."),
        ),
    ];
    crate::inspections::backfill_site_keys(&mut findings);
    let mut tree = build_tree(&mut findings, &mut [], None, &ToolMap::builtin(), "run-1");
    change(&mut findings, &mut tree);
    let mut report = crate::release_gate::tests::scan_report();
    report.findings = findings;
    report.tree = Some(tree);
    report.seal()
}

pub(super) fn group(tree: &mut ReviewTree) -> &mut TreeNode {
    let mut groups = tree
        .nodes
        .iter_mut()
        .filter(|n| n.level == NodeLevel::Subgroup);
    groups.next().expect("a rule group")
}

fn exported(sealed: &SealedReport, edits: &[Edit]) -> (ScanReport, Vec<WordToChange>) {
    let reviewed = apply_overlay(sealed, &[], edits, &[]);
    let listed = words_to_change(&reviewed);
    let copy = reviewed.in_todays_words();
    let report: &ScanReport = copy.report();
    (report.clone(), listed)
}

pub(super) fn edit(key: &str, field: EditField, new: &str, fingerprint: String) -> Edit {
    Edit {
        id: format!("edit-{key}-{}", field.wire_name()),
        key: key.to_string(),
        field,
        old: String::new(),
        new: new.to_string(),
        reason: String::new(),
        by: "reviewer".to_string(),
        at: "2026-12-25T12:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: fingerprint,
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

/// An export rewrites no such text by itself: the reviewer sees each one in the list and decides.
#[test]
fn an_export_lists_a_text_of_an_older_inspection_and_does_not_reword_it() {
    let sealed = report(|rows, tree| {
        rows[0].detail = format!("Shared module{SEP}It conforms to the accepted way.");
        group(tree).label = "Conformance note, no violation".to_string();
    });
    let (mut report, listed) = exported(&sealed, &[]);
    let texts: Vec<&str> = listed.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Conformance note, no violation",
            "It conforms to the accepted way."
        ]
    );
    assert_eq!(report.findings[0].detail, sealed.findings[0].detail);
    let node = group(report.tree.as_mut().expect("a tree"));
    assert_eq!(node.label, "Conformance note, no violation");
}

/// Every text a client's file prints is listed and can be changed: the explanation the reviewer had
/// edited in the table before, the technical reason of a row and the title of a finding merged
/// into another.
#[tokio::test]
async fn a_text_changed_in_the_window_reaches_the_package_wherever_it_is_printed() {
    const EDITED: &str = "My words on compliance in the table.";
    const WHY: &str = "The technical words on compliance.";
    const MERGED: &str = "A merged title on compliance";
    let sealed = report(|rows, _| {
        rows[0]
            .captures
            .insert(FINDER_WHY_CAPTURE.to_string(), WHY.to_string());
        let first = &mut rows[0];
        let site = crate::onboard::MergedLocation::site(
            &first.repo,
            &first.path,
            first.line,
            "ARCH-OTHER-1",
            "call()",
            false,
        );
        first
            .also_locations
            .push(site.with_rating("medium", MERGED));
    });
    let first = &sealed.findings[0];
    let edits = [edit(
        &first.site_key,
        EditField::Detail,
        EDITED,
        camerata_api_types::fingerprint::fingerprint(&first.rule_id, &first.snippet),
    )];
    let (_, listed) = exported(&sealed, &edits);
    let texts: Vec<&str> = listed.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(texts, [EDITED, WHY, MERGED]);

    let new = |old: &str| old.replace("compliance", "the agreed way");
    let records = [EDITED, WHY, MERGED].map(|old| record(old, Some(&new(old))));
    let reviewed = apply_overlay(&sealed, &[], &edits, &[]).with_client_texts(&records);
    assert_eq!(words_to_change(&reviewed), vec![]);
    let row = &reviewed.report().findings[0];
    assert!(row.detail.ends_with(&new(EDITED)), "{}", row.detail);
    assert_eq!(row.captures[FINDER_WHY_CAPTURE], new(WHY));
    assert_eq!(row.also_locations[0].headline, new(MERGED));

    let package = crate::release_gate::build_product_package_with_stem(
        &reviewed,
        None,
        &crate::release_gate::tests::client_options(),
        "acme-inspection",
    )
    .await
    .expect("the package builds");
    let released = crate::release_gate::release(package).unwrap_or_else(|e| panic!("{e}"));
    let left: Vec<_> = released.report.warnings().collect();
    assert!(left.is_empty(), "{left:?}");
    let entries = crate::release_gate::read_zip_entries(&released.bytes).expect("a zip");
    let json = String::from_utf8_lossy(&entries["json/inspection.json"]).into_owned();
    assert!(json.contains(&new(EDITED)), "the new words are printed");
    assert!(!json.contains(EDITED), "the old ones are not");
}

/// A rule group's name, cause and differences can be changed on no screen but the export's own
/// window: they are listed there and kept, once each, though the group's rows repeat them.
#[test]
fn the_texts_of_a_rule_group_are_listed_once_and_kept() {
    let sealed = report(|rows, tree| {
        let node = group(tree);
        node.label = "Privacy compliance".to_string();
        node.cause = Some("Both hinder GDPR compliance.".to_string());
        node.outliers = vec![Outlier {
            key: rows[1].site_key.clone(),
            reason: OutlierReason::Stage2Outlier,
            by: OutlierBy::Model,
            why: "This one touches HIPAA compliance.".to_string(),
        }];
        rows[0].review.subgroup_label = "Privacy compliance".to_string();
        rows[0].review.subgroup_cause = "Both hinder GDPR compliance.".to_string();
    });
    let (mut report, listed) = exported(&sealed, &[]);
    let seen: Vec<(WordToChangeField, &str, usize)> = listed
        .iter()
        .map(|w| (w.field, w.text.as_str(), w.more_places))
        .collect();
    assert_eq!(
        seen,
        [
            (WordToChangeField::GroupName, "Privacy compliance", 0),
            (
                WordToChangeField::GroupCause,
                "Both hinder GDPR compliance.",
                0
            ),
            (
                WordToChangeField::GroupDifference,
                "This one touches HIPAA compliance.",
                0
            ),
        ]
    );
    assert_eq!(
        report.findings[0].review.subgroup_label,
        "Privacy compliance"
    );
    let node = group(report.tree.as_mut().expect("a tree"));
    assert_eq!(node.cause.as_deref(), Some("Both hinder GDPR compliance."));
}

/// A real statement about compliance is the reviewer's to change: it is listed, never reworded.
#[test]
fn a_refused_word_a_person_can_change_is_listed_with_its_place_and_kept() {
    let mut node_id = String::new();
    let sealed = report(|rows, tree| {
        rows[1].captures.insert(
            FINDER_BUSINESS_CAPTURE.to_string(),
            "This complicates privacy compliance.".to_string(),
        );
        let node = group(tree);
        node.why_business = Some("It makes any compliance review harder.".to_string());
        node_id = node.id.clone();
    });
    let (report, listed) = exported(&sealed, &[]);
    let seen: Vec<(&str, WordToChangeField, &str)> = listed
        .iter()
        .map(|w| (w.place.as_str(), w.field, w.word.as_str()))
        .collect();
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert_eq!(seen[0].1, WordToChangeField::WhyBusiness);
    assert_eq!((listed[0].key.as_str(), &listed[0].node_id), ("", &node_id));
    assert_eq!(
        seen[1],
        ("src/b.ts:9", WordToChangeField::Business, "compliance")
    );
    assert_eq!(listed[1].key, sealed.findings[1].site_key);
    assert!(listed[1].text.contains("privacy compliance"), "{listed:?}");
    assert_eq!(
        report.findings[1].captures[FINDER_BUSINESS_CAPTURE],
        "This complicates privacy compliance."
    );
}

/// What the reviewer typed is theirs: not reworded, and listed when it holds such a word.
#[test]
fn the_reviewers_own_text_is_never_reworded() {
    let sealed = report(|_, tree| {
        group(tree).why_business = Some("The old words.".to_string());
    });
    let first = &sealed.findings[0];
    let mut tree = sealed.tree.clone().expect("a tree");
    let node = group(&mut tree).id.clone();
    // Two texts: the same one twice would be listed once.
    let mine = "The call conforms to the rule.";
    let of_the_row = "This call conforms to the rule.";
    let edits = [
        edit(
            &first.site_key,
            EditField::Detail,
            of_the_row,
            camerata_api_types::fingerprint::fingerprint(&first.rule_id, &first.snippet),
        ),
        edit(
            &node,
            EditField::WhyBusiness,
            mine,
            summary_fingerprint("The old words."),
        ),
    ];
    let (mut report, listed) = exported(&sealed, &edits);
    assert!(
        report.findings[0].detail.ends_with(of_the_row),
        "{}",
        report.findings[0].detail
    );
    let kept = group(report.tree.as_mut().expect("a tree"))
        .why_business
        .clone();
    assert_eq!(kept.as_deref(), Some(mine));
    let fields: Vec<WordToChangeField> = listed.iter().map(|w| w.field).collect();
    assert_eq!(
        fields,
        [WordToChangeField::WhyBusiness, WordToChangeField::Detail]
    );
    assert!(listed.iter().all(|w| w.word == "conforms"), "{listed:?}");
}

/// End to end: the texts of the real inspection that could not be exported (2026-12-25) come out
/// as a package. A text that still holds a word never stops one: the gate names it as a warning,
/// for exactly the texts the list names, until the reviewer changes or accepts it.
#[tokio::test]
async fn a_word_never_stops_the_package_and_is_named_until_it_is_changed_or_accepted() {
    const WORD: &str = "It is harder for anyone checking compliance.";
    const NEW: &str = "It is harder for anyone who reads \u{2014} or checks \u{2014} the code.";
    let accepted = record(WORD, None);
    let changed = record(WORD, Some(NEW));
    for (business, records, warned, printed) in [
        (
            "Each release is easier to follow.",
            vec![],
            false,
            "easier to follow",
        ),
        (WORD, vec![], true, "checking compliance"),
        (WORD, vec![accepted], false, "checking compliance"),
        // The long dashes the reviewer typed would refuse the package: commas are printed.
        (
            WORD,
            vec![changed],
            false,
            "anyone who reads, or checks, the code",
        ),
    ] {
        let sealed = report(|rows, tree| {
            rows[0]
                .captures
                .insert(FINDER_BUSINESS_CAPTURE.to_string(), business.to_string());
            let node = group(tree);
            node.label = "Agreement note, no violation".to_string();
            node.cause = Some("It pins versions, which matches an accepted way.".to_string());
        });
        let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new())
            .with_client_texts(&records);
        assert_eq!(!words_to_change(&reviewed).is_empty(), warned, "{business}");
        let package = crate::release_gate::build_product_package_with_stem(
            &reviewed,
            None,
            &crate::release_gate::tests::client_options(),
            "acme-inspection",
        )
        .await
        .expect("the package builds");
        let released = crate::release_gate::release(package)
            .unwrap_or_else(|refused| panic!("{business:?}, {records:?}: {refused}"));
        let warnings: Vec<_> = released.report.warnings().collect();
        assert_eq!(!warnings.is_empty(), warned, "{records:?}: {warnings:?}");
        let left = words_left(&released.report);
        assert_eq!(left.is_some_and(|l| l.total == warnings.len()), warned);
        let entries = crate::release_gate::read_zip_entries(&released.bytes).expect("a zip");
        // Why a problem matters to the business stands in the workbook only.
        let workbook = entries.iter().find(|(name, _)| name.ends_with(".xlsx"));
        let (_, workbook) = workbook.expect("a workbook");
        let texts = crate::release_gate::xlsx_strings(workbook).expect("its texts");
        assert!(
            texts.iter().any(|t| t.contains(printed)),
            "{printed:?} is in the package"
        );
    }
}

pub(super) fn record(shown: &str, new: Option<&str>) -> ClientText {
    ClientText {
        shown: shown.to_string(),
        new: new.map(str::to_string),
        accepted: new.is_none(),
        by: "reviewer".to_string(),
        at: "2026-12-25T12:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
    }
}

/// The reviewer answers the text they read, which is the one an export prints (with places for
/// numbers). Their text goes in for that one only, wherever it stands, is never reworded
/// after, and counts as no edit of a finding.
#[test]
fn a_text_the_reviewer_wrote_stands_in_every_place_of_the_one_it_replaces_and_in_no_other() {
    let ai = "It conforms to the accepted way and eases a compliance review.";
    let sealed = report(|rows, tree| {
        rows[0].detail = format!("First{SEP}{ai}");
        rows[1].detail = format!("Second{SEP}{ai}");
        rows[1].fix_specific = Some(String::new());
        group(tree).why_technical = Some("The calls differ.".to_string());
    });
    let (_, listed) = exported(&sealed, &[]);
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(
        (listed[0].more_places, listed[0].field),
        (1, WordToChangeField::Detail)
    );
    let mine = "It conforms to our rule.";
    let records = [record(&listed[0].text, Some(mine))];
    let reviewed = apply_overlay(&sealed, &[], &[], &[]).with_client_texts(&records);
    assert!(reviewed.applied_edits().is_empty());
    // On the review screens and in the package alike.
    for report in [reviewed.report(), reviewed.in_todays_words().report()] {
        assert_eq!(report.findings[0].detail, format!("First{SEP}{mine}"));
        assert_eq!(report.findings[1].detail, format!("Second{SEP}{mine}"));
        assert_eq!(report.findings[1].fix_specific.as_deref(), Some(""));
        let node = report.tree.as_ref().expect("a tree");
        let node = node.nodes.iter().find(|n| n.level == NodeLevel::Subgroup);
        let why = node.and_then(|n| n.why_technical.as_deref());
        assert_eq!(why, Some("The calls differ."));
    }
    // It holds a word itself, so it waits too, and accepting it settles it.
    let waiting = words_to_change(&reviewed);
    assert_eq!(
        (waiting.len(), waiting[0].text.as_str()),
        (1, mine),
        "{waiting:?}"
    );
    let mut settled = records[0].clone();
    settled.accepted = true;
    let reviewed = apply_overlay(&sealed, &[], &[], &[]).with_client_texts(&[settled]);
    assert_eq!(words_to_change(&reviewed), vec![]);
}

/// The reviewer writes the same text in place of two, with a long dash. They read it once, as the
/// client's files print it, so accepting it settles both places and changing it changes both.
#[test]
fn one_text_written_in_place_of_two_is_accepted_and_changed_in_both_places() {
    let texts = [
        "It conforms to the way of the app.",
        "This is a conformance note.",
    ];
    let sealed = report(|rows, _| {
        rows[0].detail = format!("First{SEP}{}", texts[0]);
        rows[1].detail = format!("Second{SEP}{}", texts[1]);
        rows[1].fix_specific = Some(String::new());
    });
    let dir = tempfile::tempdir().unwrap();
    let store = crate::edits::EditStore::at(dir.path().to_path_buf());
    let ctx = || crate::edits::EditCtx {
        now: "2026-12-26T10:00:00Z",
        run_id: "insp-1",
    };
    let choose = |shown: &str, new: Option<&str>| {
        let choice = camerata_api_types::review_view::ClientTextChoice {
            shown: shown.to_string(),
            new: new.map(str::to_string),
        };
        store
            .record_client_texts("p", &[choice], "", ctx())
            .expect("the choice is kept");
        apply_overlay(&sealed, &[], &[], &[]).with_client_texts(&store.client_texts("p"))
    };
    choose(texts[0], Some("It conforms \u{2014} as agreed."));
    let reviewed = choose(texts[1], Some("It conforms \u{2014} as agreed."));
    let waiting = words_to_change(&reviewed);
    assert_eq!(
        (waiting.len(), waiting[0].more_places),
        (1, 1),
        "{waiting:?}"
    );
    let shown = waiting[0].text.clone();
    assert!(!shown.contains('\u{2014}'), "{shown}");

    let accepted = choose(&shown, None);
    assert_eq!(words_to_change(&accepted), vec![]);

    let changed = choose(&shown, Some("It follows the rule."));
    let details: Vec<_> = changed.report().findings[..2]
        .iter()
        .map(|f| f.detail.as_str())
        .collect();
    assert_eq!(
        details,
        [
            format!("First{SEP}It follows the rule."),
            format!("Second{SEP}It follows the rule.")
        ]
    );
}

/// The reason of a decision is listed and changed only when the package prints it; the record the
/// store holds keeps the reviewer's words.
#[test]
fn a_reason_the_client_reads_can_be_changed_and_an_internal_one_is_left_alone() {
    let reason = "Agreed with the compliance team.";
    let decision = |state, key: &str| Decision {
        id: format!("d-{key}"),
        key: key.to_string(),
        state,
        reason: reason.to_string(),
        scope: camerata_api_types::decisions::Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "reviewer".to_string(),
        decided_at: "2026-12-25T12:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: String::new(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        revoked_at: None,
        ruling_scope: None,
        kept_own: Vec::new(),
        replaces: None,
    };
    let sealed = report(|_, _| {});
    let keys: Vec<String> = sealed.findings.iter().map(|f| f.site_key.clone()).collect();
    let decisions = vec![
        decision(DecisionState::FalsePositive, &keys[0]),
        decision(DecisionState::Ignored, &keys[1]),
    ];
    let listed = words_to_change(&apply_overlay(&sealed, &decisions, &[], &[]));
    let reasons = |l: &[WordToChange]| {
        l.iter()
            .filter(|w| w.field == WordToChangeField::DecisionReason)
            .map(|w| (w.text.clone(), w.more_places))
            .collect::<Vec<_>>()
    };
    assert_eq!(reasons(&listed), [(reason.to_string(), 0)], "{listed:?}");
    let records = [record(reason, Some("Agreed with the team."))];
    let changed = with_client_reasons(decisions, &records);
    assert_eq!(changed[0].reason, "Agreed with the team.");
    assert_eq!(changed[1].reason, reason, "no client reads this one");
    let reviewed = apply_overlay(&sealed, &changed, &[], &[]).with_client_texts(&records);
    assert_eq!(reasons(&words_to_change(&reviewed)), []);
}

/// The places left go into a response header, which holds ASCII only.
#[test]
fn the_places_left_survive_a_response_header() {
    let left = camerata_api_types::review_view::WordsLeft {
        total: 1,
        first: vec![camerata_api_types::review_view::WordLeft {
            file: "README.txt".to_string(),
            location: "line 1".to_string(),
            around: "caf\u{e9} \u{1f600} \"compliance\"".to_string(),
        }],
    };
    let sent = ascii(&serde_json::to_string(&left).expect("json"));
    assert!(sent.is_ascii());
    assert!(axum::http::HeaderValue::from_str(&sent).is_ok());
    assert_eq!(
        serde_json::from_str::<camerata_api_types::review_view::WordsLeft>(&sent).expect("json"),
        left
    );
}

/// "problem 4" within quotation marks is the client's own text, and stays as it is.
#[test]
fn a_problem_number_in_a_quoted_text_is_left_alone() {
    let sealed = report(|rows, _| {
        for (row, n) in rows.iter_mut().zip(["4", "9"]) {
            let part = (FINDER_PIECE_CAPTURE.to_string(), "part-1".to_string());
            let number = (FINDER_PROBLEM_CAPTURE.to_string(), n.to_string());
            row.captures.extend([part, number]);
        }
        rows[1].detail = format!("Total{SEP}The page says \"Solved, see problem 4\" (problem 4).");
    });
    let (report, _) = exported(&sealed, &[]);
    let f = report.findings.iter().find(|f| f.path == "src/b.ts");
    assert_eq!(
        f.expect("the second row").detail,
        format!("Total{SEP}The page says \"Solved, see problem 4\" (src/a.ts:3).")
    );
}

/// The client has no list with the AI's numbers: a sentence that uses one names the place.
#[test]
fn a_problem_named_by_the_ais_number_is_named_by_its_place() {
    let numbered = |f: &mut Finding, piece: &str, n: &str| {
        f.captures
            .insert(FINDER_PIECE_CAPTURE.to_string(), piece.to_string());
        f.captures
            .insert(FINDER_PROBLEM_CAPTURE.to_string(), n.to_string());
    };
    let sealed = report(|rows, _| {
        numbered(&mut rows[0], "part-1", "4");
        numbered(&mut rows[1], "part-1", "9");
        rows[1].detail = format!(
            "Total{SEP}The total (problem 4) is sent on (see problem 4). Together with problem 4 \
             it grows. Nobody checks it (problem 77), which feeds problem 77."
        );
        rows[1].fix_specific = Some("Fix problem 4 first.".to_string());
    });
    let (report, _) = exported(&sealed, &[]);
    let f = report.findings.iter().find(|f| f.path == "src/b.ts");
    let f = f.expect("the second row");
    assert_eq!(
        f.detail,
        format!(
            "Total{SEP}The total (src/a.ts:3) is sent on (see src/a.ts:3). Together with the \
             problem at src/a.ts:3 it grows. Nobody checks it, which feeds another problem."
        )
    );
    assert_eq!(
        f.fix_specific.as_deref(),
        Some("Fix the problem at src/a.ts:3 first.")
    );

    // A number of another part is another problem.
    let sealed = report_of_two_parts(numbered);
    let (report, _) = exported(&sealed, &[]);
    let f = report.findings.iter().find(|f| f.path == "src/b.ts");
    assert!(f
        .expect("the second row")
        .detail
        .ends_with("The total is sent on."));
}

/// The part across the files has one name in every run and every repository, and the AI numbers its
/// problems anew each time: "problem 9" of a new row is no kept row, no row of another repository,
/// and a kept row's "problem 9" is no new one.
#[test]
fn a_problem_number_of_another_run_or_repository_names_no_place() {
    let numbered = |f: &mut Finding, n: &str| {
        for (name, value) in [
            (FINDER_PIECE_CAPTURE, "joints"),
            (FINDER_PROBLEM_CAPTURE, n),
        ] {
            f.captures.insert(name.to_string(), value.to_string());
        }
    };
    let said = |n: u32| format!("Total{SEP}The total (problem {n}) is sent on.");
    let detail_of = |sealed: &SealedReport, path: &str| {
        let (report, _) = exported(sealed, &[]);
        let f = report.findings.iter().find(|f| f.path == path);
        f.expect("the row").detail.clone()
    };
    // `src/a.ts` was kept from an earlier run, where it was problem 9.
    let after_a_rescan = report(|rows, _| {
        numbered(&mut rows[0], "9");
        rows[0].detail = said(4);
        rows[0]
            .captures
            .insert("carried_from".to_string(), "aaa1111".to_string());
        numbered(&mut rows[1], "4");
        rows[1].detail = said(9);
    });
    for path in ["src/a.ts", "src/b.ts"] {
        let detail = detail_of(&after_a_rescan, path);
        assert!(detail.ends_with("The total is sent on."), "{detail}");
    }
    let of_two_repositories = report(|rows, _| {
        numbered(&mut rows[0], "9");
        numbered(&mut rows[1], "4");
        rows[1].repo = "acme/lib".to_string();
        rows[1].detail = said(9);
    });
    let detail = detail_of(&of_two_repositories, "src/b.ts");
    assert!(detail.ends_with("The total is sent on."), "{detail}");
}

fn report_of_two_parts(numbered: impl Fn(&mut Finding, &str, &str)) -> SealedReport {
    report(|rows, _| {
        numbered(&mut rows[0], "part-1", "4");
        numbered(&mut rows[1], "part-2", "4x");
        rows[1].detail = format!("Total{SEP}The total (problem 4) is sent on.");
    })
}
