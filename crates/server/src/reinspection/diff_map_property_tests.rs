//! Property test of the diff map: random edit scripts applied to random files.
//!
//! Each case builds an old file and applies a random edit script (keep, delete or insert lines).
//! The `git diff --unified=0` text the script stands for is then mapped and checked against the
//! script itself. Every surviving line maps to the line with identical content. Every deletion is
//! reported as one, and its content is absent from the new file. A place reported unchanged maps
//! to an unchanged, contiguous window.
//!
//! The workspace has no property-testing crate, so the cases come from a small seeded generator
//! (splitmix64). A failure names its seed; rerun one seed by putting it in `SEEDS`.

use super::*;

/// splitmix64: a tiny, well-mixed generator, deterministic per seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n` (`n > 0`).
    fn below(&mut self, n: u64) -> usize {
        usize::try_from(self.next() % n).expect("small")
    }
}

/// What the script did to each old line, and the new file it produced.
struct Case {
    old: Vec<String>,
    new: Vec<String>,
    /// For each old line (index 0 = line 1), whether the script kept it.
    kept: Vec<bool>,
    patch: String,
}

/// One run of changes: old lines deleted and new lines inserted at one place.
struct Run {
    /// 1-based first old line of the run (the line the run starts at, deleted or not).
    old_at: usize,
    deleted: Vec<String>,
    /// 1-based first new line of the run.
    new_at: usize,
    inserted: Vec<String>,
}

fn range(at: usize, len: usize) -> String {
    // git's numbering: an empty side names the line before it; a length of 1 is left out.
    let start = if len == 0 { at - 1 } else { at };
    if len == 1 {
        format!("{start}")
    } else {
        format!("{start},{len}")
    }
}

fn case(seed: u64) -> Case {
    let mut rng = Rng(seed);
    let old_len = rng.below(40);
    let old: Vec<String> = (1..=old_len).map(|i| format!("old {i}")).collect();
    let mut new = Vec::new();
    let mut kept = Vec::new();
    let mut runs: Vec<Run> = Vec::new();
    let mut fresh = 0;
    let mut open: Option<Run> = None;
    // At each gap before an old line (and once after the last) maybe insert; then keep or delete
    // the line. Consecutive deletions and insertions form one run, as git prints them.
    for i in 0..=old_len {
        if rng.below(5) == 0 {
            let run = open.get_or_insert(Run {
                old_at: i + 1,
                deleted: Vec::new(),
                new_at: new.len() + 1,
                inserted: Vec::new(),
            });
            for _ in 0..=rng.below(4) {
                fresh += 1;
                let line = format!("new {fresh}");
                run.inserted.push(line.clone());
                new.push(line);
            }
        }
        let Some(line) = old.get(i) else {
            break;
        };
        if rng.below(4) == 0 {
            let run = open.get_or_insert(Run {
                old_at: i + 1,
                deleted: Vec::new(),
                new_at: new.len() + 1,
                inserted: Vec::new(),
            });
            run.deleted.push(line.clone());
            kept.push(false);
        } else {
            runs.extend(open.take());
            new.push(line.clone());
            kept.push(true);
        }
    }
    runs.extend(open.take());
    let mut patch = String::new();
    if !runs.is_empty() {
        patch.push_str(
            "diff --git a/src/acme file.rs b/src/acme file.rs\n\
             index 1111111..2222222 100644\n\
             --- a/src/acme file.rs\t\n\
             +++ b/src/acme file.rs\t\n",
        );
        for run in &runs {
            patch.push_str(&format!(
                "@@ -{} +{} @@\n",
                range(run.old_at, run.deleted.len()),
                range(run.new_at, run.inserted.len())
            ));
            for line in &run.deleted {
                patch.push_str(&format!("-{line}\n"));
            }
            for line in &run.inserted {
                patch.push_str(&format!("+{line}\n"));
            }
        }
    }
    Case {
        old,
        new,
        kept,
        patch,
    }
}

const PATH: &str = "src/acme file.rs";

fn check(seed: u64) {
    let c = case(seed);
    let (names, counts): (&[u8], Vec<u8>) = if c.patch.is_empty() {
        (b"", Vec::new())
    } else {
        let added = c.new.iter().filter(|l| l.starts_with("new ")).count();
        let removed = c.kept.iter().filter(|k| !**k).count();
        (
            b"M\0src/acme file.rs\0",
            format!("{added}\t{removed}\tsrc/acme file.rs\0").into_bytes(),
        )
    };
    let raw: &[u8] = if c.patch.is_empty() {
        b""
    } else {
        b":100644 100644 1111111111111111111111111111111111111111 \
2222222222222222222222222222222222222222 M\0src/acme file.rs\0"
    };
    let m = DiffMap::from_git_text(&GitTexts {
        patch: c.patch.as_bytes(),
        name_status: names,
        numstat: &counts,
        raw,
    })
    .unwrap_or_else(|e| panic!("seed {seed}: {e}\n{}", c.patch));
    let mut mapped: Vec<Option<usize>> = Vec::new();
    for (i, line) in c.old.iter().enumerate() {
        let fate = m.map_line(PATH, i + 1);
        match fate {
            Ok(LineFate::Kept { ref path, line: to }) => {
                assert!(
                    c.kept[i],
                    "seed {seed}: deleted line {} reported kept",
                    i + 1
                );
                assert_eq!(path, PATH, "seed {seed}");
                assert_eq!(
                    c.new.get(to - 1),
                    Some(line),
                    "seed {seed}: old line {} mapped to {to}\n{}",
                    i + 1,
                    c.patch
                );
                mapped.push(Some(to));
            }
            Ok(LineFate::Deleted {
                ref path,
                replaced_by,
            }) => {
                assert!(
                    !c.kept[i],
                    "seed {seed}: kept line {} reported deleted",
                    i + 1
                );
                assert_eq!(path, PATH, "seed {seed}");
                assert!(
                    !c.new.contains(line),
                    "seed {seed}: deleted line is present"
                );
                for n in replaced_by.start..replaced_by.start + replaced_by.len {
                    assert!(
                        c.new[n - 1].starts_with("new "),
                        "seed {seed}: the replacement names a surviving line"
                    );
                }
                mapped.push(None);
            }
            other => panic!("seed {seed}: line {} gave {other:?}", i + 1),
        }
    }
    // A place reported unchanged is a window of kept lines that stayed contiguous.
    for radius in [0usize, 1, 3] {
        for line in 1..=c.old.len() {
            if m.place_changed(PATH, line, radius)
                .expect("a repository path")
            {
                continue;
            }
            let lo = line.saturating_sub(radius).max(1);
            let hi = (line + radius).min(c.old.len());
            for l in lo..=hi {
                assert!(
                    c.kept[l - 1],
                    "seed {seed}: line {l} deleted inside an unchanged place"
                );
                if l > lo {
                    assert_eq!(
                        mapped[l - 1],
                        mapped[l - 2].map(|m| m + 1),
                        "seed {seed}: an insertion inside an unchanged place at {line}"
                    );
                }
            }
        }
        // And a deleted line's place is always changed.
        for line in 1..=c.old.len() {
            if !c.kept[line - 1] {
                assert!(
                    m.place_changed(PATH, line, radius)
                        .expect("a repository path"),
                    "seed {seed}"
                );
            }
        }
    }
}

/// Seeds to always run (add a failing one here to replay it).
const SEEDS: &[u64] = &[0, 1, 2, 42];

#[test]
fn random_edit_scripts_keep_surviving_lines_and_report_deletions() {
    for &seed in SEEDS {
        check(seed);
    }
    let mut seeds = Rng(0x0427_0427);
    for _ in 0..3_000 {
        check(seeds.next());
    }
}
