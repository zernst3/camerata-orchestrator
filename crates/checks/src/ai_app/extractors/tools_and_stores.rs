//! The tools and vector stores extractor (#460): which tools each model call gives a model, and
//! which vector stores the code reads and writes. Deterministic, like the call-site extractor
//! (#458): every fact is read from the code, or set not determined with a plain reason, and a
//! tool or store the extractor cannot resolve shows as not determined, never silently missing.
//!
//! # Tools (`CallSite::tools`)
//!
//! For each call site, the tool list the call passes ([`tools`], [`tool_shapes`]): `tools`
//! (and OpenAI's older `functions`, Anthropic's `mcp_servers`, a Gemini `config`), and for a
//! call that makes a model object (a LangChain chat model, a Gemini `GenerativeModel`) the tools
//! this file binds to it (`bind_tools`, an agent factory). Each tool is named as the model sees
//! it, with where it is defined and its kind (function, MCP server or provider tool; a vendor
//! tool's kind comes from the reviewed table in [`tool_types`], and a type it does not list is
//! not determined). A list built at runtime, or used anywhere but a tool slot ([`tools`]), is
//! "tools set at runtime, not enumerated". A call that cannot take tools
//! (an embedding, an image, a transcription) and a call that passes none have a complete,
//! empty list.
//!
//! # Vector stores (`AiInventory::vector_stores`)
//!
//! Each store the code opens through a client of the table libraries ([`store_table`]:
//! Pinecone, Chroma, Qdrant, Weaviate and the LangChain store classes), one entry per library
//! and name, with access `read`, `write` or `read and write` from the methods the code calls
//! ([`stores`]). pgvector is listed from a migration's `CREATE EXTENSION vector` with access not
//! determined, since the code reaches it through SQL. A file that imports a store module but
//! makes no client the table reads still gets an entry, not determined.
//!
//! # Which stores a call retrieves from (`CallSite::vector_stores`)
//!
//! A generation or agent call lists the stores read in its own function. The link is only that
//! close: a read in another function whose results reach the call is not followed, so in a
//! repository with any store the list is not determined (with the stores seen). In a repository
//! with no store at all, every call's list is complete and empty, unless a file that may hold a
//! store could not be read: then every list is not determined and names it. The map's store list
//! carries the same answer (`AiInventory::vector_stores_status`, saved map version 6).
//!
//! # Names only
//!
//! Tool and store names are literals copied from the client's code. They are bounded
//! ([`names::MAX_NAME_CHARS`]) and a name that looks like a key, a token or an address is
//! recorded as not determined, never copied. No endpoint, URL, key or host is ever read: the
//! extractor reads only the name positions of [`store_table`] and the name fields of a tool. A
//! reason names a place and plain names only, never the code's own text ([`names::shown`]).

mod ecma_names;
mod ecma_syntax;
mod elsewhere;
mod names;
mod py_names;
mod py_syntax;
mod store_table;
mod store_walk;
mod stores;
mod syntax;
mod tool_shapes;
mod tool_types;
mod tools;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use tree_sitter::Node;

use crate::ai_app::inventory::{
    AiInventory, CallSite, Completeness, EntryId, Found, Language, Operation, Reason, RepoPath,
    ToolRef, Traced,
};
use crate::ai_app::registry::AiExtractor;
use crate::arch_checker::RepoView;
use crate::model_calls::table::{self, SdkLang};

pub use stores::StoreScan;
#[cfg(test)]
pub(crate) use tools::RUNTIME as TOOLS_SET_AT_RUNTIME;

use ecma_syntax::Ecma;
use py_syntax::Py;
use syntax::Syntax;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    Some(Box::new(ToolsAndStoresExtractor::default()))
}

/// The extractor in the registry's shape: `locate` adds the stores and every file the store scan
/// could not read (#835's unread channel, so an unread store file is never dropped), and
/// `enrich` fills each call's tools and the stores it retrieves from.
///
/// `locate` keeps its scan for `enrich` of the same build, so each store file is parsed once.
/// `enrich` takes it only when it was made from the same repository view (the same file list);
/// otherwise it scans again, so a kept scan never fills another repository's map.
#[derive(Debug, Default)]
pub struct ToolsAndStoresExtractor {
    kept: Mutex<Option<KeptScan>>,
}

/// A scan `locate` made, with the repository view it was made from.
#[derive(Debug)]
struct KeptScan {
    spec: String,
    files: (usize, usize),
    scan: StoreScan,
}

/// Which file list a repository view holds: its address and length.
fn files_of(repo: &RepoView<'_>) -> (usize, usize) {
    (repo.files.as_ptr() as usize, repo.files.len())
}

impl AiExtractor for ToolsAndStoresExtractor {
    fn locate(&self, repo: &RepoView<'_>, found: &mut Found) {
        let scan = scan_stores(repo);
        found.vector_stores.extend(scan.entries.iter().cloned());
        found.unread.extend(scan.unread.iter().cloned());
        let kept = KeptScan {
            spec: repo.spec.to_string(),
            files: files_of(repo),
            scan,
        };
        *self.kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(kept);
    }

    fn enrich(&self, repo: &RepoView<'_>, map: &mut AiInventory) {
        let kept = self
            .kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .filter(|k| k.spec == repo.spec && k.files == files_of(repo));
        let scan = match kept {
            Some(kept) => kept.scan,
            None => scan_stores(repo),
        };
        fill(repo, map, &scan);
    }
}

/// Every vector store in `repo`, before the map assigns ids.
pub fn scan_stores(repo: &RepoView<'_>) -> StoreScan {
    stores::scan(repo)
}

/// Fill each call site's tools and the stores it retrieves from. `scan` is what
/// [`scan_stores`] returned for the same repository, whose entries the map was built with.
pub fn fill(repo: &RepoView<'_>, map: &mut AiInventory, scan: &StoreScan) {
    fill_counted(repo, map, scan);
}

/// [`fill`], with the number of steps the tool reader took.
fn fill_counted(repo: &RepoView<'_>, map: &mut AiInventory, scan: &StoreScan) -> usize {
    let steps = std::cell::Cell::new(0);
    let ids = store_ids(map, scan);
    let reach = StoreReach::of(map, scan);
    map.set_vector_stores_status(match &reach.unread {
        None => Completeness::Complete,
        Some(unread) => Completeness::NotDetermined {
            reason: because(unread.clone()),
        },
    });
    let mut by_file: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, site) in map.call_sites().iter().enumerate() {
        by_file
            .entry(site.location().file.as_str().to_string())
            .or_default()
            .push(index);
    }
    for (path, indexes) in by_file {
        let source = repo
            .files
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, s)| s.as_str());
        let filled: Vec<(usize, Traced<ToolRef>, Traced<EntryId>)> = match source {
            Some(source) => {
                let sites: Vec<&CallSite> = indexes.iter().map(|i| &map.call_sites()[*i]).collect();
                let results = match sites.first().map(|s| s.language) {
                    Some(Language::Python) => {
                        fill_file::<Py>(repo, &path, source, &sites, scan, &ids, &reach, &steps)
                    }
                    Some(_) => {
                        fill_file::<Ecma>(repo, &path, source, &sites, scan, &ids, &reach, &steps)
                    }
                    None => Vec::new(),
                };
                indexes
                    .iter()
                    .copied()
                    .zip(results)
                    .map(|(i, (t, s))| (i, t, s))
                    .collect()
            }
            None => indexes
                .iter()
                .map(|i| {
                    let reason = because("the file was not handed to the extractor");
                    (
                        *i,
                        Traced::partial(Vec::new(), reason.clone()),
                        Traced::partial(Vec::new(), reason),
                    )
                })
                .collect(),
        };
        for (index, tools, stores) in filled {
            let site = &mut map.call_sites_mut()[index];
            site.tools = tools;
            site.vector_stores = stores;
        }
    }
    map.normalize();
    steps.get()
}

/// The map id of each scanned entry, by its index in `scan.entries`.
fn store_ids(map: &AiInventory, scan: &StoreScan) -> Vec<Option<EntryId>> {
    scan.entries
        .iter()
        .map(|entry| {
            map.vector_stores()
                .iter()
                .find(|s| {
                    s.location() == entry.location()
                        && s.library == entry.library
                        && s.name == entry.name
                })
                .map(|s| s.id().clone())
        })
        .collect()
}

/// The tools and stores of the call sites of one file, in the order of `sites`. The steps the
/// tool reader took are added to `steps`.
#[allow(clippy::too_many_arguments)] // one call's worth of context, used in one place
fn fill_file<S: Syntax>(
    repo: &RepoView<'_>,
    path: &str,
    source: &str,
    sites: &[&CallSite],
    scan: &StoreScan,
    ids: &[Option<EntryId>],
    reach: &StoreReach,
    steps: &std::cell::Cell<usize>,
) -> Vec<(Traced<ToolRef>, Traced<EntryId>)> {
    let unreadable = |reason: Reason| {
        sites
            .iter()
            .map(|_| {
                (
                    Traced::partial(Vec::new(), reason.clone()),
                    Traced::partial(Vec::new(), reason.clone()),
                )
            })
            .collect()
    };
    let Some(tree) = S::parse(path, source) else {
        return unreadable(because(
            "the file is too deeply nested to read again, so its tools and stores are not \
             determined",
        ));
    };
    let file = match RepoPath::new(path) {
        Ok(file) => file,
        Err(e) => return unreadable(because(format!("the path cannot be used ({e})"))),
    };
    let names = S::names(&tree, source);
    let calls: Vec<Node<'_>> = crate::extract::ecma_walk::descendants(tree.root_node())
        .into_iter()
        .filter(|n| S::is_call(*n))
        .collect();
    let model_names = model_call_names(S::LANG);
    let nodes: Vec<Option<Node<'_>>> = sites
        .iter()
        .map(|site| site_node::<S>(&calls, site, source, &model_names))
        .collect();
    let model_calls = nodes.iter().flatten().map(|n| n.id()).collect();
    let reader = tools::ToolReader::<S>::new(path, source, &names, repo.files, file, model_calls);
    let filled = sites
        .iter()
        .zip(nodes)
        .map(|(site, node)| {
            let Some(node) = node else {
                let reason = because(format!(
                    "the call at line {} could not be found again, so its tools and stores are \
                     not determined",
                    site.location().line
                ));
                return (
                    Traced::partial(Vec::new(), reason.clone()),
                    Traced::partial(Vec::new(), reason),
                );
            };
            let tools = reader.tools_at(node, &site.operation);
            let stores = linked_stores::<S>(node, path, &site.operation, scan, ids, reach);
            (tools, stores)
        })
        .collect();
    steps.set(steps.get() + reader.steps());
    filled
}

/// The stores a call retrieves from: those read in the call's own function.
fn linked_stores<S: Syntax>(
    node: Node<'_>,
    path: &str,
    operation: &crate::ai_app::inventory::Fact<Operation>,
    scan: &StoreScan,
    ids: &[Option<EntryId>],
    reach: &StoreReach,
) -> Traced<EntryId> {
    if let Some(op) = operation.value() {
        if !matches!(op, Operation::Generation | Operation::AgentRun) {
            return Traced::complete(Vec::new());
        }
    }
    if !reach.any_store && reach.unread.is_none() {
        return Traced::complete(Vec::new());
    }
    let function = S::function_around(node);
    let items: Vec<EntryId> = scan
        .reads
        .iter()
        .filter(|(read, _)| read.file == path && read.function == function)
        .filter_map(|(_, index)| ids.get(*index).cloned().flatten())
        .collect();
    let mut reasons = Vec::new();
    if let Some(unread) = &reach.unread {
        reasons.push(unread.clone());
    }
    if reach.any_store {
        reasons.push(
            "a store is linked when it is read in the same function as the call; a read in \
             another function whose results reach the call is not followed"
                .to_string(),
        );
    }
    Traced::partial(items, because(reasons.join("; ")))
}

/// What the store scan saw of the repository, for every call's retrieval list: whether the map
/// holds any store, and which files that may hold one could not be read. An unread file can
/// hold a store any call reads, so its retrieval list is never complete then (#460 review,
/// round 1, must-fix 2).
struct StoreReach {
    any_store: bool,
    unread: Option<String>,
}

impl StoreReach {
    fn of(map: &AiInventory, scan: &StoreScan) -> Self {
        const SHOWN: usize = 3;
        let unread = (!scan.unread.is_empty()).then(|| {
            let mut files: Vec<&str> = scan.unread.iter().map(|u| u.file.as_str()).collect();
            files.sort_unstable();
            files.dedup();
            let mut shown = files
                .iter()
                .take(SHOWN)
                .copied()
                .collect::<Vec<_>>()
                .join(", ");
            if files.len() > SHOWN {
                shown.push_str(&format!(" and {} more", files.len() - SHOWN));
            }
            let noun = if files.len() == 1 { "a file" } else { "files" };
            format!("{noun} that may hold a vector store could not be read: {shown}")
        });
        StoreReach {
            any_store: !map.vector_stores().is_empty(),
            unread,
        }
    }
}

/// The call node of a call site: the call starting at its line and column. Several calls can
/// start there (`openai.chat.completions.create(...).then(...)`, `getClient().chat...`): the one
/// whose callee ends in a name the SDK table lists wins, then the innermost.
fn site_node<'t, S: Syntax>(
    calls: &[Node<'t>],
    site: &CallSite,
    source: &str,
    model_names: &[&str],
) -> Option<Node<'t>> {
    let at = site.location();
    let mut candidates: Vec<Node<'t>> = calls
        .iter()
        .copied()
        .filter(|n| {
            let (line, column) = syntax::position(*n);
            line == at.line && column == at.column
        })
        .collect();
    candidates.sort_by_key(|n| n.byte_range().len());
    let listed = candidates.iter().copied().find(|n| {
        S::callee(*n).is_some_and(|c| {
            let callee = syntax::text(c, source);
            let last = callee.rsplit('.').next().unwrap_or(callee).trim();
            model_names.contains(&last)
        })
    });
    listed.or_else(|| candidates.first().copied())
}

/// Every last name segment of a method, constructor or function the SDK table lists.
fn model_call_names(lang: SdkLang) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for sdk in table::sdks_for(lang) {
        for shape in sdk
            .methods
            .iter()
            .chain(sdk.constructors)
            .chain(sdk.functions)
        {
            out.push(shape.name.rsplit('.').next().unwrap_or(shape.name));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn because(text: impl Into<String>) -> Reason {
    Reason::new(text).unwrap_or_else(|_| Reason::not_extracted())
}
