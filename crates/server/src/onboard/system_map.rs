//! The system map of an inspection (#1674): each repository is read right after its files are, and
//! the maps are joined when all are done. No model call, no finding and no text for the client.
//!
//! Whatever goes wrong here is said in the map and never stops the inspection.

use std::panic::{catch_unwind, AssertUnwindSafe};

use camerata_api_types::system_map::SystemMap;
use camerata_checks::arch_checker::RepoView;
use camerata_checks::system_map::{join, read_repository, RepositoryMap};

/// The files of one repository, by path.
type Files = Vec<(String, String)>;

/// The maps of the repositories read so far.
#[derive(Default)]
pub(super) struct Maps(Vec<(String, RepositoryMap)>);

impl Maps {
    /// Read the map of `repo` away from the async workers and hand its files back. `left_out`
    /// names the files that the inspection does not read.
    pub(super) async fn read(&mut self, repo: &str, files: Files, left_out: Vec<String>) -> Files {
        let spec = repo.to_string();
        let files = std::sync::Arc::new(files);
        let shared = files.clone();
        let read = tokio::task::spawn_blocking(move || {
            let view = RepoView {
                spec: &spec,
                files: &shared,
            };
            catch_unwind(AssertUnwindSafe(|| read_repository(&view, &left_out))).ok()
        })
        .await;
        match read {
            Ok(Some(map)) => self.0.push((repo.to_string(), map)),
            _ => tracing::error!(repo, "the system map of a repository could not be read"),
        }
        // The task is over, so this is the only owner left and nothing is copied.
        std::sync::Arc::try_unwrap(files).unwrap_or_else(|shared| (*shared).clone())
    }

    /// The map of the whole app. A repository that was asked for and has no map is said to be not
    /// read.
    pub(super) fn finish<'a>(self, asked: impl Iterator<Item = &'a str>) -> Option<SystemMap> {
        let mut missing: Vec<&str> = asked
            .filter(|repo| !repo.is_empty() && !self.0.iter().any(|(read, _)| read == repo))
            .collect();
        let read: Vec<String> = self.0.iter().map(|(repo, _)| repo.clone()).collect();
        let mut maps: Vec<RepositoryMap> = self.0.into_iter().map(|(_, map)| map).collect();
        maps.extend(missing.iter().map(|repo| RepositoryMap::not_read(repo)));
        match join(maps) {
            Ok(map) => Some(map),
            Err(fault) => {
                tracing::error!(?fault, "the system map does not hold together");
                missing.extend(read.iter().map(String::as_str));
                join(missing.into_iter().map(RepositoryMap::not_read).collect()).ok()
            }
        }
    }
}
