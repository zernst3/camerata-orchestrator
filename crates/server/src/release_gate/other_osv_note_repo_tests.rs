//! The other osv-scanner notes name their repository in a package of several repositories (#893).
//!
//! #591 made the "did not run" note name its repository. The other notes osv-scanner leaves on a
//! run that did happen still did not: "Dependency manifests not audited (no lockfile): ...",
//! "Dependency files not read: ..." and the sentence about files that could not be copied into the
//! private copy. In a package of several repositories a client could not tell which repository
//! `web/package.json` belongs to. Through the same `client_note_text` path as #591, each of these
//! now starts with "In <repo>: " when the package has more than one repository, in every client
//! file a dependency note reaches (the PDF's data, `json/inspection.json` and the workbook).
//!
//! A one-repo package keeps today's words: there is only one repository the note can mean, and the
//! cover already names it. A note stored without its repository says "In one of the repos in this
//! inspection: " among several, as the #591 note does, and never names a repository at random.

use super::operator_path_tests::{client_texts, package_of, released};
use super::tests::client_options;
use crate::onboard::CoverageNote;

/// The three client files a dependency note reaches.
const CLIENT_FILES: [&str; 3] = [
    "PDF data",
    "json/inspection.json",
    "acme-inspection-findings.xlsx (strings)",
];

/// The manifests sentence a scan stores (`manifests::manifests_sentence` for `web/package.json`).
const MANIFESTS: &str = "Dependency manifests not audited (no lockfile): web/package.json. \
                         osv-scanner reads lockfiles, so the packages these declare were not \
                         checked for known vulnerabilities.";

/// The unread-files sentence a scan stores, from osv-scanner's real stderr shape.
fn unread() -> String {
    crate::dep_audit::unread_files_sentence(
        "Error during extraction: web/yarn.lock: unexpected token\n",
        std::path::Path::new("/nonexistent-scan-dir"),
    )
    .expect("an error line makes the unread-files sentence")
}

/// The not-copied sentence a scan stores for osv-scanner (`scan_mirror::not_copied_note`).
fn not_copied(repo: &str) -> String {
    crate::scan_mirror::not_copied_note(repo, "osv-scanner", &["web/package-lock.json".to_string()])
        .expect("one file failed to copy")
        .message
}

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
    let package = package_of(notes, &client_options(), |report| {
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
            texts[file].contains(wanted),
            "{case}: {file} does not say {wanted:?}:\n{}",
            texts[file]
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
            !texts[file].contains(unwanted),
            "{case}: {file} says {unwanted:?}:\n{}",
            texts[file]
        );
    }
}

/// The three note kinds, each as a scan stores it for `repo`, with the words it starts with.
fn the_three_notes(repo: &str) -> [(&'static str, String, &'static str); 3] {
    [
        (
            "manifests not audited",
            MANIFESTS.to_string(),
            "Dependency manifests not audited (no lockfile): web/package.json",
        ),
        (
            "files not read",
            unread(),
            "Dependency files not read: osv-scanner reported problems reading some files",
        ),
        (
            "files not copied",
            not_copied(repo),
            "1 file(s) could not be copied into the private copy of the repository",
        ),
    ]
}

/// The red case of #893: two repositories, and each kind of note on `acme/api` starts with
/// "In acme/api: " in every client file.
#[test]
fn in_a_two_repo_package_each_other_osv_note_starts_with_its_repo_in_every_client_file() {
    for (case, message, opening) in the_three_notes("acme/api") {
        let texts = client_files(
            &["acme/portal", "acme/api"],
            vec![osv_note(Some("acme/api"), &message)],
        );
        assert_every_file_says(&texts, &format!("In acme/api: {opening}"), case);
        assert_no_file_says(&texts, "In acme/portal: ", case);
    }
}

/// Two repositories with a note each: each note names its own repository.
#[test]
fn two_repos_with_a_note_each_name_their_own_repo() {
    let texts = client_files(
        &["acme/portal", "acme/api"],
        vec![
            osv_note(Some("acme/portal"), MANIFESTS),
            osv_note(Some("acme/api"), &unread()),
        ],
    );
    assert_every_file_says(
        &texts,
        "In acme/portal: Dependency manifests not audited (no lockfile): web/package.json",
        "portal",
    );
    assert_every_file_says(&texts, "In acme/api: Dependency files not read: ", "api");
    assert_no_file_says(&texts, "In acme/api: Dependency manifests", "api");
    assert_no_file_says(
        &texts,
        "In acme/portal: Dependency files not read",
        "portal",
    );
}

/// A note that joins several sentences (manifests, unread files and files not copied, as a run
/// stores them) names its repository once, at its start.
#[test]
fn a_joined_note_names_its_repo_once_at_the_start() {
    let joined = format!("{MANIFESTS} {} {}", unread(), not_copied("acme/api"));
    let texts = client_files(
        &["acme/portal", "acme/api"],
        vec![osv_note(Some("acme/api"), &joined)],
    );
    assert_every_file_says(
        &texts,
        "In acme/api: Dependency manifests not audited (no lockfile): web/package.json",
        "joined",
    );
    for file in CLIENT_FILES {
        assert_eq!(
            texts[file].matches("In acme/api: ").count(),
            // The PDF's data and the inspection JSON carry the note in the dependency snapshot and
            // in the coverage gaps; the workbook carries it once on each sheet that lists it. The
            // count that matters is that no sentence inside the note gets a prefix of its own.
            texts[file]
                .matches("In acme/api: Dependency manifests")
                .count(),
            "joined: {file} names the repo inside the note:\n{}",
            texts[file]
        );
    }
}

/// A one-repo package keeps today's words: no "In <repo>: " before any of the three notes.
#[test]
fn a_one_repo_package_keeps_todays_words() {
    for (case, message, opening) in the_three_notes("acme/portal") {
        let texts = client_files(
            &["acme/portal"],
            vec![osv_note(Some("acme/portal"), &message)],
        );
        assert_every_file_says(&texts, opening, case);
        assert_no_file_says(&texts, "In acme/portal: ", case);
    }
}

/// A note stored without its repository: in a package of several it says it is about one of them,
/// never a repository named at random; in a package of one it keeps today's words.
#[test]
fn a_stored_note_without_its_repo_never_names_the_wrong_one() {
    let two = client_files(
        &["acme/portal", "acme/api"],
        vec![osv_note(None, MANIFESTS)],
    );
    assert_every_file_says(
        &two,
        "In one of the repos in this inspection: Dependency manifests not audited",
        "two repos, no repo on the note",
    );
    for repo in ["acme/portal", "acme/api"] {
        assert_no_file_says(
            &two,
            &format!("In {repo}: "),
            "two repos, no repo on the note",
        );
    }

    let one = client_files(&["acme/portal"], vec![osv_note(None, MANIFESTS)]);
    assert_every_file_says(&one, MANIFESTS, "one repo, no repo on the note");
    assert_no_file_says(&one, "In one of the repos", "one repo, no repo on the note");
}

/// The notes that already name their repository are left as they are: the "did not run" note of
/// #591, and the "found no lockfiles in" note even when a not-copied sentence follows it.
#[test]
fn a_note_that_already_names_its_repo_gets_no_second_name() {
    let no_lockfiles = format!(
        "dependency audit (osv-scanner) found no lockfiles in acme/api; no dependency exposure \
         detected {}",
        not_copied("acme/api")
    );
    let texts = client_files(
        &["acme/portal", "acme/api"],
        vec![
            osv_note(Some("acme/api"), &no_lockfiles),
            osv_note(
                Some("acme/portal"),
                "dependency audit (osv-scanner) did not run on this repo",
            ),
        ],
    );
    assert_every_file_says(&texts, "found no lockfiles in acme/api", "no lockfiles");
    assert_every_file_says(
        &texts,
        "did not run on acme/portal",
        "did not run (#591 unchanged)",
    );
    assert_no_file_says(&texts, "In acme/api: ", "no lockfiles");
    assert_no_file_says(&texts, "In acme/portal: ", "did not run");
}

/// The path itself, one note at a time: `client_note_text` adds the repository to exactly these
/// three openings, and only when the inspection has more than one repository.
#[test]
fn client_note_text_prefixes_only_the_three_openings_and_only_among_several_repos() {
    use crate::dep_audit::client_note_text;
    for (case, message, _) in the_three_notes("acme/api") {
        let note = osv_note(Some("acme/api"), &message);
        assert_eq!(
            client_note_text(&note, 2),
            format!(
                "In acme/api: {}",
                crate::dep_audit::client_note_message(&message)
            ),
            "{case}, two repos"
        );
        assert_eq!(
            client_note_text(&note, 1),
            crate::dep_audit::client_note_message(&message),
            "{case}, one repo"
        );
    }
    // A blank repository on the note is no repository.
    assert_eq!(
        client_note_text(&osv_note(Some("  "), MANIFESTS), 2),
        format!("In one of the repos in this inspection: {MANIFESTS}")
    );
    // A stored unread-files sentence that quoted stderr lines loses the quote and gains the repo.
    let stored = "Dependency files not read: osv-scanner reported problems reading some files, so \
                  they may not have been checked (Error: web/yarn.lock: bad token).";
    assert_eq!(
        client_note_text(&osv_note(Some("acme/api"), stored), 2),
        "In acme/api: Dependency files not read: osv-scanner reported problems reading some \
         files, so they may not have been checked."
    );
    // Words that merely mention a not-copied file later in the sentence are not an opening.
    let other = "dependency audit (osv-scanner) found no lockfiles in acme/api; 2 file(s) could \
                 not be copied into the private copy of the repository the tools run on.";
    assert_eq!(
        client_note_text(&osv_note(Some("acme/api"), other), 2),
        other
    );
}
