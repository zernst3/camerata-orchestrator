//! The names of the parts of an AI review that look at files, as a report's failed parts carry
//! them. The server writes the names and the app reads them back, so both take them from here.
//!
//! The number a failed part records (`files_not_reviewed`) says how many files were NOT READ. It
//! is zero for a part that read its files and gave no usable answer, for one that cannot say which
//! files it stood for, and for a part that is not over files at all (an estimate, a fix text). The
//! first two still leave the review of those files unfinished, and only the name tells them from
//! the third.

/// A repository that could not be read: no file of it was looked at.
pub const REPOSITORY_READ: &str = "repository read";

/// The whole AI review of a repository.
pub const AI_REVIEW_ALL_PASSES: &str = "AI review (all passes)";

/// The agent finder: its parts, the joints between them and the app compared with its server are
/// named after it.
pub const AGENT_FINDER: &str = "agent finder";

/// The second reading of security.
pub const DEEP_SECURITY: &str = "deep security review";

/// A rule that asked for files it was not shown.
pub const DEFERRED_JUDGMENT: &str = "deferred judgment";

/// One reading of several whose findings are compared.
pub const CONSENSUS_AUDIT: &str = "consensus audit";

/// What a part of the agent finder failed on when what it wrote could not be used.
pub const OUTPUT_NOT_USABLE: &str = "output not usable";

/// How the names of the parts over files begin. `audit ` and `scan pass ` are the passes over file
/// chunks; the space keeps a name that only starts like one apart.
const OVER_FILES: [&str; 8] = [
    REPOSITORY_READ,
    AI_REVIEW_ALL_PASSES,
    AGENT_FINDER,
    DEEP_SECURITY,
    DEFERRED_JUDGMENT,
    CONSENSUS_AUDIT,
    "audit ",
    "scan pass ",
];

/// Whether the part named `pass` was to look at files of the inspected code.
pub fn is_over_files(pass: &str) -> bool {
    OVER_FILES.iter().any(|begin| pass.starts_with(begin))
}

/// Whether `pass` is a part of the agent finder whose output could not be used. Its files were
/// read, so it is no gap in the reading.
pub fn is_output_not_usable(pass: &str) -> bool {
    pass.starts_with(AGENT_FINDER) && pass.ends_with(&format!("({OUTPUT_NOT_USABLE})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_over_files_is_told_from_a_step_over_results() {
        for name in [
            "repository read",
            "AI review (all passes)",
            "agent finder, part 1 of 2",
            "agent finder, joints between parts",
            "audit pass[rust] 2/3",
            "scan pass rust chunk 1/2",
            "consensus audit 1 of 3",
        ] {
            assert!(is_over_files(name), "{name}");
        }
        for name in [
            "",
            "hour estimation",
            "group review",
            "rule fit",
            "auditability",
            "secret search over build output, vendored code and lockfiles",
        ] {
            assert!(!is_over_files(name), "{name}");
        }
    }

    #[test]
    fn only_the_part_whose_output_was_not_usable_is_that_part() {
        assert!(is_output_not_usable(
            "agent finder, part 2 of 2 (output not usable)"
        ));
        assert!(!is_output_not_usable(
            "agent finder, part 2 of 2 (rules not answered)"
        ));
        assert!(!is_output_not_usable("agent finder, part 2 of 2"));
    }
}
