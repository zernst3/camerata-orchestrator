//! A dependency audit that did not run names its repository in every client file (#591).
//!
//! The note a failed dependency audit leaves carries the repository it is about, but the client
//! text used to be the fixed sentence "did not run on this repo", so a package of several
//! repositories did not say which one. The client text now names the repository the note carries:
//! in the PDF's data, `json/inspection.json` and the workbook, the three files a dependency note
//! reaches (see `the_dependency_notes_reach_the_pdf_the_inspection_json_and_the_workbook_only`).
//!
//! A one-repo package names its repository too, as the other dependency notes already do ("found
//! no lockfiles in acme/portal", "timed out after 300 s for acme/portal"). Only a note stored before
//! notes carried their repository keeps "this repo", and in a package of several repositories such
//! a note says it was one of them rather than claiming a repository it cannot name.

use super::operator_path_tests::{client_texts, package_of, released};
use super::tests::client_options;
use crate::onboard::CoverageNote;

/// The three client files a dependency note reaches.
const CLIENT_FILES: [&str; 3] = [
    "PDF data",
    "json/inspection.json",
    "acme-inspection-findings.xlsx (strings)",
];

/// The sentence a scan stores for a dependency audit that did not run (`DID_NOT_RUN_FIXED`).
const STORED_FIXED: &str = "dependency audit (osv-scanner) did not run on this repo";

/// A process exit with the tool's own words, as a scan build before #557 stored it.
const STORED_PROCESS_EXIT: &str = "dependency audit (osv-scanner) did not run: process exited \
                                   with code 2: failed to open db.json: permission denied";

fn osv_note(repo: Option<&str>, message: &str) -> CoverageNote {
    CoverageNote {
        tool: "osv-scanner".to_string(),
        message: message.to_string(),
        repo: repo.map(str::to_string),
        tool_failed: false,
    }
}

/// The client files of a package built from a report over `repos` with `notes`.
fn client_files(
    repos: &[&str],
    notes: Vec<CoverageNote>,
) -> std::collections::BTreeMap<String, String> {
    let package = package_of(notes, client_options(), |report| {
        report.repos = repos.iter().map(|r| r.to_string()).collect();
    });
    let (data_json, zip) = released(package);
    client_texts(data_json, &zip)
}

fn assert_every_file_says(
    texts: &std::collections::BTreeMap<String, String>,
    wanted: &str,
    case: &str,
) {
    for file in CLIENT_FILES {
        assert!(
            texts[file].to_lowercase().contains(&wanted.to_lowercase()),
            "{case}: {file} does not say {wanted:?}"
        );
    }
}

fn assert_no_file_says(
    texts: &std::collections::BTreeMap<String, String>,
    unwanted: &str,
    case: &str,
) {
    for file in CLIENT_FILES {
        assert!(
            !texts[file]
                .to_lowercase()
                .contains(&unwanted.to_lowercase()),
            "{case}: {file} still says {unwanted:?}"
        );
    }
}

/// The red case of #591: two repositories, one dependency audit failed, and every client file
/// names that repository and never says "this repo".
#[test]
fn a_two_repo_package_names_the_repo_whose_dependency_audit_did_not_run_in_every_client_file() {
    for (case, stored) in [
        ("fixed wording", STORED_FIXED),
        ("tool words rewritten at export", STORED_PROCESS_EXIT),
    ] {
        let texts = client_files(
            &["acme/portal", "acme/api"],
            vec![osv_note(Some("acme/api"), stored)],
        );
        assert_every_file_says(
            &texts,
            "dependency audit (osv-scanner) did not run on acme/api",
            case,
        );
        assert_no_file_says(&texts, "did not run on this repo", case);
        assert_no_file_says(&texts, "did not run on acme/portal", case);
    }
}

/// Two failed audits in one package each name their own repository.
#[test]
fn two_failed_audits_each_name_their_own_repo() {
    let texts = client_files(
        &["acme/portal", "acme/api"],
        vec![
            osv_note(Some("acme/portal"), STORED_FIXED),
            osv_note(Some("acme/api"), STORED_PROCESS_EXIT),
        ],
    );
    for repo in ["acme/portal", "acme/api"] {
        assert_every_file_says(
            &texts,
            &format!("dependency audit (osv-scanner) did not run on {repo}"),
            repo,
        );
    }
    assert_no_file_says(&texts, "did not run on this repo", "two failed audits");
}

/// A reason the engine wrote itself stays, after the repository it is about.
#[test]
fn an_engine_reason_keeps_its_words_after_the_repo() {
    for reason in [
        "no network",
        "subprocess timed out after 120 s",
        "it exited normally but produced no output",
    ] {
        let texts = client_files(
            &["acme/portal", "acme/api"],
            vec![osv_note(
                Some("acme/api"),
                &format!("dependency audit (osv-scanner) did not run: {reason}"),
            )],
        );
        assert_every_file_says(
            &texts,
            &format!("dependency audit (osv-scanner) did not run on acme/api: {reason}"),
            reason,
        );
    }
}

/// A one-repo package names its repository as well: it reads like the other dependency notes.
#[test]
fn a_one_repo_package_names_its_repo_too() {
    let texts = client_files(
        &["acme/portal"],
        vec![osv_note(Some("acme/portal"), STORED_FIXED)],
    );
    assert_every_file_says(
        &texts,
        "dependency audit (osv-scanner) did not run on acme/portal",
        "one repo",
    );
    assert_no_file_says(&texts, "did not run on this repo", "one repo");
}

/// A note stored before notes carried their repository: one repository is still "this repo"; in a
/// package of several the client reads that it was one of them, never a repository named at random
/// and never "this repo" when there is more than one.
#[test]
fn a_stored_note_without_its_repo_never_names_the_wrong_one() {
    let one = client_files(&["acme/portal"], vec![osv_note(None, STORED_FIXED)]);
    assert_every_file_says(
        &one,
        "dependency audit (osv-scanner) did not run on this repo",
        "one repo, no repo on the note",
    );

    let two = client_files(
        &["acme/portal", "acme/api"],
        vec![osv_note(None, STORED_PROCESS_EXIT)],
    );
    assert_every_file_says(
        &two,
        "dependency audit (osv-scanner) did not run on one of the repos in this inspection",
        "two repos, no repo on the note",
    );
    assert_no_file_says(
        &two,
        "did not run on this repo",
        "two repos, no repo on the note",
    );
    for repo in ["acme/portal", "acme/api"] {
        assert_no_file_says(
            &two,
            &format!("did not run on {repo}"),
            "two repos, no repo on the note",
        );
    }
}
