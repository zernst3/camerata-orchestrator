#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `camerata seed-review --variant pack` (#773): the Agent Pack's client project. Two seeds into two
//! folders print the same report, once the folder each was written into is set aside: the same
//! project, the same inspection, the same counts and the same files.

use std::path::Path;

fn fixture() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/fixtures/review-demo")
}

/// Seed the pack project into `<work>/seed-data`; the report with that folder set aside.
fn seed_pack(work: &Path) -> String {
    let data = work.join("seed-data");
    let out = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .current_dir(work)
        // A temp state folder: the real ones are never resolved or moved by a test (issue 342).
        .env("CAMERATA_STATE_DIR", work.join("state"))
        .env("CAMERATA_DATA_DIR", work.join("data"))
        .arg("seed-review")
        .arg(fixture())
        .arg("--data-dir")
        .arg(&data)
        .args(["--variant", "pack"])
        .output()
        .expect("the binary runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    stdout.replace(&*work.to_string_lossy(), "<work>")
}

#[test]
fn two_pack_seeds_print_the_same_report() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let first = seed_pack(a.path());
    let second = seed_pack(b.path());
    assert!(first.contains("Seeded project proj-1"), "{first}");
    assert!(
        first.contains("code: a git repo at <work>/seed-data/clones/acme-agent-pack-sample"),
        "the sample's clone is the project's code: {first}"
    );
    assert!(
        first.contains("held 0"),
        "the inspection is released: {first}"
    );
    assert_eq!(first, second, "two pack seeds differ");
}
