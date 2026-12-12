//! The private-copy note names its repository in a package of several repositories (#992).
//!
//! The code tools (semgrep, eslint, ruff, clippy) run on a private copy of each repository. A file
//! that could not be copied into it leaves a note (`scan_mirror::not_copied_note`, keyed
//! `scan_mirror::MIRROR_NOTE_TOOL`) that names the files and not the repository, and the
//! disclosure line merged identical messages from different repositories into one. #893 (PR 965)
//! named the repository on the osv-scanner notes. In a package of several repositories each
//! private-copy note now starts with "In <repo>: ", one note per repository, never merged across
//! repositories, in every client file the note reaches (the PDF's data and the workbook). A
//! one-repo package keeps today's words.

use super::operator_path_tests::{client_texts, package_of, released};
use super::tests::client_options;
use crate::onboard::CoverageNote;

/// The client files a tool coverage line reaches.
const CLIENT_FILES: [&str; 2] = ["PDF data", "acme-inspection-findings.xlsx (strings)"];

/// The private-copy note a scan stores for `repo` when `files` could not be copied.
fn mirror_note(repo: Option<&str>, files: &[&str]) -> CoverageNote {
    let mut note = crate::scan_mirror::not_copied_note(
        repo.unwrap_or("acme/unknown"),
        crate::scan_mirror::MIRROR_NOTE_TOOL,
        &files.iter().map(|f| f.to_string()).collect::<Vec<_>>(),
    )
    .expect("a file failed to copy");
    note.repo = repo.map(str::to_string);
    note
}

/// The words of the note for one file, as the scan stores them.
fn sentence(file: &str) -> String {
    format!(
        "1 file(s) {} the tools run on, so those tools did not check them: {file}.",
        crate::scan_mirror::NOT_COPIED_PHRASE
    )
}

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

/// Two repositories that both skip the same file: two notes, each naming its repository, in every
/// client file. Before #992 they merged into one line that named neither.
#[test]
fn two_repositories_that_skip_the_same_file_get_one_note_each_naming_it() {
    let texts = client_files(
        &["acme/api", "acme/web"],
        vec![
            mirror_note(Some("acme/api"), &["src/shared.js"]),
            mirror_note(Some("acme/web"), &["src/shared.js"]),
        ],
    );
    let bare = sentence("src/shared.js");
    for file in CLIENT_FILES {
        let text = &texts[file];
        for repo in ["acme/api", "acme/web"] {
            let wanted = format!("In {repo}: {bare}");
            assert!(
                text.contains(&wanted),
                "{file} does not say {wanted:?}:\n{text}"
            );
        }
        // A file can carry the notes in more than one place (the PDF data has them in the
        // executive summary and in the method section), so the count is per repository: every
        // copy of the sentence names a repository, and each repository has as many as the other.
        let api = text.matches(&format!("In acme/api: {bare}")).count();
        let web = text.matches(&format!("In acme/web: {bare}")).count();
        assert_eq!(
            text.matches(&bare).count(),
            api + web,
            "{file}: a copy of the note names no repository:\n{text}"
        );
        assert_eq!(
            api, web,
            "{file}: one note per repository, never merged:\n{text}"
        );
    }
}

/// Two notes from one repository stay one line for it (deduplicated as before), and a second
/// repository's note is its own line.
#[test]
fn notes_of_one_repository_stay_together_and_apart_from_another_repository() {
    let texts = client_files(
        &["acme/api", "acme/web"],
        vec![
            mirror_note(Some("acme/api"), &["src/a.js"]),
            mirror_note(Some("acme/web"), &["src/b.js"]),
            mirror_note(Some("acme/api"), &["src/a.js"]),
        ],
    );
    for file in CLIENT_FILES {
        let text = &texts[file];
        assert!(
            text.contains(&format!("In acme/api: {}", sentence("src/a.js"))),
            "{file}:\n{text}"
        );
        assert!(
            text.contains(&format!("In acme/web: {}", sentence("src/b.js"))),
            "{file}:\n{text}"
        );
        // Deduplicated within acme/api: its note appears as often as acme/web's single note.
        assert_eq!(
            text.matches(&sentence("src/a.js")).count(),
            text.matches(&sentence("src/b.js")).count(),
            "{file}:\n{text}"
        );
    }
}

/// A one-repo package keeps today's words: the note can only mean that repository.
#[test]
fn a_one_repo_package_keeps_the_words_without_the_repository() {
    let texts = client_files(
        &["acme/api"],
        vec![mirror_note(Some("acme/api"), &["src/shared.js"])],
    );
    for file in CLIENT_FILES {
        let text = &texts[file];
        assert!(text.contains(&sentence("src/shared.js")), "{file}:\n{text}");
        assert!(!text.contains("In acme/api: "), "{file}:\n{text}");
    }
}

/// A note stored before notes carried their repository names none it cannot know: among several
/// repositories it says "In one of the repos in this inspection: ", as the #591 and #893 notes do.
#[test]
fn a_stored_note_with_no_repository_never_names_one_at_random() {
    let texts = client_files(
        &["acme/api", "acme/web"],
        vec![mirror_note(None, &["src/shared.js"])],
    );
    for file in CLIENT_FILES {
        let text = &texts[file];
        assert!(
            text.contains(&format!(
                "In one of the repos in this inspection: {}",
                sentence("src/shared.js")
            )),
            "{file}:\n{text}"
        );
        assert!(!text.contains("In acme/"), "{file}:\n{text}");
    }
}
