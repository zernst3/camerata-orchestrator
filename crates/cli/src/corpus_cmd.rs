//! `camerata corpus` - the operator surface for the corpus staleness watermark.
//!
//! Design: `docs/design/2026-10-20_corpus-staleness-check.md`. Two actions:
//!
//! - `corpus check` runs the staleness nag: which domains are overdue for a sweep, and which
//!   have never been confirmed at all. Non-fatal, read-only. Under it, the framework due soon
//!   report (#921): every `[[frameworks]]` mapping and `FRAMEWORKS.toml` entry past its window or
//!   due for reconfirmation within the warning lead, so a person confirms it again before the
//!   stale mapping gate fails the build.
//! - `corpus confirm <domain> <date>` advances ONE domain's watermark after a human has
//!   reviewed that domain's sweep. This is the ONLY thing that advances a watermark; running a
//!   sweep never does. It writes `crates/rules/CORPUS_FRESHNESS.toml`; the operator commits it.
//! - `corpus lock` regenerates `crates/rules/CORPUS_LOCK.toml` (each rule's `version` and
//!   content hash). It REFUSES, writing nothing, when a rule's content changed without a
//!   `version` bump, so the command cannot launder a missed bump into the lock.

use std::path::Path;

use anyhow::{bail, Context, Result};
use camerata_rules::{
    confirm_domain, corpus_freshness_path, corpus_lock_path, corpus_path, format_framework_due,
    format_staleness_nag, framework_due_report, frameworks_registry_path, load_corpus,
    load_corpus_lenient, CorpusFreshness, CorpusLock, FrameworkDueReport, FrameworkRegistry,
    RuleSet, DEFAULT_CORPUS_PATH,
};
use chrono::Datelike;

/// The live corpus (loaded leniently) and how many of its files failed to load (each named in a
/// warning on stderr).
async fn load_live_corpus() -> (RuleSet, usize) {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    if !errors.is_empty() {
        eprintln!(
            "warning: {} corpus file(s) failed to load: {errors:?}",
            errors.len()
        );
    }
    (corpus, errors.len())
}

/// The distinct top-level domains the live corpus contains, sorted.
async fn corpus_domains() -> Vec<String> {
    load_live_corpus().await.0.top_level_domains()
}

/// What `corpus check` prints for `freshness` (`None` when the watermark file is absent) as of
/// `today` over a corpus containing `domains`: up to three labelled groups (OVERDUE, DUE SOON
/// with days remaining, NEVER CONFIRMED), or a clean-bill line. Pure, so the output is tested
/// without a clock or a filesystem.
fn render_corpus_check(
    freshness: Option<&CorpusFreshness>,
    today: (i64, u32, u32),
    domains: &[String],
) -> String {
    let Some(freshness) = freshness else {
        return format!(
            "No CORPUS_FRESHNESS.toml found. Every domain is unconfirmed:\n  {}",
            domains.join(", ")
        );
    };
    match format_staleness_nag(&freshness.report(today, domains)) {
        Some(msg) => msg,
        None => "Corpus is fresh: every domain confirmed, none due within its warning window."
            .to_string(),
    }
}

/// The framework section of `corpus check` (#921): the due soon report's groups, then either
/// one line saying nothing is due or, when `unloaded_files` rule files did not load, one line
/// saying the report is incomplete. It never says nothing is due about a corpus it could not
/// read in full. Pure, so the output is tested without a clock or a filesystem.
fn render_framework_due(report: &FrameworkDueReport, unloaded_files: usize) -> String {
    let mut parts: Vec<String> = format_framework_due(report).into_iter().collect();
    if unloaded_files > 0 {
        parts.push(format!(
            "Framework report incomplete: {unloaded_files} rule file(s) did not load, so their \
             framework mappings are not in it."
        ));
    } else if report.is_empty() {
        parts.push(format!(
            "Framework mappings and registry: nothing due for reconfirmation within {} days.",
            report.lead_days
        ));
    }
    parts.join("\n")
}

/// `corpus check`: print the staleness nag (overdue, due soon, never confirmed), or a clean-bill
/// line, then the framework due soon report. Read-only and never blocks anything; it exits with
/// an error only when the framework registry or the watermark file cannot be read, after
/// printing what it could.
pub async fn run_corpus_check() -> Result<()> {
    let (corpus, unloaded_files) = load_live_corpus().await;
    let domains = corpus.top_level_domains();

    let freshness =
        CorpusFreshness::load(&corpus_freshness_path()).context("parsing CORPUS_FRESHNESS.toml")?;
    if let Some(f) = &freshness {
        let unparseable = f.unparseable();
        if !unparseable.is_empty() {
            eprintln!(
                "warning: CORPUS_FRESHNESS.toml has unparseable dates for: {}",
                unparseable.join(", ")
            );
        }
    }

    let today = chrono::Utc::now().date_naive();
    let today = (today.year() as i64, today.month(), today.day());
    println!(
        "{}",
        render_corpus_check(freshness.as_ref(), today, &domains)
    );

    // With no watermark file the windows are the defaults (90 days, a 14 day lead), the same
    // ones the file's own defaults give.
    let windows = match freshness {
        Some(f) => f,
        None => CorpusFreshness::parse("").context("the default freshness windows")?,
    };
    let registry = FrameworkRegistry::load(&frameworks_registry_path()).with_context(|| {
        "the framework due soon report did not run: the framework registry did not load"
    })?;
    let report = framework_due_report(&corpus, &registry, &windows, today);
    println!();
    println!("{}", render_framework_due(&report, unloaded_files));
    Ok(())
}

/// `corpus confirm <domain> <date>`: advance one domain's watermark to `date` (YYYY-MM-DD).
pub async fn run_corpus_confirm(domain: String, date: String) -> Result<()> {
    // Validate the date shape here so a typo never lands in the file.
    if !is_ymd(&date) {
        bail!("date must be YYYY-MM-DD (got {date:?})");
    }
    // Validate the domain is one the corpus actually contains, so a typo cannot create a
    // watermark for a pack that does not exist.
    let domains = corpus_domains().await;
    if !domains.contains(&domain) {
        bail!(
            "'{domain}' is not a corpus domain. Known domains:\n  {}",
            domains.join(", ")
        );
    }

    confirm_domain(&corpus_freshness_path(), &domain, &date)
        .with_context(|| format!("advancing the '{domain}' watermark"))?;

    println!("Confirmed '{domain}' as reviewed current on {date}.");
    println!("Commit crates/rules/CORPUS_FRESHNESS.toml to record the confirmation.");
    Ok(())
}

/// What a `corpus lock` run changed, for the summary line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LockSummary {
    /// Rules newly entered in the lock.
    pub added: usize,
    /// Rules whose `version` moved up since the lock was last written.
    pub bumped: usize,
    /// Lock entries dropped because the rule no longer exists.
    pub removed: usize,
    /// Rules whose version matches the previous lock.
    pub unchanged: usize,
    /// Whether the file on disk was rewritten (false when it was already current).
    pub wrote: bool,
}

/// `corpus lock`: regenerate `CORPUS_LOCK.toml` for the BUNDLED corpus.
///
/// Deliberately ignores `CAMERATA_CORPUS_PATH`: the lock belongs to the corpus that ships in
/// this repo, and pointing the env override at someone else's corpus must not rewrite it.
pub async fn run_corpus_lock() -> Result<()> {
    let lock_path = corpus_lock_path();
    let summary = lock_corpus_at(Path::new(DEFAULT_CORPUS_PATH), &lock_path).await?;
    println!(
        "Locked {} rule(s): {} new, {} bumped, {} removed, {} unchanged.",
        summary.added + summary.bumped + summary.unchanged,
        summary.added,
        summary.bumped,
        summary.removed,
        summary.unchanged
    );
    if summary.wrote {
        println!("Commit crates/rules/CORPUS_LOCK.toml together with the rule changes.");
    } else {
        println!("CORPUS_LOCK.toml was already current; nothing written.");
    }
    Ok(())
}

/// The testable core of `corpus lock`: load `corpus_dir` STRICTLY, compare against the lock at
/// `lock_path` (if any), and write the regenerated lock only when every transition is allowed.
///
/// Strict load (`load_corpus`, not the lenient one) on purpose: a rule file that fails to parse
/// would otherwise vanish from the corpus, and the regeneration would treat it as a removal and
/// quietly drop its lock entry.
///
/// A malformed existing lock is an error rather than "no lock": regenerating over a lock we
/// cannot read would discard exactly the baseline the refusal logic compares against.
pub async fn lock_corpus_at(corpus_dir: &Path, lock_path: &Path) -> Result<LockSummary> {
    let set = load_corpus(corpus_dir)
        .await
        .with_context(|| format!("loading the corpus at {}", corpus_dir.display()))?;

    let existing = if lock_path.exists() {
        Some(CorpusLock::load(lock_path).with_context(|| {
            format!(
                "reading {} (restore it from git rather than regenerating over it)",
                lock_path.display()
            )
        })?)
    } else {
        None
    };

    let fresh = match CorpusLock::regenerate(&set, existing.as_ref()) {
        Ok(lock) => lock,
        Err(problems) => {
            let lines: Vec<String> = problems.iter().map(|p| format!("  {p}")).collect();
            bail!(
                "refusing to write {}: {} rule(s) cannot be locked.\n{}\nNothing was written.",
                lock_path.display(),
                problems.len(),
                lines.join("\n")
            );
        }
    };

    let mut summary = LockSummary::default();
    let empty = CorpusLock::default();
    let old = existing.as_ref().unwrap_or(&empty);
    for (id, entry) in &fresh.rules {
        match old.rules.get(id) {
            None => summary.added += 1,
            Some(prev) if entry.version > prev.version => summary.bumped += 1,
            Some(_) => summary.unchanged += 1,
        }
    }
    summary.removed = old
        .rules
        .keys()
        .filter(|id| !fresh.rules.contains_key(*id))
        .count();

    let text = fresh.render();
    let current = std::fs::read_to_string(lock_path).ok();
    if current.as_deref() != Some(text.as_str()) {
        std::fs::write(lock_path, text)
            .with_context(|| format!("writing {}", lock_path.display()))?;
        summary.wrote = true;
    }
    Ok(summary)
}

/// Strict `YYYY-MM-DD` check: the same parser the watermark file and the per-rule
/// `last_reviewed` gate use, so `corpus confirm` cannot record a date (`2026-02-30`) that the
/// rest of the system would call unparseable.
fn is_ymd(s: &str) -> bool {
    // `parse_ymd` tolerates surrounding whitespace when READING; a value we are about to WRITE
    // must not carry any.
    s.trim() == s && camerata_rules::parse_ymd(s).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ymd_validation() {
        assert!(is_ymd("2026-10-20"));
        assert!(is_ymd("2026-01-01"));
        assert!(!is_ymd("2026-13-01")); // bad month
        assert!(!is_ymd("2026-10-40")); // bad day
        assert!(!is_ymd("26-10-20")); // short year
        assert!(!is_ymd("2026/10/20")); // wrong separator
        assert!(!is_ymd("last tuesday"));
        assert!(!is_ymd("2026-10-20-1")); // trailing
        assert!(!is_ymd("2026-02-30")); // shape-valid but not a real day
        assert!(!is_ymd("2026-02-29")); // 2026 is not a leap year
        assert!(is_ymd("2024-02-29")); // 2024 is
        assert!(!is_ymd(" 2026-10-20")); // never write padding into the file
        assert!(!is_ymd("2026-1-5")); // unpadded
    }

    // ── corpus check output ─────────────────────────────────────────────────

    fn freshness(toml_src: &str) -> CorpusFreshness {
        CorpusFreshness::parse(toml_src).expect("fixture parses")
    }

    fn names(ds: &[&str]) -> Vec<String> {
        ds.iter().map(|d| d.to_string()).collect()
    }

    #[test]
    fn check_prints_overdue_due_soon_and_never_confirmed_groups() {
        let f = freshness(
            "[confirmed]\ngo = \"2026-01-01\"\njavascript = \"2025-06-01\"\nrust = \"2026-03-01\"\n",
        );
        // 2026-04-01: go is 90 days (due today), javascript is far past 90, rust is fresh.
        let out = render_corpus_check(
            Some(&f),
            (2026, 4, 1),
            &names(&["go", "javascript", "python", "rust"]),
        );
        assert!(out.contains("OVERDUE"), "{out}");
        assert!(
            out.contains("javascript: last confirmed 2025-06-01"),
            "{out}"
        );
        assert!(out.contains("DUE SOON"), "{out}");
        assert!(out.contains("go: last confirmed 2026-01-01"), "{out}");
        assert!(out.contains("Due today"), "days remaining shown: {out}");
        assert!(out.contains("NEVER CONFIRMED"), "{out}");
        assert!(out.contains("python"), "{out}");
        assert!(
            !out.contains("rust:"),
            "a fresh domain is not listed: {out}"
        );
    }

    #[test]
    fn check_says_so_when_everything_is_fresh() {
        let f = freshness("[confirmed]\ngo = \"2026-03-30\"\n");
        let out = render_corpus_check(Some(&f), (2026, 4, 1), &names(&["go"]));
        assert!(out.starts_with("Corpus is fresh"), "{out}");
    }

    // ── corpus check: the framework due soon report (#921) ─────────────────

    fn empty_report(lead_days: u64) -> FrameworkDueReport {
        FrameworkDueReport {
            overdue: Vec::new(),
            due_soon: Vec::new(),
            not_aged: Vec::new(),
            lead_days,
        }
    }

    #[test]
    fn framework_section_says_in_one_line_when_nothing_is_due() {
        let out = render_framework_due(&empty_report(14), 0);
        assert_eq!(
            out,
            "Framework mappings and registry: nothing due for reconfirmation within 14 days."
        );
    }

    #[test]
    fn framework_section_never_says_nothing_is_due_when_rule_files_did_not_load() {
        let out = render_framework_due(&empty_report(14), 2);
        assert!(!out.contains("nothing due"), "{out}");
        assert!(out.contains("incomplete"), "{out}");
        assert!(out.contains("2 rule file(s) did not load"), "{out}");
    }

    #[test]
    fn framework_section_lists_a_registry_entry_80_days_old_as_due_in_10_days() {
        // The issue's smoke test, on a fake clock: an entry confirmed 80 days before today on the
        // default 90 day window.
        let registry = FrameworkRegistry::parse(
            "[frameworks.acme-fw]\nname = \"Acme\"\nedition = \"1\"\nhosts = [\"acme.example\"]\n\
             forms = [\"A{n}\"]\nconfirmed = \"2026-09-21\"\n",
        )
        .expect("fixture registry");
        let report = framework_due_report(
            &RuleSet::default(),
            &registry,
            &freshness(""),
            (2026, 12, 10),
        );
        let out = render_framework_due(&report, 0);
        assert!(out.contains("DUE SOON"), "{out}");
        assert!(
            out.contains(
                "FRAMEWORKS.toml [frameworks.acme-fw]: confirmed 2026-09-21 (80 days ago, window \
                 90). Due in 10 days; it is past its window on 2026-12-21."
            ),
            "{out}"
        );
        assert!(!out.contains("nothing due"), "{out}");
    }

    #[test]
    fn check_without_a_watermark_file_lists_every_domain_as_unconfirmed() {
        let out = render_corpus_check(None, (2026, 4, 1), &names(&["go", "rust"]));
        assert!(out.contains("No CORPUS_FRESHNESS.toml found"), "{out}");
        assert!(out.contains("go, rust"), "{out}");
    }

    // ── corpus lock ─────────────────────────────────────────────────────────

    fn rule_file(id: &str, version: u32, directive: &str) -> String {
        format!(
            r#"id = "{id}"
version = {version}
title = "Fixture {id}"
enforcement = "prose"
kind = "decision"
inspectable = true
default = true
verification = "policy"

[decision]
question = "Which?"
default = "only"

[[option]]
id = "only"
label = "The only option"
directive = "{directive}"
why = "Fixture."
"#
        )
    }

    /// A corpus dir plus a lock path beside it, so the tests never touch the bundled lock.
    struct Fixture {
        dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new(files: &[(&str, String)]) -> Self {
            let dir = tempfile::tempdir().expect("temp dir");
            std::fs::create_dir_all(dir.path().join("corpus/universal")).expect("mkdir");
            let f = Fixture { dir };
            for (name, body) in files {
                f.write_rule(name, body);
            }
            f
        }
        fn corpus(&self) -> std::path::PathBuf {
            self.dir.path().join("corpus")
        }
        fn lock(&self) -> std::path::PathBuf {
            self.dir.path().join("CORPUS_LOCK.toml")
        }
        fn write_rule(&self, name: &str, body: &str) {
            std::fs::write(self.corpus().join("universal").join(name), body).expect("write");
        }
        fn remove_rule(&self, name: &str) {
            std::fs::remove_file(self.corpus().join("universal").join(name)).expect("rm");
        }
    }

    #[tokio::test]
    async fn lock_creates_the_file_when_there_is_none() {
        let f = Fixture::new(&[
            ("a.toml", rule_file("LOCK-A-1", 1, "Do A.")),
            ("b.toml", rule_file("LOCK-B-1", 3, "Do B.")),
        ]);
        let summary = lock_corpus_at(&f.corpus(), &f.lock()).await.expect("locks");
        assert_eq!(
            summary,
            LockSummary {
                added: 2,
                wrote: true,
                ..LockSummary::default()
            }
        );
        let lock = CorpusLock::load(&f.lock()).expect("written file parses");
        assert_eq!(lock.rules.len(), 2);
        assert_eq!(lock.rules["LOCK-B-1"].version, 3);
    }

    #[tokio::test]
    async fn lock_is_idempotent_and_does_not_rewrite_a_current_file() {
        let f = Fixture::new(&[("a.toml", rule_file("LOCK-A-1", 1, "Do A."))]);
        lock_corpus_at(&f.corpus(), &f.lock()).await.expect("first");
        let before = std::fs::read_to_string(f.lock()).expect("read");

        let again = lock_corpus_at(&f.corpus(), &f.lock())
            .await
            .expect("second");
        assert_eq!(
            again,
            LockSummary {
                unchanged: 1,
                wrote: false,
                ..LockSummary::default()
            }
        );
        assert_eq!(std::fs::read_to_string(f.lock()).expect("read"), before);
    }

    #[tokio::test]
    async fn lock_refuses_a_changed_rule_with_no_bump_and_writes_nothing() {
        let f = Fixture::new(&[
            ("a.toml", rule_file("LOCK-A-1", 1, "Do A.")),
            ("b.toml", rule_file("LOCK-B-1", 1, "Do B.")),
        ]);
        lock_corpus_at(&f.corpus(), &f.lock()).await.expect("first");
        let before = std::fs::read_to_string(f.lock()).expect("read");

        // Edit B's directive, leave version = 1.
        f.write_rule("b.toml", &rule_file("LOCK-B-1", 1, "Do B differently."));
        let err = lock_corpus_at(&f.corpus(), &f.lock())
            .await
            .expect_err("a missed bump must be refused");
        let msg = format!("{err:#}");
        assert!(msg.contains("LOCK-B-1"), "names the rule: {msg}");
        assert!(msg.contains("bump `version`"), "says what to do: {msg}");
        assert!(msg.contains("Nothing was written"), "{msg}");
        assert!(
            !msg.contains("LOCK-A-1"),
            "does not blame an innocent rule: {msg}"
        );
        assert_eq!(
            std::fs::read_to_string(f.lock()).expect("read"),
            before,
            "the lock must be untouched after a refusal"
        );
    }

    #[tokio::test]
    async fn lock_accepts_the_change_once_the_version_is_bumped() {
        let f = Fixture::new(&[("b.toml", rule_file("LOCK-B-1", 1, "Do B."))]);
        lock_corpus_at(&f.corpus(), &f.lock()).await.expect("first");

        f.write_rule("b.toml", &rule_file("LOCK-B-1", 2, "Do B differently."));
        let summary = lock_corpus_at(&f.corpus(), &f.lock())
            .await
            .expect("bumped");
        assert_eq!(
            summary,
            LockSummary {
                bumped: 1,
                wrote: true,
                ..LockSummary::default()
            }
        );
        let lock = CorpusLock::load(&f.lock()).expect("parses");
        assert_eq!(lock.rules["LOCK-B-1"].version, 2);
    }

    #[tokio::test]
    async fn lock_records_additions_and_removals() {
        let f = Fixture::new(&[
            ("a.toml", rule_file("LOCK-A-1", 1, "Do A.")),
            ("b.toml", rule_file("LOCK-B-1", 1, "Do B.")),
        ]);
        lock_corpus_at(&f.corpus(), &f.lock()).await.expect("first");

        f.remove_rule("b.toml");
        f.write_rule("c.toml", &rule_file("LOCK-C-1", 1, "Do C."));
        let summary = lock_corpus_at(&f.corpus(), &f.lock()).await.expect("again");
        assert_eq!(
            summary,
            LockSummary {
                added: 1,
                removed: 1,
                unchanged: 1,
                wrote: true,
                ..LockSummary::default()
            }
        );
        let lock = CorpusLock::load(&f.lock()).expect("parses");
        let ids: Vec<&str> = lock.rules.keys().map(String::as_str).collect();
        assert_eq!(ids, vec!["LOCK-A-1", "LOCK-C-1"]);
    }

    #[tokio::test]
    async fn lock_refuses_a_rule_with_no_version() {
        let unversioned = rule_file("LOCK-A-1", 1, "Do A.").replace("version = 1\n", "");
        let f = Fixture::new(&[("a.toml", unversioned)]);
        let err = lock_corpus_at(&f.corpus(), &f.lock())
            .await
            .expect_err("unversioned rule cannot be locked");
        assert!(format!("{err:#}").contains("LOCK-A-1"));
        assert!(!f.lock().exists(), "nothing written on refusal");
    }

    #[tokio::test]
    async fn lock_refuses_to_regenerate_over_a_corrupt_lock() {
        let f = Fixture::new(&[("a.toml", rule_file("LOCK-A-1", 1, "Do A."))]);
        std::fs::write(f.lock(), "this is [not a lock").expect("write");
        let err = lock_corpus_at(&f.corpus(), &f.lock())
            .await
            .expect_err("a corrupt lock is not 'no lock'");
        assert!(format!("{err:#}").contains("restore it from git"));
        assert_eq!(
            std::fs::read_to_string(f.lock()).expect("read"),
            "this is [not a lock"
        );
    }

    #[tokio::test]
    async fn lock_refuses_a_corpus_with_a_file_that_does_not_parse() {
        // A lenient load would drop the broken file and the run would treat it as a removal.
        let f = Fixture::new(&[
            ("a.toml", rule_file("LOCK-A-1", 1, "Do A.")),
            ("broken.toml", "id = [unclosed".to_string()),
        ]);
        assert!(lock_corpus_at(&f.corpus(), &f.lock()).await.is_err());
        assert!(!f.lock().exists());
    }
}
