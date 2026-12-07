//! The Agent Pack's seed (`--variant pack`, #773): the project the pack's click-through tests open.
//!
//! It is the `clean` project (one sealed inspection, every held row released) with three changes:
//!
//! - the project is a made-up client's, [`PROJECT_NAME`], on a client engagement (the pack is
//!   what a client receives, and a client engagement is where the app will refuse every push, #512);
//! - its one repository is the sample, [`SAMPLE_REPO`], and the inspection read it;
//! - the sample's clone holds, beside the code the findings point at, the files a coding tool
//!   reads that a client typically already has ([`SAMPLE_FILES`]): an `AGENTS.md`, a Claude Code
//!   settings file with one allow entry of the client's own, a pull request template and a
//!   `CODEOWNERS`. The pack's preview merges into these and its check compares against them.
//!
//! Every name is made up and nothing here is shaped like a secret. The commit carries the seed's
//! fixed identity and the fixture's date, so two seeds give the same commit id and the same stores.
//! The sample is the seed's own until the sample repository of #556 replaces it.

use super::Fixture;

/// The client project's name, as the Projects home lists it.
pub const PROJECT_NAME: &str = "Acme";

/// The sample repository, as the project and its inspection name it.
pub const SAMPLE_REPO: &str = "acme/agent-pack-sample";

/// The files of the sample that a coding tool reads, path and text, committed with the code the
/// inspection's findings point at.
pub const SAMPLE_FILES: &[(&str, &str)] = &[
    (
        "AGENTS.md",
        "# Working in this repository\n\
         \n\
         This file is for the coding assistants the team uses.\n\
         \n\
         - Run the tests before you open a pull request.\n\
         - Keep changes small and describe them in the pull request.\n\
         - Ask before you add a dependency.\n",
    ),
    (
        ".claude/settings.json",
        "{\n  \"permissions\": {\n    \"allow\": [\"Bash(rm -rf:*)\"]\n  }\n}\n",
    ),
    (
        ".github/pull_request_template.md",
        "## What changed\n\
         \n\
         ## How it was tested\n",
    ),
    ("CODEOWNERS", "* @acme/maintainers\n"),
];

/// Make the fixture's project the pack's: its name and its one repository.
pub(super) fn adopt(fixture: &mut Fixture) {
    fixture.run.project.name = PROJECT_NAME.to_string();
    fixture.run.project.repos = vec![SAMPLE_REPO.to_string()];
}
