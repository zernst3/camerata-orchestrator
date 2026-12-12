//! The one table of vector store libraries the stores extractor reads (#460): for each library
//! and language, the modules that bind it, the classes or functions that make a client, the
//! client methods that open one store (an index or a collection) and where its name is, the
//! client methods that act on a store they name, and what each method on an open store does.
//!
//! The libraries are the stores stack detection arms the `ai-app` domain on (#370): Pinecone,
//! Chroma, Qdrant and Weaviate, plus the LangChain classes that wrap them (and pgvector), which
//! hold a store of their own. pgvector itself is reached through SQL and is read from migrations
//! instead (see [`super::stores`]).
//!
//! # Fail closed
//!
//! A method a row does not list, called on a client or an open store, is never ignored: the
//! store's access becomes not determined, with the method named in the reason. So the next
//! method a library adds cannot turn a store that is written into one that reads "read".
//!
//! # Checked against
//!
//! Every row was checked on 2026-12-11 against the library's source on its default branch:
//! `pinecone-io/pinecone-ts-client` (v9.2.0: `src/pinecone.ts`, `src/data/index.ts`),
//! `pinecone-io/pinecone-python-client` (v10.3.0: `pinecone/_client.py`,
//! `pinecone/index/__init__.py`, `pinecone/grpc/__init__.py`), `chroma-core/chroma` (JavaScript
//! 3.5.0 `clients/new-js/packages/chromadb/src/{chroma-client,collection}.ts`, Python 1.6.0
//! `chromadb/__init__.py`, `chromadb/api/models/Collection.py`), `qdrant/qdrant-js` (1.20.0
//! `packages/js-client-rest/src/qdrant-client.ts`), `qdrant/qdrant-client` (1.20.1
//! `qdrant_client/qdrant_client.py`), `weaviate/typescript-client` (3.16.0) and
//! `weaviate/weaviate-python-client` (`weaviate/collections/`), and LangChain's `VectorStore`
//! (`langchain_core/vectorstores/base.py`, `langchain-core/src/vectorstores.ts`) with the store
//! class of each integration package. Names an older release still ships (Qdrant's `search`,
//! Pinecone's `createIndex`) are kept: a client's code may pin that release.

use crate::model_calls::table::SdkLang;

/// What a call does to a store. A write is any change the code makes to the store: adding,
/// changing or deleting data, or creating or deleting the store itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Access {
    Read,
    Write,
}

/// Where a store's name sits in a call: JavaScript, a string argument at `position` or a key of
/// an object argument; Python, a positional argument at `position` or a keyword argument.
#[derive(Debug, Clone, Copy)]
pub(super) struct NameArg {
    pub position: Option<usize>,
    pub keys: &'static [&'static str],
}

/// A client method that opens one store and returns a handle to it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Opener {
    pub method: &'static str,
    pub name: NameArg,
    /// What opening it does to the store's data on its own (a LangChain `from_documents` writes
    /// the documents it is given).
    pub access: Option<Access>,
}

/// A client method that reads or writes the store it names.
#[derive(Debug, Clone, Copy)]
pub(super) struct ClientOp {
    pub method: &'static str,
    pub name: NameArg,
    pub access: Access,
}

/// A class that is itself an open store (a LangChain vector store).
#[derive(Debug, Clone, Copy)]
pub(super) struct StoreClass {
    pub class: &'static str,
    /// `None` when the class takes no name of its own (a store object is passed in).
    pub name: Option<NameArg>,
    /// Class methods that make an open store.
    pub statics: &'static [Opener],
}

/// What each method on an open store does. A path ending in `.*` matches every method under it
/// (Weaviate's `query.near_text`, `data.insert`).
#[derive(Debug, Clone, Copy)]
pub(super) struct StoreMethods {
    pub read: &'static [&'static str],
    pub write: &'static [&'static str],
    /// Methods that touch no data (statistics, settings).
    pub neutral: &'static [&'static str],
    /// Methods that return the same store narrowed (a Pinecone namespace, a Weaviate tenant).
    pub narrow: &'static [&'static str],
    /// Methods that read the store and return a retriever over it (LangChain `as_retriever`).
    /// The retriever is followed for the writes it can make ([`RETRIEVER_WRITES`]).
    pub retriever: &'static [&'static str],
}

/// What a LangChain retriever's methods do to its store. A retriever's other uses (passed to a
/// chain, invoked) only read.
pub(super) const RETRIEVER_WRITES: &[&str] = &["add_documents", "aadd_documents", "addDocuments"];

/// One vector store library in one language.
#[derive(Debug, Clone, Copy)]
pub(super) struct StoreLib {
    pub lang: SdkLang,
    /// The import specifiers (JavaScript) or module paths (Python) that bind it. The first is
    /// the library an entry shows.
    pub modules: &'static [&'static str],
    /// Classes (or factory functions) that make a client.
    pub clients: &'static [&'static str],
    pub openers: &'static [Opener],
    pub client_ops: &'static [ClientOp],
    /// Client methods that touch no store's data.
    pub client_neutral: &'static [&'static str],
    pub classes: &'static [StoreClass],
    pub methods: StoreMethods,
}

impl StoreLib {
    /// The library an entry shows.
    pub(super) fn library(&self) -> &'static str {
        self.modules[0]
    }
}

const fn pos(position: usize) -> NameArg {
    NameArg {
        position: Some(position),
        keys: &[],
    }
}

const fn pos_or(position: usize, keys: &'static [&'static str]) -> NameArg {
    NameArg {
        position: Some(position),
        keys,
    }
}

const fn key(keys: &'static [&'static str]) -> NameArg {
    NameArg {
        position: None,
        keys,
    }
}

const fn open(method: &'static str, name: NameArg) -> Opener {
    Opener {
        method,
        name,
        access: None,
    }
}

const fn open_writing(method: &'static str, name: NameArg) -> Opener {
    Opener {
        method,
        name,
        access: Some(Access::Write),
    }
}

const fn read(method: &'static str, name: NameArg) -> ClientOp {
    ClientOp {
        method,
        name,
        access: Access::Read,
    }
}

const fn write(method: &'static str, name: NameArg) -> ClientOp {
    ClientOp {
        method,
        name,
        access: Access::Write,
    }
}

const NO_METHODS: StoreMethods = StoreMethods {
    read: &[],
    write: &[],
    neutral: &[],
    narrow: &[],
    retriever: &[],
};

const fn lib(lang: SdkLang, modules: &'static [&'static str]) -> StoreLib {
    StoreLib {
        lang,
        modules,
        clients: &[],
        openers: &[],
        client_ops: &[],
        client_neutral: &[],
        classes: &[],
        methods: NO_METHODS,
    }
}

// ── Pinecone ────────────────────────────────────────────────────────────────────────────────

const NAME: NameArg = pos_or(0, &["name"]);

const PINECONE_JS: StoreLib = StoreLib {
    clients: &["Pinecone"],
    openers: &[open("index", NAME), open("Index", NAME)],
    client_ops: &[
        write("createIndex", key(&["name"])),
        write("createIndexForModel", key(&["name"])),
        write("deleteIndex", NAME),
        write("configureIndex", NAME),
        write("indexes.create", key(&["name"])),
        write("indexes.createForModel", key(&["name"])),
        write("indexes.delete", NAME),
        write("indexes.configure", NAME),
    ],
    client_neutral: &[
        "listIndexes",
        "describeIndex",
        "indexes.describe",
        "indexes.list",
        "inference.*",
    ],
    methods: StoreMethods {
        read: &[
            "query",
            "fetch",
            "fetchByMetadata",
            "listPaginated",
            "searchRecords",
            "searchDocuments",
            "fetchDocuments",
            "listDocuments",
            "documents.search",
            "documents.fetch",
            "documents.list",
        ],
        write: &[
            "upsert",
            "upsertRecords",
            "upsertDocuments",
            "update",
            "updateDocuments",
            "deleteOne",
            "deleteMany",
            "deleteAll",
            "deleteDocuments",
            "deleteNamespace",
            "startImport",
            "documents.upsert",
            "documents.update",
            "documents.delete",
        ],
        neutral: &[
            "describeIndexStats",
            "listNamespaces",
            "describeNamespace",
            "listImports",
            "describeImport",
        ],
        narrow: &["namespace"],
        retriever: &[],
    },
    ..lib(SdkLang::Ecma, &["@pinecone-database/pinecone"])
};

const PINECONE_PY: StoreLib = StoreLib {
    clients: &[
        "Pinecone",
        "PineconeAsyncio",
        "AsyncPinecone",
        "PineconeGRPC",
    ],
    openers: &[
        open("Index", NAME),
        open("index", NAME),
        // Takes only the host, which is never copied: the name is not determined.
        open("IndexAsyncio", key(&["name"])),
    ],
    client_ops: &[
        write("create_index", NAME),
        write("create_index_for_model", NAME),
        write("delete_index", NAME),
        write("configure_index", NAME),
        write("indexes.create", NAME),
        write("indexes.create_for_model", NAME),
        write("indexes.delete", NAME),
        write("indexes.configure", NAME),
    ],
    client_neutral: &[
        "list_indexes",
        "describe_index",
        "has_index",
        "indexes.exists",
        "indexes.describe",
        "indexes.list",
        "inference.*",
    ],
    methods: StoreMethods {
        read: &[
            "query",
            "query_namespaces",
            "fetch",
            "fetch_by_metadata",
            "list",
            "list_paginated",
            "search",
            "search_records",
            "query_async",
            "fetch_async",
            "query_namespaces_async",
            "documents.search",
            "documents.fetch",
            "documents.list",
        ],
        write: &[
            "upsert",
            "upsert_records",
            "upsert_from_dataframe",
            "update",
            "delete",
            "upsert_async",
            "update_async",
            "delete_async",
            "delete_namespace",
            "start_import",
            "documents.upsert",
            "documents.batch_upsert",
            "documents.update",
            "documents.delete",
        ],
        neutral: &[
            "describe_index_stats",
            "close",
            "list_namespaces",
            "describe_namespace",
        ],
        narrow: &[],
        retriever: &[],
    },
    ..lib(SdkLang::Python, &["pinecone", "pinecone.grpc"])
};

// ── Chroma ──────────────────────────────────────────────────────────────────────────────────

const CHROMA_JS: StoreLib = StoreLib {
    clients: &["ChromaClient", "CloudClient"],
    openers: &[
        open("getCollection", key(&["name"])),
        open("getOrCreateCollection", key(&["name"])),
        open_writing("createCollection", key(&["name"])),
    ],
    client_ops: &[write("deleteCollection", key(&["name"]))],
    client_neutral: &[
        "listCollections",
        "countCollections",
        "heartbeat",
        "version",
        "getUserIdentity",
        "getMaxBatchSize",
    ],
    methods: StoreMethods {
        read: &["query", "get", "peek", "count", "search"],
        write: &["add", "upsert", "update", "delete", "modify", "fork"],
        neutral: &["forkCount", "getIndexingStatus"],
        narrow: &[],
        retriever: &[],
    },
    ..lib(SdkLang::Ecma, &["chromadb"])
};

const CHROMA_PY: StoreLib = StoreLib {
    clients: &[
        "Client",
        "PersistentClient",
        "HttpClient",
        "AsyncHttpClient",
        "CloudClient",
        "EphemeralClient",
        "RustClient",
    ],
    openers: &[
        open("get_collection", NAME),
        open("get_or_create_collection", NAME),
        open_writing("create_collection", NAME),
    ],
    client_ops: &[write("delete_collection", NAME)],
    client_neutral: &[
        "list_collections",
        "count_collections",
        "heartbeat",
        "get_version",
        "get_settings",
        "get_max_batch_size",
        "get_user_identity",
    ],
    methods: StoreMethods {
        read: &["query", "get", "peek", "count", "search"],
        write: &[
            "add",
            "upsert",
            "update",
            "delete",
            "modify",
            "fork",
            "attach_function",
            "detach_function",
        ],
        neutral: &["fork_count", "get_indexing_status"],
        narrow: &[],
        retriever: &[],
    },
    ..lib(SdkLang::Python, &["chromadb"])
};

// ── Qdrant ──────────────────────────────────────────────────────────────────────────────────

const QDRANT_JS_NAME: NameArg = pos(0);

const QDRANT_JS: StoreLib = StoreLib {
    clients: &["QdrantClient"],
    client_ops: &[
        read("search", QDRANT_JS_NAME),
        read("searchBatch", QDRANT_JS_NAME),
        read("searchPointGroups", QDRANT_JS_NAME),
        read("query", QDRANT_JS_NAME),
        read("queryBatch", QDRANT_JS_NAME),
        read("queryGroups", QDRANT_JS_NAME),
        read("retrieve", QDRANT_JS_NAME),
        read("scroll", QDRANT_JS_NAME),
        read("count", QDRANT_JS_NAME),
        read("recommend", QDRANT_JS_NAME),
        read("recommendBatch", QDRANT_JS_NAME),
        read("recommendPointGroups", QDRANT_JS_NAME),
        read("discover", QDRANT_JS_NAME),
        read("discoverBatch", QDRANT_JS_NAME),
        read("facet", QDRANT_JS_NAME),
        read("searchMatrixPairs", QDRANT_JS_NAME),
        read("searchMatrixOffsets", QDRANT_JS_NAME),
        write("upsert", QDRANT_JS_NAME),
        write("delete", QDRANT_JS_NAME),
        write("updateVectors", QDRANT_JS_NAME),
        write("deleteVectors", QDRANT_JS_NAME),
        write("setPayload", QDRANT_JS_NAME),
        write("overwritePayload", QDRANT_JS_NAME),
        write("deletePayload", QDRANT_JS_NAME),
        write("clearPayload", QDRANT_JS_NAME),
        write("batchUpdate", QDRANT_JS_NAME),
        write("createCollection", QDRANT_JS_NAME),
        write("recreateCollection", QDRANT_JS_NAME),
        write("deleteCollection", QDRANT_JS_NAME),
        write("updateCollection", QDRANT_JS_NAME),
        write("createPayloadIndex", QDRANT_JS_NAME),
        write("deletePayloadIndex", QDRANT_JS_NAME),
        write("recoverSnapshot", QDRANT_JS_NAME),
        write("recoverShardFromSnapshot", QDRANT_JS_NAME),
        write("createVectorName", QDRANT_JS_NAME),
        write("deleteVectorName", QDRANT_JS_NAME),
        write("createShardKey", QDRANT_JS_NAME),
        write("deleteShardKey", QDRANT_JS_NAME),
        write("updateCollectionCluster", QDRANT_JS_NAME),
    ],
    client_neutral: &[
        "getCollections",
        "getCollection",
        "collectionExists",
        "getAliases",
        "getCollectionAliases",
        "versionInfo",
        "createSnapshot",
        "createShardSnapshot",
    ],
    ..lib(SdkLang::Ecma, &["@qdrant/js-client-rest"])
};

const QDRANT_PY_NAME: NameArg = pos_or(0, &["collection_name"]);

const QDRANT_PY: StoreLib = StoreLib {
    clients: &["QdrantClient", "AsyncQdrantClient"],
    client_ops: &[
        read("search", QDRANT_PY_NAME),
        read("search_batch", QDRANT_PY_NAME),
        read("search_groups", QDRANT_PY_NAME),
        read("query", QDRANT_PY_NAME),
        read("query_points", QDRANT_PY_NAME),
        read("query_batch_points", QDRANT_PY_NAME),
        read("query_points_groups", QDRANT_PY_NAME),
        read("retrieve", QDRANT_PY_NAME),
        read("scroll", QDRANT_PY_NAME),
        read("count", QDRANT_PY_NAME),
        read("recommend", QDRANT_PY_NAME),
        read("recommend_batch", QDRANT_PY_NAME),
        read("recommend_groups", QDRANT_PY_NAME),
        read("discover", QDRANT_PY_NAME),
        read("discover_batch", QDRANT_PY_NAME),
        read("facet", QDRANT_PY_NAME),
        read("search_matrix_pairs", QDRANT_PY_NAME),
        read("search_matrix_offsets", QDRANT_PY_NAME),
        write("upsert", QDRANT_PY_NAME),
        write("delete", QDRANT_PY_NAME),
        write("update_vectors", QDRANT_PY_NAME),
        write("delete_vectors", QDRANT_PY_NAME),
        write("set_payload", QDRANT_PY_NAME),
        write("overwrite_payload", QDRANT_PY_NAME),
        write("delete_payload", QDRANT_PY_NAME),
        write("clear_payload", QDRANT_PY_NAME),
        write("batch_update_points", QDRANT_PY_NAME),
        write("upload_points", QDRANT_PY_NAME),
        write("upload_collection", QDRANT_PY_NAME),
        write("upload_records", QDRANT_PY_NAME),
        write("add", QDRANT_PY_NAME),
        write("create_collection", QDRANT_PY_NAME),
        write("recreate_collection", QDRANT_PY_NAME),
        write("delete_collection", QDRANT_PY_NAME),
        write("update_collection", QDRANT_PY_NAME),
        write("create_payload_index", QDRANT_PY_NAME),
        write("delete_payload_index", QDRANT_PY_NAME),
        write("recover_snapshot", QDRANT_PY_NAME),
        write("recover_shard_snapshot", QDRANT_PY_NAME),
        write("create_vector_name", QDRANT_PY_NAME),
        write("delete_vector_name", QDRANT_PY_NAME),
        write("create_shard_key", QDRANT_PY_NAME),
        write("delete_shard_key", QDRANT_PY_NAME),
        write("cluster_collection_update", QDRANT_PY_NAME),
    ],
    client_neutral: &[
        "get_collections",
        "get_collection",
        "collection_exists",
        "get_aliases",
        "get_collection_aliases",
        "close",
        "info",
        "set_model",
        "set_sparse_model",
        "create_snapshot",
    ],
    ..lib(SdkLang::Python, &["qdrant_client"])
};

// ── Weaviate ────────────────────────────────────────────────────────────────────────────────

const WEAVIATE_METHODS_JS: StoreMethods = StoreMethods {
    read: &[
        "query.*",
        "generate.*",
        "aggregate.*",
        "iterator",
        "data.exists",
    ],
    write: &["data.*"],
    neutral: &["config.get", "exists", "length"],
    narrow: &["withTenant", "withConsistency"],
    retriever: &[],
};

const WEAVIATE_JS: StoreLib = StoreLib {
    clients: &[
        "connectToLocal",
        "connectToWeaviateCloud",
        "connectToWCS",
        "connectToWCD",
        "connectToCustom",
        "client",
    ],
    openers: &[
        open("collections.get", pos(0)),
        open("collections.use", pos(0)),
        open_writing("collections.create", key(&["name"])),
        open_writing("collections.createFromSchema", key(&["class", "name"])),
    ],
    client_ops: &[write("collections.delete", pos(0))],
    client_neutral: &[
        "collections.listAll",
        "collections.exists",
        "close",
        "isReady",
        "isLive",
        "getMeta",
    ],
    methods: WEAVIATE_METHODS_JS,
    ..lib(
        SdkLang::Ecma,
        &[
            "weaviate-client",
            "@weaviate/node",
            "@weaviate/web",
            "@weaviate/core",
        ],
    )
};

/// The legacy TypeScript client: its queries are builders whose collection the inventory does
/// not read, so every use of its client is not followed (not determined, never dropped).
const WEAVIATE_TS_LEGACY: StoreLib = StoreLib {
    clients: &["client"],
    ..lib(SdkLang::Ecma, &["weaviate-ts-client"])
};

const WEAVIATE_PY: StoreLib = StoreLib {
    clients: &[
        "connect_to_local",
        "connect_to_weaviate_cloud",
        "connect_to_wcs",
        "connect_to_custom",
        "connect_to_embedded",
        "use_async_with_local",
        "use_async_with_weaviate_cloud",
        "use_async_with_custom",
        "use_async_with_embedded",
        "WeaviateClient",
        "WeaviateAsyncClient",
        "Client",
    ],
    openers: &[
        open("collections.get", NAME),
        open("collections.use", NAME),
        open_writing("collections.create", NAME),
    ],
    client_ops: &[write("collections.delete", NAME)],
    client_neutral: &[
        "collections.list_all",
        "collections.exists",
        "close",
        "connect",
        "is_ready",
        "is_live",
        "get_meta",
    ],
    methods: StoreMethods {
        read: &[
            "query.*",
            "generate.*",
            "aggregate.*",
            "iterator",
            "data.exists",
        ],
        write: &["data.*", "batch.*"],
        neutral: &["config.get", "exists"],
        narrow: &["with_tenant", "with_consistency_level"],
        retriever: &[],
    },
    ..lib(SdkLang::Python, &["weaviate"])
};

// ── LangChain vector stores ─────────────────────────────────────────────────────────────────

const LANGCHAIN_PY_METHODS: StoreMethods = StoreMethods {
    read: &[
        "similarity_search",
        "similarity_search_with_score",
        "similarity_search_with_relevance_scores",
        "similarity_search_by_vector",
        "max_marginal_relevance_search",
        "max_marginal_relevance_search_by_vector",
        "search",
        "get_by_ids",
        "asimilarity_search",
        "asimilarity_search_with_score",
        "asimilarity_search_by_vector",
        "amax_marginal_relevance_search",
        "asearch",
        "aget_by_ids",
        "asimilarity_search_with_relevance_scores",
        "amax_marginal_relevance_search_by_vector",
        "similarity_search_by_vector_with_score",
        "similarity_search_by_vector_with_relevance_scores",
        "similarity_search_with_score_by_vector",
        "max_marginal_relevance_search_with_score_by_vector",
        "similarity_search_with_vectors",
        "similarity_search_by_image",
        "similarity_search_by_image_with_relevance_score",
        "hybrid_search",
        "get",
    ],
    write: &[
        "add_documents",
        "add_texts",
        "add_embeddings",
        "add_images",
        "aadd_documents",
        "aadd_texts",
        "aadd_embeddings",
        "update_document",
        "update_documents",
        "delete",
        "adelete",
        "delete_collection",
        "reset_collection",
        "create_collection",
        "drop_tables",
        "fork",
    ],
    neutral: &[],
    narrow: &[],
    // `as_retriever` reads; its retriever is followed for `add_documents`.
    retriever: &["as_retriever"],
};

/// The class methods of a LangChain store: `from_documents` and the like take the name as a
/// keyword (their positions hold the documents and the embeddings); `from_existing_*` take it
/// first.
const fn langchain_py_statics(keyword: &'static [&'static str]) -> [Opener; 10] {
    [
        open_writing("from_documents", key(keyword)),
        open_writing("from_texts", key(keyword)),
        open_writing("from_embeddings", key(keyword)),
        open_writing("afrom_documents", key(keyword)),
        open_writing("afrom_texts", key(keyword)),
        open_writing("afrom_embeddings", key(keyword)),
        open_writing("construct_instance", key(keyword)),
        open("from_existing_index", pos_or(0, keyword)),
        open("afrom_existing_index", pos_or(0, keyword)),
        open("from_existing_collection", pos_or(0, keyword)),
    ]
}

const PY_INDEX_STATICS: [Opener; 10] = langchain_py_statics(&["index_name"]);
const PY_COLLECTION_STATICS: [Opener; 10] = langchain_py_statics(&["collection_name"]);
const PY_TABLE_STATICS: [Opener; 2] = [
    open("create", pos_or(2, &["table_name"])),
    open("create_sync", pos_or(2, &["table_name"])),
];

const fn py_store(class: &'static str, name: NameArg, statics: &'static [Opener]) -> StoreClass {
    StoreClass {
        class,
        name: Some(name),
        statics,
    }
}

const LANGCHAIN_PINECONE_PY: StoreLib = StoreLib {
    classes: &[
        py_store(
            "PineconeVectorStore",
            key(&["index_name"]),
            &PY_INDEX_STATICS,
        ),
        py_store(
            "PineconeSparseVectorStore",
            key(&["index_name"]),
            &PY_INDEX_STATICS,
        ),
        py_store("Pinecone", key(&["index_name"]), &PY_INDEX_STATICS),
    ],
    methods: LANGCHAIN_PY_METHODS,
    ..lib(SdkLang::Python, &["langchain_pinecone"])
};

const LANGCHAIN_CHROMA_PY: StoreLib = StoreLib {
    classes: &[py_store(
        "Chroma",
        pos_or(0, &["collection_name"]),
        &PY_COLLECTION_STATICS,
    )],
    methods: LANGCHAIN_PY_METHODS,
    ..lib(SdkLang::Python, &["langchain_chroma"])
};

const LANGCHAIN_QDRANT_PY: StoreLib = StoreLib {
    classes: &[
        py_store(
            "QdrantVectorStore",
            pos_or(1, &["collection_name"]),
            &PY_COLLECTION_STATICS,
        ),
        py_store(
            "Qdrant",
            pos_or(1, &["collection_name"]),
            &PY_COLLECTION_STATICS,
        ),
    ],
    methods: LANGCHAIN_PY_METHODS,
    ..lib(SdkLang::Python, &["langchain_qdrant"])
};

const LANGCHAIN_WEAVIATE_PY: StoreLib = StoreLib {
    classes: &[py_store(
        "WeaviateVectorStore",
        pos_or(1, &["index_name"]),
        &PY_INDEX_STATICS,
    )],
    methods: LANGCHAIN_PY_METHODS,
    ..lib(SdkLang::Python, &["langchain_weaviate"])
};

const LANGCHAIN_POSTGRES_PY: StoreLib = StoreLib {
    classes: &[
        py_store(
            "PGVector",
            key(&["collection_name"]),
            &PY_COLLECTION_STATICS,
        ),
        py_store(
            "PGVectorStore",
            pos_or(2, &["table_name"]),
            &PY_TABLE_STATICS,
        ),
    ],
    methods: LANGCHAIN_PY_METHODS,
    ..lib(SdkLang::Python, &["langchain_postgres"])
};

const LANGCHAIN_COMMUNITY_PY: StoreLib = StoreLib {
    // Current releases keep only `Chroma` and `PGVector`; the others are kept for code that
    // pins an older release.
    classes: &[
        py_store(
            "Chroma",
            pos_or(0, &["collection_name"]),
            &PY_COLLECTION_STATICS,
        ),
        py_store(
            "PGVector",
            pos_or(3, &["collection_name"]),
            &PY_COLLECTION_STATICS,
        ),
        py_store(
            "Qdrant",
            pos_or(1, &["collection_name"]),
            &PY_COLLECTION_STATICS,
        ),
        py_store("Pinecone", key(&["index_name"]), &PY_INDEX_STATICS),
        py_store("Weaviate", pos_or(1, &["index_name"]), &PY_INDEX_STATICS),
    ],
    methods: LANGCHAIN_PY_METHODS,
    ..lib(SdkLang::Python, &["langchain_community.vectorstores"])
};

const LANGCHAIN_JS_METHODS: StoreMethods = StoreMethods {
    read: &[
        "similaritySearch",
        "similaritySearchWithScore",
        "similaritySearchVectorWithScore",
        "similaritySearchVectorWithScores",
        "maxMarginalRelevanceSearch",
        "hybridSearch",
        "generate",
    ],
    write: &[
        "addDocuments",
        "addVectors",
        "delete",
        "ensureCollection",
        "getOrCreateCollection",
        "ensureTableInDatabase",
        "ensureCollectionTableInDatabase",
        "createHnswIndex",
    ],
    neutral: &[],
    narrow: &[],
    retriever: &["asRetriever"],
};

const fn langchain_js_statics(name: NameArg) -> [Opener; 5] {
    [
        open_writing("fromDocuments", name),
        open_writing("fromTexts", name),
        open("fromExistingIndex", name),
        open("fromExistingCollection", name),
        open("initialize", name),
    ]
}

const JS_COLLECTION_NAME: NameArg = key(&["collectionName"]);
const JS_INDEX_NAME: NameArg = key(&["indexName"]);
const JS_COLLECTION_STATICS: [Opener; 5] = langchain_js_statics(JS_COLLECTION_NAME);
const JS_INDEX_STATICS: [Opener; 5] = langchain_js_statics(JS_INDEX_NAME);
/// `PineconeStore` takes the Pinecone index object, or its name under `pineconeConfig`.
const JS_PINECONE_NAME: NameArg = key(&["pineconeConfig.indexName"]);
const JS_PINECONE_STATICS: [Opener; 5] = langchain_js_statics(JS_PINECONE_NAME);
/// `PGVectorStore`'s table is the store; a collection narrows it.
const JS_TABLE_NAME: NameArg = key(&["tableName"]);
const JS_TABLE_STATICS: [Opener; 5] = langchain_js_statics(JS_TABLE_NAME);

const fn js_store(
    class: &'static str,
    name: Option<NameArg>,
    statics: &'static [Opener],
) -> StoreClass {
    StoreClass {
        class,
        name,
        statics,
    }
}

const LANGCHAIN_CHROMA_JS: StoreLib = StoreLib {
    classes: &[js_store(
        "Chroma",
        Some(JS_COLLECTION_NAME),
        &JS_COLLECTION_STATICS,
    )],
    methods: LANGCHAIN_JS_METHODS,
    ..lib(SdkLang::Ecma, &["@langchain/community/vectorstores/chroma"])
};

const LANGCHAIN_QDRANT_JS: StoreLib = StoreLib {
    classes: &[js_store(
        "QdrantVectorStore",
        Some(JS_COLLECTION_NAME),
        &JS_COLLECTION_STATICS,
    )],
    methods: LANGCHAIN_JS_METHODS,
    ..lib(
        SdkLang::Ecma,
        &[
            "@langchain/qdrant",
            "@langchain/community/vectorstores/qdrant",
        ],
    )
};

const LANGCHAIN_PINECONE_JS: StoreLib = StoreLib {
    classes: &[js_store(
        "PineconeStore",
        Some(JS_PINECONE_NAME),
        &JS_PINECONE_STATICS,
    )],
    methods: LANGCHAIN_JS_METHODS,
    ..lib(
        SdkLang::Ecma,
        &[
            "@langchain/pinecone",
            "@langchain/community/vectorstores/pinecone",
        ],
    )
};

const LANGCHAIN_WEAVIATE_JS: StoreLib = StoreLib {
    classes: &[js_store(
        "WeaviateStore",
        Some(JS_INDEX_NAME),
        &JS_INDEX_STATICS,
    )],
    methods: LANGCHAIN_JS_METHODS,
    ..lib(
        SdkLang::Ecma,
        &[
            "@langchain/weaviate",
            "@langchain/community/vectorstores/weaviate",
        ],
    )
};

const LANGCHAIN_PGVECTOR_JS: StoreLib = StoreLib {
    classes: &[js_store(
        "PGVectorStore",
        Some(JS_TABLE_NAME),
        &JS_TABLE_STATICS,
    )],
    methods: LANGCHAIN_JS_METHODS,
    ..lib(
        SdkLang::Ecma,
        &[
            "@langchain/pgvector",
            "@langchain/community/vectorstores/pgvector",
        ],
    )
};

/// Every library the stores extractor reads.
const LIBS: &[StoreLib] = &[
    PINECONE_JS,
    PINECONE_PY,
    CHROMA_JS,
    CHROMA_PY,
    QDRANT_JS,
    QDRANT_PY,
    WEAVIATE_JS,
    WEAVIATE_TS_LEGACY,
    WEAVIATE_PY,
    LANGCHAIN_PINECONE_PY,
    LANGCHAIN_CHROMA_PY,
    LANGCHAIN_QDRANT_PY,
    LANGCHAIN_WEAVIATE_PY,
    LANGCHAIN_POSTGRES_PY,
    LANGCHAIN_COMMUNITY_PY,
    LANGCHAIN_CHROMA_JS,
    LANGCHAIN_QDRANT_JS,
    LANGCHAIN_PINECONE_JS,
    LANGCHAIN_WEAVIATE_JS,
    LANGCHAIN_PGVECTOR_JS,
];

/// Modules that hold a vector store the table has no row for. A file that imports one (or a
/// table module) and makes no client the table reads still gets a store entry, not determined,
/// so a store is never silently missing. A module matches itself and everything under it.
const OTHER_STORE_MODULES: &[(SdkLang, &str)] = &[
    (SdkLang::Ecma, "pgvector"),
    (SdkLang::Ecma, "@langchain/community/vectorstores"),
    (SdkLang::Ecma, "@llamaindex/pinecone"),
    (SdkLang::Ecma, "@llamaindex/chroma"),
    (SdkLang::Ecma, "@llamaindex/qdrant"),
    (SdkLang::Ecma, "@llamaindex/weaviate"),
    (SdkLang::Python, "pgvector"),
    (SdkLang::Python, "llama_index.vector_stores"),
];

/// The libraries of one language.
pub(super) fn libs(lang: SdkLang) -> impl Iterator<Item = &'static StoreLib> {
    LIBS.iter().filter(move |l| l.lang == lang)
}

/// Every library, for the table's own tests.
#[cfg(test)]
pub(super) fn all_libs() -> &'static [StoreLib] {
    LIBS
}

/// The store module an import names, when it is one: a table module or an [`OTHER_STORE_MODULES`]
/// entry, matched whole or as a parent (`langchain_community.vectorstores.chroma`). Returns the
/// module as the entry shows it.
pub(super) fn store_module(lang: SdkLang, imported: &str) -> Option<&'static str> {
    let separator = match lang {
        SdkLang::Ecma => '/',
        SdkLang::Python => '.',
    };
    let under = |module: &str| {
        imported == module
            || imported
                .strip_prefix(module)
                .is_some_and(|rest| rest.starts_with(separator))
    };
    libs(lang)
        .flat_map(|l| l.modules.iter().map(move |m| (*m, l.library())))
        .chain(
            OTHER_STORE_MODULES
                .iter()
                .filter(|(l, _)| *l == lang)
                .map(|(_, m)| (*m, *m)),
        )
        .filter(|(module, _)| under(module))
        .max_by_key(|(module, _)| module.len())
        .map(|(_, shown)| shown)
}

/// Words that must appear in a file before it is worth parsing for stores.
pub(super) fn hints(lang: SdkLang) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = libs(lang).flat_map(|l| l.modules.iter().copied()).collect();
    out.extend(
        OTHER_STORE_MODULES
            .iter()
            .filter(|(l, _)| *l == lang)
            .map(|(_, m)| *m),
    );
    out
}

/// Whether a method path matches a table entry (`query.*` matches `query.near_text`).
pub(super) fn path_matches(pattern: &str, path: &str) -> bool {
    match pattern.strip_suffix(".*") {
        Some(prefix) => path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('.') && rest.len() > 1),
        None => pattern == path,
    }
}

/// What a method on an open store does, by the library's table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StoreCall {
    Access(Access),
    Neutral,
    Narrow,
    Retriever,
    Unlisted,
}

impl StoreMethods {
    pub(super) fn classify(&self, path: &str) -> StoreCall {
        let any = |list: &[&str]| list.iter().any(|p| path_matches(p, path));
        if any(self.read) {
            StoreCall::Access(Access::Read)
        } else if any(self.write) {
            StoreCall::Access(Access::Write)
        } else if any(self.neutral) {
            StoreCall::Neutral
        } else if any(self.narrow) {
            StoreCall::Narrow
        } else if any(self.retriever) {
            StoreCall::Retriever
        } else {
            StoreCall::Unlisted
        }
    }
}

/// What a method on a client does, by the library's table.
#[derive(Debug, Clone, Copy)]
pub(super) enum ClientCall {
    Open(Opener),
    Op(ClientOp),
    Neutral,
    Unlisted,
}

impl StoreLib {
    pub(super) fn classify_client(&self, path: &str) -> ClientCall {
        if let Some(o) = self.openers.iter().find(|o| o.method == path) {
            return ClientCall::Open(*o);
        }
        if let Some(op) = self.client_ops.iter().find(|o| o.method == path) {
            return ClientCall::Op(*op);
        }
        if self.client_neutral.iter().any(|p| path_matches(p, path)) {
            return ClientCall::Neutral;
        }
        ClientCall::Unlisted
    }
}
