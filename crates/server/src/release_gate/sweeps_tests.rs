//! Each file of a package is swept once (#1715), and the gate is no weaker for it.
//!
//! The judge is the gate as it was before: every sweep over every file on every pass, each
//! workbook read again by every reader and each JSON file searched in all three copies. A set of
//! bad packages is held to it, planted before the first pass and between the two passes: the same
//! problems, in the same words and order, and never a release. Every key is made up at runtime.

use crate::client_text::ClientPaths;
use std::collections::{BTreeMap, HashMap};

use camerata_secrets::fixtures::{planted, wallet_hex_key};
use camerata_secrets::SecretShape;

use super::sweeps::Sweep;
use super::tests::{internal_package, package, plant, rewrite_xlsx_part, Surface, ALL_SURFACES};
use super::*;
use crate::key_values::{KeyValueRecord, RunKeyValues};

type Entries = BTreeMap<String, Vec<u8>>;

/// A folder of the operator's machine every package here names in its README. It is harmless
/// until the package's roots hold it.
const OPERATOR_FOLDER: &str = "/srv/operator-box/inspections";

/// A branch of the client's that holds a word of the framework wording contract. Every package's
/// README names it; it is excused for as long as `json/inspection.json` lists it as a branch.
const CLIENT_BRANCH: &str = "compliance-corner";

/// A wallet key with no name beside it, which only the run's own record can recognise. Every
/// package's README holds it; it is harmless until the record does.
fn wallet_key() -> String {
    wallet_hex_key(1715).trim_start_matches("0x").to_string()
}

fn record_of_the_wallet_key() -> KeyValueRecord {
    let mut run = RunKeyValues::start();
    let source = format!("const signer = new Wallet(\"0x{}\");\n", wallet_key());
    run.record_files("acme/portal", &[("src/signer.ts".to_string(), source)]);
    run.into_record()
}

// ---- the judge: the sweeps as they were before #1715 -------------------------------------------

fn json_secrets(name: &str, bytes: &[u8]) -> Vec<Problem> {
    match serde_json::from_slice(bytes) {
        Ok(value) => secrets::json_problems_searching_every_copy(name, &value),
        Err(_) => secrets::json_bytes_problems(name, bytes),
    }
}

fn archive_secrets(entries: &Entries) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (name, bytes) in entries {
        problems.extend(secrets::text_problems("(archive member name)", name));
        if name.ends_with(".xlsx") {
            problems.extend(secrets::xlsx_problems(name, bytes));
        } else if name.ends_with(".json") {
            problems.extend(json_secrets(name, bytes));
        } else if name.ends_with(".csv") {
            problems.extend(secrets::csv_problems(name, bytes));
        } else if name.ends_with(".pdf") {
            match text_style::pdf_text(bytes) {
                text_style::PdfText::Pages(pages) => {
                    problems.extend(secrets::pdf_text_problems(name, &pages.join("\n")));
                }
                text_style::PdfText::Unreadable(why) => problems.push(Problem::new(
                    name.as_str(),
                    "PDF text",
                    format!(
                        "the PDF's text could not be read, so it could not be checked for \
                         secrets ({why})"
                    ),
                    None,
                )),
                text_style::PdfText::NotJudged => {}
            }
        } else {
            problems.extend(secrets::text_problems(
                name,
                &String::from_utf8_lossy(bytes),
            ));
        }
    }
    problems
}

fn archive_style(entries: &Entries) -> Vec<Problem> {
    let names = ClientPaths::default();
    let mut problems = Vec::new();
    for (name, bytes) in entries {
        if name.chars().any(|c| matches!(c, '\u{2013}' | '\u{2014}')) {
            problems.extend(text_style::text_problems(
                "(archive member name)",
                name,
                &names,
            ));
        }
        if name.ends_with(".xlsx") {
            problems.extend(text_style::xlsx_problems(name, bytes, &names));
        } else if name.ends_with(".json") {
            problems.extend(text_style::json_bytes_problems(name, bytes, &names));
        } else if name.ends_with(".csv") {
            problems.extend(text_style::csv_problems(name, bytes, &names));
        } else if name.ends_with(".pdf") {
            problems.extend(text_style::pdf_problems(name, bytes, &names));
        } else {
            problems.extend(text_style::text_problems(
                name,
                &String::from_utf8_lossy(bytes),
                &names,
            ));
        }
    }
    problems
}

fn archive_operator_only(entries: &Entries) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (name, bytes) in entries {
        problems.extend(operator_only::text_problems(
            "(archive member name)",
            "file name",
            name,
        ));
        if name.ends_with(".xlsx") {
            problems.extend(operator_only::xlsx_problems(name, bytes));
        } else if name.ends_with(".pdf") {
            let read = text_style::pdf_text(bytes);
            problems.extend(operator_only::pdf_problems(name, bytes, Some(&read)));
        } else {
            let text = String::from_utf8_lossy(bytes);
            problems.extend(operator_only::text_problems(name, "file text", &text));
        }
    }
    problems
}

fn archive_operator_paths(entries: &Entries, roots: &[String]) -> Vec<Problem> {
    let read = |file: &str, location: &str, text: &str| {
        operator_paths::text_problems(file, location, text, roots)
    };
    let mut problems = Vec::new();
    for (name, bytes) in entries {
        problems.extend(read("(archive member name)", "file name", name));
        if name.ends_with(".xlsx") {
            problems.extend(operator_paths::xlsx_problems(name, bytes, roots));
        } else if name.ends_with(".pdf") {
            match text_style::pdf_text(bytes) {
                text_style::PdfText::Pages(pages) => {
                    for (i, page) in pages.iter().enumerate() {
                        problems.extend(read(name, &format!("page {}", i + 1), page));
                    }
                }
                text_style::PdfText::Unreadable(_) => {}
                text_style::PdfText::NotJudged => {
                    problems.extend(read(name, "PDF bytes", &String::from_utf8_lossy(bytes)));
                }
            }
        } else {
            problems.extend(read(name, "file text", &String::from_utf8_lossy(bytes)));
        }
    }
    problems
}

fn archive_claims(entries: &Entries) -> Vec<Problem> {
    let ctx = framework_claims::ClaimContext::for_archive(entries);
    let mut problems = Vec::new();
    for (name, bytes) in entries {
        problems.extend(framework_claims::text_problems(
            "(archive member name)",
            name,
            &ctx,
        ));
        if name.ends_with(".xlsx") {
            problems.extend(framework_claims::xlsx_problems(name, bytes, &ctx));
        } else if name.ends_with(".json") {
            problems.extend(framework_claims::json_bytes_problems(name, bytes, &ctx));
        } else if name.ends_with(".csv") {
            problems.extend(framework_claims::csv_problems(name, bytes, &ctx));
        } else if name.ends_with(".pdf") {
            let read = text_style::pdf_text(bytes);
            problems.extend(framework_claims::pdf_problems_of(name, &read, &ctx));
        } else {
            problems.extend(framework_claims::text_problems(
                name,
                &String::from_utf8_lossy(bytes),
                &ctx,
            ));
        }
    }
    problems
}

/// The five checks the sweeps answer, worked out the old way over `bytes`.
fn judge(
    package: &ProductPackage,
    bytes: &[u8],
    allow_incomplete: bool,
) -> Vec<(CheckId, Vec<Problem>)> {
    let entries = read_zip_entries(bytes).expect("a zip");
    let data = package.data_json.as_str();
    let mut found_secrets = archive_secrets(&entries);
    found_secrets.extend(json_secrets(PDF_DATA, data.as_bytes()));
    found_secrets.extend(key_values::package_problems_reading_every_file(
        &package.key_values,
        &entries,
        data,
    ));
    let (mut style, mut claims) = (Vec::new(), Vec::new());
    if !allow_incomplete {
        claims.extend(archive_claims(&entries));
        claims.extend(framework_claims::pdf_data_problems(
            data,
            &framework_claims::owned_names_of(&[&package.findings_json, data.as_bytes()]),
        ));
        style.extend(archive_style(&entries));
        style.extend(text_style::json_bytes_problems(
            PDF_DATA,
            data.as_bytes(),
            &ClientPaths::default(),
        ));
    }
    let mut notes = archive_operator_only(&entries);
    notes.extend(operator_only::text_problems(PDF_DATA, "data.json", data));
    let roots = &package.operator_roots;
    let mut paths = archive_operator_paths(&entries, roots);
    paths.extend(operator_paths::home_problems(dirs::home_dir().as_deref()));
    paths.extend(operator_paths::text_problems(
        PDF_DATA,
        "data.json",
        data,
        roots,
    ));
    vec![
        (CheckId::Secrets, found_secrets),
        (CheckId::ClientTextStyle, style),
        (CheckId::FrameworkClaimWords, claims),
        (CheckId::InternalNotes, notes),
        (CheckId::OperatorPaths, paths),
    ]
}

/// One pass of the gate over `package` around `pdf`: held to the judge, and to the same pass with
/// nothing swept before. Returns what the judge found.
fn pass(case: &str, package: &mut ProductPackage, pdf: &[u8], allow_incomplete: bool) -> usize {
    let bytes = zip_package(package, pdf).expect("the package zips");
    let report = gate_report(package, &bytes, allow_incomplete);
    let expected = judge(package, &bytes, allow_incomplete);
    for (check, problems) in &expected {
        let got = report.checks.iter().find(|o| o.check == *check);
        assert_eq!(
            &got.expect("the check ran").problems,
            problems,
            "{case}: {check:?}"
        );
    }
    let kept = std::mem::take(&mut package.sweeps);
    let afresh = gate_report(package, &bytes, allow_incomplete);
    package.sweeps = kept;
    let shown = |r: &GateReport| format!("{:?}", r.problems().collect::<Vec<_>>());
    assert_eq!(shown(&report), shown(&afresh), "{case}");
    expected.iter().map(|(_, p)| p.len()).sum()
}

// ---- the bad packages ----------------------------------------------------------------------------

type Spoil = Box<dyn Fn(&mut ProductPackage) + Sync + Send>;

fn bad_packages() -> Vec<(String, Spoil)> {
    let key = planted(SecretShape::StripeLiveSecretKey).value;
    let (head, tail) = key.split_at(16);
    let texts = [
        ("a key", key.clone()),
        ("a key split by a space", format!("{head} {tail}")),
        (
            "a key with a zero-width character",
            format!("{head}\u{200b}{tail}"),
        ),
        ("a long dash", "one \u{2014} two".to_string()),
        ("a claim", "the product is certified".to_string()),
        (
            "an operator-only name",
            "see the rewrite_advisory file".to_string(),
        ),
    ];
    let mut cases: Vec<(String, Spoil)> = Vec::new();
    // How a key can be hidden is a matter of the text and not of the file: a few files show it.
    let few = [
        Surface::DataJson,
        Surface::Readme,
        Surface::XlsxSharedString,
    ];
    for (what, text) in texts {
        let hidden = what.starts_with("a key ");
        let surfaces: &[Surface] = if hidden { &few } else { &ALL_SURFACES };
        for &surface in surfaces {
            let text = text.clone();
            cases.push((
                format!("{what} in {surface:?}"),
                Box::new(move |p| plant(p, surface, &text)),
            ));
        }
    }
    for surface in ALL_SURFACES {
        cases.push((
            format!("the operator's folder in {surface:?}"),
            Box::new(move |p| {
                p.operator_roots.push(OPERATOR_FOLDER.to_string());
                plant(p, surface, &format!("read from {OPERATOR_FOLDER}/a"));
            }),
        ));
        cases.push((
            format!("a recorded key value in {surface:?}"),
            Box::new(move |p| {
                p.key_values = record_of_the_wallet_key();
                plant(p, surface, &wallet_key());
            }),
        ));
    }
    // The files stay as they were and only what they are held against changes.
    cases.push((
        "a folder that became the operator's".to_string(),
        Box::new(|p| p.operator_roots.push(OPERATOR_FOLDER.to_string())),
    ));
    cases.push((
        "a value that came into the record".to_string(),
        Box::new(|p| p.key_values = record_of_the_wallet_key()),
    ));
    cases.push((
        "a record that was never made".to_string(),
        Box::new(|p| p.key_values = KeyValueRecord::SavedBeforeRecording),
    ));
    cases.push((
        "a record that cannot be read".to_string(),
        Box::new(|p| {
            p.key_values = KeyValueRecord::Unreadable {
                reason: "it does not load".to_string(),
            }
        }),
    ));
    // The README keeps its bytes: what excused a word in it was in another file.
    cases.push((
        "a claim that was the client's own name".to_string(),
        Box::new(|p| {
            let mut doc: serde_json::Value =
                serde_json::from_slice(&p.findings_json).expect("parses");
            doc.as_object_mut().expect("an object").remove("a_branch");
            p.findings_json = serde_json::to_vec_pretty(&doc).expect("serializes");
        }),
    ));
    // Files that cannot be read as what they are.
    cases.push((
        "a workbook that is no workbook".to_string(),
        Box::new(|p| p.xlsx = b"not a workbook".to_vec()),
    ));
    cases.push((
        "a workbook with no shared strings".to_string(),
        Box::new(|p| {
            let mut parts = read_zip_entries(&p.xlsx).expect("a zip");
            parts.remove("xl/sharedStrings.xml").expect("the part");
            p.xlsx = super::evasion_tests::zip_of(&parts);
        }),
    ));
    let escaped = key.replacen('s', "\\u0073", 1);
    cases.push((
        "a JSON file that does not parse and holds a key".to_string(),
        Box::new(move |p| p.findings_json = format!("{{\"note\": \"{escaped}\", ").into_bytes()),
    ));
    cases.push((
        "a PDF whose text cannot be read".to_string(),
        Box::new(|p| p.pdf = b"%PDF-1.7 broken %%EOF".to_vec()),
    ));
    let in_the_pdf = key.clone();
    cases.push((
        "an operator-only name in a stand-in PDF".to_string(),
        Box::new(move |p| p.pdf = format!("%PDF rewrite_advisory {in_the_pdf}").into_bytes()),
    ));
    cases
}

/// A clean package that names the folder and the branch and holds the value the cases make
/// harmful.
fn clean(internal: bool) -> ProductPackage {
    let mut p = if internal {
        internal_package()
    } else {
        package()
    };
    p.readme.push_str(&format!(
        "\nFolder {OPERATOR_FOLDER}/a, branch {CLIENT_BRANCH} and {}\n",
        wallet_key()
    ));
    let mut doc: serde_json::Value = serde_json::from_slice(&p.findings_json).expect("parses");
    doc["a_branch"] = serde_json::json!({ "branch": CLIENT_BRANCH });
    p.findings_json = serde_json::to_vec_pretty(&doc).expect("serializes");
    p
}

/// `spoil` breaks a clean package, before the first pass or between the two: every pass finds what
/// the judge finds, and nothing is released but a package whose only fault is a claim.
fn refused_like_before(name: &str, spoil: &Spoil, internal: bool, between: bool) {
    let case = format!("{name}, internal {internal}, between {between}");
    let mut p = clean(internal);
    if between {
        let first = held_refusal(&p).expect("zips");
        assert!(first.is_none(), "{case}: {:?}", first.map(|f| f.report));
    }
    spoil(&mut p);
    if !between {
        pass(&case, &mut p, PRE_COMPILE_PDF, internal);
    }
    let pdf = p.pdf.clone();
    let found = pass(&case, &mut p, &pdf, internal);
    // The operator's own package may carry a dash or a claim, and so may a client's own code (the
    // datasets are planted in their Snippet column).
    let words = name.starts_with("a long dash") || name.starts_with("a claim");
    let may_ship = words && (internal || name.contains("Dataset"));
    assert_eq!(found == 0, may_ship, "{case}");
    if may_ship {
        return;
    }
    let released = release_checked(p, internal);
    // A claim is named and stops no package (Zach, 2026-12-25). Everything else does.
    if name.starts_with("a claim") {
        let zip = released.unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(zip.report.warnings().count(), found, "{case}");
    } else {
        assert!(matches!(released, Err(ReleaseError::Blocked(_))), "{case}");
    }
}

#[test]
fn a_bad_package_is_refused_as_before_and_a_claim_is_only_named() {
    let cases = bad_packages();
    assert!(cases.len() >= 50, "{}", cases.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| loop {
                let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((name, spoil)) = cases.get(at) else {
                    break;
                };
                refused_like_before(name, spoil, false, false);
                refused_like_before(name, spoil, false, true);
                refused_like_before(name, spoil, true, true);
            });
        }
    });
}

/// A package put right after a refusal is judged on what it holds now.
#[test]
fn a_package_put_right_after_a_refusal_is_released() {
    let mut p = clean(false);
    let readme = p.readme.clone();
    let key = planted(SecretShape::StripeLiveSecretKey).value;
    plant(&mut p, Surface::Readme, &key);
    assert!(held_refusal(&p).expect("zips").is_some());
    p.readme = readme;
    assert!(held_refusal(&p).expect("zips").is_none());
    assert!(release(p).is_ok());
}

/// The bound of the work: over the two passes of an export every sweep reads every file once. The
/// PDF is another file in the second pass, and so is the manifest that states its hash.
#[test]
fn an_export_sweeps_each_file_once_and_reads_the_workbook_once_a_pass() {
    let mut p = clean(false);
    let mut run = RunKeyValues::start();
    let other = format!("const signer = new Wallet(\"{}\");\n", wallet_hex_key(5171));
    run.record_files("acme/portal", &[("src/signer.ts".to_string(), other)]);
    p.key_values = run.into_record();
    let read_before = archive::CELL_READS.get();
    assert!(held_refusal(&p).expect("zips").is_none());
    let bytes = zip_package(&p, &p.pdf).expect("zips");
    assert!(gate_report(&p, &bytes, false).is_clean());
    assert_eq!(archive::CELL_READS.get() - read_before, 2);

    let mut times: HashMap<(Sweep, String), usize> = HashMap::new();
    for ran in p.sweeps.ran.lock().expect("no sweep stopped").iter() {
        *times.entry(ran.clone()).or_default() += 1;
    }
    let mut files: Vec<String> = read_zip_entries(&bytes)
        .expect("a zip")
        .into_keys()
        .collect();
    files.push(PDF_DATA.to_string());
    let sweeps = [
        Sweep::Secrets,
        Sweep::TextStyle,
        Sweep::OperatorOnly,
        Sweep::OperatorPaths,
        Sweep::KeyValues,
        Sweep::FrameworkClaims,
    ];
    assert_eq!(times.len(), files.len() * sweeps.len());
    for file in &files {
        let changed = file.ends_with(".pdf") || file == MANIFEST_JSON;
        for sweep in sweeps {
            let ran = times[&(sweep, file.clone())];
            assert_eq!(ran, if changed { 2 } else { 1 }, "{sweep:?} over {file}");
        }
    }

    // The very same archive again: only its PDF is read, which is never answered from memory.
    let before = p.sweeps.ran.lock().expect("no sweep stopped").len();
    assert!(gate_report(&p, &bytes, false).is_clean());
    let ran = p.sweeps.ran.lock().expect("no sweep stopped")[before..].to_vec();
    assert_eq!(ran.len(), sweeps.len(), "{ran:?}");
    assert!(ran.iter().all(|(_, file)| file.ends_with(".pdf")));
}

/// While each workbook is read once, another workbook is another reading and an unreadable one
/// stays unreadable; after it, nothing is kept.
#[test]
fn a_workbook_read_once_never_answers_for_another() {
    let one = package().xlsx;
    let two = rewrite_xlsx_part(&one, "xl/sharedStrings.xml", |xml| {
        xml.replacen("</t>", " (another workbook)</t>", 1)
    });
    let (cells, strings) = (xlsx_cells(&one), xlsx_strings(&one));
    let (other_cells, other_strings) = (xlsx_cells(&two), xlsx_strings(&two));
    let broken = xlsx_cells(b"not a workbook");
    assert!(broken.is_err());
    assert_ne!(strings, other_strings);
    {
        let _outer = archive::WorkbookReadOnce::begin();
        for _ in 0..2 {
            let _inner = archive::WorkbookReadOnce::begin();
            assert_eq!(xlsx_cells(&one), cells);
            assert_eq!(xlsx_strings(&one), strings);
            assert_eq!(xlsx_cells(&two), other_cells);
            assert_eq!(xlsx_strings(&two), other_strings);
            assert_eq!(xlsx_cells(b"not a workbook"), broken);
        }
        let before = archive::CELL_READS.get();
        assert_eq!(xlsx_cells(&one), cells);
        assert_eq!(
            archive::CELL_READS.get(),
            before,
            "an inner end keeps the outer's"
        );
    }
    let before = archive::CELL_READS.get();
    assert_eq!(xlsx_cells(&one), cells);
    assert_eq!(archive::CELL_READS.get(), before + 1);
}
