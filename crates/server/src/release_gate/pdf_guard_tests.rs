//! The guards that keep the client's PDF inside the release module (#281).
//!
//! The compiler holds most of it: every Typst compile in `report_export` asks for a
//! [`super::ReleaseAssembly`], whose one field is private to `release_gate`, and the test
//! wrapper `report_export::compile_pdf` does not exist in a production build. What privacy
//! cannot express is held here, as source scans over the crate's own files: which items are
//! test-only, which functions ask for the proof and the remainders inside the two modules a
//! descendant module can see into (`release_gate/` and `report_export/`). Each scan filters test
//! files on the path inside the crate and proves it read production files (anti-vacuity).

use super::tests::{production_call_sites, production_part, rust_sources};

/// The crate's own directory (`crates/server`).
fn crate_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Whether a source file is test-only, read from its path INSIDE the crate (`src/...`), never
/// from the absolute path: a checkout under a folder named `x_tests` must not read as a test.
pub(super) fn is_test_source(relative: &str) -> bool {
    relative.ends_with("tests.rs") || relative.contains("/tests/") || relative.contains("_tests")
}

/// The production part of every source file under `src/<dir>` (the module's descendants), as
/// (path inside the crate, source). Test files are left out by [`is_test_source`].
fn production_sources_under(dir: &str) -> Vec<(String, String)> {
    let root = crate_dir();
    let mut files = Vec::new();
    rust_sources(&root.join("src").join(dir), &mut files);
    files
        .into_iter()
        .map(|file| {
            let relative = file
                .strip_prefix(&root)
                .expect("a file under the crate")
                .to_string_lossy()
                .to_string();
            let source = std::fs::read_to_string(&file).unwrap_or_default();
            (relative, production_part(&source).to_string())
        })
        .filter(|(relative, _)| !is_test_source(relative))
        .collect()
}

/// Each code line (not a comment) of `source` that holds one of `needles`, as `name:line`.
fn code_sites(name: &str, source: &str, needles: &[&str]) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter(|(_, line)| needles.iter().any(|n| line.contains(n)))
        .map(|(i, _)| format!("{name}:{}", i + 1))
        .collect()
}

/// The attribute line right above `signature` in `source`, past its doc comment.
fn attribute_above<'a>(source: &'a str, signature: &str) -> &'a str {
    let at = source
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} is in the source"));
    source[..at]
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("///"))
        .unwrap_or_default()
}

/// The parameter list of `fn name(` in `source`, up to the `)` that closes it.
fn parameters<'a>(source: &'a str, name: &str) -> &'a str {
    let signature = format!("fn {name}(");
    let at = source
        .find(&signature)
        .unwrap_or_else(|| panic!("{signature} is in the source"));
    let rest = &source[at + signature.len()..];
    &rest[..rest.find(')').expect("the parameter list closes")]
}

const TEST_BUILDS_ONLY: &str = "#[cfg(any(test, feature = \"test-support\"))]";

#[test]
fn the_test_file_filter_reads_the_path_inside_the_crate() {
    // The scans used to filter on the absolute path, so a checkout under a folder whose name
    // holds `_tests` or `/tests/` would have skipped every file (review round 1 nit).
    let sources = production_sources_under("release_gate");
    assert!(!sources.is_empty(), "the scan reads the release module");
    for (relative, _) in &sources {
        assert!(
            relative.starts_with("src/release_gate/"),
            "the filter must see the path inside the crate, got {relative}"
        );
    }
    assert!(!is_test_source("src/release_gate/report.rs"));
    assert!(is_test_source("src/release_gate/pdf_guard_tests.rs"));
    assert!(is_test_source("src/report_export/tests/pdf_summary.rs"));
    assert!(is_test_source("src/report_export/wo9/pdf_tests.rs"));
}

#[test]
fn the_ungated_pdf_compile_is_absent_from_production_builds() {
    // `report_export::compile_pdf` compiles a PDF from a structured report with no gate. It is
    // for tests (unit tests and the crate's integration tests, which build with
    // `test-support`), so a production build does not have it and cannot call it (#281
    // round 1, must fix 1). Its proof comes from `release_gate::compile_without_the_gate`, which
    // is test-only in the same way.
    let export = include_str!("../report_export.rs");
    assert_eq!(
        attribute_above(export, "pub async fn compile_pdf("),
        TEST_BUILDS_ONLY,
        "compile_pdf must exist only in test builds"
    );
    let gate = include_str!("../release_gate.rs");
    assert_eq!(
        attribute_above(gate, "pub(crate) async fn compile_without_the_gate("),
        TEST_BUILDS_ONLY,
        "the test wrapper's proof must exist only in test builds"
    );
}

#[test]
fn every_typst_compile_in_report_export_asks_for_the_proof() {
    // A production submodule of `report_export/` sees every private item of `report_export.rs`,
    // so a compile there that took no proof could be called with none (round 1, must fix 2).
    // Each function on the compile path asks for one instead.
    let export = production_part(include_str!("../report_export.rs"));
    for name in [
        "compile_pdf_from_data",
        "compile_after_fixes_pdf",
        "run_typst",
        "run_typst_within",
    ] {
        assert!(
            parameters(export, name).contains("&ReleaseAssembly"),
            "{name} must ask for the release proof"
        );
    }
    // The one Typst process is started in `run_typst_within`, which asks for the proof.
    let start = export
        .find("async fn run_typst_within(")
        .expect("run_typst_within");
    let body = &export[start..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    assert!(
        body.contains("typst_program()"),
        "run_typst_within starts Typst"
    );
    assert_eq!(
        code_sites("report_export.rs", export, &["typst_program()"]).len(),
        2,
        "typst_program is defined once and called once, in run_typst_within"
    );
}

#[test]
fn no_report_export_submodule_starts_typst_or_reads_the_template() {
    // The backstop for what the proof cannot hold: a submodule that resolved Typst or embedded the
    // template on its own would compile with no proof. None does in production code.
    const NEEDLES: [&str; 7] = [
        "compile_data(",
        "run_typst(",
        "run_typst_within(",
        "typst_program(",
        "typst_for_report",
        "audit_report.typ",
        "TEMPLATE_ASSETS",
    ];
    let submodules = production_sources_under("report_export");
    assert!(
        submodules.len() > 10,
        "anti-vacuity: the scan reads report_export's production files ({})",
        submodules.len()
    );
    let found: Vec<String> = submodules
        .iter()
        .flat_map(|(name, source)| code_sites(name, source, &NEEDLES))
        .collect();
    assert!(
        found.is_empty(),
        "a report_export submodule compiles the PDF outside the proof: {found:?}"
    );
    // Anti-vacuity: the same matcher finds the compile path where it does live.
    let export = production_part(include_str!("../report_export.rs"));
    for needle in [
        "run_typst(",
        "run_typst_within(",
        "typst_program(",
        "typst_for_report",
        "audit_report.typ",
        "TEMPLATE_ASSETS",
    ] {
        assert!(
            !code_sites("report_export.rs", export, &[needle]).is_empty(),
            "the matcher must find {needle} in report_export.rs"
        );
    }
}

#[test]
fn inside_the_release_module_only_the_assembly_compiles_the_pdf() {
    // The compiler holds the rule outside the release module (#281): `compile_pdf_from_data`
    // asks for a `ReleaseAssembly`, whose field is private to `release_gate`, so no route,
    // exporter or other module can compile the PDF (the `compile_fail` examples on
    // `ReleaseAssembly` show it). Privacy cannot tell the assembly from the module's own
    // submodules, so this holds the remainder: none of them builds the proof or compiles.
    let submodules = production_sources_under("release_gate");
    assert!(
        submodules.len() > 10,
        "anti-vacuity: the scan reads the module's production files, not only its tests"
    );
    let outside: Vec<String> = submodules
        .iter()
        .flat_map(|(name, source)| code_sites(name, source, &["compile_pdf_from_data(", "_sealed"]))
        .collect();
    assert!(
        outside.is_empty(),
        "a release submodule compiles the PDF or builds the proof: {outside:?}"
    );
    // In `release_gate.rs`: the field's definition, the `cfg(test)` constructor, the test-build
    // wrapper's proof, the proof for the report of the inspection after the fixes (which takes a
    // page only that report's own gate can make) and the assembly's proof name the field, and the wrapper and the assembly
    // are the two compiles (the order inside the assembly is pinned by
    // `the_assembly_checks_and_holds_before_it_compiles`). A further way to build the proof names
    // the field again.
    let gate = production_part(include_str!("../release_gate.rs"));
    assert_eq!(
        code_sites("release_gate.rs", gate, &["compile_pdf_from_data("]).len(),
        2,
        "the assembly and the test-build wrapper are the only compiles"
    );
    assert_eq!(
        code_sites("release_gate.rs", gate, &["_sealed"]).len(),
        5,
        "the field, the test constructor, the test wrapper, the report after the fixes and the \
         assembly name it, nothing else"
    );
    assert_eq!(
        production_call_sites("compile_after_fixes").len(),
        1,
        "only the gate of the inspection after the fixes compiles its report"
    );
}

#[test]
fn the_ungated_compile_is_not_called_by_production_code_outside_report_export() {
    // Backstop for the test builds: CI compiles with `--all-targets`, where `test-support` is on,
    // so a production call to `compile_pdf` would build there. The scan refuses it.
    let sites = production_call_sites("compile_pdf");
    let outside: Vec<&String> = sites
        .iter()
        .filter(|s| !s.starts_with("server/src/report_export.rs"))
        .collect();
    assert!(
        outside.is_empty(),
        "compile_pdf( bypasses the gate: {outside:?}"
    );
    let wrapper = production_call_sites("compile_without_the_gate");
    assert_eq!(
        wrapper.len(),
        1,
        "only compile_pdf calls the test wrapper: {wrapper:?}"
    );
    assert!(
        wrapper[0].starts_with("server/src/report_export.rs"),
        "{wrapper:?}"
    );
}

#[test]
fn the_crate_forbids_unsafe_code_in_its_own_source() {
    // Forging the proof without its private field takes `unsafe` (`mem::zeroed`, `transmute`).
    // The workspace lint table forbids it for every crate; the crate root says so in its own
    // source too, so dropping the crate's `[lints] workspace = true` does not reopen the dodge.
    let lib = include_str!("../lib.rs");
    let first_item = lib
        .lines()
        .position(|l| l.starts_with("pub mod ") || l.starts_with("mod "))
        .expect("the crate root declares modules");
    assert!(
        lib.lines()
            .take(first_item)
            .any(|l| l.trim() == "#![forbid(unsafe_code)]"),
        "lib.rs must carry #![forbid(unsafe_code)] before its first item"
    );
}
