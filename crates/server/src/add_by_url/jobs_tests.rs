//! The clones in flight (#1186): listed while they run, dropped once their end is read.

use std::path::PathBuf;

use super::clone::{CloneError, Cloned};
use super::jobs::CloneJobs;
use super::progress::{CloneProgress, Stage};

fn done() -> Cloned {
    Cloned {
        repo: "acme/portal".to_string(),
        path: PathBuf::from("/work/acme/portal"),
        branch: "main".to_string(),
    }
}

#[test]
fn a_running_clone_reads_as_its_stage_and_stays_listed() {
    let jobs = CloneJobs::default();
    let progress = CloneProgress::new();
    let id = jobs.start("acme/portal", progress.clone()).unwrap();

    let first = jobs.read(&id).unwrap();
    assert_eq!(first["state"], "running");
    assert_eq!(first["label"], "Contacting GitHub");
    assert_eq!(first["repo"], "acme/portal");
    progress.enter(Stage::Downloading);
    assert_eq!(
        jobs.read(&id).unwrap()["label"],
        "Downloading the repository"
    );
}

#[test]
fn the_read_that_sees_the_end_returns_it_and_drops_the_clone() {
    let jobs = CloneJobs::default();
    let id = jobs.start("acme/portal", CloneProgress::new()).unwrap();
    jobs.finish(&id, Ok(done()));

    let view = jobs.read(&id).unwrap();
    assert_eq!(view["state"], "done");
    assert_eq!(view["path"], "/work/acme/portal");
    assert_eq!(view["branch"], "main");
    assert!(jobs.read(&id).is_none(), "an ended clone is read once");
}

#[test]
fn a_failed_clone_reads_with_its_code_and_its_sentence_and_is_dropped() {
    let jobs = CloneJobs::default();
    let id = jobs.start("acme/portal", CloneProgress::new()).unwrap();
    jobs.finish(&id, Err(CloneError::Network));

    let view = jobs.read(&id).unwrap();
    assert_eq!(view["state"], "failed");
    assert_eq!(view["code"], "network");
    assert_eq!(view["error"], CloneError::Network.message());
    assert!(jobs.read(&id).is_none());
}

#[test]
fn a_repository_already_being_cloned_is_not_started_twice_but_may_be_again_once_it_ended() {
    let jobs = CloneJobs::default();
    let id = jobs.start("acme/portal", CloneProgress::new()).unwrap();
    assert!(jobs.start("Acme/Portal", CloneProgress::new()).is_none());
    assert!(jobs.start("acme/other", CloneProgress::new()).is_some());

    jobs.finish(&id, Err(CloneError::Stopped));
    assert!(jobs.start("acme/portal", CloneProgress::new()).is_some());
}

#[test]
fn an_id_nobody_started_reads_as_nothing() {
    assert!(CloneJobs::default().read("clone-99").is_none());
}
