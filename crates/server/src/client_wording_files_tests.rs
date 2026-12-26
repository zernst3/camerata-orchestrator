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

fn false_positive(key: &str, reason: &str) -> Decision {
    serde_json::from_value(serde_json::json!({
        "id": "d-1", "key": key, "state": DecisionState::FalsePositive, "reason": reason,
        "scope": "site", "decided_by": "reviewer", "decided_at": "2026-12-25T12:00:00Z",
        "run_id": "insp-1", "engine_version": ""
    }))
    .expect("a decision")
}

#[tokio::test]
async fn every_text_the_window_changes_is_changed_in_every_file_that_carries_it() {
    let sealed = report(|rows, tree| {
        let node = group(tree);
        node.label = text("group name");
        node.cause = Some(text("group cause"));
        node.summary = Some(text("group summary"));
        node.why_business = Some(text("group business reason"));
        node.why_technical = Some(text("group technical reason"));
        node.outliers = vec![Outlier {
            site_key: rows[1].site_key.clone(),
            why: text("group difference"),
            reason: OutlierReason::DifferentObject,
            by: OutlierBy::Model,
        }];
        let row = &mut rows[0];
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
    });
    let (first, second) = (&sealed.findings[0], &sealed.findings[1]);
    let print = camerata_api_types::fingerprint::fingerprint(&first.rule_id, &first.snippet);
    let by_hand = |field, words: &str| edit(&first.site_key, field, &text(words), print.clone());
    let ruled_out = [false_positive(&second.site_key, &text("decision reason"))];
    let cases: [(&str, Vec<Decision>, Vec<Edit>); 3] = [
        ("the AI's texts", vec![], vec![]),
        ("a ruled out row", ruled_out.to_vec(), vec![]),
        (
            "the reviewer's texts",
            vec![],
            vec![
                by_hand(EditField::Headline, "edited headline"),
                by_hand(EditField::Detail, "edited detail"),
                by_hand(EditField::Fix, "edited fix"),
                by_hand(EditField::Business, "edited business impact"),
            ],
        ),
    ];
    let mut wrong = Vec::new();
    for (case, decisions, edits) in &cases {
        let (mut listed, before) = files(&sealed, decisions, edits, &[]).await;
        listed.extend(decisions.iter().map(|d| d.reason.clone()));
        listed.sort();
        listed.dedup();
        assert!(listed.len() > 5, "{case}: {listed:?}");
        let records: Vec<ClientText> = listed
            .iter()
            .map(|old| record(old, Some(&changed(old))))
            .collect();
        let (_, after) = files(&sealed, decisions, edits, &records).await;
        for old in &listed {
            let (had, has) = (holding(&before, old), holding(&after, &changed(old)));
            let left = holding(&after, old);
            println!("{case}: {old}: {had:?}");
            if had != has || !left.is_empty() {
                wrong.push(format!(
                    "{case}: {old}\n  was in {had:?}\n  changed in {has:?}\n  still in {left:?}"
                ));
            }
        }
        // No file holds a text the window does not list.
        for (name, held) in &after {
            for at in held.match_indices("Old words of the ") {
                let words: String = held[at.0..].chars().take(60).collect();
                wrong.push(format!("{case}: {name} still holds: {words}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
