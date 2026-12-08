//! The repo folders a run saves and a resume reads (#592).

use std::path::{Path, PathBuf};

use super::super::finder::FinderArgs;
use super::super::{source_name, InspectArgs, InspectError};
use super::{pinned, saved_args, typed_as_dot, with_rename_advice};
use camerata_server::llm::ProjectBackend;

fn args(repo: &Path, also: &[&Path]) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: also.iter().map(|p| p.to_path_buf()).collect(),
        repo_names: Vec::new(),
        export: PathBuf::from("out.zip"),
        backend: ProjectBackend::Api,
        batch: false,
        realtime: false,
        model: None,
        calibration_model: None,
        fix_model: None,
        clone_judge_model: None,
        group_review_model: None,
        dup_check_model: None,
        rule_fit_model: None,
        escalation_rate: None,
        escalation_floor: None,
        full: false,
        verbose: false,
        max_cost_usd: None,
        efficiency: Vec::new(),
        client: "Example Client Ltd".to_string(),
        client_engagement: true,
        run_client_tooling: false,
        consensus: false,
        finder: FinderArgs::default(),
        exclude: Vec::new(),
    }
}

fn refusal(result: Result<InspectArgs, InspectError>) -> String {
    match result {
        Err(InspectError::Failed(why)) => why,
        Err(other) => panic!("expected a plain refusal, got {other}"),
        Ok(args) => panic!("expected a refusal, got {:?}", args.repo_dirs()),
    }
}

#[test]
fn a_new_run_saves_every_relative_repo_folder_joined_to_the_folder_it_starts_in() {
    let here = std::env::current_dir().unwrap();
    let absolute = tempfile::tempdir().unwrap();
    let pinned = pinned(
        args(
            Path::new("acme-repo"),
            &[absolute.path(), Path::new("../acme-api")],
        ),
        None,
    )
    .unwrap();
    assert_eq!(
        pinned.repo_dirs(),
        vec![
            here.join("acme-repo"),
            absolute.path().to_path_buf(),
            here.join("../acme-api"),
        ]
    );
    assert!(pinned.repo_dirs().iter().all(|dir| dir.is_absolute()));
}

#[test]
fn pinning_keeps_the_name_a_repo_goes_by() {
    // A repo with no `--repo-name` is named for the last part of its folder as typed; the joined
    // path keeps that part, so the findings of a run keep the names they had.
    for typed in [
        "acme-repo",
        "acme/acme-repo",
        "..",
        "acme-repo/",
        "acme-repo/.",
    ] {
        let pinned = pinned(args(Path::new(typed), &[]), None).unwrap();
        assert_eq!(
            source_name(&pinned.repo, None),
            source_name(Path::new(typed), None),
            "{typed}"
        );
    }
}

#[test]
fn the_current_folder_is_named_for_itself_in_inspect_and_in_count() {
    // `--repo .` has no last part: it is named for the folder it names, by both commands, so an
    // exclusion pattern written against one means the same files in the other.
    let here = std::env::current_dir().unwrap();
    let own_name = here.file_name().unwrap().to_str().unwrap().to_string();
    for typed in [".", "./"] {
        let pinned = pinned(args(Path::new(typed), &[]), None).unwrap();
        assert_eq!(
            source_name(&pinned.repo, None),
            Ok(own_name.clone()),
            "{typed}"
        );
        assert_eq!(
            source_name(&super::joined_to_current_folder(Path::new(typed)), None),
            Ok(own_name.clone()),
            "{typed}"
        );
    }
}

#[test]
fn count_and_a_new_run_join_a_folder_the_same_way() {
    let absolute = tempfile::tempdir().unwrap();
    for typed in [
        Path::new("acme-repo"),
        Path::new("../acme-api"),
        absolute.path(),
    ] {
        let pinned = pinned(args(typed, &[]), None).unwrap();
        assert_eq!(super::joined_to_current_folder(typed), pinned.repo);
    }
}

#[test]
fn a_new_run_with_absolute_folders_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let pinned = pinned(args(dir.path(), &[]), None).unwrap();
    assert_eq!(pinned.repo_dirs(), vec![dir.path().to_path_buf()]);
}

#[test]
fn a_resume_never_reads_a_relative_folder_against_its_own_current_folder() {
    let why = refusal(pinned(args(Path::new("acme-repo"), &[]), Some("run-1")));
    assert!(why.starts_with("run run-1 saved its repository folder as the relative path acme-repo"));
    assert!(why.ends_with("Start a new run"), "{why}");
}

#[test]
fn a_saved_run_restores_its_absolute_folders() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let saved = serde_json::to_value(args(first.path(), &[second.path()])).unwrap();
    let restored = saved_args("run-1", &saved).unwrap();
    assert_eq!(
        restored.repo_dirs(),
        vec![first.path().to_path_buf(), second.path().to_path_buf()]
    );
}

#[test]
fn a_saved_run_whose_folder_was_saved_relative_is_refused_by_name() {
    // A run saved before #592 kept the path as typed. Wherever the resume runs from, the folder the
    // run read is not known, so the resume is refused rather than read against this folder.
    let first = tempfile::tempdir().unwrap();
    let saved = serde_json::to_value(args(first.path(), &[Path::new("acme-api")])).unwrap();
    let why = refusal(saved_args("run-7", &saved));
    assert_eq!(
        why,
        "run run-7 saved its repository folder as the relative path acme-api, so Camerata cannot \
         tell which folder the run read or keep that folder out of the client files. Start a new \
         run"
    );
}

#[test]
fn a_saved_run_whose_folder_is_gone_is_refused_by_name() {
    let root = tempfile::tempdir().unwrap();
    let gone = root.path().join("acme-repo");
    let saved = serde_json::to_value(args(&gone, &[])).unwrap();
    let why = refusal(saved_args("run-3", &saved));
    assert_eq!(
        why,
        format!(
            "run run-3 read the repository folder {}, which is not there now, so the run cannot \
             be resumed, rerun or rechecked. Put the folder back where it was or start a new run",
            gone.display()
        )
    );
    // A file where the folder was is not the folder either.
    std::fs::write(&gone, "not a folder").unwrap();
    assert!(refusal(saved_args("run-3", &saved)).contains("which is not there now"));
}

#[test]
fn a_saved_run_without_its_arguments_is_refused() {
    let why = refusal(saved_args("run-9", &serde_json::Value::Null));
    assert!(
        why.starts_with("run run-9 did not save the arguments it was started with ("),
        "{why}"
    );
    assert!(why.ends_with("); start a new run"), "{why}");
}

const REFUSAL: &str = "Cannot start: Excluded by agreement holds a pattern that matches no file: \
                       \"repo/src/**\". Fix or remove it, then start again.";

fn advised(args: &InspectArgs, names: &[&str], patterns: &[&str]) -> String {
    let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    let patterns: Vec<String> = patterns.iter().map(|p| p.to_string()).collect();
    with_rename_advice(REFUSAL.to_string(), args, &names, &patterns)
}

#[test]
fn a_dot_is_read_from_the_path_as_typed_or_joined() {
    assert!(typed_as_dot(Path::new(".")));
    assert!(typed_as_dot(Path::new("./")));
    assert!(typed_as_dot(&Path::new("/work/acme-repo").join(".")));
    assert!(typed_as_dot(&Path::new("/work/acme-repo").join("./")));
    assert!(!typed_as_dot(Path::new("/work/acme-repo")));
    assert!(!typed_as_dot(Path::new("/work/..")));
    assert!(!typed_as_dot(Path::new("/work/acme.repo")));
}

#[test]
fn an_old_repo_pattern_of_a_lone_dot_repo_is_given_its_rewrite() {
    let dot = args(&Path::new("/work/acme-repo").join("."), &[]);
    assert_eq!(
        advised(
            &dot,
            &["acme-repo"],
            &["repo/src/**", "acme-repo/target/**"]
        ),
        format!(
            "{REFUSAL} \"repo/src/**\" names the repo repo, but --repo . is now named for its \
             folder, acme-repo. Write it as \"acme-repo/src/**\""
        ),
        "only the pattern the refusal names is advised"
    );
}

#[test]
fn every_other_refusal_is_returned_as_it_is() {
    let dot = args(&Path::new("/work/acme-repo").join("."), &[]);
    // Not typed as `.`: its name did not change, so `repo/...` was never its name.
    let typed = args(Path::new("/work/acme-repo"), &[]);
    assert_eq!(advised(&typed, &["acme-repo"], &["repo/src/**"]), REFUSAL);
    // A `.` whose folder is itself called `repo` kept its name.
    assert_eq!(advised(&dot, &["repo"], &["repo/src/**"]), REFUSAL);
    // Named by `--repo-name`: the folder never named it.
    let mut named = dot.clone();
    named.repo_names = vec!["acme/api".to_string()];
    assert_eq!(advised(&named, &["acme/api"], &["repo/src/**"]), REFUSAL);
    // Several repos each need a `--repo-name`.
    let several = args(
        &Path::new("/work/acme-repo").join("."),
        &[Path::new("/work/acme-web")],
    );
    assert_eq!(
        advised(&several, &["acme-repo", "acme-web"], &["repo/src/**"]),
        REFUSAL
    );
    // A pattern the refusal does not name, or one for another repo, gets no advice.
    assert_eq!(advised(&dot, &["acme-repo"], &["repo/docs/**"]), REFUSAL);
    let other = REFUSAL.replace("repo/src/**", "repository/src/**");
    assert_eq!(
        with_rename_advice(
            other.clone(),
            &dot,
            &["acme-repo".to_string()],
            &["repository/src/**".to_string()]
        ),
        other
    );
}
