//! #1107 across the whole client package: no file a client opens says the preparer "signed off"
//! the report, or offers a "re-scan" or a "delta rescan". A real package is built and released
//! through the gate (the PDF compiled by Typst), once as an unreviewed draft and once reviewed,
//! and every member is read as the client reads it: the PDF's text, every workbook string, and
//! the README, the manifest and every CSV and JSON file as text. Synthetic rows only.

use std::collections::{BTreeMap, HashMap};

use super::archive::{read_zip_entries, xlsx_strings};
use super::tests::{client_options, scan_report};
use super::text_style::{pdf_text, PdfText};
use super::*;
use crate::report_export::{finding_key, DispositionWire, ReviewedReport};

const STEM: &str = "acme-inspection";

/// The old wording, case ignored: none of it may reach a client file.
const RETIRED: [&str; 6] = [
    "signed off",
    "sign off",
    "sign-off",
    "re-scans",
    "delta rescan",
    "signs a short addendum",
];

/// Every member of a released package as the text a client reads, by member name.
async fn client_texts(dispositions: &HashMap<String, DispositionWire>) -> BTreeMap<String, String> {
    let sealed = scan_report().seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, dispositions);
    let package = build_product_package_with_stem(&reviewed, None, &client_options(), STEM)
        .await
        .expect("the package builds");
    let released = release(package).expect("a clean package clears the gate");
    let entries = read_zip_entries(&released.bytes).expect("the zip reads");
    let mut texts = BTreeMap::new();
    for (name, bytes) in entries {
        let text = if name.ends_with(".pdf") {
            match pdf_text(&bytes) {
                PdfText::Pages(pages) => pages.join("\n"),
                PdfText::NotJudged => panic!("{name}: not a compiled PDF"),
                PdfText::Unreadable(why) => panic!("{name}: the PDF's text does not read: {why}"),
            }
        } else if name.ends_with(".xlsx") {
            xlsx_strings(&bytes)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .join("\n")
        } else {
            String::from_utf8(bytes).unwrap_or_else(|_| panic!("{name} is text"))
        };
        texts.insert(name, text);
    }
    texts
}

fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn retired_hits(texts: &BTreeMap<String, String>) -> Vec<String> {
    let mut hits = Vec::new();
    for (name, text) in texts {
        let lower = collapsed(text).to_lowercase();
        for word in RETIRED {
            if lower.contains(word) {
                hits.push(format!("{name}: {word:?}"));
            }
        }
    }
    hits
}

fn pdf_of(texts: &BTreeMap<String, String>) -> String {
    let pdfs: Vec<&String> = texts
        .iter()
        .filter(|(name, _)| name.ends_with(".pdf"))
        .map(|(_, text)| text)
        .collect();
    assert_eq!(pdfs.len(), 1, "one PDF in the package");
    collapsed(pdfs[0])
}

#[tokio::test]
async fn no_file_of_a_draft_package_says_signed_off_or_rescan() {
    let texts = client_texts(&HashMap::new()).await;
    assert!(texts.keys().any(|n| n.ends_with(".xlsx")), "anti-vacuity");
    assert!(
        retired_hits(&texts).is_empty(),
        "{:?}",
        retired_hits(&texts)
    );
    let pdf = pdf_of(&texts);
    assert!(pdf.contains("(unreviewed draft)"), "{pdf}");
    assert!(pdf.contains("re-inspects the repo"), "{pdf}");
    assert!(
        pdf.contains("a monthly inspection of what changed"),
        "{pdf}"
    );
}

#[tokio::test]
async fn no_file_of_a_reviewed_package_says_signed_off_or_rescan() {
    let finding = scan_report().findings[0].clone();
    let mut dispositions = HashMap::new();
    dispositions.insert(
        finding_key(&finding),
        DispositionWire {
            state: "Ignored".to_string(),
            reason: "test fixture only".to_string(),
            bucket: String::new(),
            confirmed_by_client: false,
        },
    );
    let texts = client_texts(&dispositions).await;
    assert!(
        retired_hits(&texts).is_empty(),
        "{:?}",
        retired_hits(&texts)
    );
    let pdf = pdf_of(&texts);
    assert!(pdf.contains("Prepared and reviewed by: "), "{pdf}");
    assert!(!pdf.contains("unreviewed draft"), "{pdf}");
    assert!(pdf.contains("re-inspects the repo"), "{pdf}");
}
