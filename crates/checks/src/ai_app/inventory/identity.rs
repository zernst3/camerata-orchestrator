//! Stable entry identity: what an entry id is made from, and why.
//!
//! # The rule
//!
//! An entry id is derived from exactly four things:
//!
//! 1. the entry kind (a model call site, or a vector store construction);
//! 2. the file, as a normalized repository-relative path ([`RepoPath`]);
//! 3. the enclosing scope: the module top level, or the chain of enclosing function names
//!    from outermost to innermost ([`Scope`]);
//! 4. the entry's ordinal inside that scope: 0 for the first entry of that kind in source
//!    order, 1 for the second, and so on.
//!
//! Those four are written as length-prefixed fields after a version tag
//! ([`IDENTITY_VERSION`]) and hashed with SHA-256. The id is a kind prefix followed by the
//! first 16 hex digits: `call-1a2b3c4d5e6f7a8b` or `store-...`.
//!
//! # Why these inputs and not others
//!
//! - **No line number.** The id is the key a later re-inspection matches on (the monthly AI
//!   surface diff, #731). A call that moves down five lines because someone added an import is
//!   the same call, so its id must not change. The ordinal inside the function keeps two calls in
//!   one function apart without a line number.
//! - **The function name is in it.** A renamed function gives every call in it a new id. Keeping
//!   ids across a rename needs fuzzy matching, which can silently merge two real call sites; the
//!   agent default on #457, accepted by the owner on 2026-11-27, is that a rename is a new entry.
//!   Moving a call into another function or another file is a new entry for the same reason.
//! - **No absolute path, no machine, no time.** The path is relative to the repository root
//!   and normalized, so the same repository checked out under two different folders on two
//!   machines gives the same ids. [`RepoPath`] refuses an absolute path outright.
//! - **No repository name.** A repository's label can be a local folder, which differs by
//!   machine. An id is unique within one repository's map; across repositories the key is the
//!   pair (repository, id).
//! - **No hash map order.** The ordinal comes from sorting entries by position (line, then
//!   column), never from the order an extractor happened to find them in.
//!
//! # Naming functions that have no name
//!
//! Express-style files register many anonymous handlers side by side
//! (`app.get("/chat", async (req, res) => ...)`). If they all shared one anonymous scope, a
//! handler added above would shift the ordinal, and so the id, of every call below it. So an
//! anonymous function passed as an argument to a call is named by that call: the callee as
//! written (white space dropped) and the call's first string literal argument, cut at
//! [`CALLBACK_ARGUMENT_MAX_CHARS`] characters: `app.get("/chat")`, or `app.use()` when there is
//! no string argument ([`Scope::callback_segment`]). Only a function that is neither named nor
//! passed to a call is [`ANONYMOUS`]. Where two siblings still get the same name (two
//! `app.use()` handlers), the ordinal tells their entries apart, as before.
//!
//! # What still changes an id, on purpose
//!
//! Reordering two calls inside one function swaps their ordinals, so their ids swap. Adding a
//! new call above an existing one in the same function shifts the existing one's ordinal. Both
//! read as "the function's AI calls changed", which is true. Calls in other functions and other
//! files keep their ids. Changing a handler's route or method gives its calls new ids, like a
//! rename.
//!
//! # Changing this rule
//!
//! Any change to what goes into an id bumps [`IDENTITY_VERSION`]. A delta between two maps
//! compares ids only when both maps carry the same identity version.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

/// The version of the identity rule above. Part of every id's hash input, and written into
/// every map, so ids from two different rules are never compared as if they matched.
pub const IDENTITY_VERSION: u32 = 1;

/// How many hex digits of the SHA-256 digest an id keeps (64 bits). Ids only need to be unique
/// within one repository's map.
const ID_HEX_DIGITS: usize = 16;

/// A file path relative to the repository root, normalized: forward slashes, no leading `./`,
/// no `.` segments, no empty segments. An absolute path or a `..` segment is refused, so a
/// machine-specific folder can never reach an id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RepoPath(String);

/// Why a path could not be used as a [`RepoPath`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepoPathError {
    #[error("the path is empty")]
    Empty,
    #[error("the path is absolute; the map holds paths relative to the repo only")]
    Absolute,
    #[error("the path leaves the repo through '..'")]
    ParentSegment,
    #[error("the path is not inside the repo root")]
    OutsideRoot,
}

impl RepoPath {
    /// Normalize a repository-relative path. Refuses an absolute path (a leading `/` or `\`, or
    /// a Windows drive such as `C:`) and any `..` segment.
    pub fn new(path: &str) -> Result<Self, RepoPathError> {
        let unified = path.replace('\\', "/");
        if unified.starts_with('/') || has_drive_prefix(&unified) {
            return Err(RepoPathError::Absolute);
        }
        let mut segments = Vec::new();
        for segment in unified.split('/') {
            match segment {
                "" | "." => continue,
                ".." => return Err(RepoPathError::ParentSegment),
                other => segments.push(other),
            }
        }
        if segments.is_empty() {
            return Err(RepoPathError::Empty);
        }
        Ok(RepoPath(segments.join("/")))
    }

    /// The repository-relative path of `path`, a file under `root`. Both may be absolute; only
    /// the part below `root` is kept, so the same file under two different checkout folders
    /// gives the same [`RepoPath`].
    pub fn relative_to(root: &str, path: &str) -> Result<Self, RepoPathError> {
        let root = root.replace('\\', "/");
        let root = root.trim_end_matches('/');
        let path = path.replace('\\', "/");
        let rest = path
            .strip_prefix(root)
            .filter(|rest| rest.starts_with('/'))
            .ok_or(RepoPathError::OutsideRoot)?;
        RepoPath::new(rest.trim_start_matches('/'))
    }

    /// The normalized path.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn has_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

impl TryFrom<String> for RepoPath {
    type Error = RepoPathError;
    fn try_from(path: String) -> Result<Self, Self::Error> {
        RepoPath::new(&path)
    }
}

impl From<RepoPath> for String {
    fn from(path: RepoPath) -> Self {
        path.0
    }
}

impl fmt::Display for RepoPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where an entry sits inside its file: the module top level, or a function.
///
/// For a function, the [`FunctionPath`] is the chain of enclosing names from outermost to
/// innermost, as the extractor reads them from the code: `["ChatService", "reply"]` for a
/// method, `["handler", "summarize"]` for a nested function. The conventions every extractor
/// follows:
///
/// - a class or object that holds a method is one segment, the method another;
/// - a function bound to a name (`const handler = async () => {}`) takes that name;
/// - an anonymous function passed as an argument to a call is named by that call
///   ([`Scope::callback_segment`]): `app.get("/chat", async (req, res) => ...)` is the segment
///   `app.get("/chat")`, so a handler added above it does not change its entries' ids;
/// - any other function with no name is the segment [`ANONYMOUS`];
/// - two siblings with the same segment share the scope, and their entries are told apart by
///   the ordinal.
///
/// A function scope is never empty and never holds a blank name, whichever way it is made:
/// [`Scope::function`] and the JSON reader both turn an empty chain into [`Scope::Module`] and
/// a blank name into [`ANONYMOUS`], and [`FunctionPath`] cannot be built any other way. Without
/// that, top-level code could hash to two different ids.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "ScopeWire", into = "ScopeWire")]
pub enum Scope {
    /// Code at the top level of the file, outside every function.
    Module,
    /// Code inside a function.
    Function { path: FunctionPath },
}

/// The chain of enclosing function names of a [`Scope::Function`], outermost first. Never
/// empty and never a blank name: its field is private, so it is made only by
/// [`Scope::function`] or the JSON reader.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FunctionPath(Vec<String>);

impl FunctionPath {
    /// The names, outermost first.
    pub fn segments(&self) -> &[String] {
        &self.0
    }
}

/// How a [`Scope`] is written: `{"kind": "module"}` or `{"kind": "function", "path": [...]}`.
/// Reading goes through [`Scope::function`], so an empty or blank path is normalized.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind")]
enum ScopeWire {
    #[serde(rename = "module")]
    Module,
    #[serde(rename = "function")]
    Function { path: Vec<String> },
}

impl From<ScopeWire> for Scope {
    fn from(wire: ScopeWire) -> Self {
        match wire {
            ScopeWire::Module => Scope::Module,
            ScopeWire::Function { path } => Scope::function(path),
        }
    }
}

impl From<Scope> for ScopeWire {
    fn from(scope: Scope) -> Self {
        match scope {
            Scope::Module => ScopeWire::Module,
            Scope::Function { path } => ScopeWire::Function { path: path.0 },
        }
    }
}

/// The segment name for a function with no name that is not passed to a call.
pub const ANONYMOUS: &str = "<anonymous>";

/// How many characters of a call's first string argument name a callback passed to it
/// ([`Scope::callback_segment`]). Part of the identity rule: changing it bumps
/// [`IDENTITY_VERSION`]. It also bounds how much of a client literal (a route path, an event
/// name) the map holds.
pub const CALLBACK_ARGUMENT_MAX_CHARS: usize = 64;

impl Scope {
    /// A function scope from its enclosing names, outermost first. An empty chain is the module
    /// top level; a blank name becomes [`ANONYMOUS`].
    pub fn function<I, S>(path: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let path: Vec<String> = path
            .into_iter()
            .map(|segment| {
                let segment = segment.into();
                if segment.trim().is_empty() {
                    ANONYMOUS.to_string()
                } else {
                    segment
                }
            })
            .collect();
        if path.is_empty() {
            Scope::Module
        } else {
            Scope::Function {
                path: FunctionPath(path),
            }
        }
    }

    /// The segment name of an anonymous function passed as an argument to a call: the callee
    /// as written with its white space dropped, then the call's first string literal argument in
    /// double quotes, cut at [`CALLBACK_ARGUMENT_MAX_CHARS`] characters, or `()` when it has
    /// none. `app.get("/chat", async (req, res) => ...)` gives `app.get("/chat")`;
    /// `app.use(async (req, res, next) => ...)` gives `app.use()`. A blank callee gives
    /// [`ANONYMOUS`].
    ///
    /// The name keeps an Express-style handler's id when another handler is added above it.
    /// Two callbacks that get the same name share the scope and are told apart by the ordinal.
    pub fn callback_segment(callee: &str, first_string_argument: Option<&str>) -> String {
        let callee: String = callee.chars().filter(|c| !c.is_whitespace()).collect();
        if callee.is_empty() {
            return ANONYMOUS.to_string();
        }
        match first_string_argument {
            Some(argument) => {
                let argument: String = argument.chars().take(CALLBACK_ARGUMENT_MAX_CHARS).collect();
                format!("{callee}(\"{argument}\")")
            }
            None => format!("{callee}()"),
        }
    }

    /// The scope as a reader sees it: `module top level`, or the names joined with `.`.
    pub fn display_text(&self) -> String {
        match self {
            Scope::Module => "module top level".to_string(),
            Scope::Function { path } => path.segments().join("."),
        }
    }
}

/// The kinds of map entry that carry an id. Part of the id's hash input, so a call site and a
/// store at the same place never share an id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntryKind {
    /// A model call site.
    Call,
    /// A vector store construction.
    Store,
}

impl EntryKind {
    fn tag(self) -> &'static str {
        match self {
            EntryKind::Call => "call",
            EntryKind::Store => "store",
        }
    }
}

/// A stable entry id. See the module documentation for what it is derived from and why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntryId(String);

impl EntryId {
    /// The placeholder an entry carries between an extractor creating it and the map being
    /// built. Building the map replaces it, so no built map holds it.
    pub(crate) fn pending() -> Self {
        EntryId(String::from("pending"))
    }

    /// Derive the id of the entry of `kind` at `ordinal` inside `scope` of `file`.
    pub fn derive(kind: EntryKind, file: &RepoPath, scope: &Scope, ordinal: u32) -> Self {
        let mut hasher = Sha256::new();
        let mut field = |bytes: &[u8]| {
            hasher.update((bytes.len() as u64).to_be_bytes());
            hasher.update(bytes);
        };
        field(b"camerata-ai-map-id");
        field(IDENTITY_VERSION.to_string().as_bytes());
        field(kind.tag().as_bytes());
        field(file.as_str().as_bytes());
        match scope {
            Scope::Module => field(b"module"),
            Scope::Function { path } => {
                let path = path.segments();
                field(b"function");
                field(path.len().to_string().as_bytes());
                for segment in path {
                    field(segment.as_bytes());
                }
            }
        }
        field(ordinal.to_string().as_bytes());
        let digest = hasher.finalize();
        let mut id = String::with_capacity(kind.tag().len() + 1 + ID_HEX_DIGITS);
        id.push_str(kind.tag());
        id.push('-');
        for byte in digest.iter().take(ID_HEX_DIGITS / 2) {
            id.push_str(&format!("{byte:02x}"));
        }
        EntryId(id)
    }

    /// The id text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where an entry is in its file. `line` and `column` are 1-based (the column counts bytes).
/// They order entries and point a reader at the code; they are not part of the id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Location {
    pub file: RepoPath,
    pub line: u32,
    pub column: u32,
    pub scope: Scope,
}

/// A range of lines in one file (1-based, inclusive), for things that span lines, such as a
/// prompt.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LineSpan {
    pub file: RepoPath,
    pub start_line: u32,
    pub end_line: u32,
}

/// One line in one file, for a single fact such as a setting or a sink.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LineRef {
    pub file: RepoPath,
    pub line: u32,
}
