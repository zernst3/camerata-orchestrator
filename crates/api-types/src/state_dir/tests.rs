//! The resolution of the state folder: the new default on each platform branch, the override,
//! and the old cache location the migration reads from, the test guard, and what the app and
//! source deletion read. Pure apart from one test that checks this very process is guarded.

use super::*;

fn os(s: &str) -> Option<&OsStr> {
    Some(OsStr::new(s))
}

#[test]
fn macos_default_is_application_support() {
    assert_eq!(
        default_dir_for(Platform::MacOs, None, os("/Users/auditor"), os("/ignored")),
        PathBuf::from("/Users/auditor/Library/Application Support/camerata")
    );
}

#[test]
fn other_default_prefers_xdg_data_home_then_local_share() {
    assert_eq!(
        default_dir_for(Platform::Other, None, os("/home/u"), os("/x/data")),
        PathBuf::from("/x/data/camerata")
    );
    assert_eq!(
        default_dir_for(Platform::Other, None, os("/home/u"), None),
        PathBuf::from("/home/u/.local/share/camerata")
    );
}

/// The XDG base directory spec says a blank or relative value is ignored: a relative one would
/// put the state folder under whatever folder the process happened to start in.
#[test]
fn a_blank_or_relative_xdg_data_home_is_ignored() {
    for xdg in ["", "   ", "relative/data"] {
        assert_eq!(
            default_dir_for(Platform::Other, None, os("/home/u"), os(xdg)),
            PathBuf::from("/home/u/.local/share/camerata"),
            "{xdg:?}"
        );
    }
}

#[test]
fn the_override_wins_on_every_platform_and_camerata_is_appended() {
    for platform in [Platform::MacOs, Platform::Other] {
        assert_eq!(
            default_dir_for(platform, os("/sandbox/state"), os("/home/u"), os("/x/data")),
            PathBuf::from("/sandbox/state/camerata")
        );
        assert_eq!(
            cache_dir_for(
                platform,
                os("/sandbox/state"),
                os("/home/u"),
                os("/x/cache")
            ),
            PathBuf::from("/sandbox/state/camerata"),
            "the disposable files follow the override too"
        );
    }
}

#[test]
fn a_blank_override_is_ignored() {
    for platform in [Platform::MacOs, Platform::Other] {
        assert_eq!(
            default_dir_for(platform, os("   "), os("/home/u"), None),
            default_dir_for(platform, None, os("/home/u"), None)
        );
    }
}

/// The old location must stay byte for byte what earlier versions wrote to, or the migration
/// looks in the wrong place and a paused inspection is never found.
#[test]
fn the_cache_location_is_unchanged() {
    assert_eq!(
        cache_dir_for(Platform::MacOs, None, os("/Users/auditor"), os("/ignored")),
        PathBuf::from("/Users/auditor/Library/Caches/camerata")
    );
    assert_eq!(
        cache_dir_for(Platform::Other, None, os("/home/u"), os("/x/cache")),
        PathBuf::from("/x/cache/camerata")
    );
    assert_eq!(
        cache_dir_for(Platform::Other, None, os("/home/u"), None),
        PathBuf::from("/home/u/.cache/camerata")
    );
}

#[test]
fn no_home_degrades_to_the_temp_dir() {
    for platform in [Platform::MacOs, Platform::Other] {
        assert_eq!(
            default_dir_for(platform, None, None, None),
            std::env::temp_dir().join("camerata")
        );
    }
}

#[test]
fn the_override_resolves_with_no_migration_candidate() {
    let env = StateEnv {
        state_override: Some("/sandbox/state".into()),
        home: Some("/home/u".into()),
        xdg_data_home: Some("/x/data".into()),
        xdg_cache_home: Some("/x/cache".into()),
    };
    for platform in [Platform::MacOs, Platform::Other] {
        assert_eq!(
            resolve(platform, &env),
            Resolved::Override(PathBuf::from("/sandbox/state/camerata"))
        );
    }
}

#[test]
fn the_default_resolves_to_the_new_folder_with_the_cache_folder_to_migrate_from() {
    let env = StateEnv {
        state_override: Some("  ".into()),
        home: Some("/Users/auditor".into()),
        xdg_data_home: Some("/x/data".into()),
        xdg_cache_home: Some("/x/cache".into()),
    };
    assert_eq!(
        resolve(Platform::MacOs, &env),
        Resolved::Default {
            new: PathBuf::from("/Users/auditor/Library/Application Support/camerata"),
            old: PathBuf::from("/Users/auditor/Library/Caches/camerata"),
        }
    );
    assert_eq!(
        resolve(Platform::Other, &env),
        Resolved::Default {
            new: PathBuf::from("/x/data/camerata"),
            old: PathBuf::from("/x/cache/camerata"),
        }
    );
}

/// The test guard: a test binary is redirected to a temp folder and a binary a test started
/// refuses (#632), whenever a default folder is outside the temp dir; inside the temp dir both
/// may use it, and a process that is not under a test is never guarded.
#[test]
fn the_test_guard_redirects_a_test_binary_and_refuses_a_binary_a_test_started() {
    let temp = Path::new("/var/tmp-x");
    let (real_new, real_old) = (
        Path::new("/Users/auditor/Library/Application Support/camerata"),
        Path::new("/Users/auditor/Library/Caches/camerata"),
    );
    let (tmp_new, tmp_old) = (temp.join("a/data/camerata"), temp.join("a/cache/camerata"));
    for (new, old) in [
        (real_new, real_old),
        (tmp_new.as_path(), real_old),
        (real_new, tmp_old.as_path()),
    ] {
        assert_eq!(test_guard(true, false, new, old, temp), TestGuard::Redirect);
        // A copy of the test binary the test re-runs inherits the harness variable or the mark:
        // it is still the test's own process.
        assert_eq!(test_guard(true, true, new, old, temp), TestGuard::Redirect);
        assert_eq!(test_guard(false, true, new, old, temp), TestGuard::Refuse);
        assert_eq!(test_guard(false, false, new, old, temp), TestGuard::Off);
    }
    for (test_binary, started) in [(true, false), (true, true), (false, true)] {
        assert_eq!(
            test_guard(test_binary, started, &tmp_new, &tmp_old, temp),
            TestGuard::Off
        );
    }
}

/// The refusal names the variable to set and both real folders, in one line.
#[test]
fn the_refusal_names_the_variable_and_both_folders() {
    let line = refusal(
        Path::new("/home/u/.local/share/camerata"),
        Path::new("/home/u/.cache/camerata"),
    );
    assert!(line.starts_with("[camerata] Refused: a test started this Camerata binary"));
    assert!(line.contains("without CAMERATA_STATE_DIR"), "{line}");
    assert!(line.contains("/home/u/.local/share/camerata"), "{line}");
    assert!(line.contains("/home/u/.cache/camerata"), "{line}");
    assert!(!line.contains('\n'), "{line}");
}

/// The override tripwire (#1134): a test never uses a folder inside a real state folder, however
/// it got there. Every path here is made up: nothing on this machine is read or written.
#[test]
fn a_test_never_uses_a_folder_inside_a_real_state_folder() {
    let temp = Path::new("/var/tmp-x");
    let real = [
        PathBuf::from("/Users/auditor/Library/Application Support/camerata"),
        PathBuf::from("/Users/auditor/Library/Caches/camerata"),
    ];
    for (root, folder) in [
        // The real folder itself, a run folder under it and the staging folder beside the runs.
        (real[0].clone(), &real[0]),
        (real[0].join("runs/r-1"), &real[0]),
        (real[0].join(".state-staging"), &real[0]),
        // The old cache folder holds saved runs too.
        (real[1].join("runs"), &real[1]),
    ] {
        assert_eq!(
            real_folder_hit(true, &root, &real, temp).as_ref(),
            Some(folder),
            "{}",
            root.display()
        );
    }
}

/// Only a folder INSIDE a real one is a hit: a sibling that shares a name prefix, a folder
/// outside both and a folder in the temp dir are not.
#[test]
fn a_folder_outside_the_real_state_folders_is_never_a_hit() {
    let temp = Path::new("/var/tmp-x");
    let real = [
        PathBuf::from("/Users/auditor/Library/Application Support/camerata"),
        PathBuf::from("/Users/auditor/Library/Caches/camerata"),
    ];
    for root in [
        "/Users/auditor/Library/Application Support/camerata-other/runs",
        "/Users/auditor/Library/Application Support",
        "/Users/auditor/camerata-scan-state/acme/camerata",
        "/var/tmp-x/state/camerata",
    ] {
        assert_eq!(
            real_folder_hit(true, Path::new(root), &real, temp),
            None,
            "{root}"
        );
    }
}

/// A process that is not under a test is never guarded: an operator who points the override at
/// the real folder on purpose gets it.
#[test]
fn a_process_that_is_not_a_test_may_use_a_real_state_folder() {
    let temp = Path::new("/var/tmp-x");
    let real = [PathBuf::from("/home/u/.local/share/camerata")];
    assert_eq!(
        real_folder_hit(false, &real[0].join("runs"), &real, temp),
        None
    );
}

/// A made-up home inside the temp dir is not a real folder (a test that builds one is the point of
/// the temp dir), the same exemption the default guard makes; a real folder outside it still is.
#[test]
fn a_state_folder_of_a_made_up_home_inside_the_temp_dir_is_not_real() {
    let temp = Path::new("/var/tmp-x");
    let made_up = PathBuf::from("/var/tmp-x/home/.local/share/camerata");
    let real = PathBuf::from("/home/u/.local/share/camerata");
    let both = [made_up.clone(), real.clone()];
    assert_eq!(
        real_folder_hit(true, &made_up.join("runs"), &both, temp),
        None
    );
    assert_eq!(
        real_folder_hit(true, &real.join("runs"), &both, temp),
        Some(real)
    );
}

/// The real folders are the platform defaults of the process's own `HOME` and XDG variables, and
/// the override changes none of them: that is the point of the tripwire.
#[test]
fn the_real_state_folders_ignore_the_override() {
    let env = StateEnv {
        state_override: Some(OsString::from("/sandbox/state")),
        home: Some(OsString::from("/Users/auditor")),
        xdg_data_home: Some(OsString::from("/x/data")),
        xdg_cache_home: Some(OsString::from("/x/cache")),
    };
    assert_eq!(
        real_state_folders(Platform::MacOs, &env),
        [
            PathBuf::from("/Users/auditor/Library/Application Support/camerata"),
            PathBuf::from("/Users/auditor/Library/Caches/camerata"),
        ]
    );
    assert_eq!(
        real_state_folders(Platform::Other, &env),
        [
            PathBuf::from("/x/data/camerata"),
            PathBuf::from("/x/cache/camerata"),
        ]
    );
}

/// The refusal is one line and names the variable, the override and the real folder.
#[test]
fn the_override_refusal_names_the_variable_the_override_and_the_real_folder() {
    let line = real_folder_refusal(
        Path::new("/home/u/.local/share/camerata"),
        Path::new("/home/u/.local/share/camerata"),
    );
    assert!(line.starts_with("[camerata] Refused: CAMERATA_STATE_DIR puts the state folder at"));
    assert!(line.contains("/home/u/.local/share/camerata"), "{line}");
    assert!(
        line.contains("A test never reads or writes a real"),
        "{line}"
    );
    assert!(!line.contains('\n'), "{line}");
}

/// This test process resolves no real folder: `dir` and `cache_dir` give a temp folder.
#[test]
fn a_test_process_never_resolves_a_real_folder() {
    let temp = std::env::temp_dir();
    if std::env::var_os(STATE_DIR_ENV).is_none() {
        assert!(dir().starts_with(&temp), "{:?}", dir());
        assert!(cache_dir().starts_with(&temp), "{:?}", cache_dir());
    }
}

#[test]
fn deletion_searches_the_folder_in_use_then_both_defaults_and_the_staging_folder() {
    let (new, old) = (Path::new("/d/camerata"), Path::new("/c/camerata"));
    assert_eq!(
        search_dirs_for(new, new, old),
        vec![
            PathBuf::from("/d/camerata"),
            PathBuf::from("/c/camerata"),
            PathBuf::from("/d/camerata/.state-migration-staging"),
        ]
    );
    assert_eq!(
        search_dirs_for(old, new, old)[0],
        PathBuf::from("/c/camerata")
    );
    assert_eq!(search_dirs_for(old, new, old).len(), 3);
}

/// A run id in both folders is reported with both locations; a run in one folder is not.
#[test]
fn a_run_in_both_folders_is_reported_with_both_locations() {
    let root = tempfile::tempdir().unwrap();
    let (new, old) = (
        root.path().join("data/camerata"),
        root.path().join("cache/camerata"),
    );
    for dir in [
        new.join("runs/r-1"),
        old.join("runs/r-1"),
        new.join("runs/r-2"),
        old.join("runs/r-3"),
    ] {
        std::fs::create_dir_all(dir).unwrap();
    }
    assert_eq!(
        runs_in_both_in(&new, &old),
        vec![RunInBoth {
            run_id: "r-1".to_string(),
            locations: vec![new.join("runs/r-1"), old.join("runs/r-1")],
        }]
    );
    assert!(runs_in_both_in(&new, &root.path().join("missing")).is_empty());
}

/// The move records each moved entry; the app counts the moved runs in its window.
#[test]
fn the_move_log_counts_the_runs_moved_since_a_time() {
    let root = tempfile::tempdir().unwrap();
    let (new, old) = (
        root.path().join("data/camerata"),
        root.path().join("cache/camerata"),
    );
    for rel in ["runs/r-1/run.json", "runs/r-2/run.json", "web-1.cache.json"] {
        let path = old.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }
    std::fs::create_dir_all(new.join("runs/r-1")).unwrap();
    std::fs::write(new.join("runs/r-1/run.json"), "other").unwrap();
    let out = migrate(&old, &new);
    match &out {
        MigrationOutcome::Moved {
            entries, in_both, ..
        } => {
            assert_eq!(entries, &vec!["web-1.cache.json", "runs/r-2"]);
            assert_eq!(in_both, &vec!["runs/r-1"]);
        }
        other => panic!("{other:?}"),
    }
    let line = out.log_line(&old, &new).unwrap();
    assert!(
        line.contains("Moved 1 saved runs (r-2) and 1 other files and folders"),
        "{line}"
    );
    assert!(line.contains("left untouched in both: runs/r-1"), "{line}");
    assert_eq!(runs_moved_since(&new, 0), 1);
    assert_eq!(runs_moved_since(&new, u64::MAX), 0);
    assert_eq!(runs_moved_since(&old, 0), 0);
}

/// The log gets a line as each entry lands and as a failed step puts one back, and a later start
/// may record a placed run again. The count reads each run once, by its last line.
#[test]
fn the_move_log_counts_each_run_once_by_its_last_line() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join(migrate::MOVE_LOG),
        "10\tmoved\truns/r-1\n\
         11\treturned\truns/r-1\n\
         12\tmoved\truns/r-1\n\
         12\tmoved\truns/r-2\n\
         13\tmoved\truns/r-2\n\
         13\tmoved\truns/r-3\n\
         14\treturned\truns/r-3\n\
         14\tmoved\tweb-1.cache.json\n",
    )
    .unwrap();
    assert_eq!(runs_moved_since(root.path(), 0), 2);
    assert_eq!(runs_moved_since(root.path(), 13), 1);
}
