//! The operator's record of one container check.
//!
//! What a client reads (a check's violations and its "Could not run" sentence) and what the
//! operator reads are kept apart. The record is the operator's: it names every file the copy left
//! out with the rule that matched, lists every file the job opted back in, names the engine
//! command and the version it reported, keeps the output tail of a phase that was stopped (its
//! timeout, the copy size cap) and any warning from cleaning up (a copy that could not be fully
//! deleted), and what the run said when a package manifest the weaker folder rule left out
//! likely broke a phase (#1004) or a left-out source file did (#1026). The tail is never quoted in client text. Everything in it has passed the redaction
//! checkpoint.

use super::command::Phase;
use super::copy::{is_lockfile, is_package_manifest, is_source_file, LeftOutFile};

/// How many left-out files the record's lines name one by one; the rest are counted.
pub const LEFT_OUT_LINES_SHOWN: usize = 20;

/// The record of one container check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerRunRecord {
    /// Every file left out of the copy, with the rule that matched.
    pub left_out: Vec<LeftOutFile>,
    /// Every file the job opted back in and the copy therefore holds, with the rule that would
    /// have left it out.
    pub opted_in: Vec<LeftOutFile>,
    /// The job's opt-in entries that opted nothing in (a typo or a wrong folder leaves the file
    /// out; this names the entry so the miss is seen).
    pub opt_in_unmatched: Vec<String>,
    /// The container command that ran the checks (what the operator set).
    pub engine_command: String,
    /// The version that command's engine reported when it was asked, before any check.
    pub engine_version: String,
    /// What cleaning up could not do (a copy left in the temporary folder, a container that could
    /// not be removed before it), as plain sentences.
    pub cleanup_warnings: Vec<String>,
    /// The phase that was stopped before it ended (its timeout, the copy size cap).
    pub stopped_phase: Option<Phase>,
    /// The redacted tail of that phase's output so far. Operator-facing only.
    pub stopped_phase_tail: Option<String>,
    /// What the run said when a phase failed after the weaker folder rule left out a package
    /// manifest ([`ContainerRunRecord::manifest_break_note`], #1004): the manifests, every file
    /// that folder rule left out and the opt-in that lets them back in.
    pub manifest_break_note: Option<String>,
    /// What the run said when a phase failed after the copy left out a file with a source code
    /// extension ([`ContainerRunRecord::source_break_note`], #1026): every such file and the
    /// opt-in that lets them back in.
    pub source_break_note: Option<String>,
}

impl ContainerRunRecord {
    /// One line per opt-in entry that matched nothing.
    pub fn opt_in_unmatched_lines(&self) -> Vec<String> {
        self.opt_in_unmatched
            .iter()
            .map(|e| {
                format!(
                    "Opt-in entry `{e}` matched no file that a rule leaves out, so nothing was \
                     opted in for it."
                )
            })
            .collect()
    }

    /// One line per file the job opted back in, with the rule that would have left it out.
    pub fn opted_in_lines(&self) -> Vec<String> {
        self.opted_in
            .iter()
            .map(|f| {
                format!(
                    "Opted in by the job and copied into the container: {} (it would have been \
                     left out as {})",
                    f.path,
                    f.rule.describe()
                )
            })
            .collect()
    }

    /// When the weaker folder rule (a folder whose name holds "secret", "credential" or "key",
    /// see [`super::copy::ExclusionRule::is_weak_folder_rule`]) left out a package manifest or a
    /// lockfile (#1064: a locked build breaks on a missing lockfile too, as when the manifest
    /// was opted in and the lockfile was not) and the `failed` phase failed: a plain sentence
    /// that the phase likely broke because of it, naming every manifest, then every lockfile,
    /// every file that folder rule left out (none held back, unlike
    /// [`ContainerRunRecord::left_out_lines`]) and the job's opt-in that lets them back in, so a
    /// rerun is one step (the product owner's ruling on #1004: keep failing closed, make the
    /// break easy to fix). `None` when no manifest or lockfile was left out that way. This is the
    /// record's full form; the diagnostics and the log get
    /// [`ContainerRunRecord::manifest_break_summary`].
    pub fn manifest_break_note(&self, failed: Phase) -> Option<String> {
        self.manifest_break(failed, usize::MAX)
    }

    /// [`ContainerRunRecord::manifest_break_note`] with at most [`LEFT_OUT_LINES_SHOWN`]
    /// manifests and lockfiles and [`LEFT_OUT_LINES_SHOWN`] other files named, then how many more, all named
    /// in the run record. It is bounded so the diagnostics cap never cuts the sentence that says
    /// why the phase broke, the opt-in or the phase's own output (review round 1 on PR 1015).
    pub fn manifest_break_summary(&self, failed: Phase) -> Option<String> {
        self.manifest_break(failed, LEFT_OUT_LINES_SHOWN)
    }

    /// The manifest note naming at most `shown` paths in each of its two lists.
    fn manifest_break(&self, failed: Phase, shown: usize) -> Option<String> {
        let by_folder: Vec<&str> = self
            .left_out
            .iter()
            .filter(|f| f.rule.is_weak_folder_rule())
            .map(|f| f.path.as_str())
            .collect();
        let manifests: Vec<&str> = by_folder
            .iter()
            .copied()
            .filter(|path| is_package_manifest(path))
            .collect();
        let lockfiles: Vec<&str> = by_folder
            .iter()
            .copied()
            .filter(|path| is_lockfile(path))
            .collect();
        let what = match (manifests.len(), lockfiles.len()) {
            (0, 0) => return None,
            (1, 0) => "a package manifest",
            (_, 0) => "package manifests",
            (0, 1) => "a lockfile",
            (0, _) => "lockfiles",
            (1, 1) => "a package manifest and a lockfile",
            (1, _) => "a package manifest and lockfiles",
            (_, 1) => "package manifests and a lockfile",
            (_, _) => "package manifests and lockfiles",
        };
        let blamed: Vec<&str> = manifests.iter().chain(&lockfiles).copied().collect();
        Some(format!(
            "The {} likely broke because the container's copy left out {what}: {}. A file with no \
             source code extension inside a folder whose name holds \"secret\", \"credential\" \
             or \"key\" is left out to be safe. Every file that folder rule left out: {}. To copy \
             them in, add their paths to the job's opt-in files (opt_in_files) and run again; \
             the run record then lists every file let back in.",
            failed.label(),
            named(&blamed, shown),
            named(&by_folder, shown),
        ))
    }

    /// When the copy left out a file with a source code extension, by any rule (a name such as
    /// `session_token.py` or `prod-secrets.js`, or a folder above it), and the `failed` phase
    /// failed: a plain sentence that the phase likely broke because of it, naming every such
    /// file and the job's opt-in that lets them back in (the product owner's ruling on #1026:
    /// each qualifier word adds false refusals, which is acceptable only because the run says
    /// so and the fix is one step). `None` when no source file was left out. This is the
    /// record's full form; the diagnostics and the log get
    /// [`ContainerRunRecord::source_break_summary`].
    pub fn source_break_note(&self, failed: Phase) -> Option<String> {
        self.source_break(failed, usize::MAX)
    }

    /// [`ContainerRunRecord::source_break_note`] with at most [`LEFT_OUT_LINES_SHOWN`] files
    /// named, then how many more, all named in the run record, so the diagnostics cap never cuts
    /// the sentence, the opt-in or the phase's own output.
    pub fn source_break_summary(&self, failed: Phase) -> Option<String> {
        self.source_break(failed, LEFT_OUT_LINES_SHOWN)
    }

    /// The source note naming at most `shown` paths.
    fn source_break(&self, failed: Phase, shown: usize) -> Option<String> {
        let sources: Vec<&str> = self
            .left_out
            .iter()
            .map(|f| f.path.as_str())
            .filter(|path| is_source_file(path))
            .collect();
        if sources.is_empty() {
            return None;
        }
        let (what, them, their) = if sources.len() == 1 {
            ("source code", "it", "its path")
        } else {
            ("source files", "them", "their paths")
        };
        Some(format!(
            "The {} likely broke because the container's copy left out {what}: {}. A source file \
             is left out to be safe when its name or a folder above it may name a secret, key or \
             token. To copy {them} in, add {their} to the job's opt-in files (opt_in_files) and \
             run again; the run record then lists every file let back in.",
            failed.label(),
            named(&sources, shown),
        ))
    }

    /// One line per file left out, with the rule that matched: the first
    /// [`LEFT_OUT_LINES_SHOWN`], then how many more.
    pub fn left_out_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .left_out
            .iter()
            .take(LEFT_OUT_LINES_SHOWN)
            .map(|f| {
                format!(
                    "Left out of the container's copy: {} ({})",
                    f.path,
                    f.rule.describe()
                )
            })
            .collect();
        let more = self.left_out.len().saturating_sub(LEFT_OUT_LINES_SHOWN);
        if more > 0 {
            lines.push(format!(
                "Left out of the container's copy: {more} more files, named in the run record."
            ));
        }
        lines
    }
}

/// `paths` joined with `, `, at most `shown` of them, then "and N more, all named in the run
/// record" (no serial comma).
fn named(paths: &[&str], shown: usize) -> String {
    if paths.len() <= shown {
        return paths.join(", ");
    }
    format!(
        "{} and {} more, all named in the run record",
        paths[..shown].join(", "),
        paths.len() - shown
    )
}
