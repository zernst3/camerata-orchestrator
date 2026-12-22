//! #861: images, fonts and other binary files are their own Not read group. The list never
//! overlaps what the walk reads, lists or prunes. Each type line names its group, and the ledger
//! records the group with its own reason. Compiled code and packaged builds are code, never in
//! the group: they are their own group (#996, `compiled_types_tests.rs`).

use super::files::{
    is_admissible_text, is_binary_type, is_noise_path, is_not_inspected_type, not_read_type_line,
    split_unrecognized, type_line_in_group, BINARY_TYPES,
};
use crate::scan_ledger::{RepoSkips, SkipReason, SkippedFileList, UnrecognizedTypeCount};

const BINARY: &str = "Images, fonts and other binary files (not code)";

/// Every entry is a type nothing else claims, so a file is never both read and listed as binary,
/// a binary key store (`.p12`, `.jks`) stays admitted for the secret search, and the group is
/// consulted only for a file the walk would otherwise call not recognized.
#[test]
fn no_binary_type_is_admitted_listed_or_noise() {
    for entry in BINARY_TYPES {
        let ext = entry.strip_prefix('.').expect("an extension with a dot");
        assert_eq!(ext, ext.to_ascii_lowercase(), "{entry} is lowercase");
        let path = format!("assets/sample.{ext}");
        assert!(is_binary_type(&path), "{path}");
        assert!(!is_admissible_text(&path), "{path} is admitted");
        assert!(!is_not_inspected_type(&path), "{path} is a listed type");
        assert!(!is_noise_path(&path, &[]), "{path} is noise");
    }
    for admitted in ["keys/store.p12", "keys/app.jks", "certs/a.pem"] {
        assert!(is_admissible_text(admitted), "{admitted}");
        assert!(!is_binary_type(admitted), "{admitted}");
    }
}

/// Case does not matter. A text format that only looks like an asset is not in the group, and
/// neither is a name without an extension.
#[test]
fn binary_types_are_matched_by_extension_without_case() {
    assert!(is_binary_type("img/Logo.PNG"));
    assert!(is_binary_type("fonts/Inter.woff2"));
    assert!(!is_binary_type("img/logo.svg"));
    assert!(!is_binary_type("notes.zzz"));
    assert!(!is_binary_type("LICENSE"));
    assert!(!is_binary_type("png"));
}

#[test]
fn each_type_line_names_its_group() {
    assert_eq!(
        not_read_type_line(".png", 2),
        format!("{BINARY} (.png, 2 files)")
    );
    assert_eq!(
        not_read_type_line(".woff2", 1),
        format!("{BINARY} (.woff2, 1 file)")
    );
    assert_eq!(
        not_read_type_line(".zzz", 1),
        "File type not recognized (.zzz, 1 file)"
    );
    assert_eq!(SkipReason::BinaryFile.label(), BINARY);
}

/// Compiled code and packaged builds are code (round 1 ruling on #861), so none is under the
/// "(not code)" group: since #996 they are their own group, "Compiled code and packaged builds
/// (not source code)". An image and a plain archive stay in the binary group, through the list,
/// each type line, the walk and the ledger.
#[test]
fn compiled_and_packaged_code_is_never_in_the_binary_group() {
    for code in [
        ".exe", ".dll", ".so", ".dylib", ".class", ".pyc", ".wasm", ".bin", ".jar", ".war", ".ear",
    ] {
        assert!(!BINARY_TYPES.contains(&code), "{code} is code");
        assert_eq!(
            not_read_type_line(code, 1),
            format!("Compiled code and packaged builds (not source code) ({code}, 1 file)")
        );
    }
    assert_eq!(
        not_read_type_line(".zip", 1),
        format!("{BINARY} (.zip, 1 file)")
    );
    let dir = tempfile::tempdir().unwrap();
    for rel in [
        "src/a.ts",
        "lib/App.dll",
        "java/Main.class",
        "logo.png",
        "src.zip",
    ] {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "export const a = 1;\n").unwrap();
    }
    let extracted =
        super::files::read_local_repo_files(dir.path(), &super::scope::RepoScope::none()).unwrap();
    let split = split_unrecognized(&extracted.unrecognized);
    assert_eq!(split.binary, ["logo.png", "src.zip"]);
    assert_eq!(split.compiled, ["java/Main.class", "lib/App.dll"]);
    assert!(split.unrecognized.is_empty(), "{split:?}");
    let sizes = std::collections::HashMap::new();
    let mut list = SkippedFileList::default();
    let unrecognized: Vec<&str> = extracted.unrecognized.iter().map(String::as_str).collect();
    let tally = super::files::type_tally(&extracted.unrecognized);
    let types: Vec<(&str, usize)> = tally.iter().map(|(t, n)| (t.as_str(), *n)).collect();
    list.record_repo("acme/app", skips(&unrecognized, &types, &sizes));
    let totals = list.totals();
    assert_eq!(
        (
            totals.binary_file,
            totals.compiled_build,
            totals.unrecognized_type
        ),
        (2, 2, 0)
    );
    let mut rows: Vec<(String, SkipReason)> = list
        .finish()
        .0
        .into_iter()
        .filter(|f| f.reason != SkipReason::NameNotText)
        .map(|f| (f.path, f.reason))
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        rows,
        [
            ("java/Main.class".to_string(), SkipReason::CompiledBuild),
            ("lib/App.dll".to_string(), SkipReason::CompiledBuild),
            ("logo.png".to_string(), SkipReason::BinaryFile),
            ("src.zip".to_string(), SkipReason::BinaryFile),
        ]
    );
}

#[test]
fn split_unrecognized_keeps_the_order_given_in_each_group() {
    let paths: Vec<String> = ["b.zzz", "logo.png", "a.yyy", "font.woff2"]
        .map(String::from)
        .to_vec();
    let split = split_unrecognized(&paths);
    assert_eq!(split.binary, ["logo.png", "font.woff2"]);
    assert_eq!(split.unrecognized, ["b.zzz", "a.yyy"]);
}

fn skips<'a>(
    unrecognized: &[&str],
    types: &[(&str, usize)],
    sizes: &'a std::collections::HashMap<String, u64>,
) -> RepoSkips<'a> {
    RepoSkips {
        too_deeply_nested: Vec::new(),
        oversize: Vec::new(),
        beyond_cap: Vec::new(),
        not_text: Vec::new(),
        excluded_by_agreement: Vec::new(),
        long_line: Vec::new(),
        generated: Vec::new(),
        generated_unsearched: Vec::new(),
        not_inspected_type: Vec::new(),
        unrecognized: unrecognized.iter().map(|p| p.to_string()).collect(),
        unrecognized_types: types.iter().map(|(t, n)| (t.to_string(), *n)).collect(),
        excluded_never_read: Vec::new(),
        symlink: Vec::new(),
        submodule: Vec::new(),
        name_not_text: vec!["caf\\xE9.py".to_string()],
        sizes,
        file_cap: 20_000,
    }
}

/// The ledger counts the group under its own reason and lists its types before the types nobody
/// has listed in each repo. Its rows come last, after every other repo's rows and after the types
/// not recognized, so a repo full of images never pushes another repo's files or a type nobody
/// has listed out of the PDF's capped list.
#[test]
fn the_ledger_records_binary_files_under_their_own_reason_and_their_rows_last() {
    let sizes = std::collections::HashMap::new();
    let mut list = SkippedFileList::default();
    list.record_repo(
        "acme/web",
        skips(
            &["a.zzz", "b.zzz", "logo.png"],
            &[(".zzz", 2), (".png", 1)],
            &sizes,
        ),
    );
    list.record_repo("acme/api", skips(&["font.woff2"], &[(".woff2", 1)], &sizes));
    let totals = list.totals();
    assert_eq!((totals.binary_file, totals.unrecognized_type), (2, 2));
    assert_eq!(
        totals.total(),
        6,
        "two names not text, two binary, two unknown"
    );
    let types: Vec<(String, String)> = list
        .unrecognized_types()
        .into_iter()
        .map(|t| {
            let line = type_line_in_group(t.group(), &t.extension, t.files);
            (t.repo, line)
        })
        .collect();
    assert_eq!(
        types,
        [
            ("acme/web".to_string(), format!("{BINARY} (.png, 1 file)")),
            (
                "acme/web".to_string(),
                "File type not recognized (.zzz, 2 files)".to_string()
            ),
            ("acme/api".to_string(), format!("{BINARY} (.woff2, 1 file)")),
        ]
    );
    let rows: Vec<(String, SkipReason)> = list
        .finish()
        .0
        .into_iter()
        .map(|f| (f.path, f.reason))
        .collect();
    assert_eq!(
        rows,
        [
            ("caf\\xE9.py".to_string(), SkipReason::NameNotText),
            ("caf\\xE9.py".to_string(), SkipReason::NameNotText),
            ("a.zzz".to_string(), SkipReason::UnrecognizedType),
            ("b.zzz".to_string(), SkipReason::UnrecognizedType),
            ("logo.png".to_string(), SkipReason::BinaryFile),
            ("font.woff2".to_string(), SkipReason::BinaryFile),
        ]
    );
}

/// The walk names a binary file with its size and never opens it: it is in `unrecognized` (the
/// files nothing reads), split into the group at every surface.
#[test]
fn the_walk_names_a_binary_file_never_read() {
    let dir = tempfile::tempdir().unwrap();
    for (rel, body) in [
        ("src/a.ts", "export const a = 1;\n"),
        ("logo.png", "not really a png\n"),
        ("a.zzz", "made up\n"),
    ] {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    let extracted =
        super::files::read_local_repo_files(dir.path(), &super::scope::RepoScope::none()).unwrap();
    let read: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(read, ["src/a.ts"]);
    assert_eq!(extracted.unrecognized, ["a.zzz", "logo.png"]);
    assert_eq!(extracted.skipped_sizes.get("logo.png"), Some(&17));
    let split = split_unrecognized(&extracted.unrecognized);
    assert_eq!(
        (split.binary, split.unrecognized),
        (vec!["logo.png".to_string()], vec!["a.zzz".to_string()])
    );
}

/// An inspection saved before #861 recorded a `.png` as a type not recognized, rows and type
/// lines alike. Its type count has no `binary` key, so re-exporting it names the type as its rows
/// do, never under the binary group; a type recorded as binary keeps that group, and a type not
/// binary serializes exactly as before.
#[test]
fn a_ledger_saved_before_the_binary_group_keeps_its_wording() {
    let old: UnrecognizedTypeCount = serde_json::from_value(serde_json::json!({
        "repo": "acme/app", "extension": ".png", "files": 2
    }))
    .unwrap();
    assert!(!old.binary);
    assert_eq!(
        type_line_in_group(old.group(), &old.extension, old.files),
        "File type not recognized (.png, 2 files)"
    );
    let new = UnrecognizedTypeCount {
        binary: true,
        ..old.clone()
    };
    assert_eq!(
        type_line_in_group(new.group(), &new.extension, new.files),
        format!("{BINARY} (.png, 2 files)")
    );
    let json = serde_json::to_value(&new).unwrap();
    assert_eq!(json["binary"], true);
    let zzz = UnrecognizedTypeCount {
        repo: "acme/app".to_string(),
        extension: ".zzz".to_string(),
        files: 1,
        binary: false,
        compiled: false,
    };
    assert_eq!(
        serde_json::to_value(&zzz).unwrap(),
        serde_json::json!({"repo": "acme/app", "extension": ".zzz", "files": 1})
    );
}
