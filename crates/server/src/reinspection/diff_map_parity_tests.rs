//! Parity of the gitoxide comparison (#896) with the system git one it replaced (#427, PR 886).
//!
//! The reference is exactly what the removed shell-out ran: `git diff` four times with the pinned
//! arguments below and the Rename limit setting as `diff.renameLimit`, its texts read by
//! [`DiffMap::from_git_text`], and the refusal when git wrote that it skipped rename detection.
//! Each test maps a repository both ways and requires the same answer: the same map, or the same
//! refusal. The system git runs only here, in tests, as the reference; the product never starts
//! it.
//!
//! - The #426 sample repository (`acme-shop`): every pair of its three commits, both ways, at a
//!   sweep of Rename limits that crosses the point where its renames stop being searched (a pure
//!   rename, a rename with edits, a removed file and added files).
//! - A repository with every kind of change the map reads (binary, mode-only, type change, CRLF,
//!   odd names), under repository settings chosen to change how git prints a diff.
//! - Seeded random repositories: random edit scripts over files that share lines (blank lines,
//!   braces, repeated statements, so where a change sits is ambiguous), renames at every
//!   similarity, files moved under a shared name, removed, added, made executable, binary, CRLF
//!   and without a final newline. A failure names its seed.

use std::path::Path;

use camerata_api_types::limits::{LimitKey, Limits, SavedLimits};

use super::*;
use crate::test_support::reinspection_fixture::{build_acme_shop, git, FixtureCommit};

/// The arguments the removed shell-out passed to every `git diff` (PR 886), before the four
/// output options.
const DIFF_ARGS: &[&str] = &[
    "-c",
    "core.quotePath=true",
    "-c",
    "diff.noprefix=false",
    "-c",
    "diff.mnemonicPrefix=false",
    "-c",
    "color.ui=never",
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--no-relative",
    "--ignore-submodules=none",
    "--submodule=short",
    "--inter-hunk-context=0",
    "-M",
];

/// What git writes when it gave up looking for renames.
const RENAMES_SKIPPED: &str = "rename detection was skipped";

pub(super) fn with_rename_limit(n: u64) -> Limits {
    let mut saved = SavedLimits::default();
    saved
        .run
        .insert(LimitKey::RenameLimit.id().to_string(), serde_json::json!(n));
    saved.resolve().expect("the rename limit resolves")
}

/// One `git diff` of the reference, as the removed shell-out ran it.
async fn reference_git_diff(
    dir: &Path,
    limits: &Limits,
    args: &[&str],
) -> Result<Vec<u8>, DiffMapError> {
    let mut cmd = crate::workspace::git_command(Some(dir), crate::workspace::GitEnv::Isolated);
    cmd.args([
        "-c".to_string(),
        format!("diff.renameLimit={}", limits.rename_limit()),
    ])
    .args(DIFF_ARGS)
    .args(args)
    .arg("--")
    .env_remove("GIT_DIFF_OPTS")
    .env_remove("GIT_EXTERNAL_DIFF")
    .env("LC_ALL", "C")
    .env("LANGUAGE", "C")
    .stdin(std::process::Stdio::null());
    let out = cmd.output().await.expect("the reference git starts");
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        let first = stderr.lines().next().unwrap_or("no reason given").trim();
        return Err(DiffMapError::Git {
            why: first.to_string(),
        });
    }
    if stderr.contains(RENAMES_SKIPPED) {
        return Err(DiffMapError::RenamesSkipped {
            limit: limits.rename_limit(),
        });
    }
    Ok(out.stdout)
}

/// The map the removed shell-out made for `from` and `to`.
pub(super) async fn reference_map(
    dir: &Path,
    from: &str,
    to: &str,
    limits: &Limits,
) -> Result<DiffMap, DiffMapError> {
    let patch = reference_git_diff(dir, limits, &["--unified=0", from, to]).await?;
    let names = reference_git_diff(dir, limits, &["--name-status", "-z", from, to]).await?;
    let counts = reference_git_diff(dir, limits, &["--numstat", "-z", from, to]).await?;
    let raw = reference_git_diff(dir, limits, &["--raw", "-z", "--no-abbrev", from, to]).await?;
    DiffMap::from_git_text(&GitTexts {
        patch: &patch,
        name_status: &names,
        numstat: &counts,
        raw: &raw,
    })
}

/// Map `from` to `to` both ways at `limits` and require the same answer. Returns it.
pub(super) async fn same_both_ways(
    dir: &Path,
    from: &str,
    to: &str,
    limits: &Limits,
    case: &str,
) -> Result<DiffMap, DiffMapError> {
    let want = reference_map(dir, from, to, limits).await;
    let got = diff_map_between(dir, from, to, limits).await;
    assert_eq!(
        got,
        want,
        "{case}: the gitoxide map (left) differs from the git map (right) at Rename limit {}",
        limits.rename_limit()
    );
    got
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_sample_repository_maps_the_same_at_every_rename_limit() {
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let shop = build_acme_shop();
    let mut refused = 0;
    let mut followed = 0;
    for from in FixtureCommit::ALL {
        for to in FixtureCommit::ALL {
            for limit in [1, 2, 3, 4, 5, 6, 8, 1_000, 32_767] {
                let limits = with_rename_limit(limit);
                let case = format!("acme-shop {from:?} to {to:?}");
                let answer = same_both_ways(
                    shop.repo(),
                    shop.commits.id(from),
                    shop.commits.id(to),
                    &limits,
                    &case,
                )
                .await;
                match answer {
                    Err(DiffMapError::RenamesSkipped { .. }) => refused += 1,
                    Ok(m)
                        if m.path_fate("src/payments/refund.ts")
                            == Ok(PathFate::RenamedTo("src/billing/refund.ts".into())) =>
                    {
                        followed += 1
                    }
                    _ => {}
                }
            }
        }
    }
    // The sweep crosses the limit: some comparisons refuse, and others follow the edited rename.
    assert!(refused > 0, "no Rename limit in the sweep refused");
    assert!(followed > 0, "no comparison followed the edited rename");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn every_kind_of_change_maps_the_same_under_hostile_repository_settings() {
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    let (from, to) = super::git_tests::every_kind_of_change(&dir);
    for limit in [1, 1_000] {
        let limits = with_rename_limit(limit);
        let forward = same_both_ways(&dir, &from, &to, &limits, "every kind of change").await;
        let reversed =
            same_both_ways(&dir, &to, &from, &limits, "every kind of change, reversed").await;
        // At the default limit both ways make a map; at 1 the edited rename is not searched.
        if limit == 1_000 {
            forward.expect("the commits compare");
            reversed.expect("the commits compare");
        } else {
            assert_eq!(forward, Err(DiffMapError::RenamesSkipped { limit }));
        }
    }
}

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

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// Lines code shares a lot, so a change among them can sit in more than one place.
const COMMON: &[&str] = &[
    "",
    "}",
    "{",
    "    }",
    "    return acme;",
    "    let total = 0;",
    "fn acme() {",
    "        if done {",
    "        }",
    "// acme",
    "\tindented",
    "    ",
];

/// A random line: common most of the time, otherwise unique to `tag`.
fn line(rng: &mut Rng, tag: &str) -> String {
    if rng.chance(60) {
        COMMON[rng.below(COMMON.len())].to_string()
    } else {
        format!(
            "let {tag}_{} = acme({});",
            rng.below(1_000_000),
            rng.below(50)
        )
    }
}

/// A random file of `n` lines.
fn random_lines(rng: &mut Rng, n: usize, tag: &str) -> Vec<String> {
    (0..n).map(|_| line(rng, tag)).collect()
}

/// A random edit script over `lines`: each line is kept, deleted, replaced or followed by new
/// lines; `percent` is the chance a line is touched at all.
fn edited(rng: &mut Rng, lines: &[String], percent: usize, tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    if rng.chance(percent / 2) {
        out.push(line(rng, tag));
    }
    for l in lines {
        if !rng.chance(percent) {
            out.push(l.clone());
            continue;
        }
        match rng.below(3) {
            0 => {}
            1 => out.push(line(rng, tag)),
            _ => {
                out.push(l.clone());
                for _ in 0..=rng.below(3) {
                    out.push(line(rng, tag));
                }
            }
        }
    }
    out
}

/// The bytes of `lines` with `eol` after each, the last one without it when `no_final` is set.
fn bytes(lines: &[String], eol: &str, no_final: bool) -> Vec<u8> {
    let mut text = lines.join(eol);
    if !lines.is_empty() && !no_final {
        text.push_str(eol);
    }
    text.into_bytes()
}

pub(super) fn write(dir: &Path, rel: &str, content: &[u8]) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
    std::fs::write(path, content).expect("write");
}

#[cfg(unix)]
pub(super) fn make_executable(dir: &Path, rel: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir.join(rel), std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

#[cfg(not(unix))]
pub(super) fn make_executable(_dir: &Path, _rel: &str) {}

/// Commit the working tree (every file, removals included) and return the commit id.
pub(super) fn commit_all(dir: &Path, message: &str) -> String {
    git(dir, None, &["add", "-A"]);
    git(dir, None, &["commit", "-q", "--allow-empty", "-m", message]);
    git(dir, None, &["rev-parse", "HEAD"])
}

/// A random repository of two commits for `seed`. Returns the two commit ids, oldest first.
pub(super) fn random_repository(dir: &Path, seed: u64) -> (String, String) {
    let mut rng = Rng(seed);
    std::fs::create_dir_all(dir).expect("a folder");
    git(dir, None, &["init", "-q", "-b", "main"]);
    let files = 24 + rng.below(16);
    let mut first = Vec::new();
    for i in 0..files {
        // Some files share a name in different folders, so a move keeps or loses a unique name.
        let name = if rng.chance(25) {
            "mod.rs".to_string()
        } else {
            format!("f{i}.rs")
        };
        let path = format!("src/m{}/{name}", i % 7);
        if first.iter().any(|(p, _)| p == &path) {
            continue;
        }
        let n = 1 + rng.below(60);
        let lines = random_lines(&mut rng, n, &format!("s{seed}f{i}"));
        first.push((path, lines));
    }
    for (path, lines) in &first {
        write(dir, path, &bytes(lines, "\n", false));
    }
    write(dir, "assets/logo.bin", b"\x00\x01acme logo\n");
    let from = commit_all(dir, "one");

    for (i, (path, lines)) in first.iter().enumerate() {
        let tag = format!("s{seed}e{i}");
        match rng.below(20) {
            // Edited in place, lightly or heavily.
            0..=6 => {
                let percent = if rng.chance(50) { 10 } else { 40 };
                write(
                    dir,
                    path,
                    &bytes(&edited(&mut rng, lines, percent, &tag), "\n", false),
                );
            }
            // Left alone.
            7..=9 => {}
            // Moved: to a new folder under the same name, or to a new name; edited to any degree,
            // so some moves are below git's 50% similarity.
            10..=13 => {
                std::fs::remove_file(dir.join(path)).expect("remove");
                let file = path.rsplit('/').next().expect("a name");
                let to = if rng.chance(50) {
                    format!("moved/m{i}/{file}")
                } else {
                    format!("moved/r{i}.rs")
                };
                let percent = [0, 5, 20, 40, 60, 90][rng.below(6)];
                write(
                    dir,
                    &to,
                    &bytes(&edited(&mut rng, lines, percent, &tag), "\n", false),
                );
            }
            // Removed.
            14 | 15 => std::fs::remove_file(dir.join(path)).expect("remove"),
            // Made executable, sometimes edited too.
            16 => {
                if rng.chance(50) {
                    write(
                        dir,
                        path,
                        &bytes(&edited(&mut rng, lines, 20, &tag), "\n", false),
                    );
                }
                make_executable(dir, path);
            }
            // CRLF line ends on some lines, or the final newline dropped.
            17 => {
                let eol = if rng.chance(50) { "\r\n" } else { "\n" };
                write(dir, path, &bytes(lines, eol, eol == "\n"));
            }
            // Turned binary.
            18 => {
                let mut content = bytes(lines, "\n", false);
                content.insert(0, 0);
                write(dir, path, &content);
            }
            // Emptied.
            _ => write(dir, path, b""),
        }
    }
    for k in 0..rng.below(6) {
        let n = rng.below(30);
        let lines = random_lines(&mut rng, n, &format!("s{seed}n{k}"));
        write(
            dir,
            &format!("src/new/n{k}.rs"),
            &bytes(&lines, "\n", false),
        );
    }
    write(dir, "assets/logo.bin", b"\x00\x02acme logo\n");
    let to = commit_all(dir, "two");
    (from, to)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn random_repositories_map_the_same_both_ways() {
    let (_home, _guards) = crate::test_git::isolated_git_config();
    for seed in 1..=24u64 {
        let tmp = tempfile::TempDir::new().expect("a folder");
        let dir = tmp.path().join("acme-app");
        let (from, to) = random_repository(&dir, seed);
        for limit in [2, 6, 1_000] {
            let limits = with_rename_limit(limit);
            for (a, b, case) in [
                (&from, &to, format!("seed {seed}")),
                (&to, &from, format!("seed {seed}, reversed")),
            ] {
                let answer = same_both_ways(&dir, a, b, &limits, &case).await;
                // At the default limit every rename is searched: both ways must make a map.
                if limit == 1_000 {
                    answer.unwrap_or_else(|why| panic!("{case}: {why}"));
                }
            }
        }
    }
}
