//! Check files of projects that are gone.
//!
//! A version of the app from before checks does not know their folder, so when it deletes a project
//! the reviewer's questions stay behind. The next start of a version that does know it removes them
//! and says so. It asks the list of projects first and removes nothing when that list could not be
//! read: then nobody can say which projects are gone.
//!
//! A project that is missing from the list but still has its inspections, decisions or edits was not
//! deleted: a deletion removes those first. That is what a list looks like that was damaged and
//! started again. Its checks stay with the rest of its data.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The file stems of the projects `projects_file` lists. `None` when it could not be read as the
/// list of projects it should be.
fn listed(projects_file: &Path) -> Option<BTreeSet<String>> {
    #[derive(serde::Deserialize)]
    struct Listed {
        projects: Vec<Named>,
    }
    #[derive(serde::Deserialize)]
    struct Named {
        id: String,
    }
    let text = std::fs::read_to_string(projects_file).ok()?;
    let list: Listed = serde_json::from_str(&text).ok()?;
    Some(
        list.projects
            .iter()
            .map(|p| crate::inspections::file_stem(&p.id))
            .collect(),
    )
}

/// Remove from the data folder `data` the check files of the projects that were deleted, and say
/// which. Run before the store opens, so nothing of theirs is loaded.
pub fn remove(data: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(data.join("checks")) else {
        return Vec::new();
    };
    let has_data = |stem: &str| {
        ["inspections", "decisions", "edits"]
            .iter()
            .any(|store| data.join(store).join(format!("{stem}.json")).exists())
    };
    let Some(there) = listed(&data.join("projects.json")) else {
        tracing::warn!(
            "the list of projects could not be read, so no check file of a deleted project was \
             looked for"
        );
        return Vec::new();
    };
    let mut removed = Vec::new();
    for path in read.filter_map(Result::ok).map(|e| e.path()) {
        // `<stem>.json`, and what a stopped write or a damaged file leaves beside it.
        let stem = path.file_name().and_then(|n| n.to_str()).and_then(|name| {
            [".json", ".json.tmp", ".json.corrupt"]
                .iter()
                .find_map(|end| name.strip_suffix(end))
        });
        if stem.is_none_or(|stem| there.contains(stem) || has_data(stem)) {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                tracing::warn!(
                    file = %path.display(),
                    "removed the checks of a project that was deleted by an older version"
                );
                removed.push(path);
            }
            Err(e) => tracing::warn!(
                file = %path.display(),
                error = %e,
                "the checks of a deleted project could not be removed"
            ),
        }
    }
    removed.sort();
    removed
}
