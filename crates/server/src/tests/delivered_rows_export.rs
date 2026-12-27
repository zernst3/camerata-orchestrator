//! What the export route keeps of a released package and how it names the earlier inspection
//! (#417, #418), and that with the switch off nothing of either exists. Made-up rows only.

use super::rule_snapshot_export::{bytes_of, fixture, live_rules, product, typst_missing, Fx};
use crate::feature_flags::Feature;
use crate::reinspection::delivered::DeliveredList;
use crate::reinspection::earlier::{link, LinkPurpose};
use crate::release_gate::read_zip_entries;

async fn exported(fx: &Fx) -> std::collections::BTreeMap<String, Vec<u8>> {
    let (status, zip) = bytes_of(product(fx).await).await;
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&zip));
    read_zip_entries(&zip).expect("a zip")
}

/// The files of a package whose bytes do not carry the time they were written: all but the
/// workbook and the manifest, which hashes it.
fn fixed_files(files: &std::collections::BTreeMap<String, Vec<u8>>) -> Vec<(&String, &Vec<u8>)> {
    files
        .iter()
        .filter(|(name, _)| !name.ends_with(".xlsx") && !name.ends_with("manifest.json"))
        .collect()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_switch_decides_whether_rows_are_kept_and_changes_no_file_of_the_package() {
    if typst_missing("the_switch_decides_whether_rows_are_kept") {
        return;
    }
    let mut fx = fixture(&live_rules().await, |_| {}).await;
    let entry_file = fx.state.inspections.file_for(&fx.project_id).expect("file");

    fx.state
        .feature_flags
        .set(Feature::InspectionAfterFixes, false);
    let off = exported(&fx).await;
    let saved = std::fs::read_to_string(&entry_file).expect("the saved inspection");
    assert!(!saved.contains("\"delivered\"") && !saved.contains("\"earlier\""));

    fx.state
        .feature_flags
        .set(Feature::InspectionAfterFixes, true);
    let on = exported(&fx).await;
    assert_eq!(
        off.keys().collect::<Vec<_>>(),
        on.keys().collect::<Vec<_>>()
    );
    for ((name, before), (_, after)) in fixed_files(&off).into_iter().zip(fixed_files(&on)) {
        assert!(before == after, "{name} changed with the switch");
    }
    let sheets = |files: &std::collections::BTreeMap<String, Vec<u8>>| {
        let (_, book) = files.iter().find(|(n, _)| n.ends_with(".xlsx")).unwrap();
        crate::release_gate::xlsx_cells(book)
            .expect("cells")
            .into_iter()
            .map(|c| c.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(sheets(&off), sheets(&on));

    let entry = fx.state.inspections.latest(&fx.project_id).expect("entry");
    let [kept] = entry.delivered.as_slice() else {
        panic!("one package was kept: {:?}", entry.delivered);
    };
    let package = entry.package.as_ref().expect("the package");
    assert_eq!(kept.package.0, package.zip_sha256);
    let live = kept
        .rows
        .iter()
        .filter(|r| r.list != DeliveredList::RuledOut);
    assert_eq!(live.count(), 1);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_internal_export_keeps_no_rows() {
    if typst_missing("an_internal_export_keeps_no_rows") {
        return;
    }
    let fx = fixture(&live_rules().await, |_| {}).await;
    fx.state
        .projects
        .set_client_engagement(&fx.project_id, false, false)
        .expect("an internal project");
    exported(&fx).await;
    let entry = fx.state.inspections.latest(&fx.project_id).expect("entry");
    assert!(entry.package.is_some(), "the export itself is on record");
    assert!(entry.delivered.is_empty(), "no client holds it");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_export_of_a_linked_inspection_names_the_delivered_one() {
    if typst_missing("the_export_of_a_linked_inspection_names_the_delivered_one") {
        return;
    }
    let fx = fixture(&live_rules().await, |_| {}).await;
    exported(&fx).await;
    let mut first = fx.state.inspections.latest(&fx.project_id).expect("entry");
    // The sample report names a short commit; a link needs a full one.
    first.repos[0].sha = Some("4".repeat(40));
    let to = vec![(first.repos[0].repo.clone(), "5".repeat(40))];
    let mut second = first.clone();
    second.package = None;
    second.delivered.clear();
    second.earlier = Some(link(&first, &to, LinkPurpose::AfterFixes).expect("linked"));
    fx.state.inspections.append(second).expect("saved");

    let files = exported(&fx).await;
    let readme = String::from_utf8_lossy(&files["README.txt"]).into_owned();
    let named = readme
        .lines()
        .find(|l| l.starts_with("This inspection continues from the inspection of "))
        .expect("the line");
    assert!(named.contains(&"4".repeat(40)), "{named}");
    assert!(!readme.contains(&first.id), "no internal id");
}
