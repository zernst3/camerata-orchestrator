//! The tools a call gives a model, and the vector stores the code builds. Filled by the tools
//! and stores extractor (#460). Names and places only: never an endpoint, a key or an index
//! host.

use super::fact::Fact;
use super::identity::{EntryId, LineRef, Location};
use serde::{Deserialize, Serialize};

/// One tool passed to a call.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ToolRef {
    /// The tool's name as the code gives it to the model: a function tool's name, an MCP
    /// server's label, or a provider tool's name or type (`web_search`, `code_interpreter`).
    pub name: String,
    /// Where the tool is defined.
    pub defined_at: LineRef,
    /// Whether the tool can write data (a database write, a file write). A write-capable tool
    /// is one leg of a trust-boundary path (#728). The tools extractor (#460) records names and
    /// places only, so it leaves this not determined with its reason; the AI rules judge it.
    #[serde(default)]
    pub write_capable: Fact<bool>,
    /// What kind of tool it is (#460). Added with a default, so a map written before it reads
    /// it as not extracted and no schema bump is needed.
    #[serde(default)]
    pub kind: Fact<ToolKind>,
}

/// What kind of tool a call gives a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ToolKind {
    /// A tool the product's own code runs when the model asks: a function it defines, or a
    /// vendor-defined tool whose actions it carries out (a shell, a text editor, a computer, a
    /// memory store: the vendor gives the schema, the product runs it).
    #[serde(rename = "function")]
    Function,
    /// A Model Context Protocol server: every tool it serves is reachable through it.
    #[serde(rename = "mcp server")]
    McpServer,
    /// A tool the model provider runs on its own servers (web search, code execution, file
    /// search), as the vendor's reference states for that tool type.
    #[serde(rename = "provider tool")]
    ProviderTool,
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
    /// Where the store is first opened: the call that opens the index or collection (or the
    /// store class construction), else the client construction when the code opens no store
    /// through it, or the line that shows it (a pgvector migration, an import).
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

    /// Where the store is first opened.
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
