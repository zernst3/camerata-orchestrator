//! The filter commands a repository's own configuration defines, switched off.
//!
//! A filter driver (`filter.<name>.clean`, `smudge` and `process`) is a command git runs on a
//! file's content whenever it compares or writes the working tree. A folder handed to Camerata
//! brings its own `.git/config`, so a driver there is the client's command, not the operator's.
//! Every read through gitoxide ([`super::git::open_trusted`]) and every system `git` Camerata
//! starts in a folder ([`crate::workspace::git_command`]) leaves those out. A driver the operator
//! set up for the whole machine (`git lfs install`) is not the repository's and keeps working,
//! under the operator's command even when the repository names another one for it.

use std::ffi::OsString;
use std::path::Path;

use gix::config::Source;

const FILTER: &str = "filter";
/// What a driver consists of, with the value that switches each part off.
const PARTS: [(&str, &str); 4] = [
    ("clean", ""),
    ("smudge", ""),
    ("process", ""),
    ("required", "false"),
];

/// Remove every `filter` section that comes from `repo`'s own configuration (the files it
/// includes too) from the configuration in memory. The files are not changed. Returns the names
/// of the drivers those sections define.
pub(crate) fn switch_off(repo: &mut gix::Repository) -> Vec<gix::bstr::BString> {
    let own: Vec<_> = repo
        .config_snapshot()
        .plumbing()
        .sections_and_ids()
        .filter(|(section, _)| {
            matches!(section.meta().source, Source::Local | Source::Worktree)
                && section
                    .header()
                    .name()
                    .eq_ignore_ascii_case(FILTER.as_bytes())
        })
        .map(|(section, id)| {
            (
                section.header().subsection_name().map(ToOwned::to_owned),
                id,
            )
        })
        .collect();
    if own.is_empty() {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut config = repo.config_snapshot_mut();
    for (name, id) in own {
        config.remove_section_by_id(id);
        names.extend(name);
    }
    names.sort();
    names.dedup();
    names
}

/// The arguments and variables that make a system `git` started in `dir` leave out the drivers of
/// the repository `dir` belongs to: `--config-env` outranks the repository's configuration and
/// takes a name with any character in it. Empty when `dir` is in no repository or the repository
/// defines no driver.
pub(crate) fn for_system_git(dir: &Path) -> Vec<(OsString, String, String)> {
    let Some(mut repo) = camerata_checks::repo_path::absolute_for_gix(dir)
        .ok()
        .and_then(|dir| gix::discover(dir).ok())
    else {
        return Vec::new();
    };
    let names = switch_off(&mut repo);
    let config = repo.config_snapshot();
    let mut out = Vec::new();
    for name in names {
        let Ok(name_as_given) = gix::path::from_bstr(gix::bstr::BStr::new(&name)) else {
            continue;
        };
        for (part, off) in PARTS {
            // The operator's own value for this driver, when there is one.
            let value = config
                .plumbing()
                .string_by(FILTER, Some(name.as_ref()), part)
                .map_or_else(|| off.to_string(), |v| v.to_string());
            let variable = format!("CAMERATA_GIT_FILTER_{}", out.len());
            let mut arg = OsString::from("--config-env=filter.");
            arg.push(name_as_given.as_os_str());
            arg.push(format!(".{part}={variable}"));
            out.push((arg, variable, value));
        }
    }
    out
}
