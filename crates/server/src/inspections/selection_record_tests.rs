//! #1602: a new inspection keeps the rule selection its scan ran, exactly, marked recorded; a
//! selection is written once.

use tempfile::TempDir;

use super::{InspectionEntry, InspectionKind, InspectionStore, SelectedRule, SelectionSource};
use crate::onboard::{AuditedRef, ScanReport};
use crate::AppState;

const API: &str = "acme/api";
const WEB: &str = "acme/web";

fn finished(ran: &[crate::onboard::SelectedRule]) -> ScanReport {
    let mut r = ScanReport::gated(&[API.to_string(), WEB.to_string()]);
    r.gated = false;
    r.message = None;
    r.provenance.audited_refs = [API, WEB]
        .iter()
        .map(|repo| AuditedRef {
            repo: repo.to_string(),
            sha: Some("abc".to_string()),
            ..AuditedRef::default()
        })
        .collect();
    r.provenance.started_at = "2026-12-01T10:00:00Z".to_string();
    r.provenance.finished_at = "2026-12-01T10:00:00Z".to_string();
    // What `audit_repos` does with the selection it ran.
    r.ledger.note_ran_selection(ran);
    r
}

fn ran() -> Vec<crate::onboard::SelectedRule> {
    vec![
        crate::onboard::SelectedRule {
            id: "ACME-RUST-1".to_string(),
            directive: "Do it the b way".to_string(),
            repos: vec![API.to_string()],
        },
        crate::onboard::SelectedRule {
            id: "ACME-ALL-1".to_string(),
            directive: "Everywhere".to_string(),
            repos: Vec::new(),
        },
    ]
}

#[test]
fn a_new_inspection_writes_the_selection_it_ran_as_recorded() {
    let dir = TempDir::new().unwrap();
    let state = AppState::from_data_dir(dir.path());
    let project = state
        .projects
        .create("P", vec![API.to_string(), WEB.to_string()])
        .unwrap();
    state.set_last_scan(project.id.clone(), finished(&ran()));

    let rows = state
        .inspections
        .latest(&project.id)
        .unwrap()
        .selected_rules
        .expect("the inspection keeps its selection");
    let row = |id: &str, repo: &str, directive: &str| SelectedRule {
        id: id.to_string(),
        repo: repo.to_string(),
        directive: directive.to_string(),
        source: SelectionSource::Recorded,
    };
    assert_eq!(
        rows,
        vec![
            row("ACME-RUST-1", API, "Do it the b way"),
            row("ACME-ALL-1", API, "Everywhere"),
            row("ACME-ALL-1", WEB, "Everywhere"),
        ]
    );
    // And it is on disk: a restart reads it back.
    let reopened = InspectionStore::at(dir.path().join("inspections"));
    assert_eq!(
        reopened.latest(&project.id).unwrap().selected_rules,
        Some(rows)
    );
}

#[test]
fn an_entry_saved_before_the_field_loads_with_none_and_a_selection_is_written_once() {
    let dir = TempDir::new().unwrap();
    let store = InspectionStore::at(dir.path().to_path_buf());
    let stored = store
        .append(InspectionEntry::from_report(
            "p",
            finished(&[]),
            InspectionKind::Full,
        ))
        .unwrap();
    let raw = std::fs::read_to_string(store.file_for("p").unwrap()).unwrap();
    assert!(
        !raw.contains("selected_rules"),
        "no field is written while there is none"
    );
    let reopened = InspectionStore::at(dir.path().to_path_buf());
    assert_eq!(reopened.latest("p").unwrap().selected_rules, None);

    let first = vec![SelectedRule {
        id: "ACME-RUST-1".to_string(),
        repo: API.to_string(),
        directive: "d".to_string(),
        source: SelectionSource::Reconstructed {
            fingerprint_verified: true,
            reason: None,
        },
    }];
    assert!(reopened
        .set_selected_rules("p", &stored.id, first.clone())
        .unwrap());
    assert!(
        !reopened
            .set_selected_rules("p", &stored.id, Vec::new())
            .unwrap(),
        "a selection is never replaced"
    );
    assert_eq!(
        InspectionStore::at(dir.path().to_path_buf())
            .latest("p")
            .unwrap()
            .selected_rules,
        Some(first)
    );
    assert!(!reopened
        .set_selected_rules("p", "no-such-id", Vec::new())
        .unwrap());
}
