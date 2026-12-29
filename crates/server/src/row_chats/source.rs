//! The conversations that go with a repository's source ([`crate::client_source::delete`]).
//!
//! An answer can quote lines of the client's files that stand in no finding. So the deletion of a
//! repository's source removes the project's conversations about its rows. A file that did not
//! parse and was put aside, or was half written, cannot be told apart by repository: it goes too.

use std::path::PathBuf;

use camerata_api_types::row_chat::RowChat;

use super::{RowChatError, RowChatStore};
use crate::client_source::PurgeOutcome;

/// A row that names no repository is taken for one of this repository.
fn is_of(chat: &RowChat, repo: &str) -> bool {
    chat.row.repo.is_empty() || chat.row.repo.eq_ignore_ascii_case(repo)
}

impl RowChatStore {
    /// How many bytes the project holds in conversations about rows of `repo`.
    pub(crate) fn bytes_of_repo(&self, project_id: &str, repo: &str) -> u64 {
        let held = self.read(project_id, |p| {
            let of_repo = p.chats.iter().filter(|c| is_of(c, repo));
            of_repo
                .map(|c| serde_json::to_vec(c).map_or(0, |json| json.len() as u64))
                .sum::<u64>()
        });
        let aside = self.leftovers(project_id).unwrap_or_default();
        let aside = aside.iter().filter_map(|f| std::fs::metadata(f).ok());
        held.unwrap_or_default() + aside.map(|m| m.len()).sum::<u64>()
    }

    /// The project's files beside its own: those that were put aside, and a write that never ended.
    pub(crate) fn leftovers(&self, project_id: &str) -> std::io::Result<Vec<PathBuf>> {
        let Some(file) = self.file_for(project_id) else {
            return Ok(Vec::new());
        };
        let mut found = super::put_aside(&file)?;
        let half = file.with_extension("json.tmp");
        if std::fs::symlink_metadata(&half).is_ok() {
            found.push(half);
        }
        Ok(found)
    }

    /// Delete the conversations about rows of `repo`. `remove` takes one file off the disk.
    /// Blocking.
    pub(crate) fn delete_repo(
        &self,
        project_id: &str,
        repo: &str,
        remove: impl Fn(&std::path::Path) -> PurgeOutcome,
    ) -> PurgeOutcome {
        // Read first: that can put a damaged file aside, which is then one of the leftovers.
        let any = |p: &super::ProjectChats| p.chats.iter().any(|c| is_of(c, repo));
        let gone = self.read(project_id, any).and_then(|any| match any {
            true => self.write(project_id, |p| {
                p.chats.retain(|c| !is_of(c, repo));
                Ok(true)
            }),
            false => Ok(false),
        });
        let mut removed = match gone {
            Ok(removed) => removed,
            Err(e) => return failed(&e),
        };
        let leftovers = match self.leftovers(project_id) {
            Ok(files) => files,
            Err(e) => return failed(&RowChatError::Unreadable(e)),
        };
        for file in leftovers {
            match remove(&file) {
                PurgeOutcome::Removed => removed = true,
                PurgeOutcome::AlreadyAbsent => {}
                left => return left,
            }
        }
        match removed {
            true => PurgeOutcome::Removed,
            false => PurgeOutcome::AlreadyAbsent,
        }
    }
}

fn failed(e: &RowChatError) -> PurgeOutcome {
    PurgeOutcome::Failed {
        error: e.to_string(),
    }
}
