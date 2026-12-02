//! The one time move of saved runs from the cache folder to the app data folder. Every failure
//! is injected through [`Ops`], so each branch runs on any machine (root included, where file
//! modes cannot make a write fail).
#![allow(clippy::unwrap_used)]

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::*;

/// The real file operations, with failures switched on per test.
#[derive(Default)]
struct Faulty {
    /// Fail every rename from inside this folder to outside it (a different volume, say).
    fail_rename_from: Option<PathBuf>,
    /// Fail the rename of exactly this source.
    fail_rename_of: Option<PathBuf>,
    /// Fail the copy of the Nth file (1 based).
    fail_copy_at: Option<usize>,
    copies: Cell<usize>,
    /// Panic at the Nth rename, copy or removal of one file (1 based): the process is killed there. Nothing after it
    /// runs, as after a real kill (no clean up, no put back); the locks are released as the
    /// operating system releases them for a dead process.
    kill_at: Option<usize>,
    steps: Cell<usize>,
}

impl Faulty {
    fn step(&self) {
        let n = self.steps.get() + 1;
        self.steps.set(n);
        if self.kill_at == Some(n) {
            panic!("killed at step {n}");
        }
    }
}

impl Ops for Faulty {
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.step();
        let blocked = self
            .fail_rename_from
            .as_ref()
            .is_some_and(|d| from.starts_with(d) && !to.starts_with(d))
            || self.fail_rename_of.as_deref() == Some(from);
        if blocked {
            return Err(std::io::Error::other("injected rename failure"));
        }
        std::fs::rename(from, to)
    }
    fn copy_file(&self, from: &Path, to: &Path) -> std::io::Result<u64> {
        self.step();
        let n = self.copies.get() + 1;
        self.copies.set(n);
        if self.fail_copy_at == Some(n) {
            return Err(std::io::Error::other("injected copy failure"));
        }
        std::fs::copy(from, to)
    }
    /// One file or link at a time, each a step, as a real removal goes: a kill part way leaves
    /// part of the tree.
    fn remove(&self, path: &Path) -> std::io::Result<()> {
        let meta = std::fs::symlink_metadata(path)?;
        if meta.is_dir() {
            let mut names: Vec<_> = std::fs::read_dir(path)?
                .map(|e| e.map(|e| e.path()))
                .collect::<Result<_, _>>()?;
            names.sort();
            for child in names {
                self.remove(&child)?;
            }
            std::fs::remove_dir(path)
        } else {
            self.step();
            std::fs::remove_file(path)
        }
    }
}

struct Fixture {
    _root: tempfile::TempDir,
    old: PathBuf,
    new: PathBuf,
}

fn write(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

/// An old cache folder as a released build leaves it, and a new folder that already holds the
/// cockpit's own data (it is the same folder as the app data root).
fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("cache").join("camerata");
    let new = root.path().join("data").join("camerata");
    write(&old.join("runs/r-1/run.json"), r#"{"run_id":"r-1"}"#);
    write(&old.join("runs/r-1/calls/abc.json"), "[1,2,3]");
    write(&old.join("runs/r-1/calls/def.json"), "[4,5,6]");
    write(&old.join("runs/r-2/run.json"), r#"{"run_id":"r-2"}"#);
    write(&old.join("web-0011aabb.cache.json"), "cache");
    write(&old.join("web-0011aabb.ledger.json"), "ledger");
    write(&old.join("project-2-deadbeef.repos.json"), "[]");
    write(&old.join("finder-traces/t.json"), "trace");
    write(&old.join("tmp/system-prompts/1-0-1/prompt.txt"), "prompt");
    write(&new.join("projects.json"), "[]");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(old.join("runs/r-1"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
    }
    Fixture {
        _root: root,
        old,
        new,
    }
}

/// Every file and folder under `root` with its bytes, Camerata's own lock files left out.
fn snapshot(root: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".state-") {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if path.is_dir() {
                out.insert(rel, None);
                walk(root, &path, out);
            } else {
                out.insert(rel, Some(std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

const MOVED: [&str; 7] = [
    "runs/r-1/run.json",
    "runs/r-1/calls/abc.json",
    "runs/r-1/calls/def.json",
    "runs/r-2/run.json",
    "web-0011aabb.cache.json",
    "web-0011aabb.ledger.json",
    "project-2-deadbeef.repos.json",
];

fn assert_moved(fx: &Fixture, before: &BTreeMap<String, Option<Vec<u8>>>) {
    let after = snapshot(&fx.new);
    for rel in MOVED.iter().chain(["finder-traces/t.json"].iter()) {
        assert_eq!(
            after.get(*rel),
            before.get(*rel),
            "{rel} arrived in the new folder with the same bytes"
        );
        assert!(!fx.old.join(rel).exists(), "{rel} left the old folder");
    }
    assert_eq!(
        std::fs::read_to_string(fx.new.join("projects.json")).unwrap(),
        "[]",
        "the data already in the new folder is untouched"
    );
    assert!(
        fx.old.join("tmp/system-prompts/1-0-1/prompt.txt").exists(),
        "the disposable per call files stay in the cache folder"
    );
    assert!(!fx.new.join("tmp").exists());
    assert!(
        !fx.new.join(".state-migration-staging").exists(),
        "no staging folder is left behind"
    );
}

#[test]
fn runs_and_bookkeeping_move_by_rename() {
    let fx = fixture();
    let before = snapshot(&fx.old);
    let out = migrate(&fx.old, &fx.new);
    match &out {
        MigrationOutcome::Moved {
            method, leftovers, ..
        } => {
            assert_eq!(*method, MoveMethod::Renamed);
            assert!(leftovers.is_empty(), "{leftovers:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_moved(&fx, &before);
}

/// Per-run files added after the first release (the rule snapshot, the report, the prior manifest
/// and the batch files) live inside a run folder, so the run moves with them and they arrive
/// byte for byte.
#[test]
fn files_added_to_a_run_later_move_with_it() {
    let fx = fixture();
    let later = [
        "runs/r-1/rules/0011aabb.json",
        "runs/r-1/report.json",
        "runs/r-1/prior_manifest.json",
        "runs/r-1/batches/k-1.json",
    ];
    for rel in later {
        write(&fx.old.join(rel), rel);
    }
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::Moved { .. }), "{out:?}");
    for rel in later {
        assert_eq!(std::fs::read_to_string(fx.new.join(rel)).unwrap(), rel);
        assert!(!fx.old.join(rel).exists(), "{rel} left the old folder");
    }
}

/// Two volumes (a rename that cannot cross them): copy, verify, then remove the old copy.
#[test]
fn a_rename_that_fails_falls_back_to_copy_then_verify() {
    let fx = fixture();
    let before = snapshot(&fx.old);
    let ops = Faulty {
        fail_rename_from: Some(fx.old.clone()),
        ..Faulty::default()
    };
    let out = migrate_with(&fx.old, &fx.new, &ops);
    match &out {
        MigrationOutcome::Moved {
            method, leftovers, ..
        } => {
            assert_eq!(*method, MoveMethod::Copied);
            assert!(leftovers.is_empty(), "{leftovers:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_moved(&fx, &before);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(fx.new.join("runs/r-1"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o700,
            "a run folder stays private after a copy"
        );
    }
}

fn assert_old_intact(fx: &Fixture, before: &BTreeMap<String, Option<Vec<u8>>>) {
    assert_eq!(
        &snapshot(&fx.old),
        before,
        "the old folder is exactly as it was"
    );
    assert!(
        !fx.new.join("runs").exists(),
        "the new folder holds no runs, so the next start tries again"
    );
    assert!(!fx.new.join("web-0011aabb.cache.json").exists());
    assert!(!fx.new.join(".state-migration-staging").exists());
}

#[test]
fn a_failed_copy_leaves_the_old_folder_intact_and_keeps_it() {
    let fx = fixture();
    let before = snapshot(&fx.old);
    let ops = Faulty {
        fail_rename_from: Some(fx.old.clone()),
        fail_copy_at: Some(3),
        ..Faulty::default()
    };
    let out = migrate_with(&fx.old, &fx.new, &ops);
    assert!(matches!(out, MigrationOutcome::KeptOld { .. }), "{out:?}");
    assert_old_intact(&fx, &before);
}

/// The runs folder is renamed last; when it fails, every entry renamed before it goes back
/// before the copy is tried, and when the copy fails too nothing has moved.
#[test]
fn a_rename_that_fails_part_way_is_put_back_before_anything_else() {
    let fx = fixture();
    let before = snapshot(&fx.old);
    let ops = Faulty {
        // Runs move one by one, runs last: the last run's rename fails.
        fail_rename_of: Some(fx.old.join("runs/r-2")),
        fail_copy_at: Some(1),
        ..Faulty::default()
    };
    let out = migrate_with(&fx.old, &fx.new, &ops);
    assert!(matches!(out, MigrationOutcome::KeptOld { .. }), "{out:?}");
    assert_old_intact(&fx, &before);
}

/// PO ruling 2026-12-01 (merge by run id): runs already in the new folder stay, and the old
/// folder's runs join them. Before the ruling nothing moved here and the old runs were stranded.
#[test]
fn two_disjoint_sets_of_runs_merge() {
    let fx = fixture();
    write(&fx.new.join("runs/r-9/run.json"), r#"{"run_id":"r-9"}"#);
    let before = snapshot(&fx.old);
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::Moved { .. }), "{out:?}");
    assert_moved(&fx, &before);
    assert_eq!(
        std::fs::read_to_string(fx.new.join("runs/r-9/run.json")).unwrap(),
        r#"{"run_id":"r-9"}"#,
        "the run already in the new folder is untouched"
    );
    assert!(!fx.old.join("runs").exists(), "no run is left behind");
}

/// A run id in both folders with different contents: neither copy is touched, every other run
/// moves.
#[test]
fn a_run_id_in_both_folders_is_left_untouched_in_both() {
    let fx = fixture();
    write(
        &fx.new.join("runs/r-1/run.json"),
        r#"{"run_id":"r-1","later":true}"#,
    );
    let old_r1 = snapshot(&fx.old.join("runs/r-1"));
    let new_r1 = snapshot(&fx.new.join("runs/r-1"));
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::Moved { .. }), "{out:?}");
    assert_eq!(
        snapshot(&fx.old.join("runs/r-1")),
        old_r1,
        "the old copy is untouched"
    );
    assert_eq!(
        snapshot(&fx.new.join("runs/r-1")),
        new_r1,
        "the new copy is untouched"
    );
    assert_eq!(
        std::fs::read_to_string(fx.new.join("runs/r-2/run.json")).unwrap(),
        r#"{"run_id":"r-2"}"#,
        "the other run moved"
    );
    assert!(!fx.old.join("runs/r-2").exists());
    assert!(fx.new.join("web-0011aabb.cache.json").is_file());
}

#[test]
fn nothing_moves_when_the_old_folder_is_missing_or_holds_only_disposable_files() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("cache/camerata");
    let new = root.path().join("data/camerata");
    assert_eq!(migrate(&old, &new), MigrationOutcome::NothingToMove);
    write(&old.join("tmp/system-prompts/x/prompt.txt"), "p");
    assert_eq!(migrate(&old, &new), MigrationOutcome::NothingToMove);
    assert!(old.join("tmp/system-prompts/x/prompt.txt").exists());
}

/// A run another process is working on right now (an earlier build, say) is not moved out from
/// under it.
#[test]
fn a_run_in_use_is_not_moved() {
    let fx = fixture();
    let lock_path = fx.old.join("runs/r-2/lock.json");
    write(&lock_path, "{}");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)
        .unwrap();
    held.try_lock().unwrap();
    let before = snapshot(&fx.old);
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::KeptOld { .. }), "{out:?}");
    assert_old_intact(&fx, &before);
    drop(held);
}

/// A name already taken in the new folder with other contents is never overwritten: that entry
/// stays in both, everything else moves. (Before the merge ruling the whole move stopped.)
#[test]
fn a_name_already_taken_with_other_contents_is_left_in_both() {
    let fx = fixture();
    write(&fx.new.join("web-0011aabb.ledger.json"), "someone else's");
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::Moved { .. }), "{out:?}");
    assert_eq!(
        std::fs::read_to_string(fx.new.join("web-0011aabb.ledger.json")).unwrap(),
        "someone else's"
    );
    assert_eq!(
        std::fs::read_to_string(fx.old.join("web-0011aabb.ledger.json")).unwrap(),
        "ledger"
    );
    assert!(fx.new.join("runs/r-1/run.json").is_file());
    assert!(fx.new.join("runs/r-2/run.json").is_file());
}

/// An empty `runs` folder in the new location (created by a listing, say) holds no runs and does
/// not block the move.
#[test]
fn an_empty_runs_folder_in_the_new_location_does_not_block_the_move() {
    let fx = fixture();
    std::fs::create_dir_all(fx.new.join("runs")).unwrap();
    let before = snapshot(&fx.old);
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::Moved { .. }), "{out:?}");
    assert_moved(&fx, &before);
}

/// The files of every run in the fixture, with their bytes.
fn run_files(before: &BTreeMap<String, Option<Vec<u8>>>, run: &str) -> Vec<(String, Vec<u8>)> {
    before
        .iter()
        .filter(|(rel, _)| rel.starts_with(&format!("runs/{run}/")))
        .filter_map(|(rel, bytes)| bytes.clone().map(|b| (rel.clone(), b)))
        .collect()
}

/// True when `root` holds the run with exactly its original files.
fn whole_in(root: &Path, files: &[(String, Vec<u8>)]) -> bool {
    files
        .iter()
        .all(|(rel, bytes)| std::fs::read(root.join(rel)).ok().as_ref() == Some(bytes))
}

/// The PO's interrupted move: the process is killed at every step of the rename path and of the
/// copy path in turn, removal of each old file included. After each kill every run is whole in
/// one folder or the other, never a part of a run under its own name in either folder (a part
/// left in the old folder would read as a second, different copy of the run), every run that
/// landed in the new folder is already in the move log, and the next start finishes the move and
/// the removal. Before the round 1 fix a kill while the copies were placed left "already exists"
/// on every later start, and a kill after placement left the old copies for good. Before the
/// round 3 fix a kill while an old copy was being removed left a part of it in the old folder,
/// reported for good as a run in both folders.
#[test]
fn a_kill_at_any_step_leaves_every_run_whole_and_the_next_start_finishes() {
    for copy_path in [false, true] {
        let mut kill_at = 1;
        loop {
            let fx = fixture();
            let before = snapshot(&fx.old);
            let ops = Faulty {
                fail_rename_from: copy_path.then(|| fx.old.clone()),
                kill_at: Some(kill_at),
                ..Faulty::default()
            };
            let killed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                migrate_with(&fx.old, &fx.new, &ops)
            }))
            .is_err();
            for run in ["r-1", "r-2"] {
                let files = run_files(&before, run);
                let (in_old, in_new) = (whole_in(&fx.old, &files), whole_in(&fx.new, &files));
                assert!(
                    in_old || in_new,
                    "copy path {copy_path}, killed at step {kill_at}: {run} is whole nowhere"
                );
                assert!(
                    in_new || !fx.new.join("runs").join(run).exists(),
                    "copy path {copy_path}, killed at step {kill_at}: part of {run} is in the \
                     new folder"
                );
                assert!(
                    in_old || !fx.old.join("runs").join(run).exists(),
                    "copy path {copy_path}, killed at step {kill_at}: part of {run} is in the \
                     old folder"
                );
            }
            let landed = ["r-1", "r-2"]
                .iter()
                .filter(|run| whole_in(&fx.new, &run_files(&before, run)))
                .count();
            assert_eq!(
                crate::state_dir::runs_moved_since(&fx.new, 0),
                landed,
                "copy path {copy_path}, killed at step {kill_at}: a run that landed is not in \
                 the move log"
            );
            let out = migrate(&fx.old, &fx.new);
            // Moved, or nothing left to move (the round ran to the end, or was killed while the
            // last old copies were being removed).
            assert!(
                matches!(
                    out,
                    MigrationOutcome::Moved { .. } | MigrationOutcome::NothingToMove
                ),
                "copy path {copy_path}, killed at step {kill_at}: the next start gave {out:?}"
            );
            assert_moved(&fx, &before);
            assert_eq!(
                removal_leftovers(&fx.old),
                Vec::new(),
                "copy path {copy_path}, killed at step {kill_at}: an old copy was not finished"
            );
            assert_eq!(crate::state_dir::runs_moved_since(&fx.new, 0), 2);
            if !killed {
                break;
            }
            kill_at += 1;
        }
        assert!(kill_at > 3, "the kill reached only {kill_at} steps");
    }
}

/// A kill after every copy was placed but before the old copies were removed: the next start
/// verifies each old copy against its copy in the new folder and removes it.
#[test]
fn placed_copies_whose_old_copies_were_not_removed_are_finished_on_the_next_start() {
    let fx = fixture();
    let before = snapshot(&fx.old);
    for (rel, bytes) in &before {
        if rel.starts_with("tmp") {
            continue;
        }
        match bytes {
            Some(b) => {
                std::fs::create_dir_all(fx.new.join(rel).parent().unwrap()).unwrap();
                std::fs::write(fx.new.join(rel), b).unwrap();
            }
            None => std::fs::create_dir_all(fx.new.join(rel)).unwrap(),
        }
    }
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::Moved { .. }), "{out:?}");
    assert_moved(&fx, &before);
}

/// An old copy that no longer matches its placed copy is never removed.
#[test]
fn a_placed_copy_that_does_not_verify_keeps_its_old_copy() {
    let fx = fixture();
    write(
        &fx.new.join("runs/r-2/run.json"),
        r#"{"run_id":"r-2","edited":1}"#,
    );
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::Moved { .. }), "{out:?}");
    assert_eq!(
        std::fs::read_to_string(fx.old.join("runs/r-2/run.json")).unwrap(),
        r#"{"run_id":"r-2"}"#
    );
}

/// No run moves while a run is live, in either folder.
#[test]
fn nothing_moves_while_a_run_in_either_folder_is_live() {
    for live_in_new in [false, true] {
        let fx = fixture();
        write(&fx.new.join("runs/r-9/run.json"), r#"{"run_id":"r-9"}"#);
        let lock_path = if live_in_new {
            fx.new.join("runs/r-9/lock.json")
        } else {
            fx.old.join("runs/r-2/lock.json")
        };
        write(&lock_path, "{}");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        held.try_lock().unwrap();
        let before = snapshot(&fx.old);
        let out = migrate(&fx.old, &fx.new);
        assert!(
            !matches!(
                out,
                MigrationOutcome::Moved { .. } | MigrationOutcome::NothingToMove
            ),
            "live in new: {live_in_new}: {out:?}"
        );
        assert_eq!(snapshot(&fx.old), before, "live in new: {live_in_new}");
        assert!(
            !fx.new.join("runs/r-1").exists(),
            "live in new: {live_in_new}"
        );
        drop(held);
    }
}

/// Two processes starting at once: the second waits on the migration lock, then finds the move
/// done and touches nothing.
#[test]
fn a_second_process_waits_for_the_first_and_then_finds_nothing_to_move() {
    let fx = fixture();
    std::fs::create_dir_all(&fx.new).unwrap();
    let first = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(fx.new.join(".state-migration.lock"))
        .unwrap();
    first.lock().unwrap();
    let (old, new) = (fx.old.clone(), fx.new.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    let second = std::thread::spawn(move || tx.send(migrate(&old, &new)).unwrap());
    assert!(
        rx.recv_timeout(std::time::Duration::from_millis(400))
            .is_err(),
        "the second process did not wait for the lock"
    );
    // The first process moves everything, then releases its lock.
    let before = snapshot(&fx.old);
    for entry in std::fs::read_dir(&fx.old).unwrap().flatten() {
        let name = entry.file_name();
        if name != "tmp" && !name.to_string_lossy().starts_with(".state-") {
            std::fs::rename(entry.path(), fx.new.join(&name)).unwrap();
        }
    }
    drop(first);
    let out = rx.recv().unwrap();
    second.join().unwrap();
    assert_eq!(out, MigrationOutcome::NothingToMove);
    assert_moved(&fx, &before);
}

/// Another process still using the old folder (it holds the in-use lock shared): nothing moves.
#[test]
fn nothing_moves_while_another_process_uses_the_old_folder() {
    let fx = fixture();
    let in_use = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(fx.old.join(".state-dir-in-use.lock"))
        .unwrap();
    in_use.lock_shared().unwrap();
    let before = snapshot(&fx.old);
    let out = migrate(&fx.old, &fx.new);
    assert!(matches!(out, MigrationOutcome::KeptOld { .. }), "{out:?}");
    assert_old_intact(&fx, &before);
    drop(in_use);
}

/// A link in the old folder moves as a link on the copy path: it is never followed out of the
/// folder, what it points at is neither copied nor removed.
#[cfg(unix)]
#[test]
fn a_link_moves_as_a_link_and_is_never_followed_out_of_the_folder() {
    let fx = fixture();
    let outside = fx.old.parent().unwrap().parent().unwrap().join("outside");
    write(&outside.join("secret.txt"), "not camerata's");
    std::os::unix::fs::symlink(outside.join("secret.txt"), fx.old.join("runs/r-1/link")).unwrap();
    std::os::unix::fs::symlink(&outside, fx.old.join("linked-folder")).unwrap();
    let ops = Faulty {
        fail_rename_from: Some(fx.old.clone()),
        ..Faulty::default()
    };
    let out = migrate_with(&fx.old, &fx.new, &ops);
    assert!(matches!(out, MigrationOutcome::Moved { .. }), "{out:?}");
    for (link, target) in [
        ("runs/r-1/link", outside.join("secret.txt")),
        ("linked-folder", outside.clone()),
    ] {
        let placed = fx.new.join(link);
        assert!(
            std::fs::symlink_metadata(&placed)
                .unwrap()
                .file_type()
                .is_symlink(),
            "{link} arrived as a link"
        );
        assert_eq!(std::fs::read_link(&placed).unwrap(), target);
        assert!(std::fs::symlink_metadata(fx.old.join(link)).is_err());
    }
    assert_eq!(
        std::fs::read_to_string(outside.join("secret.txt")).unwrap(),
        "not camerata's",
        "what a link points at is untouched"
    );
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
}
