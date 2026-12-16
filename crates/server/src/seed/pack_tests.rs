//! The Agent Pack's seed (#773): the made-up client project the pack's click-through tests open,
//! its sample repository as a real git clone, one sealed inspection that the reviewer released,
//! and the same bytes every time it is seeded.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use super::pack::{PROJECT_NAME, SAMPLE_FILES, SAMPLE_REPO};
use super::{seed_review, SeedOptions, Seeded, Variant};
use crate::AppState;

fn fixture_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/review-demo")
}

async fn seed_pack() -> (tempfile::TempDir, Seeded) {
    let dir = tempfile::tempdir().expect("temp dir");
    let seeded = seed_review(
        &fixture_dir(),
        dir.path(),
        &SeedOptions {
            variant: Variant::Pack,
            force: false,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("the pack seed must succeed: {e}"));
    (dir, seeded)
}

/// `git <args>` in `dir`, its trimmed output.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Every file under `root` (not `.git`), relative path to bytes.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, at: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(at).expect("a folder").flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).expect("under the root");
                out.insert(
                    rel.to_string_lossy().replace('\\', "/"),
                    std::fs::read(&path).expect("readable"),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[tokio::test]
async fn the_pack_seed_writes_the_client_project_with_one_released_inspection_of_the_sample() {
    let (dir, seeded) = seed_pack().await;
    let state = AppState::from_data_dir(&seeded.store_dir);
    let project = state
        .projects()
        .get(&seeded.project_id)
        .expect("the project is saved");
    assert_eq!(project.name, PROJECT_NAME);
    assert_eq!(project.repos, vec![SAMPLE_REPO.to_string()]);
    assert!(
        project.client_engagement,
        "the pack is delivered to a client: the project is a client engagement"
    );

    // One inspection, sealed (its review tree is stored with it) and released: nothing is held.
    assert_eq!(seeded.run_ids.len(), 1, "{:?}", seeded.run_ids);
    let latest = state
        .inspections()
        .latest(&seeded.project_id)
        .expect("the inspection is saved");
    assert!(latest.report.tree.is_some(), "the inspection is sealed");
    assert_eq!(seeded.shell.counts.held, 0, "{:?}", seeded.shell.counts);

    // It read the sample at the commit the clone holds; the clone is the repo's checkout.
    assert!(
        seeded.clone_dir.starts_with(dir.path()),
        "the clone is under the data folder: {}",
        seeded.clone_dir.display()
    );
    assert!(
        seeded.clone_dir.ends_with("clones/acme-agent-pack-sample"),
        "{}",
        seeded.clone_dir.display()
    );
    let head = git(&seeded.clone_dir, &["rev-parse", "HEAD"]);
    assert_eq!(latest.sha_for(SAMPLE_REPO), Some(head.as_str()));
    assert_eq!(
        state.settings.repo_path(SAMPLE_REPO),
        Some(seeded.clone_dir.to_string_lossy().into_owned())
    );
}

#[tokio::test]
async fn the_sample_clone_holds_the_files_a_coding_tool_reads_committed_and_clean() {
    let (_dir, seeded) = seed_pack().await;
    let clone = &seeded.clone_dir;
    let files = tree(clone);
    for (path, text) in SAMPLE_FILES {
        assert_eq!(
            files.get(*path).map(Vec::as_slice),
            Some(text.as_bytes()),
            "{path} is in the sample as written"
        );
    }
    // The settings file a coding tool reads is JSON with one allow entry of the client's own.
    let settings: serde_json::Value = serde_json::from_slice(&files[".claude/settings.json"])
        .expect("the sample's settings file is JSON");
    let allow = settings["permissions"]["allow"]
        .as_array()
        .expect("an allow list");
    assert_eq!(allow.len(), 1, "{settings}");

    // Everything is committed: the clone is clean, on main, with the sample's origin.
    assert_eq!(git(clone, &["status", "--porcelain"]), "");
    assert_eq!(git(clone, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    assert_eq!(
        git(clone, &["remote", "get-url", "origin"]),
        format!("https://github.com/{SAMPLE_REPO}.git")
    );
}

/// The made-up names only: nothing in the sample looks like a key, a token or a real address.
#[test]
fn the_sample_holds_no_value_shaped_like_a_secret() {
    for (path, text) in SAMPLE_FILES {
        for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
            let long_run = word.len() >= 20 && word.chars().any(|c| c.is_ascii_digit());
            let key_prefix = ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-", "AKIA"]
                .iter()
                .any(|p| word.starts_with(p));
            assert!(
                !long_run && !key_prefix,
                "{path} holds {word:?}, which is shaped like a secret"
            );
        }
        for token in text.split_whitespace() {
            let email = token
                .split_once('@')
                .is_some_and(|(name, host)| !name.is_empty() && host.contains('.'));
            assert!(!email, "{path} holds an address: {token}");
        }
    }
}

/// Every RFC 3339 time in `text` that falls inside `window`, set aside as `<written at>`: the
/// moment the server stamped a write whose route takes no time (a merge, an Engine Check verdict,
/// a decision the fixture gives no time). Every time the fixture authored stays as it is.
fn set_aside_write_times(
    text: &str,
    window: (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>),
) -> String {
    let stamp =
        regex::Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})")
            .expect("a pattern");
    stamp
        .replace_all(text, |c: &regex::Captures<'_>| {
            let written = chrono::DateTime::parse_from_rfc3339(&c[0])
                .map(|t| t.with_timezone(&chrono::Utc))
                .is_ok_and(|t| t >= window.0 && t <= window.1);
            if written {
                "<written at>".to_string()
            } else {
                c[0].to_string()
            }
        })
        .into_owned()
}

/// Two seeds into two folders write the same project: the same ids, the same sample commit, the
/// same clone and the same stores, once the folder each was written into and the moments the
/// server stamped its own writes are set aside.
#[tokio::test]
async fn two_pack_seeds_are_identical() {
    let start = chrono::Utc::now() - chrono::Duration::seconds(1);
    let (dir_a, a) = seed_pack().await;
    let (dir_b, b) = seed_pack().await;
    let window = (start, chrono::Utc::now() + chrono::Duration::seconds(1));
    assert_eq!(a.project_id, b.project_id);
    assert_eq!(a.run_ids, b.run_ids);
    assert_eq!(
        serde_json::to_value(&a.shell).expect("json"),
        serde_json::to_value(&b.shell).expect("json")
    );
    assert_eq!(
        git(&a.clone_dir, &["rev-parse", "HEAD"]),
        git(&b.clone_dir, &["rev-parse", "HEAD"]),
        "the sample commit is the same commit"
    );
    assert_eq!(tree(&a.clone_dir), tree(&b.clone_dir));

    let stores = |dir: &Path, seeded: &Seeded| -> BTreeMap<String, String> {
        let folder = dir.to_string_lossy().into_owned();
        tree(&seeded.store_dir)
            .into_iter()
            .map(|(path, bytes)| {
                let text = String::from_utf8_lossy(&bytes).replace(&folder, "<data dir>");
                (path, set_aside_write_times(&text, window))
            })
            .collect()
    };
    let (sa, sb) = (stores(dir_a.path(), &a), stores(dir_b.path(), &b));
    assert_eq!(
        sa.keys().collect::<Vec<_>>(),
        sb.keys().collect::<Vec<_>>(),
        "the same store files"
    );
    for (path, text) in &sa {
        assert_eq!(Some(text), sb.get(path), "{path} differs between two seeds");
    }
}

/// The set-aside is narrow: a time the fixture authored is kept, only one stamped now goes.
#[test]
fn only_a_time_stamped_while_seeding_is_set_aside() {
    let now = chrono::Utc::now();
    let window = (
        now - chrono::Duration::seconds(5),
        now + chrono::Duration::seconds(5),
    );
    let written = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let text = format!("{{\"a\":\"2026-11-03T09:00:00Z\",\"b\":\"{written}\"}}");
    assert_eq!(
        set_aside_write_times(&text, window),
        "{\"a\":\"2026-11-03T09:00:00Z\",\"b\":\"<written at>\"}"
    );
}
