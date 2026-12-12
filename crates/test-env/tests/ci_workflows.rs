//! The CI workflows are a guarded area (#1035). Every file under `.github/workflows/` is read
//! here and refused when it:
//!
//! 1. uses an action by tag or branch instead of a full 40-character commit SHA with the
//!    version as a trailing comment (a tag can be moved, a SHA cannot);
//! 2. grants more than `permissions: contents: read` at the top, or anything `write`;
//! 3. reads a secret (`secrets.`) or runs on `pull_request_target`, which runs a fork's code
//!    with the base repository's token.
//!
//! The macOS UI checks workflow (`ui-macos.yml`) is also held to the issue's Done items: it runs
//! on every pull request into `main` and `feat/audit-report-export`, on an arm64 macOS runner,
//! runs `scripts/visual-check.sh` and `scripts/clickthrough.sh` unchanged, uploads
//! `target/visual-diff/` when the visual check fails, and installs the one pinned Chrome for
//! Testing build whose major version is the one `baselines/CHROME_VERSION` records. That last
//! check runs on Linux too, so a re-approval on a new Chrome that forgets the CI pin goes red
//! in the ordinary test jobs, before any macOS runner starts.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn workflows() -> Vec<(String, String)> {
    let dir = workspace_root().join(".github/workflows");
    let mut out: Vec<(String, String)> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| matches!(p.extension().and_then(|x| x.to_str()), Some("yml" | "yaml")))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    out.sort();
    out
}

fn ui_macos() -> String {
    fs::read_to_string(workspace_root().join(".github/workflows/ui-macos.yml")).unwrap_or_else(
        |e| panic!(".github/workflows/ui-macos.yml (the macOS UI checks, #1035) is missing: {e}"),
    )
}

/// The YAML lines with any `#` comment removed (a `#` inside a quoted value is kept).
fn code_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().map(|(i, line)| {
        let mut quote = None;
        let mut end = line.len();
        for (at, c) in line.char_indices() {
            match (quote, c) {
                (None, '\'' | '"') => quote = Some(c),
                (Some(q), c) if c == q => quote = None,
                (None, '#') if at == 0 || line[..at].ends_with(' ') => {
                    end = at;
                    break;
                }
                _ => {}
            }
        }
        (i + 1, &line[..end])
    })
}

/// The refusal, if any, for one `uses:` line: `owner/repo[/path]@<40 hex> # <version>`.
fn pin_problem(line: &str) -> Option<String> {
    let after = line.split("uses:").nth(1)?.trim();
    let (action, comment) = match after.split_once(" #") {
        Some((a, c)) => (a.trim(), c.trim()),
        None => (after, ""),
    };
    if action.starts_with("./") {
        return None;
    }
    let Some((_, reference)) = action.split_once('@') else {
        return Some(format!("{action} names no version"));
    };
    let is_sha = reference.len() == 40 && reference.chars().all(|c| c.is_ascii_hexdigit());
    if !is_sha {
        return Some(format!(
            "{action} is pinned to {reference:?}, not a full commit SHA"
        ));
    }
    if comment.is_empty() {
        return Some(format!(
            "{action} has no trailing comment naming the version its SHA is"
        ));
    }
    None
}

#[test]
fn every_action_in_every_workflow_is_pinned_by_full_commit_sha_with_its_version() {
    let mut problems = Vec::new();
    for (file, text) in workflows() {
        for (n, line) in text.lines().enumerate() {
            if line.trim_start().starts_with('#') || !line.contains("uses:") {
                continue;
            }
            if let Some(p) = pin_problem(line) {
                problems.push(format!("{file}:{}: {p}", n + 1));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "unpinned actions:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_pin_check_refuses_a_tag_a_short_sha_and_a_sha_with_no_version() {
    let sha = "11d5960a326750d5838078e36cf38b85af677262";
    assert_eq!(
        pin_problem(&format!("- uses: actions/checkout@{sha} # v4.4.0")),
        None
    );
    assert!(pin_problem("- uses: actions/checkout@v4").is_some());
    assert!(pin_problem("- uses: actions/checkout@11d5960 # v4.4.0").is_some());
    assert!(pin_problem(&format!("- uses: actions/checkout@{sha}")).is_some());
    assert!(pin_problem("- uses: actions/checkout").is_some());
}

#[test]
fn every_workflow_reads_the_repository_only_and_never_a_secret() {
    let mut problems = Vec::new();
    for (file, text) in workflows() {
        let code: Vec<(usize, &str)> = code_lines(&text).collect();
        let top = code
            .iter()
            .position(|(_, l)| *l == "permissions:")
            .map(|i| code[i + 1].1.trim());
        if top != Some("contents: read") {
            problems.push(format!(
                "{file}: the top level must be `permissions:` then `contents: read`, found {top:?}"
            ));
        }
        for (n, line) in &code {
            if line.contains("write") && (line.contains(": write") || line.contains("write-all")) {
                problems.push(format!("{file}:{n}: grants write: {}", line.trim()));
            }
            if line.contains("secrets.") {
                problems.push(format!("{file}:{n}: reads a secret: {}", line.trim()));
            }
            if line.contains("pull_request_target") {
                problems.push(format!(
                    "{file}:{n}: runs on pull_request_target, which runs a fork's code with this \
                     repository's token"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_macos_ui_checks_run_on_every_pull_request_into_main_and_the_integration_branch() {
    let text = ui_macos();
    let code: Vec<&str> = code_lines(&text).map(|(_, l)| l).collect();
    let at = code
        .iter()
        .position(|l| l.trim() == "pull_request:")
        .expect("ui-macos.yml has no `pull_request:` trigger");
    let branches = code[at + 1].trim();
    for wanted in ["main", "feat/audit-report-export"] {
        assert!(
            branches.starts_with("branches:")
                && branches.split(['[', ',', ']']).any(|b| b.trim() == wanted),
            "the pull_request trigger must list {wanted}, found {branches:?}"
        );
    }
    assert!(
        !code
            .iter()
            .any(|l| l.contains("paths:") || l.contains("paths-ignore:")),
        "the macOS UI checks run on every pull request; a path filter would let one pass unchecked"
    );
}

#[test]
fn the_macos_ui_checks_run_both_scripts_on_an_arm64_macos_runner_and_keep_the_diffs() {
    let text = ui_macos();
    let code: String = code_lines(&text)
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n");
    let runners: Vec<&str> = code
        .lines()
        .filter_map(|l| l.trim().strip_prefix("runs-on:"))
        .map(str::trim)
        .collect();
    assert!(!runners.is_empty(), "ui-macos.yml names no runner");
    for r in &runners {
        // The standard arm64 macOS labels (the runner-images README): macos-26, macos-15. A
        // `-latest` label would move to a new macOS under the baselines without a review, and the
        // `-large` and `-intel` labels are x64.
        assert!(
            matches!(*r, "macos-26" | "macos-15"),
            "runner {r:?} is not a pinned arm64 macOS label (macos-26 or macos-15)"
        );
    }
    for script in ["./scripts/visual-check.sh", "./scripts/clickthrough.sh"] {
        assert!(code.contains(script), "ui-macos.yml does not run {script}");
    }
    assert!(
        code.contains("./scripts/ci-install-chrome.sh"),
        "ui-macos.yml does not install the pinned Chrome for Testing"
    );
    let upload = code
        .find("path: target/visual-diff")
        .expect("ui-macos.yml does not upload target/visual-diff");
    let step_start = code[..upload].rfind("- name:").unwrap();
    assert!(
        code[step_start..upload].contains("if: failure()"),
        "the target/visual-diff upload must run when the visual check fails"
    );
}

/// `(version, sha256)` pinned in `scripts/ci-install-chrome.sh`.
fn chrome_pin() -> (String, String) {
    let script = fs::read_to_string(workspace_root().join("scripts/ci-install-chrome.sh"))
        .expect("scripts/ci-install-chrome.sh is missing");
    let value = |name: &str| {
        script
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name}=\"")))
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or_else(|| panic!("scripts/ci-install-chrome.sh sets no {name}"))
            .to_string()
    };
    (value("CHROME_VERSION"), value("CHROME_SHA256"))
}

#[test]
fn the_ci_chrome_is_the_major_version_and_platform_the_baselines_were_approved_with() {
    let recorded = fs::read_to_string(
        workspace_root().join("crates/ui/tests/visual/baselines/CHROME_VERSION"),
    )
    .unwrap();
    let mut lines = recorded.lines();
    let (rec_version, rec_platform) = (lines.next().unwrap().trim(), lines.next().unwrap().trim());
    let (version, sha) = chrome_pin();
    let major = |v: &str| v.split('.').next().unwrap().to_string();
    assert_eq!(
        major(&version),
        major(rec_version),
        "baselines/CHROME_VERSION records Chrome {rec_version}, but scripts/ci-install-chrome.sh \
         pins Chrome for Testing {version}: pin a {} build (version and its mac-arm64 SHA-256) in \
         the same change that re-approved the baselines",
        major(rec_version)
    );
    assert_eq!(
        rec_platform, "macos-aarch64",
        "the baselines were approved on {rec_platform}; the CI runner is macOS arm64"
    );
    assert!(
        sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit()),
        "CHROME_SHA256 {sha:?} is not a SHA-256"
    );
}

#[test]
fn the_click_through_runner_installs_the_pinned_typst_the_exports_render_with() {
    let text = ui_macos();
    let code: String = code_lines(&text)
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n");
    let job = code
        .find("clickthrough:")
        .expect("ui-macos.yml has no clickthrough job");
    let typst = code[job..]
        .find("./scripts/ci-install-typst.sh")
        .expect("the click-through job does not install the pinned typst");
    let suite = code[job..].find("./scripts/clickthrough.sh").unwrap();
    assert!(
        typst < suite,
        "typst must be installed before the click-through suite runs"
    );
}

/// The value of the top-level `NAME="value"` line of a shell script (one at the start of a line,
/// as `scripts/ci-clean-container-inspection.sh` reads them with `grep -E '^TYPST_...='`).
fn top_level_value(script: &str, name: &str) -> Option<String> {
    script
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{name}=\"")))
        .and_then(|v| v.strip_suffix('"'))
        .map(str::to_string)
}

#[test]
fn the_ci_typst_checksums_are_the_products_own_pins() {
    let root = workspace_root();
    let script = fs::read_to_string(root.join("scripts/ci-install-typst.sh")).unwrap();
    let pins = fs::read_to_string(root.join("crates/server/src/pinned_tools/pins.rs")).unwrap();
    for (archive_var, sha_var) in [
        ("TYPST_ARCHIVE", "TYPST_SHA256"),
        ("TYPST_MAC_ARCHIVE", "TYPST_MAC_SHA256"),
    ] {
        let archive = top_level_value(&script, archive_var)
            .unwrap_or_else(|| panic!("scripts/ci-install-typst.sh sets no {archive_var}"));
        let in_script = top_level_value(&script, sha_var)
            .unwrap_or_else(|| panic!("scripts/ci-install-typst.sh sets no {sha_var}"));
        let in_pins = pins
            .split(&format!("{archive}\""))
            .nth(1)
            .and_then(|rest| rest.split("sha256: \"").nth(1))
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_else(|| panic!("pins.rs has no pin for {archive}"));
        assert_eq!(
            in_script, in_pins,
            "scripts/ci-install-typst.sh and the product's pin disagree on {archive}"
        );
    }
}

/// `scripts/ci-clean-container-inspection.sh` reads the Linux typst release (version, file name
/// and checksum) from the top-level lines of `scripts/ci-install-typst.sh` by name. Moving them
/// under a condition broke that job once (#1035): it stopped on an unbound variable.
#[test]
fn the_clean_container_job_still_finds_the_linux_typst_pin_by_name() {
    let root = workspace_root();
    let reader = fs::read_to_string(root.join("scripts/ci-clean-container-inspection.sh")).unwrap();
    assert!(
        reader.contains("grep -E '^TYPST_(VERSION|ARCHIVE|SHA256)=' scripts/ci-install-typst.sh"),
        "scripts/ci-clean-container-inspection.sh no longer reads the pin this way: update this test"
    );
    let script = fs::read_to_string(root.join("scripts/ci-install-typst.sh")).unwrap();
    for name in ["TYPST_VERSION", "TYPST_ARCHIVE", "TYPST_SHA256"] {
        let count = script
            .lines()
            .filter(|l| l.starts_with(&format!("{name}=")))
            .count();
        assert_eq!(
            count, 1,
            "scripts/ci-install-typst.sh has {count} top-level {name}= lines; the clean container \
             job reads exactly one"
        );
    }
    assert_eq!(
        top_level_value(&script, "TYPST_ARCHIVE").as_deref(),
        Some("typst-x86_64-unknown-linux-musl.tar.xz"),
        "the top-level TYPST_ARCHIVE is the Linux x64 release the clean container runs"
    );
}
