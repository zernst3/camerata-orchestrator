use super::*;
use crate::report_export::{build_report_json, render_data_json, ReportOptions, ReviewedReport};
use crate::tests::client_package::{finding, inspected};

fn named() -> EarlierNamed {
    EarlierNamed {
        inspection_date: "2026-11-02".to_string(),
        repos: vec![NamedRepo {
            name: "acme/web".to_string(),
            commit: "1".repeat(40),
        }],
    }
}

/// The package of a made-up inspection that continues from `earlier`, before the gate.
fn package(earlier: Option<EarlierNamed>) -> crate::release_gate::ProductPackage {
    let rows = vec![finding("acme/web", "ACME-A-1", "src/a.ts", 3, "medium")];
    let sealed = inspected("acme/web", rows).seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &Default::default());
    let options = ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        earlier,
        ..ReportOptions::default()
    };
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("the data renders");
    let pdf = b"%PDF-1.7 stand-in".to_vec();
    crate::release_gate::assemble_package(&reviewed, None, &options, "acme", (json, data, pdf))
        .expect("assembled")
}

fn files(package: crate::release_gate::ProductPackage) -> BTreeMap<String, Vec<u8>> {
    let zip = crate::release_gate::release(package).unwrap_or_else(|why| panic!("{why}"));
    crate::release_gate::read_zip_entries(&zip.bytes).expect("the zip reads")
}

#[test]
fn a_package_names_the_earlier_inspection_in_three_places() {
    let files = files(package(Some(named())));
    let readme = String::from_utf8_lossy(&files[README_TXT]).into_owned();
    let line = format!(
        "This inspection continues from the inspection of November 2, 2026 (acme/web at commit \
         {}).",
        "1".repeat(40)
    );
    assert_eq!(readme.lines().filter(|l| *l == line).count(), 1, "{readme}");
    let wanted = serde_json::json!({
        "inspection_date": "2026-11-02",
        "repos": [{ "name": "acme/web", "commit": "1".repeat(40) }],
    });
    for (file, at) in [
        (MANIFEST_JSON, "/inspection/earlier_inspection"),
        (INSPECTION_JSON, "/earlier_inspection"),
    ] {
        let doc: Value = serde_json::from_slice(&files[file]).expect("json");
        assert_eq!(doc.pointer(at), Some(&wanted), "{file}");
    }
}

#[test]
fn a_first_inspections_files_say_nothing_about_an_earlier_one() {
    let first = files(package(None));
    for (name, bytes) in &first {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains(KEY) && !text.contains(OPENING), "{name}");
    }
}

#[test]
fn a_missing_altered_or_wrong_name_is_refused() {
    let refused = |change: &dyn Fn(&mut crate::release_gate::ProductPackage)| {
        let mut package = package(Some(named()));
        change(&mut package);
        match crate::release_gate::release(package) {
            Err(why) => why.to_string(),
            Ok(_) => panic!("released"),
        }
    };
    let line = named().readme_line();
    // The line is gone, says another date or stands there twice.
    for changed in [
        String::new(),
        line.replace("November 2", "November 3"),
        format!("{line}\n{line}"),
    ] {
        let why = refused(&|p| p.readme = p.readme.replace(&line, &changed));
        assert!(why.contains(NOT_NAMED), "{why}");
    }
    // The manifest and the README name another commit than the machine file.
    let why = refused(&|p| {
        let other = p.provenance.earlier.as_mut().expect("named");
        other.repos[0].commit = "3".repeat(40);
    });
    assert!(why.contains(NOT_NAMED), "{why}");
    // A first inspection that names one.
    let why = refused(&|p| p.provenance.earlier = None);
    assert!(why.contains(NOT_NAMED), "{why}");
}

/// Each file is held to the name on its own, not only when another one is wrong too.
#[test]
fn one_file_with_another_name_is_refused_by_itself() {
    let right = files(package(Some(named())));
    assert!(problems(&right, Some(&named())).is_empty());
    for (file, at) in [
        (MANIFEST_JSON, "/inspection/earlier_inspection"),
        (INSPECTION_JSON, "/earlier_inspection"),
    ] {
        let mut changed = right.clone();
        let mut doc: Value = serde_json::from_slice(&changed[file]).expect("json");
        doc.pointer_mut(at).expect("named")["inspection_date"] = "2026-11-03".into();
        changed.insert(file.to_string(), doc.to_string().into_bytes());
        let found = problems(&changed, Some(&named()));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].file, file);
    }
}

#[test]
fn several_repositories_are_listed_without_a_serial_comma() {
    let mut several = named();
    for repo in ["acme/api", "acme/jobs"] {
        several.repos.push(NamedRepo {
            name: repo.to_string(),
            commit: "2".repeat(40),
        });
    }
    let line = several.readme_line();
    assert!(!line.contains(", and"), "{line}");
    assert!(line.contains(" and acme/jobs at commit 2"), "{line}");
}
