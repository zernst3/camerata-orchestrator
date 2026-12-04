//! The tools a call gives a model, and the vector stores the code builds. Filled by the tools
//! and stores extractor (#460). Names and places only: never an endpoint, a key or an index
//! host.

use super::fact::Fact;
use super::identity::{EntryId, LineRef, Location};
use serde::{Deserialize, Serialize};

/// One tool passed to a call.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ToolRef {
    /// The tool's name as the code gives it to the model.
    pub name: String,
    /// Where the tool is defined.
    pub defined_at: LineRef,
    /// Whether the tool can write data (a database write, a file write). A write-capable tool
    /// is one leg of a trust-boundary path (#728).
    #[serde(default)]
    pub write_capable: Fact<bool>,
}

/// A vector store the code constructs. A store is shared (an ingest job writes it, a chat route
/// reads it), so it is its own map entry with its own id, and each call site lists the stores
/// it retrieves from (`CallSite::vector_stores`). That list is the one record of the link; the
/// store does not repeat it.
///
/// The id and the location are fixed when the map is built, so nothing after that can change
/// what the id was derived from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VectorStore {
    /// Stable id, derived like a call site's (see `identity`), with the store kind.
    pub(super) id: EntryId,
    /// Where the client is constructed.
    pub(super) location: Location,
    /// The library as imported (`@pinecone-database/pinecone`, `chromadb`).
    pub library: String,
    /// The index or collection name, when the code states it. A literal copied from the
    /// client's code: the extractor (#460) bounds its length and records a name that looks like
    /// a secret as not determined, never copied.
    #[serde(default)]
    pub name: Fact<String>,
    /// What the code does with the store, from the methods it calls on the client.
    #[serde(default)]
    pub access: Fact<StoreAccess>,
}

impl VectorStore {
    /// A store found at `location`, every fact not determined until an extractor fills it. Its
    /// id is assigned when the map is built.
    pub fn new(location: Location, library: impl Into<String>) -> Self {
        VectorStore {
            id: EntryId::pending(),
            location,
            library: library.into(),
            name: Fact::not_extracted(),
            access: Fact::not_extracted(),
        }
    }

    /// The store's stable id.
    pub fn id(&self) -> &EntryId {
        &self.id
    }

    /// Where the store is constructed.
    pub fn location(&self) -> &Location {
        &self.location
    }
}

/// What the code does with a vector store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StoreAccess {
    #[serde(rename = "read")]
    Read,
    #[serde(rename = "write")]
    Write,
    #[serde(rename = "read and write")]
    ReadWrite,
}
