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

/// The test guard: a process under a test (a cargo test binary, or one the harness started)
/// never touches a default folder outside the temp dir; inside the temp dir it may.
#[test]
fn the_test_guard_applies_under_a_test_unless_both_folders_are_in_temp() {
    let temp = Path::new("/var/tmp-x");
    let (real_new, real_old) = (
        Path::new("/Users/auditor/Library/Application Support/camerata"),
        Path::new("/Users/auditor/Library/Caches/camerata"),
    );
    let (tmp_new, tmp_old) = (temp.join("a/data/camerata"), temp.join("a/cache/camerata"));
    assert!(guard_applies(true, real_new, real_old, temp));
    assert!(guard_applies(true, &tmp_new, real_old, temp));
    assert!(guard_applies(true, real_new, &tmp_old, temp));
    assert!(!guard_applies(true, &tmp_new, &tmp_old, temp));
    assert!(!guard_applies(false, real_new, real_old, temp));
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
