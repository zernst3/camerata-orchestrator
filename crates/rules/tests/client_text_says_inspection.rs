//! House style: client-read rule text calls Camerata's own work an inspection, never a scan
//! (#395).
//!
//! Two gates:
//! - **No re-scan, anywhere.** No client-reaching field (`common::client_reaching_fields`) says
//!   "rescan", "re-scan" or any of their forms. Only this inspection is ever run again, so the
//!   word can only mean it. "Verify by re-running the inspection" is the wording.
//! - **No scan in any client-reaching field, unless it names another tool's scan.** Every word
//!   with the stem `scan` in a title, summary, decision text, option label, directive, why,
//!   remediation, finding text or escalation condition must sit inside one of the phrases of
//!   [`OTHER_SCANS`]: each names a scan the client runs with a tool of their own (CodeQL code
//!   scanning, osv-scanner, Semgrep, a secret scan, a linter or an AST check) or a database's
//!   own table scan. The list is closed: new text that says "scan" for anything else fails here,
//!   and the fix is to reword it, not to widen the list.
//!
//! Identifiers are not text: a rule id, an option id and a `[[sources]].linter` keep their
//! names (`CICD-SEMGREP-SECURITY-SCAN-1` stays), so those slots are skipped.

mod common;

use camerata_rules::{corpus_path, load_corpus_lenient, RuleSet};
use common::client_reaching_fields;

/// The phrases in which "scan" names something other than this inspection, each with what it is.
/// Matched case-blind against the text of a client-reaching field.
const OTHER_SCANS: &[(&str, &str)] = &[
    (
        "code scanning",
        "GitHub's code scanning feature, by its own name",
    ),
    ("code-scanning", "the name of the client's CodeQL workflow"),
    ("codeql scan results", "what GitHub's CodeQL shows"),
    ("osv-scanner", "the OSV tool, by its own name"),
    (
        "osv-scan:",
        "the job id of the client's osv-scanner workflow",
    ),
    (
        "dependency vulnerability scanner by google",
        "the title of the OSV-Scanner page cited as a source",
    ),
    ("secret scan", "a secret scanner the client runs"),
    ("secret-scan", "a secret scanner the client runs"),
    (
        "repository-wide scan finds",
        "a secret scanner the client runs",
    ),
    ("ast scan", "a static analysis check the client wires in"),
    ("linter that scans", "a migration linter"),
    ("narrow a scan", "a database's own table scan"),
    ("full table scan", "a database's own table scan"),
    ("full-table scan", "a database's own table scan"),
    ("sequential scan", "a database's own table scan"),
    ("sequential-scan", "a database's own table scan"),
    ("rows.scan(", "Go's database/sql method, by its own name"),
    (").scan(&", "GORM's method, by its own name"),
    (
        "configurationpropertiesscan",
        "a Spring annotation, by its own name",
    ),
];

/// Whether `word` (lowercase) is a form of re-scan.
fn is_rescan(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
    w.starts_with("rescan") || w.starts_with("re-scan")
}

/// The words of `text` that are a form of re-scan.
fn rescan_words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(str::to_ascii_lowercase)
        .filter(|w| is_rescan(w))
        .collect()
}

/// Every word of `text` with the stem `scan` that sits in none of [`OTHER_SCANS`].
fn own_scans(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    // The byte ranges the allowed phrases cover.
    let mut covered: Vec<(usize, usize)> = Vec::new();
    for (phrase, _) in OTHER_SCANS {
        let mut from = 0;
        while let Some(at) = lower[from..].find(phrase) {
            let start = from + at;
            covered.push((start, start + phrase.len()));
            from = start + phrase.len();
        }
    }
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find("scan") {
        let start = from + at;
        from = start + "scan".len();
        if covered.iter().any(|(a, b)| *a <= start && start < *b) {
            continue;
        }
        let word_start = lower[..start]
            .rfind(|c: char| c.is_whitespace())
            .map_or(0, |i| i + 1);
        let word_end = lower[start..]
            .find(|c: char| c.is_whitespace())
            .map_or(lower.len(), |i| start + i);
        out.push(lower[word_start..word_end].to_string());
    }
    out
}

/// Whether a slot holds an identifier (a rule id, an option id or a source's linter name) rather
/// than prose. Identifiers keep their names, so the gate does not read them.
fn is_identifier(loc: &str) -> bool {
    loc == "rule id" || loc.starts_with("option id ") || loc.starts_with("source linter ")
}

fn offenders(corpus: &RuleSet) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for f in client_reaching_fields(corpus) {
        for w in rescan_words(f.text) {
            out.insert(format!("{}: {}: says {w:?}", f.rule_id, f.loc));
        }
        if is_identifier(&f.loc) {
            continue;
        }
        for w in own_scans(f.text) {
            out.insert(format!("{}: {}: says {w:?}", f.rule_id, f.loc));
        }
    }
    out.into_iter().collect()
}

#[tokio::test]
async fn client_read_rule_text_says_inspection_and_never_rescan() {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
    assert!(corpus.iter().count() > 100, "vacuity guard");
    let found = offenders(&corpus);
    assert!(
        found.is_empty(),
        "client-read rule text calls this work an inspection, never a scan ({} offenders):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

#[test]
fn the_matcher_finds_our_own_scan_and_spares_another_tools() {
    assert_eq!(
        rescan_words("Verify by rescanning: the line is gone. Re-scan later."),
        vec!["rescanning:", "re-scan"]
    );
    assert!(rescan_words("Verify by re-running the inspection.").is_empty());
    assert_eq!(
        own_scans("Run the scan again and check the scanner."),
        vec!["scan", "scanner."]
    );
    assert!(own_scans("Enable CodeQL code scanning, then run osv-scanner.").is_empty());
    assert!(own_scans("The planner no longer does a full table scan.").is_empty());
    // A phrase covers only the words inside it.
    assert_eq!(
        own_scans("A secret scan finds nothing; the next scan does too."),
        vec!["scan"]
    );
}

#[tokio::test]
async fn every_allowed_phrase_is_still_used_by_a_client_reaching_field() {
    // A phrase no field uses any more is dead weight that would let a later rule through.
    let (corpus, _) = load_corpus_lenient(&corpus_path()).await;
    let texts: Vec<String> = client_reaching_fields(&corpus)
        .iter()
        .filter(|f| !is_identifier(&f.loc))
        .map(|f| f.text.to_ascii_lowercase())
        .collect();
    for (phrase, what) in OTHER_SCANS {
        assert!(
            texts.iter().any(|t| t.contains(phrase)),
            "{phrase:?} ({what}) is in no client-reaching field: drop it"
        );
    }
}

#[tokio::test]
async fn the_gate_reads_every_prose_field_and_skips_identifiers() {
    // Planted in every slot of a synthetic rule: each prose slot must be reported, none of the
    // identifier slots, and the source's linter (an identifier) must not be.
    let (_dir, corpus) = common::load_planted("scan").await;
    let found = offenders(&corpus);
    for loc in common::PLANTED_LOCATIONS {
        assert!(
            found.iter().any(|o| o.starts_with(loc)),
            "{loc} is not read by the gate: {found:?}"
        );
    }
    assert!(
        found.iter().all(|o| !o.contains("rule id")
            && !o.contains("option id")
            && !o.contains("source linter")),
        "an identifier slot was reported: {found:?}"
    );
}
