//! Tests for scheduler entry drift detection (#794). Made-up paths only; the "is a file" answer is
//! a closure, so nothing reads the disk.

use super::*;
use crate::launchd_entry::{build_launchd_entry, EntryInputs};
use std::path::{Path, PathBuf};

const PROGRAM: &str = "/Applications/Camerata.app/Contents/MacOS/camerata";

fn entry_for(program: &str) -> String {
    build_launchd_entry(&EntryInputs {
        program: Path::new(program),
        check_interval_minutes: 60,
        log_folder: Path::new("/Users/auditor/Library/Logs/Camerata"),
        home: Path::new("/Users/auditor"),
    })
    .expect("valid inputs")
    .text
}

fn only(files: &[&str]) -> impl Fn(&Path) -> bool {
    let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    move |p: &Path| files.iter().any(|f| f == p)
}

#[test]
fn the_text_camerata_installs_with_its_program_there_matches() {
    let text = entry_for(PROGRAM);
    assert_eq!(judge(Some(&text), &text, &only(&[PROGRAM])), Drift::Matches);
}

#[test]
fn the_same_text_whose_program_is_gone_is_program_gone() {
    let text = entry_for(PROGRAM);
    assert_eq!(judge(Some(&text), &text, &only(&[])), Drift::ProgramGone);
}

#[test]
fn an_entry_for_another_program_that_is_there_differs() {
    let old = "/Applications/Camerata Old.app/Contents/MacOS/camerata";
    let on_disk = entry_for(old);
    let install = entry_for(PROGRAM);
    assert_eq!(
        judge(Some(&install), &on_disk, &only(&[PROGRAM, old])),
        Drift::Differs
    );
}

#[test]
fn an_entry_whose_own_program_is_gone_says_so_even_when_the_text_differs() {
    let old = "/Users/auditor/worktrees/a/target/debug/camerata";
    let on_disk = entry_for(old);
    let install = entry_for(PROGRAM);
    assert_eq!(
        judge(Some(&install), &on_disk, &only(&[PROGRAM])),
        Drift::ProgramGone
    );
}

#[test]
fn one_changed_byte_differs() {
    let install = entry_for(PROGRAM);
    let edited = install.replace("<integer>3600</integer>", "<integer>3601</integer>");
    assert_ne!(edited, install);
    assert_eq!(
        judge(Some(&install), &edited, &only(&[PROGRAM])),
        Drift::Differs
    );
    let trailing = format!("{install}\n");
    assert_eq!(
        judge(Some(&install), &trailing, &only(&[PROGRAM])),
        Drift::Differs
    );
}

#[test]
fn a_file_with_no_program_arguments_differs() {
    let install = entry_for(PROGRAM);
    assert_eq!(
        judge(Some(&install), "not a plist", &only(&[PROGRAM])),
        Drift::Differs
    );
    let empty = "<key>ProgramArguments</key>\n  <array>\n  </array>";
    assert_eq!(program_of(empty), None);
    assert_eq!(
        judge(Some(&install), empty, &only(&[PROGRAM])),
        Drift::Differs
    );
}

#[test]
fn with_nothing_to_compare_an_entry_whose_program_is_there_differs() {
    let on_disk = entry_for(PROGRAM);
    assert_eq!(judge(None, &on_disk, &only(&[PROGRAM])), Drift::Differs);
    assert_eq!(judge(None, &on_disk, &only(&[])), Drift::ProgramGone);
}

#[test]
fn the_program_is_the_first_program_argument_unescaped() {
    assert_eq!(program_of(&entry_for(PROGRAM)).as_deref(), Some(PROGRAM));
    let odd = "/opt/R&D <tools>/\"x\"/it's/camerata";
    assert_eq!(program_of(&entry_for(odd)).as_deref(), Some(odd));
}

#[test]
fn a_string_before_program_arguments_is_not_the_program() {
    // The label comes first in the file; it is never read as the program.
    let text = entry_for(PROGRAM);
    assert!(text.find("<string>com.").unwrap() < text.find("ProgramArguments").unwrap());
    assert_ne!(
        program_of(&text).as_deref(),
        Some(crate::launchd_entry::LABEL)
    );
}
