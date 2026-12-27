//! The files of a package as the gate read them, each read and parsed once (#1715).
//!
//! Every check is a function of the package's files, and most of them want the same few files
//! parsed: the rows of `json/inspection.json`, the cells of the workbook. While a [`Pass`] lives,
//! [`json_of`], [`csv_of`] and the workbook readers of [`super::archive`] give every check the one
//! reading of the bytes it holds.
//!
//! # Why a check cannot be given another file's reading
//!
//! - Bytes are recognised by where they lie in memory. The pass borrows them for as long as it
//!   lives, so nothing else can lie there and they cannot change.
//! - Any other bytes (a copy, a file a check made itself) are not known to the pass and are read
//!   on the spot, as they are outside a pass.
//! - From one pass to the next a reading is kept by the SHA-256 of the exact bytes, with the one
//!   package it belongs to ([`Readings`]). A file that changed in between is read again.
//!
//! # Texts already searched
//!
//! The same text stands in up to eight files of a package. A search that found nothing in a text
//! finds nothing in it anywhere, so a pass remembers the exact text ([`nothing_in`]) and a check
//! goes on to the next one. A text with a hit is never remembered: each place it stands is searched
//! and reported in full.

use std::cell::RefCell;
use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use serde_json::Value;

use super::archive::Workbook;
use super::sweeps::Member;

/// One file, and what was read out of it so far.
#[derive(Default)]
struct File {
    json: OnceLock<Result<Arc<Value>, String>>,
    csv: OnceLock<Arc<Csv>>,
    workbook: OnceLock<Arc<Workbook>>,
}

/// The readings kept with one package, by the SHA-256 of the bytes.
#[derive(Default)]
pub(super) struct Readings {
    files: Mutex<HashMap<[u8; 32], Arc<File>>>,
    #[cfg(test)]
    pub(super) work: Arc<work::Counts>,
}

/// What the threads of one pass share.
pub(super) struct Shared {
    files: Vec<(Lies, Arc<File>)>,
    texts: Texts,
    #[cfg(test)]
    work: Arc<work::Counts>,
}

/// Where bytes lie in memory.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Lies {
    at: usize,
    len: usize,
}

impl Lies {
    fn of(bytes: &[u8]) -> Self {
        Self {
            at: bytes.as_ptr() as usize,
            len: bytes.len(),
        }
    }
}

thread_local! {
    /// The pass this thread is working in.
    static PASS: RefCell<Option<Arc<Shared>>> = const { RefCell::new(None) };
}

/// A thread's part in a pass; it leaves the pass when this is dropped.
#[must_use]
pub(super) struct Joined {
    before: Option<Arc<Shared>>,
}

impl Drop for Joined {
    fn drop(&mut self) {
        PASS.set(self.before.take());
    }
}

/// Work in the pass `shared` on this thread.
pub(super) fn join(shared: Option<Arc<Shared>>) -> Joined {
    Joined {
        before: PASS.replace(shared),
    }
}

/// The pass this thread is working in, to be [`join`]ed by the threads that help it.
pub(super) fn shared() -> Option<Arc<Shared>> {
    PASS.with_borrow(Clone::clone)
}

/// A pass over files that stay where they are while it lives.
#[must_use]
pub(super) struct Pass<'a> {
    _joined: Joined,
    _files: PhantomData<&'a [u8]>,
}

impl<'a> Pass<'a> {
    /// Begin a pass over `members`. What `readings` kept of the same bytes is used again.
    pub fn over(members: &[&Member<'a>], readings: &Readings) -> Self {
        let mut kept = readings
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let files = members
            .iter()
            .map(|m| {
                let file = kept.entry(m.sha256()).or_default();
                (Lies::of(m.bytes), Arc::clone(file))
            })
            .collect();
        Self {
            _joined: join(Some(Arc::new(Shared {
                files,
                texts: Texts::default(),
                #[cfg(test)]
                work: Arc::clone(&readings.work),
            }))),
            _files: PhantomData,
        }
    }
}

/// The reading of `bytes` this pass shares, or one of its own.
fn file_of(bytes: &[u8]) -> Arc<File> {
    let lies = Lies::of(bytes);
    PASS.with_borrow(|pass| {
        let files = &pass.as_ref()?.files;
        let (_, file) = files.iter().find(|(l, _)| *l == lies)?;
        Some(Arc::clone(file))
    })
    .unwrap_or_default()
}

/// `bytes` as a JSON document, or why they are none.
pub(super) fn json_of(bytes: &[u8]) -> Result<Arc<Value>, String> {
    file_of(bytes)
        .json
        .get_or_init(|| {
            count(Work::JsonRead, 1);
            serde_json::from_slice(bytes)
                .map(Arc::new)
                .map_err(|e| e.to_string())
        })
        .clone()
}

/// The workbook in `bytes`.
pub(super) fn workbook_of(bytes: &[u8]) -> Arc<Workbook> {
    Arc::clone(file_of(bytes).workbook.get_or_init(Arc::default))
}

/// The rows of a document: the document itself when it is a list, or the list under a key. It
/// holds the shared reading, so no row is copied.
#[derive(Clone)]
pub(super) struct Rows {
    doc: Arc<Value>,
    under: Option<&'static str>,
}

impl Rows {
    /// The rows of a document that is a list; any other document has none.
    pub fn of(doc: Arc<Value>) -> Self {
        Self { doc, under: None }
    }

    /// The list under `key`; a document without one has no rows.
    pub fn under(doc: Arc<Value>, key: &'static str) -> Self {
        Self {
            doc,
            under: Some(key),
        }
    }
}

impl Default for Rows {
    /// No rows.
    fn default() -> Self {
        Self::of(Arc::new(Value::Null))
    }
}

impl Deref for Rows {
    type Target = [Value];

    fn deref(&self) -> &[Value] {
        let list = match self.under {
            None => Some(&*self.doc),
            Some(key) => self.doc.get(key),
        };
        list.and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }
}

/// A CSV file as a reader that lets rows differ in length gives it.
#[derive(Default)]
pub(super) struct Csv {
    /// The first line; `None` when it cannot be read.
    pub headers: Option<csv::StringRecord>,
    /// The rows below it, up to the first that cannot be read.
    pub rows: Vec<csv::StringRecord>,
    /// Whether every row could be read.
    pub whole: bool,
}

/// `bytes` as a CSV file.
pub(super) fn csv_of(bytes: &[u8]) -> Arc<Csv> {
    let read = || {
        count(Work::CsvRead, 1);
        let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
        let Ok(headers) = reader.headers().cloned() else {
            return Arc::default();
        };
        let mut csv = Csv {
            headers: Some(headers),
            rows: Vec::new(),
            whole: true,
        };
        for record in reader.records() {
            match record {
                Ok(record) => csv.rows.push(record),
                Err(_) => {
                    csv.whole = false;
                    break;
                }
            }
        }
        Arc::new(csv)
    };
    Arc::clone(file_of(bytes).csv.get_or_init(read))
}

/// A CSV file whose rows all have as many cells as its header, or the first that does not.
pub(super) struct EvenCsv {
    csv: Arc<Csv>,
    /// The first row that cannot be read as one of the table (0 is the first below the header),
    /// and what the reader says of it.
    fault: Option<(usize, String)>,
}

impl EvenCsv {
    pub fn headers(&self) -> &csv::StringRecord {
        static NONE: OnceLock<csv::StringRecord> = OnceLock::new();
        self.csv
            .headers
            .as_ref()
            .unwrap_or_else(|| NONE.get_or_init(csv::StringRecord::new))
    }

    /// Every row, or the first fault.
    pub fn rows(&self) -> Result<&[csv::StringRecord], &(usize, String)> {
        self.fault.as_ref().map_or(Ok(&self.csv.rows), Err)
    }
}

/// `bytes` as a CSV table: what [`csv_of`] read when every row fits the header. A file with a row
/// that does not is read again by the reader that names it. `Err` is that reader's word on a header
/// it cannot read.
pub(super) fn even_csv_of(bytes: &[u8]) -> Result<EvenCsv, String> {
    let csv = csv_of(bytes);
    if let Some(headers) = &csv.headers {
        if csv.whole && csv.rows.iter().all(|r| r.len() == headers.len()) {
            return Ok(EvenCsv { csv, fault: None });
        }
    }
    let mut reader = csv::ReaderBuilder::new().from_reader(bytes);
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    let mut read = Csv {
        headers: Some(headers),
        ..Csv::default()
    };
    let mut fault = None;
    for (i, record) in reader.records().enumerate() {
        match record {
            Ok(record) => read.rows.push(record),
            Err(e) => {
                fault = Some((i, e.to_string()));
                break;
            }
        }
    }
    read.whole = fault.is_none();
    Ok(EvenCsv {
        csv: Arc::new(read),
        fault,
    })
}

// ---- texts already searched ---------------------------------------------------------------------

/// A search of one text whose answer depends on nothing but the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Search {
    /// The secret search, over the text and what it hides ([`super::secrets`]).
    Secrets,
    /// The words and characters of the text style check.
    Style,
    /// The marks around code of the text style check.
    CodeMarks,
    /// The words of the framework wording contract, before any is excused.
    ClaimWords,
    /// The operator-only names.
    OperatorOnly,
}

impl Search {
    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A text longer than this is not remembered: it is a whole file, which no other file repeats.
const LONGEST_REMEMBERED: usize = 64 * 1024;

const SHARDS: usize = 64;

/// The texts a search found nothing in, by the text itself: never by a digest of it, so no other
/// text can stand for it.
struct Texts {
    hasher: RandomState,
    shards: Vec<Mutex<HashMap<Box<str>, u8>>>,
}

impl Default for Texts {
    fn default() -> Self {
        Self {
            hasher: RandomState::new(),
            shards: std::iter::repeat_with(Mutex::default)
                .take(SHARDS)
                .collect(),
        }
    }
}

impl Texts {
    fn shard(&self, text: &str) -> &Mutex<HashMap<Box<str>, u8>> {
        let hash = self.hasher.hash_one(text);
        // The high bits: the maps are ordered by a hash of their own.
        &self.shards[(hash >> 58) as usize % SHARDS]
    }

    fn holds(&self, search: Search, text: &str) -> bool {
        self.shard(text)
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(text)
            .is_some_and(|found| found & search.bit() != 0)
    }

    fn remember(&self, search: Search, text: &str) {
        let mut shard = self
            .shard(text)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match shard.get_mut(text) {
            Some(found) => *found |= search.bit(),
            None => {
                shard.insert(text.into(), search.bit());
            }
        }
    }
}

/// Whether `search` finds nothing in `text`. `look` searches, and answers whether it found
/// nothing; it does not run when this pass has searched the same text and found nothing.
pub(super) fn nothing_in(search: Search, text: &str, look: impl FnOnce() -> bool) -> bool {
    if text.is_empty() || text.len() > LONGEST_REMEMBERED {
        count(Work::Searched(search), 1);
        return look();
    }
    // The pass is not borrowed while `look` runs: a search may ask for another one.
    let Some(pass) = shared() else {
        return look();
    };
    if pass.texts.holds(search, text) {
        return true;
    }
    count(Work::Searched(search), 1);
    let nothing = look();
    if nothing {
        pass.texts.remember(search, text);
    }
    nothing
}

// ---- the work, for the tests that bound it --------------------------------------------------------

/// A piece of work that grows with the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    /// A JSON file parsed.
    JsonRead,
    /// A CSV file parsed.
    CsvRead,
    /// A workbook unpacked.
    WorkbookUnpacked,
    /// The cells of a workbook read out of its sheets.
    CellsRead,
    /// A text searched.
    Searched(Search),
    /// A row looked at by a check that compares rows with each other.
    RowCompared,
}

/// Count `n` pieces of `work` for the pass this thread is in. Only a test build counts.
#[inline]
pub(super) fn count(work: Work, n: usize) {
    #[cfg(test)]
    PASS.with_borrow(|pass| {
        if let Some(pass) = pass {
            pass.work.add(work, n);
        }
    });
    #[cfg(not(test))]
    let _ = (work, n);
}

#[cfg(test)]
pub(super) mod work {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::Work;

    /// How much of each piece of work one package took.
    #[derive(Default)]
    pub(in super::super) struct Counts(Mutex<BTreeMap<String, usize>>);

    impl Counts {
        pub(super) fn add(&self, work: Work, n: usize) {
            *self
                .0
                .lock()
                .expect("counted")
                .entry(format!("{work:?}"))
                .or_insert(0) += n;
        }

        pub fn of(&self, work: Work) -> usize {
            let counts = self.0.lock().expect("counted");
            counts.get(&format!("{work:?}")).copied().unwrap_or(0)
        }

        pub fn all(&self) -> BTreeMap<String, usize> {
            self.0.lock().expect("counted").clone()
        }
    }
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
