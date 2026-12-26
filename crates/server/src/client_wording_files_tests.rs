//! A text changed for the client is changed in every file that carries it: each text the wording
//! window can change, against every file of the package and the PDF's source.

use std::collections::BTreeMap;

use camerata_api_types::decisions::{Decision, DecisionState};
use camerata_api_types::edits::{Edit, EditField};

use super::tests::{edit, group, record, report};
use super::*;
use crate::edits::ClientText;
use crate::report_export::{apply_overlay, build_report_json, render_data_json};
use crate::review_tree::{Outlier, OutlierBy, OutlierReason};

const SEP: &str = crate::ai_audit::HEADLINE_SEP;

/// The name every text of this test starts with, so a file can be searched for it.
fn text(of: &str) -> String {
    format!("Old words of the {of} here")
}

fn changed(old: &str) -> String {
    old.replace("Old words", "New words")
}

/// Every file of the package `decisions` and `edits` give, as text, with the PDF's source.
async fn files(
    sealed: &SealedReport,
    decisions: &[Decision],
    edits: &[Edit],
    texts: &[ClientText],
) -> (Vec<String>, BTreeMap<String, String>) {
    let decisions = with_client_reasons(decisions.to_vec(), texts);
    let reviewed = apply_overlay(sealed, &decisions, edits, &[]).with_client_texts(texts);
    let mut listed = Vec::new();
    let mut printed: ScanReport = reviewed.printed().as_scan_report().clone();
    each_text(&mut printed, &mut |_, text, _| {
        if text.contains(" words of the ") {
            listed.push(text.clone());
        }
    });
    let options = crate::release_gate::tests::client_options();
    let data = render_data_json(&build_report_json(
        &reviewed.in_todays_words(),
        None,
        &options,
    ))
    .expect("the PDF's source");
    let package = crate::release_gate::build_product_package_with_stem(
        &reviewed,
        None,
        &options,
        "acme-inspection",
    )
    .await
    .expect("the package builds");
    let released = crate::release_gate::release(package).unwrap_or_else(|e| panic!("{e}"));
    let mut files = BTreeMap::from([("the PDF's source".to_string(), data)]);
    for (name, bytes) in crate::release_gate::read_zip_entries(&released.bytes).expect("a zip") {
        let text = if name.ends_with(".pdf") {
            continue;
        } else if name.ends_with(".xlsx") {
            crate::release_gate::read_zip_entries(&bytes)
                .expect("a workbook")
                .values()
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect()
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        files.insert(name, text);
    }
    (listed, files)
}

/// The files that hold `text`.
fn holding<'f>(files: &'f BTreeMap<String, String>, text: &str) -> Vec<&'f str> {
    files
        .iter()
        .filter(|(_, held)| held.contains(text))
        .map(|(name, _)| name.as_str())
        .collect()
}

fn decision(key: &str, state: DecisionState, reason: &str) -> Decision {
    serde_json::from_value(serde_json::json!({
        "id": "d-1", "key": key, "state": state, "reason": reason,
        "scope": "site", "decided_by": "reviewer", "decided_at": "2026-12-25T12:00:00Z",
        "run_id": "insp-1", "engine_version": ""
    }))
    .expect("a decision")
}

/// The report whose first row and rule group hold a text in every field, at `severity`, as `kind`.
fn every_field_filled(severity: &str, kind: serde_json::Value) -> SealedReport {
    report(|rows, tree| {
        let node = group(tree);
        node.label = text("group name");
        node.cause = Some(text("group cause"));
        node.summary = Some(text("group summary"));
        node.why_business = Some(text("group business reason"));
        node.why_technical = Some(text("group technical reason"));
        node.outliers = vec![Outlier {
            key: rows[1].site_key.clone(),
            why: text("group difference"),
            reason: OutlierReason::DifferentObject,
            by: OutlierBy::Model,
        }];
        let row = &mut rows[0];
        row.severity = severity.to_string();
        row.kind = serde_json::from_value(kind).expect("a kind");
        row.detail = format!("{}{SEP}{}", text("headline"), text("detail"));
        row.fix_specific = Some(text("fix"));
        row.calibration_rationale = Some(text("rating reason"));
        for (name, words) in [
            (FINDER_BUSINESS_CAPTURE, "business impact"),
            (FINDER_WHY_CAPTURE, "technical reason"),
        ] {
            row.captures.insert(name.to_string(), text(words));
        }
        let site = crate::onboard::MergedLocation::site(
            &row.repo,
            &row.path,
            row.line,
            "ARCH-OTHER-1",
            "call()",
            false,
        );
        row.also_locations
            .push(site.with_rating("medium", &text("merged headline")));
    })
}

#[tokio::test]
async fn every_text_the_window_changes_is_changed_in_every_file_that_carries_it() {
    let defect = || serde_json::json!({ "kind": "defect" });
    let departure = serde_json::json!({
        "kind": "deviation", "deviating_sites": 1, "convention_label": "The usual way"
    });
    let convention = serde_json::json!({
        "kind": "convention_observed", "convention_option_id": "o",
        "convention_label": "The usual way", "exception_count": 0
    });
    let medium = every_field_filled("medium", defect());
    let first = &medium.findings[0];
    let print = camerata_api_types::fingerprint::fingerprint(&first.rule_id, &first.snippet);
    let by_hand = |field, words: &str| edit(&first.site_key, field, &text(words), print.clone());
    let decided = |state, reason: &str| vec![decision(&first.site_key, state, reason)];
    let edited = vec![
        by_hand(EditField::Headline, "edited headline"),
        by_hand(EditField::Detail, "edited detail"),
        by_hand(EditField::Fix, "edited fix"),
        by_hand(EditField::Business, "edited business impact"),
    ];
    let seen = || decided(DecisionState::Confirmed, "read it");
    let cases = [
        ("the AI's texts", medium.clone(), vec![], vec![]),
        ("the reviewer's texts", medium.clone(), vec![], edited),
        (
            "a row beside a ruled out one",
            medium.clone(),
            vec![decision(
                &medium.findings[1].site_key,
                DecisionState::FalsePositive,
                &text("decision reason"),
            )],
            vec![],
        ),
        (
            "a critical row",
            every_field_filled("critical", defect()),
            seen(),
            vec![],
        ),
        (
            "a departure",
            every_field_filled("medium", departure),
            seen(),
            vec![],
        ),
        (
            "a convention",
            every_field_filled("info", convention),
            vec![],
            vec![],
        ),
    ];
    let mut wrong = Vec::new();
    for (case, sealed, decisions, edits) in &cases {
        let (mut listed, before) = files(sealed, decisions, edits, &[]).await;
        listed.extend(decisions.iter().map(|d| d.reason.clone()));
        listed.retain(|text| text.starts_with("Old words"));
        listed.sort();
        listed.dedup();
        assert!(listed.len() > 5, "{case}: {listed:?}");
        let records: Vec<ClientText> = listed
            .iter()
            .map(|old| record(old, Some(&changed(old))))
            .collect();
        let (_, after) = files(sealed, decisions, edits, &records).await;
        for old in &listed {
            let (had, has) = (holding(&before, old), holding(&after, &changed(old)));
            println!("{case}: {old}: {had:?}");
            if had != has {
                wrong.push(format!(
                    "{case}: {old}\n  was in {had:?}\n  changed in {has:?}"
                ));
            }
        }
        // Neither a file that keeps an old text, nor one with a text the window does not list.
        for (name, held) in &after {
            for (at, _) in held.match_indices("Old words of the ") {
                let words: String = held[at..].chars().take(60).collect();
                wrong.push(format!("{case}: {name} still holds: {words}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
