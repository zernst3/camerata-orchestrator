//! What an export of a large inspection costs (#1715).
//!
//! The bound is a count of the work and not a time, so a busy machine cannot fail it: every file
//! of the package is read once over the two passes of the gate, and twice the findings are at most
//! about twice the work. `how_long_an_export_takes` prints the seconds; the numbers of before and
//! after are in `docs/EXPORT_SPEED.md`:
//!
//! ```text
//! cargo test --release -p camerata-server --lib -- --ignored --nocapture how_long_an_export_takes
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::export_size::{decided, Decided, FINDINGS};
use super::reading::{Search, Work};
use super::*;

fn package_of(d: &Decided) -> ProductPackage {
    let reviewed = d.reviewed.in_todays_words();
    let rules = Some(&d.rules);
    let counts = crate::report_export::report_counts(&reviewed, rules, &d.options);
    let report =
        crate::report_export::build_report_json_with_counts(&reviewed, rules, &d.options, &counts);
    let data = crate::report_export::render_data_json(&report).expect("the PDF's data");
    let made = (report, data, Vec::new());
    assemble_package(&reviewed, rules, &d.options, "acme", made).expect("a package")
}

/// The work of both passes of the gate over a package of `findings` findings.
fn work_of(findings: usize) -> BTreeMap<String, usize> {
    let mut p = package_of(&decided(findings));
    let refused = held_refusal(&p).expect("zips");
    assert!(refused.is_none(), "{:?}", refused.map(|f| f.report));
    p.pdf = b"%PDF-1.7\n% another stand-in\n".to_vec();
    let bytes = zip_package(&p, &p.pdf).expect("zips");
    assert!(gate_report(&p, &bytes, false).is_clean());

    let work = &p.sweeps.readings.work;
    // The manifest states the PDF's hash, so it is the one JSON file the second pass reads anew.
    // The PDF's data is a file of its own beside the archive's. Files with the same bytes (the
    // empty tables) are read as one.
    let files = read_zip_entries(&bytes).expect("a zip");
    let different = |end: &str| {
        let with_the_end = files.iter().filter(|(name, _)| name.ends_with(end));
        with_the_end.map(|(_, b)| b).collect::<BTreeSet<_>>().len()
    };
    assert_eq!(work.of(Work::JsonRead), different(".json") + 2);
    assert_eq!(work.of(Work::CsvRead), different(".csv"));
    assert_eq!(work.of(Work::WorkbookUnpacked), 1);
    assert_eq!(work.of(Work::CellsRead), 1);
    work.all()
}

#[test]
fn twice_the_findings_are_at_most_twice_the_work() {
    // Two checks at once can search the same text before either remembers it, so side by side the
    // number differs from run to run; one after the other it is always the same.
    let counted = |findings| side_by_side::one_by_one::run(|| work_of(findings));
    let (one, two) = (counted(400), counted(800));
    // Shown when the test fails.
    println!("{one:#?}\n{two:#?}");
    for search in [Search::Secrets, Search::Style, Search::ClaimWords] {
        let what = format!("{:?}", Work::Searched(search));
        assert!(one[&what] > 400, "{what} was counted: {one:?}");
    }
    assert!(one[&format!("{:?}", Work::RowCompared)] > 400, "{one:?}");
    assert_eq!(
        one.keys().collect::<Vec<_>>(),
        two.keys().collect::<Vec<_>>()
    );
    for (what, before) in &one {
        // A quarter more is room for texts that differ more in a larger package. Work that compares
        // every row with every other is four times as much.
        let most = before * 2 + before / 4 + 100;
        assert!(two[what] <= most, "{what}: {before}, then {}", two[what]);
    }
}

/// The files are written side by side and the package is the one they make when each is written
/// after the other: the same names in the same order, and the same bytes in each. Only the times
/// of the two zips can differ.
#[test]
fn files_written_side_by_side_are_the_same_bytes() {
    let d = decided(400);
    let files = |p: &ProductPackage| {
        let zip = zip_package(p, PRE_COMPILE_PDF).expect("zips");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip)).expect("a zip");
        let mut files = Vec::new();
        for at in 0..zip.len() {
            let mut file = zip.by_index(at).expect("a file");
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut bytes).expect("it reads");
            files.push((file.name().expect("a name").into_owned(), bytes));
        }
        (files, p.data_json.clone())
    };
    let ((together, data), (after_each_other, same_data)) = (
        files(&package_of(&d)),
        side_by_side::one_by_one::run(|| files(&package_of(&d))),
    );
    assert_eq!(data, same_data);
    assert_eq!(together.len(), after_each_other.len());
    for ((name, bytes), (same_name, same_bytes)) in together.iter().zip(&after_each_other) {
        assert_eq!(name, same_name);
        assert!(bytes == same_bytes, "{name} differs");
    }
}

/// Prints where the time of a whole export goes, from the reviewed inspection to the released zip.
#[tokio::test]
#[ignore = "a measurement, for a release build with Typst"]
async fn how_long_an_export_takes() {
    let findings = std::env::var("FINDINGS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(FINDINGS);
    let d = decided(findings);
    let start = Instant::now();
    let steps: Arc<Mutex<Vec<(String, f64)>>> = Arc::default();
    let heard = Arc::clone(&steps);
    let progress = Progress::to(move |at| {
        let line = format!("{:?} {}/{}", at.step, at.done, at.of);
        let seconds = start.elapsed().as_secs_f64();
        heard.lock().expect("heard").push((line, seconds));
    });
    let package = build_product_package_telling(&d.reviewed, Some(&d.rules), &d.options, &progress)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let zip = release(package).unwrap_or_else(|e| panic!("{e}"));
    for (step, at) in steps.lock().expect("heard").iter() {
        println!("{at:7.2} s  {step}");
    }
    println!(
        "{:7.2} s  released: {findings} findings, {} bytes",
        start.elapsed().as_secs_f64(),
        zip.bytes.len()
    );
    if let Some(folder) = std::env::var_os("EXPORT_TO") {
        std::fs::write(
            std::path::Path::new(&folder).join("package.zip"),
            &zip.bytes,
        )
        .expect("written");
    }
}
