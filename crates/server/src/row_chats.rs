//! The chat conversations a reviewer holds about single rows of the review: one file per project
//! under `<data dir>/camerata/row-chats/`, beside the decisions.
//!
//! They are the person's own working material. No export, ticket or log reads this store, a
//! project's settings backup does not hold it, and the deletion of a project removes it
//! ([`crate::client_source`]). Every text goes through the redaction of known secrets before it
//! is written, whatever the feature flag says, as for the chat itself. Nothing here calls a model.
//!
//! A question is written before it is sent, and its answer when it comes, by the ids the store
//! gave them. So an answer lands on the question it belongs to wherever the person is by then, a
//! question whose answer never came stays there unanswered, and an answer to a conversation that
//! was deleted meanwhile finds nothing to write to. Ids are never used twice in a project.
//!
//! The deletion of a project closes it here first ([`RowChatStore::close`]). Every write looks at
//! that under the lock it writes with, so none can bring the file back after it was removed. The
//! deletion of a repository's source takes the conversations about its rows ([`source`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use camerata_api_types::row_chat::{
    take_out, ChatId, ChatRow, ExchangeId, RowAnswer, RowChat, RowExchange,
};
use serde::{Deserialize, Serialize};

use crate::onboard::redact::redact_visible;

mod looked_at;
pub(crate) mod places;
pub(crate) mod routes;
pub(crate) mod source;

const FILE_VERSION: u32 = 1;
/// The ending of a file that did not parse. A second one gets a number behind it.
const PUT_ASIDE: &str = "json.corrupt";

/// Why the store refused. The words are for the person; none of them quotes a conversation.
#[derive(Debug, thiserror::Error)]
pub enum RowChatError {
    #[error("The saved conversations of this project could not be read ({0}).")]
    Unreadable(std::io::Error),
    #[error("The conversation could not be saved ({0}).")]
    NotSaved(std::io::Error),
    #[error("This project is being deleted, so nothing more is saved for it.")]
    Closed,
    #[error("This conversation is not there any more.")]
    NoSuchChat,
    #[error("This question is not there any more.")]
    NoSuchQuestion,
}

/// One project's file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ProjectChats {
    version: u32,
    project_id: String,
    /// The number the next id takes.
    #[serde(default)]
    next: u64,
    #[serde(default)]
    chats: Vec<RowChat>,
}

impl ProjectChats {
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn chat(&mut self, id: &ChatId) -> Result<&mut RowChat, RowChatError> {
        self.chats
            .iter_mut()
            .find(|c| c.id == *id)
            .ok_or(RowChatError::NoSuchChat)
    }
}

/// A question about to be sent.
pub struct NewQuestion<'a> {
    /// The conversation it goes on; `None` starts one.
    pub chat: Option<&'a ChatId>,
    /// The unanswered question this one asks again: it leaves its place.
    pub again: Option<&'a ExchangeId>,
    pub row: ChatRow,
    pub question: &'a str,
    /// The inspection the row was read from.
    pub inspection: &'a str,
    /// The line the conversation was about so far, when `row` can be another place.
    pub line_before: Option<usize>,
    /// RFC 3339, UTC.
    pub now: &'a str,
}

/// What is held in memory, all of it under one lock.
#[derive(Debug, Default)]
struct Held {
    /// Read from disk at a project's first use.
    projects: BTreeMap<String, ProjectChats>,
    /// The projects that take no more writes.
    closed: BTreeSet<String>,
}

/// See the module docs. `Clone` shares the same store.
#[derive(Debug, Clone, Default)]
pub struct RowChatStore {
    dir: Option<Arc<PathBuf>>,
    mem: Arc<Mutex<Held>>,
    links: Arc<Mutex<HashMap<String, places::Links>>>,
}

impl RowChatStore {
    /// An in-memory store.
    pub fn new() -> Self {
        Self::default()
    }

    /// The store kept in `dir`.
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: Some(Arc::new(dir.into())),
            ..Self::default()
        }
    }

    /// The file one project's conversations are kept in, if the store is file-backed.
    pub fn file_for(&self, project_id: &str) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        Some(dir.join(format!(
            "{}.json",
            crate::inspections::file_stem(project_id)
        )))
    }

    /// Take no more writes for `project_id` and drop what is held of it in memory; the caller
    /// then removes the file. A write that has begun is done before this returns. The project is
    /// open again when the answer is dropped, unless it is gone for good ([`Closing::for_good`]).
    #[must_use]
    pub fn close(&self, project_id: &str) -> Closing {
        let mut held = self.lock();
        held.closed.insert(project_id.to_string());
        held.projects.remove(project_id);
        locked(&self.links).remove(project_id);
        Closing {
            store: self.clone(),
            project_id: project_id.to_string(),
            for_good: false,
        }
    }

    /// Every conversation of the project, and whether a damaged file of it was put aside. That is
    /// said for as long as the file is there.
    pub fn list(&self, project_id: &str) -> Result<(Vec<RowChat>, bool), RowChatError> {
        let chats = self.read(project_id, |p| p.chats.clone())?;
        let file = self.file_for(project_id);
        let aside = file.map(|f| put_aside(&f)).transpose();
        let aside = aside.map_err(RowChatError::Unreadable)?;
        Ok((chats, aside.is_some_and(|files| !files.is_empty())))
    }

    /// Keep a question that is about to be sent.
    pub fn ask(
        &self,
        project_id: &str,
        new: NewQuestion<'_>,
    ) -> Result<(ChatId, ExchangeId), RowChatError> {
        self.write(project_id, |p| {
            let id = match new.chat {
                Some(id) => p.chat(id)?.id.clone(),
                None => ChatId(format!("chat-{:06}", p.number())),
            };
            let exchange = RowExchange {
                id: ExchangeId(format!("question-{:06}", p.number())),
                question: redact_visible(new.question).into_owned(),
                asked_at: new.now.to_string(),
                inspection: new.inspection.to_string(),
                line_before: new.line_before,
                answer: None,
            };
            let asked = (id.clone(), exchange.id.clone());
            match p.chats.iter_mut().find(|c| c.id == id) {
                Some(chat) => {
                    chat.row = new.row;
                    chat.exchanges.push(exchange);
                    let again = |e: &RowExchange| e.answer.is_none() && Some(&e.id) == new.again;
                    take_out(&mut chat.exchanges, again, |e| &mut e.line_before);
                }
                None => p.chats.push(RowChat {
                    id,
                    row: new.row,
                    exchanges: vec![exchange],
                }),
            }
            Ok(asked)
        })
    }

    /// Write the answer to a kept question. Written again when its summary is there.
    pub fn answer(
        &self,
        project_id: &str,
        chat: &ChatId,
        exchange: &ExchangeId,
        answer: RowAnswer,
    ) -> Result<(), RowChatError> {
        let clean = |t: &str| redact_visible(t).into_owned();
        let answer = RowAnswer {
            text: clean(&answer.text),
            summary: answer.summary.as_deref().map(clean),
            sent: answer.sent,
            looked_at: answer.looked_at.map(looked_at::kept),
        };
        self.write(project_id, |p| {
            p.chat(chat)?
                .exchanges
                .iter_mut()
                .find(|e| e.id == *exchange)
                .ok_or(RowChatError::NoSuchQuestion)?
                .answer = Some(answer);
            Ok(())
        })
    }

    pub fn delete(&self, project_id: &str, chat: &ChatId) -> Result<(), RowChatError> {
        self.write(project_id, |p| {
            p.chat(chat)?;
            p.chats.retain(|c| c.id != *chat);
            Ok(())
        })
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        locked(&self.mem)
    }

    fn read<R>(
        &self,
        project_id: &str,
        look: impl FnOnce(&ProjectChats) -> R,
    ) -> Result<R, RowChatError> {
        let mut held = self.lock();
        Ok(look(self.loaded(&mut held.projects, project_id)?))
    }

    /// Change a copy, write it, then hold it: a write that fails leaves everything as it was.
    fn write<R>(
        &self,
        project_id: &str,
        change: impl FnOnce(&mut ProjectChats) -> Result<R, RowChatError>,
    ) -> Result<R, RowChatError> {
        let mut held = self.lock();
        if held.closed.contains(project_id) {
            return Err(RowChatError::Closed);
        }
        let now = self.loaded(&mut held.projects, project_id)?;
        let mut next = now.clone();
        let out = change(&mut next)?;
        if let Some(file) = self.file_for(project_id) {
            save(&file, &next).map_err(RowChatError::NotSaved)?;
        }
        *now = next;
        Ok(out)
    }

    /// The project's conversations, read from its file the first time. A file that cannot be read
    /// is an error, never an empty list that the next write would put in its place. One that does
    /// not parse is put aside first.
    fn loaded<'a>(
        &self,
        mem: &'a mut BTreeMap<String, ProjectChats>,
        project_id: &str,
    ) -> Result<&'a mut ProjectChats, RowChatError> {
        if !mem.contains_key(project_id) {
            let fresh = ProjectChats {
                version: FILE_VERSION,
                project_id: project_id.to_string(),
                ..ProjectChats::default()
            };
            let found = match self.file_for(project_id) {
                Some(file) => open(&file, fresh).map_err(RowChatError::Unreadable)?,
                None => fresh,
            };
            mem.insert(project_id.to_string(), found);
        }
        Ok(mem.entry(project_id.to_string()).or_default())
    }
}

/// A project whose deletion is going on ([`RowChatStore::close`]).
#[derive(Debug)]
pub struct Closing {
    store: RowChatStore,
    project_id: String,
    for_good: bool,
}

impl Closing {
    /// The project is deleted: nothing is ever written for it again.
    pub fn for_good(mut self) {
        self.for_good = true;
    }
}

impl Drop for Closing {
    fn drop(&mut self) {
        let mut held = self.store.lock();
        // Read again from what the deletion left on disk.
        held.projects.remove(&self.project_id);
        if !self.for_good {
            held.closed.remove(&self.project_id);
        }
    }
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn open(file: &Path, fresh: ProjectChats) -> std::io::Result<ProjectChats> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(fresh),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice::<ProjectChats>(&bytes) {
        Ok(p) if p.project_id == fresh.project_id => Ok(p),
        parsed => {
            // The place only: a parse error can quote the text it stopped at.
            let line = parsed.err().map_or(0, |e| e.line());
            let aside = free_name(file)?;
            std::fs::rename(file, &aside)?;
            tracing::warn!(file = %file.display(), line, moved_to = %aside.display(), "a file of row conversations did not parse; it was put aside");
            // An id is never used twice in a project, and nobody knows which ones that file had. No
            // project ever counts as far as the milliseconds since 1970.
            let next = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or_default();
            Ok(ProjectChats { next, ..fresh })
        }
    }
}

/// The copies of `file` that were put aside because they did not parse.
fn put_aside(file: &Path) -> std::io::Result<Vec<PathBuf>> {
    let first = file.with_extension(PUT_ASIDE);
    let (Some(dir), Some(name)) = (file.parent(), first.file_name().and_then(|n| n.to_str()))
    else {
        return Ok(Vec::new());
    };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?.file_name();
        let rest = entry.to_str().and_then(|n| n.strip_prefix(name));
        if rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-')) {
            found.push(dir.join(entry));
        }
    }
    found.sort();
    Ok(found)
}

/// A name for one more copy of `file`: an earlier copy is never replaced.
fn free_name(file: &Path) -> std::io::Result<PathBuf> {
    let taken = put_aside(file)?;
    let numbered = (2..).map(|n: usize| file.with_extension(format!("{PUT_ASIDE}-{n}")));
    let mut names = std::iter::once(file.with_extension(PUT_ASIDE)).chain(numbered);
    let free = names.find(|name| !taken.contains(name));
    free.ok_or_else(|| std::io::Error::other("no name is free"))
}

fn save(file: &Path, chats: &ProjectChats) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec(chats).map_err(std::io::Error::other)?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, file)
}

#[cfg(test)]
mod deletion_tests;
#[cfg(test)]
mod tests;
