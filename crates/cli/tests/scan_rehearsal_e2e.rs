#![allow(clippy::unwrap_used)]
//! A zero-token rehearsal of a whole scan: 13 neutral repositories of mixed languages, the real
//! run through `run_inspect_pipeline_with`, and every model call answered by a script.
//!
//! * the finder is the REAL API transport (`ApiPieceAgent`) over a scripted wire, built on the
//!   run's own shared meter through the `test-support` factory seam;
//! * the stages after it (fix, group review, duplicate check) run on a scripted model and a fake
//!   Message Batches API ([`BatchSeam`]);
//! * nothing touches a network or a keychain: the proxy variables point at a closed port, so a
//!   real HTTP client that was built for a provider address by mistake would fail at once.
//!
//! What it plays, in order, on one run saved to disk:
//!
//! 1. a 429 burst on a batch submit (the stage waits the provider's `retry-after`);
//! 2. a batch that stays "in progress" for many polls;
//! 3. a credit-error row in a batch (the run stops and the row is not sent again);
//! 4. a spend-limit stop, then a resume to completion on batches;
//! 5. the export and the release gate.
//!
//! It asserts that every admitted file reaches a piece, that Coverage names every file left out
//! with its reason, that no problem is lost across the stop and the resume, that the run's spend
//! is exactly the sum of what the scripts reported, and that the export opens and agrees with the
//! run. Peak resident memory and wall time are printed, never asserted.
//!
//! Two sizes share one body: a small one in the normal suite, and the full size (about 200K
//! lines) behind `--ignored` because it takes minutes.
//!
//! The fixture, the scripts, the seams and the body of this rehearsal live in the shared kit
//! `rehearsal/mod.rs`, which the app's rehearsal (`app_rehearsal_e2e.rs`) uses too.
//!
//! The fixture is built in a temp folder (the test's `TMPDIR`). One name here cannot be built on
//! this machine's file system: a tracked file whose name is not UTF-8 (APFS refuses to create
//! one). It is put into the index only, in its own test at the bottom.

mod rehearsal;

use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rehearsal::{
    git, on_a_big_stack, rehearse, typst_available, zero_token_env, Faults, Rig, Scale, FULL,
    FULL_FAULTS, SMALL, SMALL_FAULTS,
};

/// A credit error on one row of a batch stops the run and the row is not sent again; a resume,
/// with the credit back, sends only that row again and finishes the run.
async fn credit_row_then_resume(scale: Scale) {
    let state = tempfile::tempdir().unwrap();
    let _guards = zero_token_env(state.path());
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let faults = Faults {
        finder_credit_after: None,
        batch_credit_row: true,
        limit_usd: None,
        limit_stops_before: None,
    };
    let rig = Rig::new(&scale, &faults);
    let a = rig.start(&scale).await;
    let run_id = a.run_id.clone().expect("the run was saved");
    assert!(
        !rig.fake.credit_armed.load(Ordering::SeqCst),
        "the credit error row was played"
    );
    assert!(
        a.outage_stopped(),
        "a credit error on a batch row stops the run: {:?}",
        a.incomplete_reasons
    );
    let credit_id = rig.fake.credit_custom_id.lock().unwrap().clone().unwrap();
    assert_eq!(
        rig.fake.times_accepted(&credit_id),
        1,
        "the row that failed for credit was not sent again in the run that stopped"
    );
    // The credit is back. The resume must send the row again and finish.
    let c = rig.resume(&run_id, None).await;
    assert!(
        c.incomplete_reasons.is_empty() && !c.outage_stopped(),
        "the resume finishes the run; it said: {:?}",
        c.incomplete_reasons
    );
    assert!(
        rig.fake.times_accepted(&credit_id) >= 2,
        "the row that failed for credit was sent again by the resume"
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_small_rehearsal_of_the_whole_scan_runs_to_a_gated_export() {
    if !typst_available("a_small_rehearsal_of_the_whole_scan") {
        return;
    }
    on_a_big_stack(rehearse(SMALL, SMALL_FAULTS));
}

#[test]
#[serial_test::serial(process_env)]
#[ignore = "full size: about 200K lines and three attempts, minutes of wall time"]
fn the_full_size_rehearsal_of_the_whole_scan_runs_to_a_gated_export() {
    if !typst_available("the_full_size_rehearsal_of_the_whole_scan") {
        return;
    }
    on_a_big_stack(rehearse(FULL, FULL_FAULTS));
}

#[test]
#[serial_test::serial(process_env)]
fn a_resume_after_a_credit_row_in_a_batch_sends_the_row_again_and_finishes() {
    if !typst_available("a_resume_after_a_credit_row_in_a_batch") {
        return;
    }
    on_a_big_stack(credit_row_then_resume(SMALL));
}

// ---------------------------------------------------------------------------------------------
// A tracked path that is not UTF-8
// ---------------------------------------------------------------------------------------------

/// The walk reads the files git tracks and the walk skipped (a committed file under a
/// `.gitignore` pattern) from `git ls-files -z`. One tracked path that is not UTF-8 must not make
/// that whole list unusable: the other tracked files are read, and the bad path is named as not
/// read. This machine's file system cannot hold a non-UTF-8 name, so the path is put into the
/// index only.
#[test]
fn a_tracked_path_that_is_not_utf8_does_not_hide_the_other_tracked_files() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "rehearsal@camerata.local"]);
    git(root, &["config", "user.name", "Rehearsal"]);
    std::fs::write(root.join(".gitignore"), "hidden/\n").unwrap();
    std::fs::create_dir_all(root.join("hidden")).unwrap();
    std::fs::write(root.join("hidden/kept.py"), "def kept():\n    return 1\n").unwrap();
    std::fs::write(root.join("main.py"), "def main():\n    return 2\n").unwrap();
    git(root, &["add", "-f", "hidden/kept.py"]);
    git(root, &["add", "."]);
    // A blob, then an index entry whose path bytes are not UTF-8.
    let blob = {
        use std::io::Write;
        let mut child = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(root)
            .args(["hash-object", "-w", "--stdin"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"def legacy():\n    return 3\n")
            .unwrap();
        let out = child.wait_with_output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let bad_name = std::ffi::OsStr::from_bytes(b"legacy_\xff.py");
    // The argument is built as bytes: the path is not text.
    let mut arg: Vec<u8> = format!("100644,{blob},").into_bytes();
    arg.extend_from_slice(bad_name.as_bytes());
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(root)
        .args(["update-index", "--add", "--cacheinfo"])
        .arg(std::ffi::OsStr::from_bytes(&arg))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    git(root, &["commit", "-q", "-m", "fixture"]);

    let extracted = camerata_server::onboard::files::read_local_repo_files(
        root,
        &camerata_server::onboard::scope::RepoScope::none(),
    )
    .unwrap();
    let read: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
    assert!(read.contains(&"main.py"), "{read:?}");
    assert!(
        read.contains(&"hidden/kept.py"),
        "the tracked file under a .gitignore pattern is read: {read:?}"
    );
    assert_eq!(
        extracted.names_not_text,
        ["legacy_\\xFF.py"],
        "the bad path is named as not read, with its invalid byte as a hex escape"
    );
}
