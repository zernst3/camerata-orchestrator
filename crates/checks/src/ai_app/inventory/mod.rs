//! The AI surface map: the data model every AI story reads (#457).
//!
//! One map per repository. It lists every model call site the extractors find with the facts
//! the code shows about it. It also lists the vector stores the code builds. No model is involved
//! in building it (owner clarification on #369, 2026-12-02): the map is deterministic, the
//! checks are deterministic rules over it, and where the code does not settle a question the
//! map says "not determined" with a reason ([`fact`]), which goes to the coverage statement
//! (#725) and never into a guessed finding.
//!
//! # Shape
//!
//! ```text
//! AiInventory { schema_version, identity_version, call_sites[], vector_stores[], unread[],
//!               vector_stores_status, coverage }
//! CallSite    { id, location, language, library, provider, operation, model,
//!               prompts, tools, vector_stores, inputs, outputs, runs_as, context, limits }
//! ```
//!
//! Each section has its own file so the story that fills it edits only that file:
//! [`model_id`] (#458), [`prompts`] (#459), [`tools`] (#460), [`inputs`] (#461), [`outputs`]
//! (#724), [`context`] and [`limits`] (#786, read by #371, #382 and #726).
//!
//! # Determinism
//!
//! Building the same repository twice gives byte-identical JSON. The map holds no absolute
//! path, no timestamp and no hash map; [`AiInventory::build`] sorts entries by file, then line,
//! then column, sorts and de-duplicates every list inside them and derives each id from the
//! rule in [`identity`]. The order extractors run in, or find things in, never reaches the
//! output.
//!
//! # Absent versus empty
//!
//! A repository with no AI library has no map at all (the caller holds `None`), not an empty
//! one. An empty map means the domain was armed and no call site was found.

pub mod context;
pub mod coverage;
pub mod fact;
pub mod identity;
pub mod inputs;
pub mod limits;
pub mod model_id;
pub mod outputs;
pub mod prompts;
pub mod tools;
pub mod unread;

#[cfg(test)]
mod saved_maps_tests;
#[cfg(test)]
mod schema_v6_tests;
#[cfg(test)]
mod stores_status_tests;
#[cfg(test)]
mod tests;

pub use context::{CallContext, Entrypoint, EntrypointKind, Runtime};
pub use coverage::{Coverage, MapCoverage, NotReadKind};
pub use fact::{Completeness, EmptyReason, Fact, Reason, Traced, NOT_EXTRACTED};
pub use identity::{
    EntryId, EntryKind, FunctionPath, LineRef, LineSpan, Location, RepoPath, RepoPathError, Scope,
    ANONYMOUS, CALLBACK_ARGUMENT_MAX_CHARS, IDENTITY_VERSION,
};
pub use inputs::{DataHint, DataInput, InputSource};
pub use limits::{CallLimits, Setting};
pub use model_id::ModelId;
pub use outputs::{OutputSink, RunsAs, RunsAsKind, SinkKind};
pub use prompts::{PromptKind, PromptNote, PromptRef, PromptRole, PromptSize};
pub use tools::{StoreAccess, ToolKind, ToolRef, VectorStore};
pub use unread::UnreadFile;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The version of the map's JSON shape.
///
/// Adding a fact needs no bump, at any depth, as long as it has a default and is marked
/// `#[serde(default)]`: an older reader ignores a field it does not know, and a newer reader
/// reads a field an older map lacks as not extracted. Every section of a call site is marked.
/// [`CallContext`] and [`CallLimits`] are marked as a whole. Every [`Fact`] inside a prompt,
/// a tool, an endpoint or a store is marked, so a new fact there follows the same rule.
///
/// Bump it when a field is renamed or removed, a field's type changes, a field without a
/// default is added or an enum gains a value: an older reader cannot read those. Bump it too
/// when a new field's default reads as "complete" (an empty list of what was left out, say): an
/// older reader would drop the field and read the map as complete, so it must refuse the map
/// instead.
///
/// Version 2 (#786): [`Runtime`] gained `worker`.
/// Version 3 (#836): [`Operation`] gained `image`, `speech`, `transcription`, `translation` and
/// `moderation`.
/// Version 4 (#998): [`Operation`] gained `video` and `ocr`.
/// Version 5 (#835): the map gained `unread`, and an older reader would read a map with unread
/// files as complete.
/// Version 6 (#459): [`PromptRef::kind`] became a [`Fact`], so a prompt whose kind the code does
/// not settle is listed as not determined with its reason rather than left out, and
/// [`PromptRef`] gained `note` ([`PromptNote`]). No map before version 6 held a prompt (no
/// extractor filled the list), so every older map still loads.
/// Version 6 (#460, owner approved 2026-12-12) also: [`ToolRef`]
/// gained `kind` ([`ToolKind`]), and the map gained `vector_stores_status`, which says whether
/// its store list was extracted and is whole. A map from before it holds an empty store list
/// that says nothing about the repository's stores, so it reads as not extracted, never as
/// "no stores".
/// Version 7 (#1132, owner ruling): the map gained `coverage`, the statement of the file kinds it
/// does not read. A map from before it says nothing about that (`Coverage::NotStated`), and an
/// older reader would drop the key and read a map that states its gaps as one that does not, so
/// it must refuse the map instead.
pub const SCHEMA_VERSION: u32 = 7;

/// The language of the file a call site is in. The extractors cover these three (#458).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "javascript")]
    JavaScript,
    #[serde(rename = "typescript")]
    TypeScript,
    #[serde(rename = "python")]
    Python,
}

/// What a call asks the model to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Operation {
    /// Generate text or structured output (chat, completion, responses).
    #[serde(rename = "generation")]
    Generation,
    /// Turn text into vectors.
    #[serde(rename = "embedding")]
    Embedding,
    /// Run an agent loop that may call tools several times.
    #[serde(rename = "agent run")]
    AgentRun,
    /// Make, edit or transform an image (#836).
    #[serde(rename = "image")]
    Image,
    /// Turn text into spoken audio (#836).
    #[serde(rename = "speech")]
    Speech,
    /// Turn spoken audio into text in its own language (#836).
    #[serde(rename = "transcription")]
    Transcription,
    /// Turn spoken audio into English text (#836).
    #[serde(rename = "translation")]
    Translation,
    /// Classify content against a provider's safety categories (#836).
    #[serde(rename = "moderation")]
    Moderation,
    /// Make a video from a prompt or an image (#998).
    #[serde(rename = "video")]
    Video,
    /// Read the text and layout of a document or an image (#998).
    #[serde(rename = "ocr")]
    Ocr,
}

/// One model call site and every fact the code shows about it.
///
/// The id and the location are fixed when the map is built ([`AiInventory::build`]), so an
/// extractor that runs afterwards can fill the sections but can never change what the id was
/// derived from. Every section starts not determined ([`Fact::not_extracted`],
/// [`Traced::not_extracted`]) and stays so until its extractor fills it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CallSite {
    /// Stable id (see [`identity`]).
    id: EntryId,
    /// Where the call is.
    location: Location,
    pub language: Language,
    /// The library as imported (`openai`, `@anthropic-ai/sdk`, `langchain`).
    pub library: String,
    /// The model provider, in lowercase (`openai`, `anthropic`, `google`, `mistral`). A
    /// framework wrapper names the provider it wraps when the code shows it.
    #[serde(default)]
    pub provider: Fact<String>,
    #[serde(default)]
    pub operation: Fact<Operation>,
    #[serde(default)]
    pub model: ModelId,
    #[serde(default)]
    pub prompts: Traced<PromptRef>,
    #[serde(default)]
    pub tools: Traced<ToolRef>,
    /// The ids of the vector stores this call retrieves from.
    #[serde(default)]
    pub vector_stores: Traced<EntryId>,
    #[serde(default)]
    pub inputs: Traced<DataInput>,
    #[serde(default)]
    pub outputs: Traced<OutputSink>,
    #[serde(default)]
    pub runs_as: Fact<RunsAs>,
    #[serde(default)]
    pub context: CallContext,
    #[serde(default)]
    pub limits: CallLimits,
}

impl CallSite {
    /// A call site found at `location`, every fact not determined until an extractor fills it.
    /// Its id is assigned when the map is built.
    pub fn new(location: Location, language: Language, library: impl Into<String>) -> Self {
        CallSite {
            id: EntryId::pending(),
            location,
            language,
            library: library.into(),
            provider: Fact::not_extracted(),
            operation: Fact::not_extracted(),
            model: ModelId::default(),
            prompts: Traced::not_extracted(),
            tools: Traced::not_extracted(),
            vector_stores: Traced::not_extracted(),
            inputs: Traced::not_extracted(),
            outputs: Traced::not_extracted(),
            runs_as: Fact::not_extracted(),
            context: CallContext::default(),
            limits: CallLimits::default(),
        }
    }

    /// The call site's stable id.
    pub fn id(&self) -> &EntryId {
        &self.id
    }

    /// Where the call is.
    pub fn location(&self) -> &Location {
        &self.location
    }

    fn normalize(&mut self) {
        self.prompts.normalize();
        self.tools.normalize();
        self.vector_stores.normalize();
        self.inputs.normalize();
        self.outputs.normalize();
        self.context.entrypoint.normalize();
    }
}

/// What the locating extractors produce before ids exist: the call sites and stores they
/// found, and the files they could not read, in any order.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub call_sites: Vec<CallSite>,
    pub vector_stores: Vec<VectorStore>,
    /// Files an extractor could not read, with the reason ([`unread`], #835). An extractor
    /// that cannot read a file adds it here instead of dropping it, so the map keeps it.
    pub unread: Vec<UnreadFile>,
}

/// The AI surface map of one repository.
///
/// Reading one ([`AiInventory::from_json`], or any serde reader) refuses a map this build
/// cannot trust: one written with a newer [`SCHEMA_VERSION`] or [`IDENTITY_VERSION`] than this
/// build knows, or one holding an entry whose id was never assigned ("pending"). An older map
/// loads; whether its ids can be matched with a new one is [`AiInventory::ids_comparable_with`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "AiInventoryWire")]
pub struct AiInventory {
    /// [`SCHEMA_VERSION`] when the map was written.
    schema_version: u32,
    /// [`IDENTITY_VERSION`] when the map was written. Ids from two maps are comparable only
    /// when this matches.
    identity_version: u32,
    call_sites: Vec<CallSite>,
    vector_stores: Vec<VectorStore>,
    /// Files an extractor could not read, sorted by path, then reason ([`unread`]).
    unread: Vec<UnreadFile>,
    /// What the map says it did not read ([`coverage`], #1132).
    coverage: Coverage,
    /// Whether [`AiInventory::vector_stores`] is the whole answer (#460). Starts not
    /// extracted; the stores extractor sets it.
    vector_stores_status: Completeness,
}

impl AiInventory {
    /// Build the map: order the entries, assign every id and normalize every list. The same
    /// entries in any order give the same map.
    pub fn build(found: Found) -> Self {
        let mut call_sites = found.call_sites;
        let mut vector_stores = found.vector_stores;
        let mut unread = found.unread;
        unread.sort();
        unread.dedup();
        for site in &mut call_sites {
            site.normalize();
        }
        sort_by_position(&mut call_sites, |s| &s.location);
        sort_by_position(&mut vector_stores, |s| &s.location);
        assign_ids(
            &mut call_sites,
            EntryKind::Call,
            |s| &s.location,
            |s, id| s.id = id,
        );
        assign_ids(
            &mut vector_stores,
            EntryKind::Store,
            |s| &s.location,
            |s, id| s.id = id,
        );
        AiInventory {
            schema_version: SCHEMA_VERSION,
            identity_version: IDENTITY_VERSION,
            call_sites,
            vector_stores,
            unread,
            coverage: Coverage::NotStated,
            vector_stores_status: stores_not_extracted(),
        }
    }

    /// The map with its coverage statement. The entry point sets it from the files it read; a
    /// map built by hand states nothing ([`Coverage::NotStated`]).
    #[must_use]
    pub(crate) fn with_coverage(mut self, coverage: MapCoverage) -> Self {
        self.coverage = Coverage::Stated(coverage);
        self
    }

    /// What the map says about the files it did not read ([`coverage`], #1132).
    pub fn coverage(&self) -> &Coverage {
        &self.coverage
    }

    /// Re-normalize after extractors have filled sections: every list sorted and de-duplicated.
    /// Ids and order do not change.
    pub fn normalize(&mut self) {
        for site in &mut self.call_sites {
            site.normalize();
        }
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn identity_version(&self) -> u32 {
        self.identity_version
    }

    /// The call sites, ordered by file, then line, then column.
    pub fn call_sites(&self) -> &[CallSite] {
        &self.call_sites
    }

    /// The call sites, to fill their sections. Entries cannot be added or removed here, and a
    /// call site's id and location have no setter. Replacing or reordering entries through the
    /// slice is possible, so `build_map` (in `ai_app::registry`) checks after every extractor
    /// and refuses a map where that happened.
    pub fn call_sites_mut(&mut self) -> &mut [CallSite] {
        &mut self.call_sites
    }

    /// The vector stores, ordered by file, then line, then column.
    pub fn vector_stores(&self) -> &[VectorStore] {
        &self.vector_stores
    }

    /// The files the extractors could not read, with the reason, sorted by path. A call site in
    /// one of them is not in the map; the coverage statement (#725) names them as not read.
    pub fn unread(&self) -> &[UnreadFile] {
        &self.unread
    }

    /// Whether the store list is the whole answer: complete when the stores extractor read
    /// every file that may hold a store, not determined with the reason otherwise (not
    /// extracted, a map from before version 6, a file that could not be read). An empty store
    /// list means "no stores" only when this is complete.
    pub fn vector_stores_status(&self) -> &Completeness {
        &self.vector_stores_status
    }

    /// Set by the stores extractor once it has scanned the repository.
    pub fn set_vector_stores_status(&mut self, status: Completeness) {
        self.vector_stores_status = status;
    }

    /// The vector stores, to fill their facts. Same rule as [`AiInventory::call_sites_mut`].
    pub fn vector_stores_mut(&mut self) -> &mut [VectorStore] {
        &mut self.vector_stores
    }

    /// Whether ids in this map and in `other` can be matched (the monthly AI surface diff,
    /// #731): only when both were made by the same identity rule. Two maps of different
    /// identity versions must be compared some other way, never by id.
    pub fn ids_comparable_with(&self, other: &AiInventory) -> bool {
        self.identity_version == other.identity_version
    }

    /// The call site with this id.
    pub fn call_site(&self, id: &EntryId) -> Option<&CallSite> {
        self.call_sites.iter().find(|s| &s.id == id)
    }

    /// The map as pretty-printed JSON. Byte-identical for the same map.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }

    /// Read a map written by [`AiInventory::to_json`]. Refuses a map from a newer build, or one
    /// with an unassigned id (see [`AiInventory`]).
    pub fn from_json(text: &str) -> serde_json::Result<Self> {
        serde_json::from_str(text)
    }
}

/// The map as written, before the checks [`AiInventory`] makes when it is read.
#[derive(Deserialize)]
struct AiInventoryWire {
    schema_version: u32,
    identity_version: u32,
    call_sites: Vec<CallSite>,
    vector_stores: Vec<VectorStore>,
    /// Absent from a map written before the channel existed (#835): reads as no unread file.
    #[serde(default)]
    unread: Vec<UnreadFile>,
    /// Absent from a map written before the statement existed (#1132): reads as not stated.
    #[serde(default)]
    coverage: Coverage,
    /// Absent in a map from before version 6: its stores were not extracted.
    #[serde(default = "stores_not_extracted")]
    vector_stores_status: Completeness,
}

fn stores_not_extracted() -> Completeness {
    Completeness::NotDetermined {
        reason: Reason::not_extracted(),
    }
}

/// Why a written map was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapReadError {
    #[error(
        "the map was written with schema version {found}, newer than this build reads ({known})"
    )]
    NewerSchema { found: u32, known: u32 },
    #[error(
        "the map's ids follow identity rule version {found}, newer than this build knows ({known})"
    )]
    NewerIdentity { found: u32, known: u32 },
    #[error("the map holds an entry whose id was never assigned (\"pending\")")]
    PendingId,
}

impl TryFrom<AiInventoryWire> for AiInventory {
    type Error = MapReadError;
    fn try_from(wire: AiInventoryWire) -> Result<Self, Self::Error> {
        read_wire(wire, SCHEMA_VERSION)
    }
}

/// Read a written map as a reader that knows schema versions up to `known_schema`. This build
/// reads with [`SCHEMA_VERSION`]; the tests read with an older version to show what an older
/// build does with a map this build writes.
fn read_wire(wire: AiInventoryWire, known_schema: u32) -> Result<AiInventory, MapReadError> {
    if wire.schema_version > known_schema {
        return Err(MapReadError::NewerSchema {
            found: wire.schema_version,
            known: known_schema,
        });
    }
    if wire.identity_version > IDENTITY_VERSION {
        return Err(MapReadError::NewerIdentity {
            found: wire.identity_version,
            known: IDENTITY_VERSION,
        });
    }
    let pending = EntryId::pending();
    let mut ids = (wire.call_sites.iter().map(CallSite::id))
        .chain(wire.vector_stores.iter().map(VectorStore::id));
    if ids.any(|id| *id == pending) {
        return Err(MapReadError::PendingId);
    }
    Ok(AiInventory {
        schema_version: wire.schema_version,
        identity_version: wire.identity_version,
        call_sites: wire.call_sites,
        vector_stores: wire.vector_stores,
        unread: wire.unread,
        coverage: wire.coverage,
        vector_stores_status: wire.vector_stores_status,
    })
}

/// Sort entries by position, then by their whole content, so two entries an extractor reports
/// at the same position still land in one fixed order.
fn sort_by_position<T: Ord>(entries: &mut [T], location: impl Fn(&T) -> &Location) {
    entries.sort_by(|a, b| {
        let (la, lb) = (location(a), location(b));
        (&la.file, la.line, la.column)
            .cmp(&(&lb.file, lb.line, lb.column))
            .then_with(|| a.cmp(b))
    });
}

/// Give each entry its id: the ordinal is its place among the entries of the same scope in the
/// same file, in the order `entries` is already sorted in.
fn assign_ids<T>(
    entries: &mut [T],
    kind: EntryKind,
    location: impl Fn(&T) -> &Location,
    set: impl Fn(&mut T, EntryId),
) {
    let mut next: BTreeMap<(RepoPath, Scope), u32> = BTreeMap::new();
    for entry in entries.iter_mut() {
        let at = location(entry);
        let key = (at.file.clone(), at.scope.clone());
        let ordinal = next.entry(key).or_insert(0);
        let id = EntryId::derive(kind, &at.file, &at.scope, *ordinal);
        *ordinal += 1;
        set(entry, id);
    }
}
