//! The model call-site extractor (#458): every call to a model SDK in a repository's
//! JavaScript, TypeScript and Python code, with the model id when the code states it.
//!
//! It answers the first question of any AI due diligence, "which models does this product
//! call", from the code alone. Deterministic: no model, no network, no clock. It builds the AI
//! surface map's call sites ([`AiInventory`], #457) and fills, for each one, the library, the
//! provider, the operation and the model id. Then the call context extractor (#786,
//! [`crate::ai_app::extractors::call_context`]) fills each call's runtime, and the tools and
//! stores extractor (#460, [`crate::ai_app::extractors::tools_and_stores`]) adds the vector
//! stores and fills each call's tools and the stores it retrieves from. The prompt and input
//! extractors (#459, #461, [`crate::ai_app::extractors::prompts`] and
//! [`crate::ai_app::extractors::inputs`]) fill its prompts and inputs. Every other section stays
//! "not extracted" for the stories that fill it (#724, the rest of #786).
//!
//! The registry-shaped `ModelCallExtractor` is not public API: the entry point is
//! [`model_call_inventory`], which runs the AI map's registry ([`crate::ai_app::registry`],
//! with this extractor in its `call_sites` slot, #835) behind the domain gate. No other public
//! path builds a map with call sites, so the gate and the unread files always come with it.
//!
//! ```compile_fail
//! use camerata_checks::model_calls::ModelCallExtractor;
//! ```
//!
//! ```compile_fail
//! use camerata_checks::ai_app::registry::registered_extractors;
//! ```
//!
//! ```compile_fail
//! use camerata_checks::ai_app::extractors::call_sites;
//! ```
//!
//! # What it reads
//!
//! The syntax tree of each file (the tree-sitter grammars the highlighter and the extractor
//! layer already use), so a comment or a string that mentions an SDK is never a call. A call is
//! recognized from the one table of SDK shapes in [`table`]:
//!
//! - a method on a client the same file constructs (`const client = new OpenAI()`, then
//!   `client.chat.completions.create(...)`), on an inline construction or on a module that is
//!   itself a client (Python `openai.chat.completions.create`). When one variable holds clients
//!   of more than one SDK (`if a: client = OpenAI() else: client = Anthropic()`), the call is
//!   listed when any of them has the method, with every such library named and the provider not
//!   determined. A class the table does not list but that comes from a listed SDK's module or
//!   npm scope (`AnthropicNext` from `@anthropic-ai/sdk`) is read against that SDK's rows, alone,
//!   inline or sharing a variable with a listed client, with the provider not determined (#872).
//!   A client assigned through Python's `global` or `nonlocal` is visible where that name lives.
//!   A client made by a function the same file defines and returns (`const c = makeClient()`)
//!   is followed to its class (#998). A method the table does not list, called on such a client
//!   with a `model` key, is still an entry with the operation not determined (#998);
//! - a constructor or function of the SDK that names a model itself (`new ChatOpenAI(...)`,
//!   `generateText({ model: openai("...") })`, `GenerativeModel("...")`). A function the table
//!   does not list, exported by a listed SDK module and called with a `model` key, is still an
//!   entry with the operation not determined (#1025). A class the table does not list, imported
//!   from a listed SDK module and constructed with a model (`new ChatAcmeNext({ model: "..." })`
//!   or `ChatAcmeNext({ model: "..." })` in JavaScript, `ChatAcmeNext(model="...")` in Python),
//!   is an entry with the operation and the provider not determined (#1065). An unlisted class
//!   reads `model` plus every key the row's listed constructors read, so LangChain rows read
//!   `modelName` and `model_name` too;
//! - a method whose path is a table method but whose client is made in another file
//!   (`import { openai } from "./lib/openai"`), when the call names a model. The entry names the
//!   library by the call's shape and says the provider is not determined, because imports are
//!   not followed.
//!
//! Test code ([`crate::extract::paths::is_test_path`]) and vendored or built code are not read.
//!
//! Plain HTTP calls to a model API with no SDK (#723) are read beside the SDK calls, from the
//! host in the reviewed provider table: see [`http`], which says where each host is listed.
//!
//! Not read at all, so a model call there has no entry: the script blocks of `.vue`, `.svelte`
//! and `.astro` files, Jupyter notebook cells (`.ipynb`).
//!
//! A call on what a function imported from another file returns is never followed into that
//! file: in both languages it is read by the call's shape (in Python since the EM ruling on
//! #998's design note: an imported lowercase name is a function whose return is not known, an
//! imported capitalised name a class that is not an SDK's, #872).
//!
//! # The model id
//!
//! Exactly one of ([`ModelId`]): a string literal at the call; a module-level constant (or a
//! property of a module-level constant object) in the same file, resolved to its literal, with
//! the constant's name; the default of an environment lookup (`process.env.X ?? "..."`,
//! `os.getenv("X", "...")`) with the variable's name; or not determined with the reason (a
//! function parameter, an import from another file, an environment variable with no default, no
//! model named at all, a later key the code computes in the same object). A later member of an
//! object literal replaces an earlier one, whether it is a pair, a shorthand, a computed literal
//! key (`["model"]`) or an accessor (#872). Imports are never followed into another file: a model id defined in
//! another module is not determined (the default on #458's open question). A literal longer than
//! [`MAX_MODEL_ID_CHARS`] or shaped like a key or token is never copied.
//!
//! # Gate and absence
//!
//! It runs only when the `ai-app` domain is armed ([`AiAppDomain`]): the caller passes the
//! decision stack detection made (#370). A repository the domain is not armed on has no
//! inventory at all (`None`), not an empty one. An armed repository with no call site has an
//! empty map.
//!
//! # Fail closed
//!
//! A file it cannot read (nested too deeply to walk safely, or a path that cannot be made
//! repository-relative) is never silently dropped: the extractor adds it to the registry's
//! shared result ([`Found::unread`]), the map keeps it ([`AiInventory::unread`]) and
//! [`ModelCallInventory::unread`] names it with the reason, for the coverage statement (#725).
//! When the registry refuses the map (an extractor broke the ids), the entry point returns a
//! map with no call site and every source file it would have read named unread, never a map
//! that looks complete.

mod coverage;
mod ecma;
mod ecma_returns;
mod ecma_values;
mod ecma_writes;
mod http;
mod http_ecma;
mod http_names;
mod http_python;
mod python;
mod python_values;
mod python_writes;
mod receiver;
mod resolve;
mod scoped;
mod specifier;
pub(crate) mod table;

#[cfg(test)]
mod tests;

use crate::ai_app::inventory::{
    AiInventory, CallSite, Fact, Found, Language, Location, ModelId, Operation, Reason, RepoPath,
    Scope,
};
use crate::ai_app::registry::{build_map, registered_extractors, AiExtractor};
use crate::arch_checker::RepoView;
use crate::extract::paths::is_test_path;

pub use crate::ai_app::inventory::UnreadFile;
pub use crate::ai_app::inventory::{Coverage, MapCoverage, NotReadKind};
pub use coverage::NOT_FOLLOWED;
pub(crate) use ecma::normalize_specifier;
pub(crate) use resolve::looks_like_secret;
pub use resolve::MAX_MODEL_ID_CHARS;

/// The library of a plain HTTP entry whose request this extractor does not read (#723): a model
/// API host passed to a function it does not know as a request, or named where no request in the
/// file uses it.
pub const PLAIN_HTTP: &str = "plain HTTP";

/// Whether stack detection armed the `ai-app` domain on the repository (#370). The extractor
/// does not decide this itself: the caller passes the decision the inspection already made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiAppDomain {
    Armed,
    NotArmed,
}

/// What the extractor produced for one repository. Serializable so an inspection can keep it in
/// its run record, which the AI coverage statement (#725) reads.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelCallInventory {
    /// The map with its call sites, as the registry builds it. The sections other stories fill
    /// are not extracted yet.
    pub map: AiInventory,
    /// Files that may hold a model call but could not be read, with the reason, sorted by path.
    /// The same list as [`AiInventory::unread`] on `map`, kept here for callers that read it
    /// beside the map.
    pub unread: Vec<UnreadFile>,
}

impl ModelCallInventory {
    /// The same inventory with the count of files the inspection's walk named and did not hand
    /// over, added to the map's coverage statement (#1132). The map cannot see those files; the
    /// inspection can.
    #[must_use]
    pub fn with_walk_skipped(mut self, files: usize) -> Self {
        if let Coverage::Stated(stated) = self.map.coverage().clone() {
            self.map = self.map.with_coverage(stated.with_walk_skipped(files));
        }
        self
    }
}

/// The AI map of `repo` with its model call sites, or `None` when the `ai-app` domain is not
/// armed on it.
///
/// This is the registry run behind the gate (#835): every registered extractor, in slot order
/// (the call sites first, then the ones that enrich them, such as the runtime, #786). Each file is
/// read once.
pub fn model_call_inventory(
    repo: &RepoView<'_>,
    domain: AiAppDomain,
) -> Option<ModelCallInventory> {
    if domain == AiAppDomain::NotArmed {
        return None;
    }
    Some(inventory_with(repo, &registered_extractors()))
}

/// The map `extractors` build through the registry. When the registry refuses the map, no call
/// site is returned and every source file the call-site extractor would have read is named
/// unread with the reason (fail closed: a refused map never reads as a complete one). The
/// reason is client text, so it is a plain sentence; the build error's developer text goes to
/// the log.
pub(crate) fn inventory_with(
    repo: &RepoView<'_>,
    extractors: &[Box<dyn AiExtractor>],
) -> ModelCallInventory {
    let map = build_map(repo, extractors).unwrap_or_else(|refused| {
        tracing::warn!(repo = repo.spec, error = %refused, "the AI map was refused");
        let reason = resolve::because(
            "the AI map could not be built safely, so this file's model calls are not listed",
        );
        let unread = candidate_files(repo)
            .into_iter()
            .map(|(path, _)| UnreadFile {
                file: path.clone(),
                reason: reason.clone(),
            })
            .collect();
        AiInventory::build(Found {
            unread,
            ..Found::default()
        })
    });
    let map = map.with_coverage(coverage::coverage_of(repo));
    ModelCallInventory {
        unread: map.unread().to_vec(),
        map,
    }
}

/// The identity scope of a JavaScript or TypeScript node, by the rule the call sites follow, so
/// a vector store's id (#460) is derived the same way.
pub(crate) fn ecma_scope(node: tree_sitter::Node<'_>, source: &str) -> Scope {
    ecma_values::scope_of(node, source)
}

/// The identity scope of a Python node, by the rule the call sites follow.
pub(crate) fn python_scope(node: tree_sitter::Node<'_>, source: &str) -> Scope {
    python_values::scope_of(node, source)
}

/// The extractor in the AI map's registry shape ([`AiExtractor`]), registered in the slot
/// `ai_app::extractors::call_sites` (#835). It adds the call sites to [`Found::call_sites`] and
/// every file it could not read to [`Found::unread`], so nothing it could not read is dropped.
///
/// Crate-private: the public surface is [`model_call_inventory`] and its result types.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ModelCallExtractor;

impl AiExtractor for ModelCallExtractor {
    fn locate(&self, repo: &RepoView<'_>, found: &mut Found) {
        let (call_sites, unread) = locate(repo);
        found.call_sites.extend(call_sites);
        found.unread.extend(unread);
    }
}

/// One call the language walkers recognized, before it becomes a [`CallSite`].
#[derive(Debug, Clone)]
pub(crate) struct Recognized {
    /// 1-based line and byte column of the call.
    pub line: u32,
    pub column: u32,
    pub scope: Scope,
    pub library: String,
    pub provider: Fact<String>,
    pub operation: Fact<Operation>,
    pub model: ModelId,
}

/// Every call site in the repository, and the files that could not be read. Files are read in
/// parallel; the map's build sorts the result, so the order never reaches the output.
fn locate(repo: &RepoView<'_>) -> (Vec<CallSite>, Vec<UnreadFile>) {
    let files = candidate_files(repo);
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8);
    let chunk = files.len().div_ceil(workers).max(1);
    let results: Vec<(Vec<CallSite>, Vec<UnreadFile>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|part| (part, scope.spawn(move || read_files(part))))
            .collect();
        handles
            .into_iter()
            .map(|(part, handle)| handle.join().unwrap_or_else(|_| stopped(part)))
            .collect()
    });
    let mut sites = Vec::new();
    let mut unread = Vec::new();
    for (s, u) in results {
        sites.extend(s);
        unread.extend(u);
    }
    (sites, unread)
}

/// The files the extractor reads: JavaScript, TypeScript and Python, except test, vendored and
/// built code.
fn candidate_files<'a>(repo: &RepoView<'a>) -> Vec<&'a (String, String)> {
    repo.files
        .iter()
        .filter(|(path, _)| source_language(path).is_some() && !skipped(path))
        .collect()
}

/// A group of files whose reader stopped unexpectedly: every file in it is named unread, so a
/// fault never turns into a silently missing call site.
fn stopped(files: &[&(String, String)]) -> (Vec<CallSite>, Vec<UnreadFile>) {
    let unread = files
        .iter()
        .map(|(path, _)| UnreadFile {
            file: path.clone(),
            reason: resolve::because(
                "the extractor stopped unexpectedly while reading this file's group, so its model \
                 calls were not extracted",
            ),
        })
        .collect();
    (Vec::new(), unread)
}

fn read_files(files: &[&(String, String)]) -> (Vec<CallSite>, Vec<UnreadFile>) {
    let mut sites = Vec::new();
    let mut unread = Vec::new();
    for (path, content) in files {
        match read_file(path, content) {
            Ok(found) => sites.extend(found),
            Err(reason) => unread.push(UnreadFile {
                file: path.clone(),
                reason,
            }),
        }
    }
    (sites, unread)
}

/// The call sites in one file. `Err` with the reason when the file may hold a call but cannot
/// be read.
fn read_file(path: &str, content: &str) -> Result<Vec<CallSite>, Reason> {
    let Some(language) = source_language(path) else {
        return Ok(Vec::new());
    };
    let recognized = match language {
        Language::Python => http::merge(python::calls(content)?, http_python::calls(content)?),
        Language::JavaScript | Language::TypeScript => http::merge(
            ecma::calls(path, content)?,
            http_ecma::calls(path, content)?,
        ),
    };
    if recognized.is_empty() {
        return Ok(Vec::new());
    }
    let file = RepoPath::new(path)
        .map_err(|e| resolve::because(format!("the path cannot be used as a repo path ({e})")))?;
    Ok(recognized
        .into_iter()
        .map(|r| {
            let location = Location {
                file: file.clone(),
                line: r.line,
                column: r.column,
                scope: r.scope,
            };
            let mut site = CallSite::new(location, language, r.library);
            site.provider = r.provider;
            site.operation = r.operation;
            site.model = r.model;
            site
        })
        .collect())
}

/// The map's language for a path, for the three languages the extractor reads.
pub(crate) fn source_language(path: &str) -> Option<Language> {
    use crate::extract::{lang_for_path, SourceLang};
    match lang_for_path(path)? {
        SourceLang::TypeScript | SourceLang::Tsx => Some(Language::TypeScript),
        SourceLang::JavaScript => Some(Language::JavaScript),
        SourceLang::Python => Some(Language::Python),
        SourceLang::Rust => None,
    }
}

/// Test code, and vendored or built code, which is not the product's own.
pub(crate) fn skipped(path: &str) -> bool {
    const FRAGMENTS: &[&str] = &[
        "/node_modules/",
        "/dist/",
        "/build/",
        "/.next/",
        "/vendor/",
        "/site-packages/",
        "/.venv/",
        "/venv/",
        "/__pycache__/",
    ];
    if is_test_path(path) || path.ends_with(".min.js") || path.ends_with(".d.ts") {
        return true;
    }
    let padded = format!("/{}", path.replace('\\', "/"));
    FRAGMENTS.iter().any(|f| padded.contains(f))
}
