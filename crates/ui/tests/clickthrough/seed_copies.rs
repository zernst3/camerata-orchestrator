//! One seed run, one fresh folder per test (#1105): `camerata seed-review` takes seconds in a
//! debug build, so each variant is seeded once per test binary run and copied for each test. The
//! copy is a folder of the test's own (nothing one test writes reaches another) and is what a
//! fresh seed would have written, down to the last file.

use std::collections::BTreeMap;
use std::path::Path;

use crate::support::{seed_afresh, seed_left_state_folder_empty, seed_runs, seeded_copy, serial};

/// `text` with each moment the seed stamped from the wall clock (`2026-12-13T22:52:03Z`) written
/// as `@TIME@`: two fresh seeds differ by exactly these, so a copy may too.
fn without_the_clock(text: &str) -> String {
    let (bytes, mut out, mut at) = (text.as_bytes(), String::new(), 0);
    let is_moment = |w: &[u8]| {
        w.len() == 20
            && w.iter().enumerate().all(|(i, b)| match i {
                4 | 7 => *b == b'-',
                10 => *b == b'T',
                13 | 16 => *b == b':',
                19 => *b == b'Z',
                _ => b.is_ascii_digit(),
            })
    };
    while at < bytes.len() {
        if at + 20 <= bytes.len() && is_moment(&bytes[at..at + 20]) {
            out.push_str("@TIME@");
            at += 20;
        } else {
            let ch = text[at..].chars().next().expect("a character");
            out.push(ch);
            at += ch.len_utf8();
        }
    }
    out
}

/// Every file under `dir` (but its `.git` folders, whose objects hold no folder name), by path
/// relative to `dir`, with the folder's own path in its text written as `@DATA@`.
fn files_of(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).expect("a readable folder").flatten() {
            let path = entry.path();
            if entry.file_name() == ".git" {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
                continue;
            }
            let name = path
                .strip_prefix(root)
                .expect("under the root")
                .to_string_lossy()
                .into_owned();
            let text = std::fs::read(&path).expect("a readable file");
            let marked = without_the_clock(
                &String::from_utf8_lossy(&text).replace(root.to_string_lossy().as_ref(), "@DATA@"),
            )
            .into_bytes();
            out.insert(name, marked);
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

#[test]
fn a_seed_runs_once_and_each_test_gets_a_folder_of_its_own() {
    let _turn = serial();
    let scratch = tempfile::tempdir().expect("a folder");
    let (first, second) = (scratch.path().join("first"), scratch.path().join("second"));
    std::fs::create_dir_all(&first).expect("a folder");
    std::fs::create_dir_all(&second).expect("a folder");
    let (first, second) = (first.join("seed"), second.join("seed"));
    let said_first = seeded_copy("base", &first);
    let first_files = files_of(&first);
    // A write by the first test: it must not be in the second's folder.
    std::fs::write(first.join("left-behind.txt"), "first").expect("written");
    let said_second = seeded_copy("base", &second);
    assert_eq!(
        seed_runs("base"),
        1,
        "the base seed was run again for the second test"
    );
    assert!(
        !second.join("left-behind.txt").exists(),
        "the second saw the first's file"
    );
    // Each folder is the other's twin and names itself.
    assert_eq!(first_files, files_of(&second));
    let settings =
        std::fs::read_to_string(second.join("camerata/settings.json")).expect("settings");
    assert!(
        settings.contains(second.to_string_lossy().as_ref()),
        "{settings}"
    );
    assert!(
        !settings.contains(first.to_string_lossy().as_ref()),
        "{settings}"
    );
    assert!(
        said_second.contains(second.to_string_lossy().as_ref()),
        "{said_second}"
    );
    assert!(
        !said_second.contains(first.to_string_lossy().as_ref()),
        "{said_second}"
    );
    assert!(
        said_first.contains(first.to_string_lossy().as_ref()),
        "{said_first}"
    );
    assert!(second.join("clones/acme-portal/.git").exists());
}

#[test]
fn a_copied_seed_is_what_a_fresh_seed_writes() {
    let _turn = serial();
    let scratch = tempfile::tempdir().expect("a folder");
    let copied = scratch.path().join("copied").join("seed");
    let fresh = scratch.path().join("fresh").join("seed");
    std::fs::create_dir_all(copied.parent().unwrap()).expect("a folder");
    std::fs::create_dir_all(fresh.parent().unwrap()).expect("a folder");
    let said_copy = seeded_copy("clean", &copied);
    let said_fresh = seed_afresh("clean", &fresh, &scratch.path().join("state"));
    let (copied_files, fresh_files) = (files_of(&copied), files_of(&fresh));
    assert_eq!(
        copied_files.keys().collect::<Vec<_>>(),
        fresh_files.keys().collect::<Vec<_>>(),
        "the copy holds other files than a fresh seed"
    );
    for (name, bytes) in &copied_files {
        let other = &fresh_files[name];
        if bytes != other {
            let (a, b) = (
                String::from_utf8_lossy(bytes),
                String::from_utf8_lossy(other),
            );
            let at = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
            let around = |t: &str| {
                t.chars()
                    .skip(at.saturating_sub(40))
                    .take(120)
                    .collect::<String>()
            };
            panic!(
                "{name} differs from a fresh seed's at character {at}:\n copy: {}\n seed: {}",
                around(&a),
                around(&b)
            );
        }
    }
    assert_eq!(
        without_the_clock(&said_copy.replace(copied.to_string_lossy().as_ref(), "@DATA@")),
        without_the_clock(&said_fresh.replace(fresh.to_string_lossy().as_ref(), "@DATA@")),
        "the copy's account of itself differs from a fresh seed's"
    );
}

#[test]
fn a_seed_that_wrote_to_its_state_folder_fails_naming_the_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let state = folder.path().join("state");
    // The twin: a seed that wrote nothing (the folder was never made, or is empty) passes.
    assert_eq!(seed_left_state_folder_empty("base", &state), Ok(()));
    std::fs::create_dir_all(&state).expect("a state folder");
    assert_eq!(seed_left_state_folder_empty("base", &state), Ok(()));
    // A seed that wrote a file, however deep, fails and the failure names the file and the seed.
    std::fs::create_dir_all(state.join("keys")).expect("a folder in the state folder");
    std::fs::write(state.join("keys").join("device.json"), "{}").expect("a file");
    let failure = seed_left_state_folder_empty("base", &state).expect_err("a written file fails");
    assert!(failure.contains("keys/device.json"), "{failure}");
    assert!(failure.contains("base seed"), "{failure}");
}
