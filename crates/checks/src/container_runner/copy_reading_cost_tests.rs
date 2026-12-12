//! #1064: what the look-alike check costs. Readings are produced one at a time and checked as
//! they come, so a name stops at its first matching reading; a run is read at shortened lengths
//! only up to [`names::MAX_SHORTENED_RUN`], since a longer shortened run reads the same as one at
//! that length. No refusal may be lost: the old path (every reading built first, every length
//! read) is kept here and gives the same answer as the new one on every look-alike fixture of the
//! copy tests and on generated names with long runs. Also the `id_` false positive on
//! `说明_文档.md` and the lockfile note from the PR 1015 follow-up list. The names below are made
//! up.

use super::super::command::Phase;
use super::super::record::ContainerRunRecord;
use super::*;
use std::time::{Duration, Instant};

/// The old path: every reading built before the first is checked, every shortened length read,
/// and the rules asked about every reading.
const EVERY_WAY: LookAlikePath = LookAlikePath {
    readings: every_way_readings,
    skip_without_watched_word: false,
};

fn every_way_readings(folded: &str) -> Option<Box<dyn Iterator<Item = String>>> {
    names::mixed_readings_every_way(folded)
        .map(|readings| Box::new(readings.into_iter()) as Box<dyn Iterator<Item = String>>)
}

const PRUNED: LookAlikePath = LookAlikePath::PRUNED;

/// The copy test files whose string literals hold the look-alike fixtures.
const FIXTURE_SOURCES: &[&str] = &[
    include_str!("copy_tests.rs"),
    include_str!("copy_script_tests.rs"),
    include_str!("copy_form_tests.rs"),
    include_str!("copy_bypass_tests.rs"),
    include_str!("copy_followup_tests.rs"),
    include_str!("copy_name_gap_tests.rs"),
    include_str!("copy_neighbour_tests.rs"),
];

/// The string literals of Rust source `src`, unescaped (`\u{..}`, `\n`, `\t`, `\\`, `\"`),
/// comments and character literals skipped.
fn string_literals(src: &str) -> Vec<String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            // A character literal (`'"'`, `'\u{2014}'`); a lifetime is only a quote and a name.
            '\'' if chars.get(i + 2) == Some(&'\'') => i += 3,
            '\'' if chars.get(i + 1) == Some(&'\\') => {
                i += 2;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                i += 1;
            }
            '"' => {
                i += 1;
                let mut text = String::new();
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' {
                        i += 1;
                        match chars.get(i) {
                            Some('u') => {
                                let close = (i..chars.len()).find(|j| chars[*j] == '}').unwrap();
                                let hex: String = chars[i + 2..close].iter().collect();
                                text.push(
                                    char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap(),
                                );
                                i = close;
                            }
                            Some('n') => text.push('\n'),
                            Some('t') => text.push('\t'),
                            // A line continuation: the line break and the next line's indent.
                            Some('\n') => {
                                while chars.get(i + 1).is_some_and(|c| c.is_whitespace()) {
                                    i += 1;
                                }
                            }
                            Some(c) => text.push(*c),
                            None => {}
                        }
                    } else {
                        text.push(chars[i]);
                    }
                    i += 1;
                }
                out.push(text);
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// Every name in the copy tests' fixtures that holds a character that is not ASCII: each part of
/// each string literal between `/`.
fn look_alike_fixtures() -> Vec<String> {
    let mut names: Vec<String> = FIXTURE_SOURCES
        .iter()
        .flat_map(|src| string_literals(src))
        .filter(|literal| !literal.is_ascii() && literal.len() < 200)
        .flat_map(|literal| {
            literal
                .split('/')
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Names with one or two long runs of unreadable characters beside the letters of watched,
/// qualifier and environment words, so the pruned lengths are reached.
fn long_run_names() -> Vec<String> {
    const U: char = '\u{13C2}';
    const O: char = '\u{53E3}';
    let befores = ["", "z", "key-", "secrets", "d", "api"];
    let afters = ["", "evelopment", "redential", "ey", "-prod", "a"];
    let mut runs: Vec<String> = Vec::new();
    for len in [2usize, 11, 12, 13, 20] {
        let others: String = std::iter::repeat_n(O, len).collect();
        runs.push(others.clone());
        let mut first = others.clone();
        first.replace_range(..O.len_utf8(), &U.to_string());
        runs.push(first.clone());
        let mut last = others.clone();
        last.pop();
        last.push(U);
        runs.push(last.clone());
        let mut both = first.clone();
        both.pop();
        both.push(U);
        runs.push(both);
        let mut two_first: String = std::iter::repeat_n(U, 2).collect();
        two_first.extend(std::iter::repeat_n(O, len.saturating_sub(2)));
        runs.push(two_first);
    }
    let mut names = Vec::new();
    for before in befores {
        for run in &runs {
            for after in afters {
                for ext in ["js", "md"] {
                    names.push(format!("{before}{run}{after}.{ext}"));
                }
            }
        }
    }
    // Two long runs in one name.
    for run in &runs {
        names.push(format!("key{run}-{run}prod.js"));
        names.push(format!("{run}secrets{run}.md"));
    }
    names.extend(folder_shaped_names());
    names
}

/// Folder shaped names around runs of 3 or more placeholders that may imitate a Latin letter
/// (round 1 review on PR 1088). The strong folder check never asks `could_hide_watched_word`, so
/// on that path a shortened run with three or more of them is still read: these names reach the
/// pruned lengths there.
fn folder_shaped_names() -> Vec<String> {
    const U: char = '\u{13C2}';
    const O: char = '\u{53E3}';
    let mut runs: Vec<String> = Vec::new();
    for len in [3usize, 11, 12, 13, 14, 20] {
        runs.push(std::iter::repeat_n(U, len).collect());
        // Broken by one CJK character in the middle: for 14, six, one CJK, seven.
        let before = (len - 1) / 2;
        let mut broken: String = std::iter::repeat_n(U, before).collect();
        broken.push(O);
        broken.extend(std::iter::repeat_n(U, len - 1 - before));
        runs.push(broken);
    }
    let mut names = Vec::new();
    for run in &runs {
        for before in ["secrets", "credentials", "key", ""] {
            for after in ["x", "", "evelopment", "ev"] {
                if before.is_empty() && after.is_empty() {
                    continue;
                }
                names.push(format!("{before}{run}{after}"));
            }
        }
        names.push(format!("{run}secrets"));
    }
    names
}

#[test]
fn the_new_readings_give_the_same_answers_as_the_old_path_on_every_look_alike_fixture() {
    let fixtures = look_alike_fixtures();
    assert!(
        fixtures.len() > 100,
        "only {} look-alike fixtures were found",
        fixtures.len()
    );
    let mut left_out = 0;
    for name in &fixtures {
        let new = exclusion_rule_in(name, PRUNED);
        assert_eq!(new, exclusion_rule_in(name, EVERY_WAY), "file {name:?}");
        assert_eq!(
            folder_rule_in(name, PRUNED),
            folder_rule_in(name, EVERY_WAY),
            "folder {name:?}"
        );
        left_out += usize::from(new == Some(ExclusionRule::UnsureLookAlike));
    }
    // Not a vacuous comparison: many fixtures are left out as unsure, many are not.
    assert!(left_out > 40, "{left_out} of {} left out", fixtures.len());
    assert!(fixtures.len() - left_out > 40);
}

/// [`LookAlikePath::PRUNED`] skips the rules for a reading that holds no watched word, so every
/// rule must need one. Held to it on every name in the copy tests, ASCII or not, as it is and
/// split at its camelCase boundaries: wherever a rule meets a name, the folded name holds a
/// watched word.
#[test]
fn every_rule_needs_a_watched_word() {
    let mut met = 0;
    for name in FIXTURE_SOURCES
        .iter()
        .flat_map(|src| string_literals(src))
        .flat_map(|literal| {
            literal
                .split('/')
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
    {
        for folded in folded_readings(&name) {
            if rule_for_folded(&folded).is_some() || folder_rule_for_folded(&folded).is_some() {
                met += 1;
                assert!(
                    names::holds_watched_word(&folded),
                    "a rule meets {name:?} ({folded:?}) but it holds no watched word"
                );
            }
        }
    }
    assert!(met > 500, "only {met} names met a rule");
}

#[test]
fn the_new_readings_give_the_same_answers_as_the_old_path_on_names_with_long_runs() {
    let names = long_run_names();
    let mut left_out = 0;
    for name in &names {
        let new = exclusion_rule_in(name, PRUNED);
        assert_eq!(new, exclusion_rule_in(name, EVERY_WAY), "file {name:?}");
        assert_eq!(
            folder_rule_in(name, PRUNED),
            folder_rule_in(name, EVERY_WAY),
            "folder {name:?}"
        );
        left_out += usize::from(new.is_some());
    }
    assert!(left_out > 100, "{left_out} of {} left out", names.len());
    assert!(names.len() - left_out > 100);
}

#[test]
fn the_pruning_bound_is_above_every_word_a_placeholder_may_complete() {
    let longest = completing_words()
        .iter()
        .map(|word| word.len())
        .max()
        .unwrap();
    // `development` is the longest today.
    assert_eq!(longest, "development".len());
    // Room for the longest word with a placeholder left on both sides of it, as the strong
    // folder check may read (round 1 review on PR 1088).
    assert_eq!(names::MAX_SHORTENED_RUN, longest + 2);
}

#[test]
fn the_longest_word_is_read_with_a_placeholder_left_on_both_sides_in_the_middle_of_a_run() {
    // Round 1 review on PR 1088: the strong folder check never asks `could_hide_watched_word`,
    // so a run of many placeholders that may imitate a Latin letter is read there, and a word
    // may be completed in the middle of it with a placeholder left on each side. In these runs
    // one CJK character breaks the placeholders, so the run kept whole has no window of the
    // longest word: only a shortened run of the longest word plus two reads it with both sides
    // left. Asked with that one word, the pruned readings must still read it.
    const U: char = '\u{13C2}';
    const O: char = '\u{53E3}';
    let longest = completing_words()
        .into_iter()
        .max_by_key(|word| word.len())
        .unwrap();
    let wanted = format!("secrets-{longest}-x");
    let both_sides = |r: &str| r == wanted;
    for (left, right) in [(6, 7), (9, 10), (7, 7)] {
        let mut run: String = std::iter::repeat_n(U, left).collect();
        run.push(O);
        run.extend(std::iter::repeat_n(U, right));
        let folded = names::fold(&format!("secrets{run}x"));
        let every_way = names::mixed_readings_every_way(&folded)
            .unwrap()
            .iter()
            .any(|r| names::completes_a_word(r, &[longest], both_sides));
        assert!(every_way, "the old path reads {wanted:?} in {folded:?}");
        let pruned = names::readings(&folded)
            .unwrap()
            .any(|r| names::completes_a_word(&r, &[longest], both_sides));
        assert!(pruned, "the pruned readings lose {wanted:?} in {folded:?}");
    }
}

#[test]
fn a_name_left_out_stops_at_its_first_matching_reading() {
    // Six runs: a swapped letter in `token`, then five words of two CJK characters. Read every
    // way that is 4 times 5 to the power of 5 readings; the first, every run kept, already
    // reads `t?ken`.
    let name = "t\u{13A4}ken_\u{53E3}\u{53E3}_\u{53E3}\u{53E3}_\u{53E3}\u{53E3}_\u{53E3}\u{53E3}_\u{53E3}\u{53E3}.md";
    names::reset_readings_made();
    assert_eq!(exclusion_rule(name), Some(ExclusionRule::UnsureLookAlike));
    assert_eq!(names::readings_made(), 1);
}

#[test]
fn a_long_run_is_read_at_shortened_lengths_only_up_to_the_bound() {
    // One run of 40 CJK characters between two letters no watched word holds: copied, so every
    // reading is checked. Kept whole, removed, `.`, `-`, then kept at 1 to the bound.
    let run: String = std::iter::repeat_n('\u{53E3}', 40).collect();
    let name = format!("z{run}z.md");
    names::reset_readings_made();
    assert_eq!(exclusion_rule(&name), None);
    assert_eq!(names::readings_made(), 4 + names::MAX_SHORTENED_RUN);
    // The cap still counts every length, so which names fail closed at it does not change:
    // six runs of three are past it, as before.
    let three = "z\u{53E3}\u{53E3}\u{53E3}q\u{53E3}\u{53E3}\u{53E3}j\u{53E3}\u{53E3}\u{53E3}z\u{53E3}\u{53E3}\u{53E3}q\u{53E3}\u{53E3}\u{53E3}j\u{53E3}\u{53E3}\u{53E3}.md";
    assert_eq!(exclusion_rule(three), Some(ExclusionRule::UnsureLookAlike));
    // Three runs of 30: 33 to the power of 3 readings counted every length, past the cap, though
    // only 16 to the power of 3 would be made. It fails closed as before.
    let long: String = std::iter::repeat_n('\u{53E3}', 30).collect();
    let three_long = format!("z{long}z{long}z{long}z.md");
    assert_eq!(
        exclusion_rule(&three_long),
        Some(ExclusionRule::UnsureLookAlike)
    );
    assert_eq!(
        folder_rule(&three_long),
        Some(ExclusionRule::UnsureLookAlike)
    );
}

/// A loose watchdog far above the expected time (TECHNICAL.md, timing in the shared suite): it
/// only fails a check that grew by orders of magnitude, never a slow machine.
const WATCHDOG: Duration = Duration::from_secs(120);

#[test]
fn many_multi_word_names_are_read_well_inside_a_loose_bound() {
    // Chinese, Japanese, Korean, Cyrillic (`д`, `ж` and `ш` are unreadable) and Greek words, and
    // a plain one.
    let words = [
        "\u{8BF4}\u{660E}",
        "\u{30C9}\u{30AD}\u{30E5}",
        "\u{D68C}\u{C758}\u{B85D}",
        "\u{0434}\u{0436}\u{0448}",
        "\u{03BB}\u{03BE}\u{03C8}",
        "token",
    ];
    let seps = ["_", "-", " "];
    let mut names = Vec::new();
    for (i, a) in words.iter().enumerate() {
        for b in &words {
            for c in &words {
                let sep = seps[i % seps.len()];
                names.push(format!("{a}{sep}{b}{sep}{c}.md"));
                names.push(format!("{a}{sep}{b}{sep}{c}{sep}{a}.ts"));
            }
        }
    }
    assert!(names.len() > 400);
    names::reset_readings_made();
    let started = Instant::now();
    let left_out = names
        .iter()
        .filter(|name| exclusion_rule(name).is_some() || folder_rule(name).is_some())
        .count();
    let took = started.elapsed();
    println!(
        "{} multi-word names ({left_out} left out, {} readings made) in {took:?}",
        names.len(),
        names::readings_made()
    );
    assert!(took < WATCHDOG, "{took:?}");
}

#[test]
fn a_name_wholly_in_another_script_with_separated_words_is_copied() {
    // `_` is not a letter: two CJK characters before it cannot spell `id_` (the PR 1015
    // follow-up list).
    for name in [
        "\u{8BF4}\u{660E}_\u{6587}\u{6863}.md",
        "\u{8BF4}\u{660E}_\u{6587}\u{6863}_\u{8BF4}\u{660E}_\u{6587}\u{6863}.md",
    ] {
        assert_eq!(exclusion_rule(name), None, "{name:?}");
        assert_eq!(folder_rule(name), None, "{name:?}");
    }
    // A letter the fold reads beside the placeholder still counts.
    for name in ["i\u{53E3}_rsa", "\u{53E3}d_rsa", "t\u{53E3}ken.md"] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::UnsureLookAlike),
            "{name:?}"
        );
    }
}

#[test]
fn lockfiles_are_known_by_name() {
    for path in [
        "Cargo.lock",
        "crates/secret-store/Cargo.lock",
        "web/package-lock.json",
        "yarn.lock",
        "pnpm-lock.yaml",
        "go.sum",
        "poetry.lock",
        "Pipfile.lock",
        "uv.lock",
        "Gemfile.lock",
        "composer.lock",
        "pubspec.lock",
    ] {
        assert!(is_lockfile(path), "{path}");
    }
    for path in ["Cargo.toml", "lock.rs", "docs/lockfile.md", "go.mod"] {
        assert!(!is_lockfile(path), "{path}");
    }
}

fn record_left_out(paths: &[(&str, ExclusionRule)]) -> ContainerRunRecord {
    ContainerRunRecord {
        left_out: paths
            .iter()
            .map(|(path, rule)| LeftOutFile {
                path: path.to_string(),
                rule: *rule,
            })
            .collect(),
        ..ContainerRunRecord::default()
    }
}

#[test]
fn a_lockfile_left_out_by_the_weaker_folder_rule_is_named_as_why_the_build_broke() {
    // The manifest was opted in on a rerun; the lockfile is still out, and a locked build
    // breaks on it.
    let record = record_left_out(&[
        (
            "crates/secret-store/Cargo.lock",
            ExclusionRule::FileInSecretNamedFolder,
        ),
        (
            "crates/secret-store/fixtures/rotation.json",
            ExclusionRule::FileInSecretNamedFolder,
        ),
    ]);
    let note = record
        .manifest_break_note(Phase::Build)
        .expect("a lockfile was left out by the weaker folder rule");
    assert!(
        note.starts_with(
            "The build likely broke because the container's copy left out a lockfile: \
             crates/secret-store/Cargo.lock."
        ),
        "{note}"
    );
    assert!(note.contains("opt_in_files"), "{note}");
    assert!(
        note.contains("crates/secret-store/fixtures/rotation.json"),
        "{note}"
    );

    // With the manifest out too, both are named, the manifest first.
    let both = record_left_out(&[
        (
            "crates/secret-store/Cargo.lock",
            ExclusionRule::FileInSecretNamedFolder,
        ),
        (
            "crates/secret-store/Cargo.toml",
            ExclusionRule::FileInSecretNamedFolder,
        ),
    ]);
    let note = both.manifest_break_note(Phase::Build).unwrap();
    assert!(
        note.starts_with(
            "The build likely broke because the container's copy left out a package manifest \
             and a lockfile: crates/secret-store/Cargo.toml, crates/secret-store/Cargo.lock."
        ),
        "{note}"
    );
    assert!(!note.contains(['\u{2014}', '\u{2013}']), "{note}");

    // A lockfile a name rule left out, not the weaker folder rule, gets no note.
    let by_name = record_left_out(&[("secrets.lock", ExclusionRule::SecretNamedFile)]);
    assert_eq!(by_name.manifest_break_note(Phase::Build), None);
}
