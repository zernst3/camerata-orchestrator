//! The build a run was started on, saved with the run, and the rule that the build that starts an
//! inspection finishes it (V1 item 39; design in camerata-internal docs/plans/2026-11-23).
//!
//! Everything here is read from the RUNNING binary and the rule library it actually loaded: the
//! commit, dirty flag and version compiled in by `build.rs`, the two prompt schema numbers, and
//! the digest of the loaded rules. Nothing is read from the folder the binary runs in, so a kept
//! worktree today and a sealed executable with the rules built in later record exactly the same
//! identity.

use serde::{Deserialize, Serialize};

/// What is known about a build at compile time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildId {
    /// The crate version.
    pub version: String,
    /// The full git commit the binary was built from; `None` outside a git checkout.
    pub commit: Option<String>,
    /// Whether the tree had uncommitted changes when the build script last ran.
    pub dirty: bool,
    /// [`crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION`].
    pub prompt_schema: u32,
    /// The clone advisory's prompt schema number.
    pub clone_prompt_schema: u32,
    /// The folder the binary was built from (the workspace root `cargo` compiled it in), so a
    /// refusal can say where the build that started an inspection is kept. Operator state only:
    /// it is a local path, never part of the build's identity ([`check_pin`] compares commits)
    /// and never exported ([`ScanBuild`] leaves it out). `None` for a pin saved before it was
    /// recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built_from: Option<String>,
}

impl BuildId {
    /// The running binary's own identity. The one place the build is read.
    #[cfg(not(test))]
    pub fn current() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            commit: crate::ENGINE_COMMIT.map(str::to_string),
            dirty: crate::ENGINE_DIRTY,
            prompt_schema: crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION,
            clone_prompt_schema: crate::onboard::clone_advisory::cache::PROMPT_SCHEMA_VERSION,
            built_from: compiled_in_folder(),
        }
    }

    /// In this crate's own tests the build is a fixed clean commit, so a test result does not
    /// depend on the state of the checkout; a test can replace it with [`test_build::set`].
    #[cfg(test)]
    pub fn current() -> Self {
        test_build::get().unwrap_or_else(Self::clean_test_build)
    }

    #[cfg(test)]
    pub fn clean_test_build() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            commit: Some("a".repeat(40)),
            dirty: false,
            prompt_schema: crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION,
            clone_prompt_schema: crate::onboard::clone_advisory::cache::PROMPT_SCHEMA_VERSION,
            built_from: None,
        }
    }

    /// The first 12 characters of the commit, for messages.
    pub fn short_commit(&self) -> Option<String> {
        self.commit.as_deref().map(short)
    }
}

#[cfg(test)]
pub mod test_build {
    use super::BuildId;
    use std::sync::Mutex;
    static OVERRIDE: Mutex<Option<BuildId>> = Mutex::new(None);
    pub fn get() -> Option<BuildId> {
        OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Replace the build for the tests that hold `serial(process_env)` (the one shared key); `None` restores it.
    pub fn set(build: Option<BuildId>) {
        *OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = build;
    }
}

fn short(commit: &str) -> String {
    commit.chars().take(12).collect()
}

/// The workspace root this crate was compiled in (`crates/server` is two folders below it).
#[cfg(not(test))]
fn compiled_in_folder() -> Option<String> {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .map(|root| root.to_string_lossy().into_owned())
}

/// The build an inspection was scanned with, as the package states it (README, `manifest.json`,
/// `json/inspection.json` and the PDF's last page). Saved on the scan's
/// [`crate::onboard::ScanProvenance::scanned_with`] from the run's [`EnginePin`] at scan time, so
/// an export made later, by a newer build, reads it and never recomputes it. Holds no local path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanBuild {
    /// The crate version of the scanning build.
    pub version: String,
    /// The full git commit of the scanning build; `None` outside a git checkout.
    pub commit: Option<String>,
    /// Whether the scanning build had uncommitted changes.
    pub dirty: bool,
    /// [`camerata_rules::corpus_version`] of the rule library the scan loaded; `None` when none
    /// loaded.
    pub corpus_version: Option<String>,
}

impl ScanBuild {
    /// The scanning build, from the pin the run was started on.
    pub fn from_pin(pin: &EnginePin) -> Self {
        Self {
            version: pin.build.version.clone(),
            commit: pin.build.commit.clone(),
            dirty: pin.build.dirty,
            corpus_version: Some(pin.corpus_version.clone()).filter(|c| !c.is_empty()),
        }
    }

    /// The build running now, the one that builds a package: its version, commit and dirty flag
    /// (the rule library is the export's own, see [`crate::ManifestProvenance::corpus_version`]).
    pub fn package_build() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            commit: crate::ENGINE_COMMIT.map(str::to_string),
            dirty: crate::ENGINE_DIRTY,
            corpus_version: None,
        }
    }

    /// The first 12 characters of the commit, the build's reference in client text.
    pub fn short_commit(&self) -> Option<String> {
        self.commit.as_deref().map(short)
    }

    /// Whether `other` is the same build: version, commit and dirty flag.
    pub fn same_build(&self, other: &Self) -> bool {
        self.version == other.version && self.commit == other.commit && self.dirty == other.dirty
    }

    /// The version after a name (` 0.4.0`), empty for a build that is no release: it has the
    /// version 0.0.0, which tells a reader nothing, and the commit names the build.
    fn version_after_a_name(&self) -> String {
        if self.version.is_empty() || self.version == NO_RELEASE {
            String::new()
        } else {
            format!(" {}", self.version)
        }
    }

    /// The manifest's one-line name of this build: `camerata 0.4.0 (commit 1a2b...)`, with the
    /// full commit.
    pub fn engine_version(&self) -> String {
        let version = self.version_after_a_name();
        match &self.commit {
            Some(commit) => format!("camerata{version} (commit {commit})"),
            None => format!("camerata{version}"),
        }
    }

    /// The README's words for this build: `Camerata 0.4.0, build 1a2b3c4d5e6f`, with
    /// `(built with uncommitted changes)` after a dirty one; the version alone when no commit
    /// was recorded.
    pub fn readme_label(&self) -> String {
        let mut out = format!("Camerata{}", self.version_after_a_name());
        if let Some(short) = self.short_commit() {
            out.push_str(&format!(", build {short}"));
        }
        if self.dirty {
            out.push_str(&format!(" {UNCOMMITTED_NOTE}"));
        }
        out
    }

    /// The one sentence the client PDF's last page carries about the build (owner ruling Q2).
    /// `None` when the scanning build recorded no commit: there is no reference to give.
    pub fn pdf_sentence(&self) -> Option<String> {
        let short = self.short_commit()?;
        Some(format!(
            "Inspected with Camerata{} (reference {short}). The full technical record is in the \
             manifest file included with this report.",
            self.version_after_a_name()
        ))
    }

    /// The manifest's object for this build. `with_corpus` adds `corpus_version` (the scanning
    /// build's; the package build's rule library is the manifest's own `corpus_version`).
    pub fn manifest_json(&self, with_corpus: bool) -> serde_json::Value {
        let mut out = serde_json::json!({
            "version": self.version,
            "commit": self.commit,
            "dirty": self.dirty,
        });
        if with_corpus {
            out["corpus_version"] = serde_json::json!(self.corpus_version);
        }
        out
    }
}

/// The version of the crates in this repository until a release sets one.
const NO_RELEASE: &str = "0.0.0";

/// The README's note after a build with uncommitted changes.
pub const UNCOMMITTED_NOTE: &str = "(built with uncommitted changes)";

/// Whether a saved run was started on another commit than the running build (both recorded).
/// The case the app answers with "Start again on this build".
pub fn is_other_build(saved: Option<&EnginePin>, now: &BuildId) -> bool {
    match (saved.and_then(|p| p.build.commit.as_ref()), &now.commit) {
        (Some(saved), Some(now)) => saved != now,
        _ => false,
    }
}

/// The refusal for a saved run started on another commit than the running build, naming the
/// folder that build was made in when the pin recorded it; `None` when it is the same commit (or
/// either commit is unknown, which [`check_pin`] refuses in its own words).
pub fn other_build_refusal(saved: Option<&EnginePin>, now: &BuildId) -> Option<String> {
    if !is_other_build(saved, now) {
        return None;
    }
    let saved = saved?;
    let saved_short = saved.build.short_commit().unwrap_or_default();
    let now_short = now.short_commit().unwrap_or_default();
    let open = match saved
        .build
        .built_from
        .as_deref()
        .filter(|f| !f.trim().is_empty())
    {
        Some(folder) => format!("Open build {saved_short} from the folder {folder}"),
        None => format!("Open build {saved_short}"),
    };
    Some(format!(
        "This inspection was started on build {saved_short} and cannot be continued on this build \
         ({now_short}). The build that starts an inspection must finish it. {open} to run what \
         remains, or start the inspection again on this build."
    ))
}

/// The identity saved with a run: the build, the rule library, the clone judge model and the rule
/// fit model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnginePin {
    pub build: BuildId,
    /// [`camerata_rules::corpus_version`] of the rule library this run loaded; empty when none
    /// loaded.
    pub corpus_version: String,
    /// The clone judge's resolved model id, kept for the life of the run.
    pub clone_judge_model: String,
    /// The rule fit judge's resolved model id (#616), kept for the life of the run: a resume or
    /// a recheck asks on it, whatever the project or the command line names now. Empty for a run
    /// saved before rule fit existed, which then uses the model named when it is rechecked.
    #[serde(default)]
    pub rule_fit_model: String,
    /// The languages whose rules were off when the run started (#1787), by their library folder:
    /// whatever is switched on or off since, a resume or a recheck leaves out the same rules.
    /// Empty for a run saved before there was a switch, which left none out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parked_languages: Vec<String>,
}

impl EnginePin {
    /// The languages whose rules the run leaves out.
    pub fn language_parking(&self) -> crate::feature_flags::LanguageParking {
        crate::feature_flags::LanguageParking::of_groups(&self.parked_languages)
    }

    /// Computed once per start, from the running binary, the rules it loaded and the run controls.
    pub fn for_run(
        corpus: Option<&camerata_rules::RuleSet>,
        controls: &crate::cost_cap::RunControls,
    ) -> Self {
        Self {
            build: BuildId::current(),
            corpus_version: corpus
                .map(camerata_rules::corpus_version)
                .unwrap_or_default(),
            clone_judge_model: controls.clone_judge_model_for(),
            rule_fit_model: controls.rule_fit_model_for(),
            parked_languages: corpus.map(|c| c.parking().groups()).unwrap_or_default(),
        }
    }

    /// A resume or a recheck keeps the rule fit model the inspection started on (#616), like the
    /// clone judge's. Returns a note when the pick had to be put back. A run pinned before rule
    /// fit existed holds nothing.
    pub fn hold_rule_fit_model(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        let saved = self.rule_fit_model.trim();
        if saved.is_empty() {
            return None;
        }
        let asked = controls.review.rule_fit_model.trim().to_string();
        if asked == saved {
            return None;
        }
        controls.review.rule_fit_model = saved.to_string();
        // A run that named no model resolves to the default; holding the same model is no news.
        if asked.is_empty() && crate::rule_fit::judge::resolve_rule_fit_model(None) == saved {
            return None;
        }
        Some(if asked.is_empty() {
            format!("The rule fit judge stays on {saved}, the model this inspection started with.")
        } else {
            format!(
                "The rule fit judge stays on {saved}, the model this inspection started with \
                 (not {asked})."
            )
        })
    }

    /// A resume keeps the clone judge model the inspection started on, whatever the project or the
    /// command line names now (the stored clone verdicts came from it, and a mid-inspection
    /// settings change must not strand the run). Returns a note when the pick had to be put back.
    pub fn hold_clone_judge_model(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        let saved = self.clone_judge_model.trim();
        if saved.is_empty() {
            return None;
        }
        let asked = controls
            .clone_judge_model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty());
        if asked == Some(saved) {
            return None;
        }
        let was = asked.map(str::to_string);
        controls.clone_judge_model = Some(saved.to_string());
        Some(match was {
            Some(pick) => format!(
                "The clone check stays on {saved}, the model this inspection started with \
                 (not {pick})."
            ),
            None => {
                format!("The clone check stays on {saved}, the model this inspection started with.")
            }
        })
    }
}

/// The refusal when a saved run cannot continue on this build, in plain words; `Ok` when it can.
/// `corpus_version` is the digest of the rule library now loaded, or `None` when it is not known
/// yet (the app's preview), in which case the rule library is checked when the resume starts.
pub fn check_pin(
    saved: Option<&EnginePin>,
    now: &BuildId,
    corpus_version: Option<&str>,
) -> Result<(), String> {
    let Some(saved) = saved else {
        return Err(
            "This inspection was started before Camerata recorded which build ran it, so \
                    it cannot be continued. Start it again."
                .to_string(),
        );
    };
    let saved_short = saved.build.short_commit();
    if now.commit.is_none() {
        return Err(format!(
            "This copy of Camerata does not know which build it is, so it cannot continue a saved \
             inspection. Open build {} to run what remains, or start the inspection again.",
            saved_short.as_deref().unwrap_or("(unknown)")
        ));
    }
    if saved.build.commit.is_none() {
        return Err(
            "This inspection was started on a build that did not record its commit, so it \
             cannot be continued. Start it again."
                .to_string(),
        );
    }
    if let Some(refusal) = other_build_refusal(Some(saved), now) {
        return Err(refusal);
    }
    if !saved.build.dirty && now.dirty {
        return Err(format!(
            "This inspection was started on a clean build and this copy has changes that are \
             not committed, so it cannot be continued here. Open build {} to run what remains, \
             or start the inspection again.",
            saved_short.as_deref().unwrap_or("(unknown)")
        ));
    }
    if saved.build.prompt_schema != now.prompt_schema
        || saved.build.clone_prompt_schema != now.clone_prompt_schema
    {
        return Err(
            "The questions Camerata asks the model changed since this inspection started, \
                    so it cannot be continued. Start it again."
                .to_string(),
        );
    }
    if let Some(now_corpus) = corpus_version {
        if saved.corpus_version != now_corpus {
            return Err(format!(
                "The rule library changed since this inspection started, so it cannot be \
                 continued. Put the rule library back as it was on build {}, or start the \
                 inspection again.",
                saved_short.as_deref().unwrap_or("(unknown)")
            ));
        }
    }
    Ok(())
}

/// The refusal when a saved run's deterministic stages cannot be rerun on this build, in plain
/// words; `Ok` when they can (#588). A rerun never asks a model, so the build that made the model
/// work may differ from this one, but everything a stored reply answers must be what it was: the
/// questions the model is asked (the two prompt schema numbers) and the rule library the finder
/// and the group reviewer read (its digest). The run's own rule snapshot (#560) will replace the
/// digest comparison when a run carries one; until then the live digest must equal the pinned one.
pub fn check_pin_for_rerun(
    saved: Option<&EnginePin>,
    now: &BuildId,
    corpus_version: &str,
) -> Result<(), String> {
    let Some(saved) = saved else {
        return Err(
            "This inspection was started before Camerata recorded which build ran it, so its \
             deterministic checks cannot be rerun. Start it again."
                .to_string(),
        );
    };
    let Some(saved_commit) = &saved.build.commit else {
        return Err(
            "This inspection was started on a build that did not record its commit, so its \
             deterministic checks cannot be rerun. Start it again."
                .to_string(),
        );
    };
    if now.commit.is_none() {
        return Err(
            "This copy of Camerata does not know which build it is, so it cannot rerun the \
             deterministic checks of a saved inspection: the rerun records the build it ran on. \
             Build it from a git checkout."
                .to_string(),
        );
    }
    if saved.build.prompt_schema != now.prompt_schema
        || saved.build.clone_prompt_schema != now.clone_prompt_schema
    {
        return Err(format!(
            "The questions Camerata asks the model changed between build {} and this build, so \
             the stored replies would answer different questions and the model work would have \
             to be done again. A rerun never asks a model. Start the inspection again on this \
             build.",
            short(saved_commit)
        ));
    }
    if saved.corpus_version != corpus_version {
        return Err(format!(
            "The rule library changed since this inspection started on build {}, and the finder \
             and the group reviewer read it, so their prompts would differ from the ones the \
             stored replies answer. A rerun never asks a model. Put the rule library back as it \
             was on that build, or start the inspection again.",
            short(saved_commit)
        ));
    }
    Ok(())
}

/// One rerun of a saved run's deterministic stages: the build that made the model work and the
/// build the deterministic stages ran on (#588). Kept in the run, in the ledger, and named in the
/// report's "How this was done".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RerunRecord {
    /// The build the run started on: the finder, the group review, the fix text and the clone and
    /// duplicate checks are its results, from the stored replies.
    pub model_build: BuildId,
    /// The build that ran the deterministic stages this time.
    pub deterministic_build: BuildId,
    /// When the rerun started (RFC 3339 UTC).
    pub at: String,
    /// Set when this is a recheck of a saved, incomplete run (`camerata inspect --recheck-saved`):
    /// what ran again on `deterministic_build`, and the clone check parts that were redone. `None`
    /// for a rerun of every deterministic stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recheck: Option<RecheckDetail>,
    /// Set when this is a recheck of a COMPLETE run (#646): the report it made is a new sealed
    /// version, and this names the version it replaces. The replaced report is kept beside the
    /// new one under its seal ([`crate::run_store::kept_report_path`]), never overwritten. `None`
    /// for every other rerun and recheck, and for records saved before versions existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<ReportVersion>,
}

/// One sealed report version of a complete run that a recheck replaced (#646). Operator-only:
/// the seal stays in the run record, the ledger and an internal package; a client package states
/// only the date of the report it replaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportVersion {
    /// The version number of the report this recheck made: 2 for the first recheck of a complete
    /// run (the report the run first sealed is version 1).
    pub number: u32,
    /// The seal of the replaced report: the SHA-256 (lowercase hex) of its `report.json` bytes.
    pub replaces_seal: String,
    /// The date of the replaced version: the date it was sealed, as its cover printed it (#720).
    pub replaces_dated: String,
    /// The date this version was sealed, in the cover's date format (#720): what the cover prints
    /// as "Report version N, dated <date>". Empty only on a version made before it was recorded,
    /// which then reads as its inspection date ([`crate::report_export::version_dates`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dated: String,
}

/// How a clone check part that failed on the first build was redone by a recheck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RedoHow {
    /// Its stored model reply was read again, by the current reader. No call was made.
    ReadStored,
    /// Its stored reply could not be read, so it was asked once more, on the model the inspection
    /// started with (the model is named here).
    AskedAgain { model: String },
}

/// One clone check part a recheck redid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedonePart {
    pub repo: String,
    /// The clone rule the part was about.
    pub rule: String,
    /// How many candidate pairs the part judged.
    #[serde(default)]
    pub candidates: u32,
    /// How many batches of candidates the part had.
    pub batches: usize,
    /// How many of them were asked again (the rest were read from their stored replies).
    pub asked_again: usize,
    /// When this recheck made its first re-ask, and the run's attempt number then. Every stored
    /// call of the part's batches recorded at or after that time is this recheck's own, never
    /// what the first build applied. Absent when nothing was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasked_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasked_attempt: Option<u32>,
    pub how: RedoHow,
}

/// What a recheck ran again, in the order it ran.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RecheckDetail {
    /// The clone check parts redone; empty when the first build's only failure was a check.
    pub clone_parts: Vec<RedonePart>,
    /// The secret search the recheck ran over build output, vendored code and lockfiles, which the
    /// saved build did not search. `None` when the saved build already had it, when the
    /// repositories held no such file, or when the checkout was not the tree the run read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_search: Option<SecretSearchRedone>,
    /// The rule fit judge calls this recheck sent (#616, `--judge-rule-fits`). Zero for a recheck
    /// that asked no model, which every recheck of a complete run is without that flag (#646).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rule_fit_calls: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// What the recheck's secret search over build output, vendored code and lockfiles did: no model
/// call, over the inspected repositories at their recorded commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SecretSearchRedone {
    /// Files of each class met, and files opened.
    pub files: crate::scan_ledger::SecretOnlyTotals,
    /// Rows the search added to the report, by class.
    pub new_rows: crate::scan_ledger::SecretOnlyRows,
}

impl RerunRecord {
    pub fn new(model_build: &BuildId, deterministic_build: &BuildId) -> Self {
        Self {
            model_build: model_build.clone(),
            deterministic_build: deterministic_build.clone(),
            at: super::now(),
            recheck: None,
            version: None,
        }
    }

    /// A recheck of a saved, incomplete run (see [`RecheckDetail`]).
    pub fn for_recheck(
        model_build: &BuildId,
        deterministic_build: &BuildId,
        detail: RecheckDetail,
    ) -> Self {
        Self {
            recheck: Some(detail),
            ..Self::new(model_build, deterministic_build)
        }
    }

    /// The sentence the report's "How this was done" carries, in the client's words: no dashes,
    /// no serial commas, American English.
    pub fn report_sentence(&self) -> String {
        let name = |b: &BuildId| b.short_commit().unwrap_or_else(|| "(unnamed)".to_string());
        if let Some(detail) = &self.recheck {
            return detail.sentence(&name(&self.model_build), &name(&self.deterministic_build));
        }
        format!(
            "The findings, fix text and reviews in this inspection come from Camerata build {}. The \
             final consistency checks were run again on Camerata build {}, using those saved \
             results unchanged and with no new model calls.",
            name(&self.model_build),
            name(&self.deterministic_build)
        )
    }
}

/// The note for a resume on the same commit when the saved build carried uncommitted changes (a
/// clean saved build is never continued on a dirty one, see [`check_pin`]).
pub fn dirty_note(saved: Option<&EnginePin>, now: &BuildId) -> Option<String> {
    let saved = saved?;
    (saved.build.commit == now.commit && saved.build.dirty && now.dirty)
        .then(|| "Continued on a build with uncommitted changes.".to_string())
}

/// The refusal to START an inspection for a client on a build that cannot be named exactly: one
/// with uncommitted changes or no commit. Also while a test clock is set
/// ([`crate::run_clock::client_refusal`], #780), so no client package is dated by it. Internal
/// runs are not refused.
pub fn client_start_refusal(client_engagement: bool, build: &BuildId) -> Option<String> {
    if !client_engagement {
        return None;
    }
    if let Some(why) = crate::run_clock::client_refusal(client_engagement) {
        return Some(why);
    }
    if build.commit.is_none() {
        return Some(
            "This copy of Camerata does not know which build it is, so it cannot start an \
             inspection for a client. Build it from a git checkout, or run it as an internal \
             inspection."
                .to_string(),
        );
    }
    if build.dirty {
        return Some(
            "This copy of Camerata was built with changes that are not committed, so it cannot \
             start an inspection for a client. Commit the changes and build again, or run it as \
             an internal inspection."
                .to_string(),
        );
    }
    None
}

impl SecretSearchRedone {
    /// The sentence "How this was done" carries for the secret search: which classes of file were
    /// searched on the newer build, how many files, and how many rows it added. Client words: no
    /// dashes, no serial commas.
    pub fn sentence(&self, checks_build: &str) -> String {
        use crate::onboard::secret_only::SecretOnlyClass;
        let classes: Vec<String> = SecretOnlyClass::ALL
            .iter()
            .filter(|c| c.of(&self.files).files > 0)
            .map(|c| c.label().to_string())
            .collect();
        let rows = |n: usize| {
            if n == 1 {
                "1 row".to_string()
            } else {
                format!("{n} rows")
            }
        };
        let by_class: Vec<String> = SecretOnlyClass::ALL
            .iter()
            .filter(|c| c.of(&self.files).files > 0)
            .map(|c| {
                let n = match c {
                    SecretOnlyClass::Generated => self.new_rows.generated,
                    SecretOnlyClass::Vendored => self.new_rows.vendored,
                    SecretOnlyClass::Lockfile => self.new_rows.lockfile,
                };
                format!("{} for {}", rows(n), c.label())
            })
            .collect();
        format!(
            " The pattern checks for secrets were also run on Camerata build {checks_build}, with no \
             model call, over files the inspection does not read, at the commits it inspected: {}. \
             They opened {} of {} such files and added {} ({}). {}",
            classes.join("; "),
            self.files.searched(),
            self.files.generated.files + self.files.vendored.files + self.files.lockfile.files,
            rows(self.new_rows.total()),
            by_class.join("; "),
            crate::onboard::secret_only::limits_sentence()
        )
    }
}

impl RecheckDetail {
    /// "How this was done" for a recheck: both builds, what ran again and what did not. Client
    /// words: no dashes, no serial commas, American English.
    pub fn sentence(&self, model_build: &str, checks_build: &str) -> String {
        let mut out = format!(
            "The findings, fix text and reviews in this inspection come from Camerata build \
             {model_build}. The final consistency checks and the export were run again on \
             Camerata build {checks_build}, using those saved results unchanged."
        );
        for part in &self.clone_parts {
            let pairs = if part.candidates == 1 {
                "1 candidate pair".to_string()
            } else {
                format!("{} candidate pairs", part.candidates)
            };
            let how = match &part.how {
                RedoHow::ReadStored => "by reading the model's saved answer again".to_string(),
                RedoHow::AskedAgain { model } => format!("by asking {model} once more"),
            };
            out.push_str(&format!(
                " The duplicated code check for {pairs} in {} was completed on build \
                 {checks_build}, {how}.",
                part.repo
            ));
        }
        if !self.clone_parts.is_empty() {
            out.push_str(
                " Any duplicated code it confirmed carries the rule's standard fix and is not included in \
                 Patterns across services.",
            );
        }
        if let Some(search) = &self.secret_search {
            out.push_str(&search.sentence(checks_build));
        }
        out
    }
}
